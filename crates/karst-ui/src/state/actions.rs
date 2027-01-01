use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use egui::Context;
use karst_core::{
    AiProposal, Block, BlockId, BlockKind, Document, Frontmatter, NoteId, NoteSummary,
    SessionState, WindowSession, document_content_hash, remove_ai_markers_commands,
};
use karst_editor::BlockIdAllocator;
use karst_editor_egui::EditorView;

use crate::backend::{Backend, BackendEvent, ChangeKind, Intent, UiError};
use crate::design;

use super::format::{derive_document_title, filter_notes_by_tags};
use super::persistence::{save_current_note, save_current_note_async};
use super::{
    AI_PROPOSAL_HISTORY_CAPACITY, AUTO_SAVE_DEBOUNCE, AUTO_SAVE_RETRY_DELAY,
    AiProposalHistoryEntry, AiProposalStatus, ConflictState, NOTE_CACHE_CAPACITY,
    PendingAiProposal, PendingOpen, SaveState, UiState, WINDOW_ID,
};

impl UiState {
    /// 关闭框架 / 退出应用前的同步 flush。
    pub fn flush(&mut self, backend: &Arc<dyn Backend>) -> Result<(), UiError> {
        save_current_note(backend, self)?;
        backend.flush_pending()?;

        let (width, height) = self.window_host.window_size();
        let snapshot = self.editor.cursor().clone();
        let window = WindowSession {
            width: if width.is_finite() && width > 0.0 {
                width
            } else {
                1000.0
            },
            height: if height.is_finite() && height > 0.0 {
                height
            } else {
                700.0
            },
        };
        let session = SessionState {
            window,
            active_note: self.current_note_id.clone(),
            active_note_path: self.current_note_path.clone(),
            cursor: snapshot.cursor,
            selection: snapshot.selection.clone(),
            sidebar_width: self.sidebar_width,
            right_panel_open: self.right_panel_open,
            sidebar_scroll: 0.0,
            editor_scroll: self.editor.scroll_y(),
            theme: self.theme.as_str().to_owned(),
        };
        backend.save_session(WINDOW_ID, &session)?;
        self.dirty = false;
        Ok(())
    }

    pub fn show_error(&mut self, error: impl ToString) {
        self.error_message = Some(error.to_string());
    }

    /// 当前文档能直接提供的标题：frontmatter title → 正文首个 Heading/首行。
    /// 正文派生结果按文档 revision 缓存，避免每帧解析首个块。
    fn live_note_title(&mut self) -> Option<String> {
        let frontmatter_title = self.editor.document().meta.title.trim().to_owned();
        if !frontmatter_title.is_empty() {
            return Some(frontmatter_title);
        }
        let revision = self.editor.document_revision();
        if let Some((cached_revision, title)) = &self.derived_title_cache
            && *cached_revision == revision
        {
            return (!title.is_empty()).then(|| title.clone());
        }
        let derived = derive_document_title(self.editor.document());
        self.derived_title_cache = Some((revision, derived.clone()));
        (!derived.is_empty()).then_some(derived)
    }

    /// 当前笔记标题：live title → 列表标题 → “无标题笔记”。
    pub(crate) fn current_note_title(&mut self) -> String {
        if let Some(title) = self.live_note_title() {
            return title;
        }
        let list_title = self
            .note_list
            .iter()
            .find(|note| Some(&note.path) == self.current_note_path.as_ref())
            .map(|note| note.title.trim().to_owned())
            .unwrap_or_default();
        if list_title.is_empty() {
            "无标题笔记".to_owned()
        } else {
            list_title
        }
    }

    /// 把当前文档的实时标题同步回侧栏列表，保证编辑 H1 后左侧标题立即跟随。
    pub(crate) fn sync_current_note_title(&mut self) {
        let Some(path) = self.current_note_path.clone() else {
            return;
        };
        let title = self
            .live_note_title()
            .unwrap_or_else(|| "无标题笔记".to_owned());
        let mut changed = false;
        if let Some(note) = self.note_list.iter_mut().find(|note| note.path == path)
            && note.title != title
        {
            note.title = title;
            changed = true;
        }
        if changed {
            self.note_list_revision = self.note_list_revision.wrapping_add(1);
        }
    }

    /// 切换主题并立即应用到 egui/编辑器（M2.5）。
    pub fn toggle_theme(&mut self, ctx: &Context) {
        self.theme = self.theme.toggled();
        self.tokens = self.theme.tokens();
        self.theme.apply(ctx);
        self.applied_theme = Some(self.theme);
        self.editor
            .set_render_style(design::render_style(&self.tokens));
        if !self.has_modal() {
            self.editor.request_focus();
        }
        ctx.request_repaint();
    }

    pub(super) fn install_note(
        &mut self,
        path: PathBuf,
        document: Document,
        block_ids: BlockIdAllocator,
    ) {
        let note_id = document.meta.id.clone();
        let mut editor = EditorView::new(document, block_ids, design::editor_style(&self.tokens));
        editor.set_render_style(design::render_style(&self.tokens));
        editor.set_window_host(self.window_host.clone());
        editor.set_attachment_root(self.vault_root.clone());
        self.editor = editor;
        self.current_note_path = Some(path.clone());
        self.current_note_id = Some(note_id);
        self.derived_title_cache = None;
        self.note_cache.retain(|(cached, _, _)| cached != &path);
        self.pending_open = None;
        self.dirty = false;
        self.save_state = SaveState::Saved;
        self.last_doc_changed = None;
        self.auto_save_retry_at = None;
        self.ai_proposal = None;
        self.ai_request = None;
        self.reset_search_highlights();
        self.apply_pending_search_highlight();
        self.maybe_show_pending_ai_proposal();
    }

    fn empty_editor(&self) -> EditorView {
        let document = Document {
            meta: Frontmatter::default(),
            blocks: vec![Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: String::new(),
            }],
        };
        let mut editor = EditorView::new(
            document,
            BlockIdAllocator::new(2),
            design::editor_style(&self.tokens),
        );
        editor.set_render_style(design::render_style(&self.tokens));
        editor.set_window_host(self.window_host.clone());
        editor.set_attachment_root(self.vault_root.clone());
        editor
    }

    pub(super) fn push_current_to_cache(&mut self) {
        let Some(path) = self.current_note_path.clone() else {
            return;
        };
        if self.pending_open.is_some() {
            return;
        }
        let placeholder = self.empty_editor();
        let mut editor = std::mem::replace(&mut self.editor, placeholder);
        // 缓存文档时保留 Document/undo/滚动位置，但释放可重建的布局、渲染与图片纹理缓存。
        editor.clear_visual_caches();
        let dirty = self.dirty;
        self.note_cache.retain(|(cached, _, _)| cached != &path);
        self.note_cache.push((path, editor, dirty));
        if self.note_cache.len() > NOTE_CACHE_CAPACITY {
            self.note_cache.remove(0);
        }
    }

    fn take_cached_editor(&mut self, path: &PathBuf) -> Option<(EditorView, bool)> {
        let idx = self.note_cache.iter().position(|(p, _, _)| p == path)?;
        let (_, editor, dirty) = self.note_cache.remove(idx);
        Some((editor, dirty))
    }

    pub(super) fn invalidate_cached_note(&mut self, path: &std::path::Path) {
        self.note_cache.retain(|(cached, _, _)| cached != path);
    }

    fn install_cached_editor(&mut self, path: PathBuf, mut editor: EditorView, dirty: bool) {
        // 缓存期间主题可能切换，安装时同步当前主题的渲染样式。
        editor.set_render_style(design::render_style(&self.tokens));
        editor.set_attachment_root(self.vault_root.clone());
        editor.request_focus();
        let note_id = editor.document().id().clone();
        self.editor = editor;
        self.current_note_path = Some(path);
        self.current_note_id = Some(note_id);
        self.derived_title_cache = None;
        self.pending_open = None;
        self.dirty = dirty;
        self.save_state = if dirty {
            SaveState::Unsaved
        } else {
            SaveState::Saved
        };
        self.last_doc_changed = dirty.then(Instant::now);
        self.auto_save_retry_at = None;
        self.ai_proposal = None;
        self.ai_request = None;
        self.reset_search_highlights();
        self.apply_pending_search_highlight();
        self.maybe_show_pending_ai_proposal();
    }

    pub(super) fn install_empty_editor(&mut self) {
        self.editor = self.empty_editor();
        self.current_note_path = None;
        self.current_note_id = None;
        self.derived_title_cache = None;
        self.pending_open = None;
        self.dirty = false;
        self.save_state = SaveState::Saved;
        self.last_doc_changed = None;
        self.auto_save_retry_at = None;
        self.ai_proposal = None;
        self.ai_request = None;
        self.pending_search_highlight = None;
        self.reset_search_highlights();
    }

    /// 处理拖入窗口的文件：图片写入 `attachments/` 并插入图片语法，其它文件写入附件并插入链接。
    pub(crate) fn handle_dropped_files(&mut self, ctx: &Context, backend: &Arc<dyn Backend>) {
        let dropped = ctx.input(|input| input.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        for file in dropped {
            let path = file.path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("attachment")
                .to_owned();
            let bytes = match file.bytes() {
                Ok(bytes) => bytes,
                Err(e) => {
                    self.show_error(format!("读取拖入文件失败：{e}"));
                    continue;
                }
            };
            let ext = Path::new(&name)
                .extension()
                .and_then(|ext| ext.to_str())
                .unwrap_or("");
            let lower_ext = ext.to_ascii_lowercase();
            let is_image = matches!(lower_ext.as_str(), "png" | "jpg" | "jpeg");
            let rel = match backend.store_attachment(&bytes, ext) {
                Ok(rel) => rel,
                Err(e) => {
                    self.show_error(format!("保存附件失败：{e}"));
                    continue;
                }
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            let stem = Path::new(&name)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("attachment");
            let markdown = if is_image {
                format!("![{}]({})", escape_markdown_label(stem), rel)
            } else {
                format!("[{}]({})", escape_markdown_label(stem), rel)
            };
            if self.editor.insert_markdown(&markdown) {
                self.mark_content_changed();
            }
        }
    }

    /// 剪贴板图片粘贴（Ctrl/Cmd+V）：处理 egui-winit 传来的 `Event::PasteImage`。
    ///
    /// egui-winit 在剪贴板没有文本、只有图片时生成 `Event::PasteImage(ColorImage)`（例如截图工具）；
    /// 这里把 `ColorImage` 转为 RGBA8 → PNG → `attachments/` → 插入图片语法。若剪贴板是文本，
    /// `Event::Paste` 仍由编辑器走文本粘贴。
    pub(crate) fn handle_clipboard_image_paste(
        &mut self,
        ctx: &Context,
        backend: &Arc<dyn Backend>,
    ) {
        if !self.editor.is_focused() {
            return;
        }
        let images: Vec<std::sync::Arc<egui::ColorImage>> = ctx.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::PasteImage(image) => Some(image.clone()),
                    _ => None,
                })
                .collect()
        });
        if images.is_empty() {
            return;
        }
        ctx.input_mut(|input| {
            input
                .events
                .retain(|event| !matches!(event, egui::Event::PasteImage(_)));
        });
        for color_image in images {
            let [width, height] = color_image.size;
            if width == 0 || height == 0 {
                continue;
            }
            let mut rgba = Vec::with_capacity(width * height * 4);
            for pixel in &color_image.pixels {
                rgba.extend_from_slice(&pixel.to_srgba_unmultiplied());
            }
            let Some(rgba) = image::RgbaImage::from_raw(width as u32, height as u32, rgba) else {
                self.show_error("剪贴板图片数据无效");
                continue;
            };
            let mut cursor = std::io::Cursor::new(Vec::new());
            if image::DynamicImage::ImageRgba8(rgba)
                .write_to(&mut cursor, image::ImageFormat::Png)
                .is_err()
            {
                self.show_error("剪贴板图片编码失败");
                continue;
            }
            let bytes = cursor.into_inner();
            let rel = match backend.store_attachment(&bytes, "png") {
                Ok(rel) => rel,
                Err(e) => {
                    self.show_error(format!("保存剪贴板图片失败：{e}"));
                    continue;
                }
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if self
                .editor
                .insert_markdown(&format!("![剪贴板图片]({rel})"))
            {
                self.mark_content_changed();
            }
        }
    }

    /// HTML 剪贴板粘贴：若剪贴板同时提供 `text/html`，把本帧 `Event::Paste` 的文本
    /// 替换为保守转换后的 Markdown；读取失败或转换结果为空时保留原纯文本。
    pub(crate) fn handle_html_paste(&mut self, ctx: &Context) {
        if !self.editor.is_focused() {
            return;
        }
        let has_paste = ctx.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Paste(_)))
        });
        if !has_paste {
            return;
        }
        let Some(html) = clipboard_html() else {
            return;
        };
        self.apply_html_paste(ctx, &html);
    }

    /// 把当前帧的 `Event::Paste` 文本替换为 HTML 转换后的 Markdown（供测试直接调用）。
    ///
    /// 文件预览/代码查看器的 HTML 剪贴板常把整篇内容包在 `<pre><code>` 中；若转换结果
    /// 只是一个代码围栏，而纯文本本身已经是 Markdown 文档，则保留纯文本，避免整篇被
    /// 粘贴成一个代码块。
    pub(crate) fn apply_html_paste(&mut self, ctx: &Context, html: &str) {
        let converted = karst_markdown::html_to_markdown(html);
        if converted.trim().is_empty() {
            return;
        }
        let plain = ctx.input(|input| {
            input.events.iter().find_map(|event| match event {
                egui::Event::Paste(text) => Some(text.clone()),
                _ => None,
            })
        });
        let replacement = match plain.as_deref() {
            // 只要 HTML 转换结果以代码围栏开头（整篇或首段被文件预览/代码查看器包成
            // <pre><code>），而纯文本已经是 Markdown 文档，就优先使用纯文本。
            Some(plain)
                if converted.trim_start().starts_with("```")
                    && karst_markdown::looks_like_markdown_document(plain) =>
            {
                plain.to_owned()
            }
            _ => converted,
        };
        ctx.input_mut(|input| {
            for event in &mut input.events {
                if let egui::Event::Paste(text) = event {
                    *text = replacement.clone();
                }
            }
        });
    }

    pub(crate) fn mark_content_changed(&mut self) {
        self.dirty = true;
        self.save_state = if self.conflict.is_some() {
            SaveState::Conflict
        } else {
            SaveState::Unsaved
        };
        self.last_doc_changed = Some(Instant::now());
        self.auto_save_retry_at = None;
    }

    /// 当前笔记被外部删除且无脏编辑：清空当前视图并切到其它笔记（或新建一篇）。
    pub fn close_removed_note(&mut self, backend: &Arc<dyn Backend>) -> Result<(), UiError> {
        self.conflict = None;
        self.install_empty_editor();
        let path = backend.first_or_create_note_path()?;
        let (document, block_ids) = backend.open_note(&path)?;
        self.install_note(path, document, block_ids);
        Ok(())
    }

    fn reload_current_note(
        &mut self,
        backend: &Arc<dyn Backend>,
        path: PathBuf,
    ) -> Result<(), UiError> {
        let cursor = self.editor.cursor().clone();
        let (document, block_ids) = backend.open_note(&path)?;
        self.install_note(path, document, block_ids);
        self.editor.set_cursor(cursor);
        self.conflict = None;
        self.dirty = false;
        self.save_state = SaveState::Saved;
        self.last_doc_changed = None;
        Ok(())
    }

    /// 冲突处理 A：以磁盘版本重载并丢弃本地修改与未落盘 journal。
    pub fn resolve_conflict_reload(&mut self, backend: &Arc<dyn Backend>) -> Result<(), UiError> {
        let conflict = self
            .conflict
            .clone()
            .ok_or_else(|| UiError::new("当前没有未解决的冲突"))?;
        if conflict.is_deleted {
            backend.discard_unsaved(&conflict.note_id)?;
            self.close_removed_note(backend)?;
            self.submit_intent(backend, Intent::RefreshNoteList);
            return Ok(());
        }
        let cursor = self.editor.cursor().clone();
        let (doc, alloc) = backend.open_note(&conflict.disk_path)?;
        backend.discard_unsaved(&conflict.note_id)?;
        self.install_note(conflict.disk_path, doc, alloc);
        self.editor.set_cursor(cursor);
        self.conflict = None;
        self.dirty = false;
        self.save_state = SaveState::Saved;
        self.last_doc_changed = None;
        self.auto_save_retry_at = None;
        self.submit_intent(backend, Intent::RefreshNoteList);
        Ok(())
    }

    /// 冲突处理 B：保留本地修改并立即覆盖磁盘（用户明确知情）。
    pub fn resolve_conflict_keep_local(
        &mut self,
        backend: &Arc<dyn Backend>,
    ) -> Result<(), UiError> {
        let conflict = self
            .conflict
            .clone()
            .ok_or_else(|| UiError::new("当前没有未解决的冲突"))?;
        let document = self.editor.document();
        // 写冲突对应的磁盘路径：外部重命名后的 B 应覆盖新路径，而不是重建旧路径副本。
        // 用户已明确选择保留本地修改，跳过外部修改检测（force overwrite）。
        backend.save_note_now_force(
            &conflict.note_id,
            &conflict.disk_path,
            &document.meta,
            &document.blocks,
        )?;
        self.current_note_path = Some(conflict.disk_path);
        self.current_note_id = Some(conflict.note_id);
        self.conflict = None;
        self.dirty = false;
        self.save_state = SaveState::Saved;
        self.last_doc_changed = None;
        self.auto_save_retry_at = None;
        self.submit_intent(backend, Intent::RefreshNoteList);
        Ok(())
    }

    /// 当前是否有未解决的外部修改冲突。
    pub fn has_conflict(&self) -> bool {
        self.conflict.is_some()
    }

    /// 后台事件处理（M2：外部修改三态 + 显式冲突状态）。
    pub fn handle_backend_events(&mut self, backend: &Arc<dyn Backend>, events: Vec<BackendEvent>) {
        for ev in events {
            match ev {
                BackendEvent::NoteList(notes) => {
                    self.note_list = notes;
                    self.note_list_revision = self.note_list_revision.wrapping_add(1);
                    if let Ok(notebooks) = backend.list_notebooks() {
                        self.notebook_list = notebooks;
                        self.notebook_list_revision = self.notebook_list_revision.wrapping_add(1);
                    }
                }
                BackendEvent::SearchResults { request_id, result } => {
                    if self.pending_search_request_id == Some(request_id) {
                        self.pending_search_request_id = None;
                        match result {
                            Ok(hits) => self.search_results = Some(hits),
                            Err(e) => self.error_message = Some(format!("搜索失败：{e}")),
                        }
                    }
                }
                BackendEvent::IndexProgress { .. } => {
                    // M2 简化：忽略进度
                }
                BackendEvent::IndexReady => {
                    self.submit_intent(backend, Intent::RefreshNoteList);
                }
                BackendEvent::NoteChangedExternally {
                    note_id,
                    path,
                    kind,
                } => {
                    self.invalidate_cached_note(&path);
                    let is_current = self.current_note_id.as_ref() == Some(&note_id);
                    match kind {
                        ChangeKind::Modified => {
                            if is_current && self.dirty {
                                self.conflict = Some(ConflictState {
                                    note_id,
                                    disk_path: path,
                                    reason: "笔记被外部修改，且有未保存的改动".into(),
                                    is_deleted: false,
                                });
                                self.save_state = SaveState::Conflict;
                            } else if is_current {
                                if let Err(e) = self.reload_current_note(backend, path) {
                                    self.error_message =
                                        Some(format!("外部版本无法打开，已保留当前视图：{e}"));
                                }
                            }
                        }
                        ChangeKind::Removed => {
                            if is_current {
                                if self.dirty {
                                    self.conflict = Some(ConflictState {
                                        note_id,
                                        disk_path: path,
                                        reason: "外部删除了当前笔记，但你有未保存的修改".into(),
                                        is_deleted: true,
                                    });
                                    self.save_state = SaveState::Conflict;
                                } else if let Err(e) = self.close_removed_note(backend) {
                                    self.error_message = Some(format!("打开后续笔记失败：{e}"));
                                }
                            }
                        }
                    }
                    self.submit_intent(backend, Intent::RefreshNoteList);
                }
                BackendEvent::Conflict { note, reason } => {
                    if self.current_note_id.as_ref() == Some(&note)
                        && let Some(path) = self.current_note_path.clone()
                    {
                        self.conflict = Some(ConflictState {
                            note_id: note,
                            disk_path: path,
                            reason,
                            is_deleted: false,
                        });
                        self.save_state = SaveState::Conflict;
                    } else {
                        self.error_message = Some(format!("冲突：{reason}"));
                    }
                }
                BackendEvent::NoteLoaded {
                    request_id,
                    path,
                    result,
                } => {
                    let Some(pending) = self.pending_open.clone() else {
                        continue;
                    };
                    if pending.request_id != request_id {
                        continue;
                    }
                    self.pending_open = None;
                    match result {
                        Ok((document, block_ids)) => {
                            self.push_current_to_cache();
                            self.install_note(path, document, block_ids);
                            if let Some(cursor) = self.pending_restore_cursor.take() {
                                self.editor.set_cursor(cursor);
                            }
                            self.clear_search();
                        }
                        Err(e) => {
                            self.pending_restore_cursor = None;
                            self.pending_search_highlight = None;
                            self.error_message = Some(format!("打开笔记失败：{e}"));
                        }
                    }
                }
                BackendEvent::Saved { note_id, path: _ } => {
                    if self.current_note_id.as_ref() == Some(&note_id) && !self.dirty {
                        self.save_state = SaveState::Saved;
                        self.last_doc_changed = None;
                        self.auto_save_retry_at = None;
                    }
                }
                BackendEvent::SaveFailed {
                    note_id,
                    path,
                    error,
                } => {
                    if self.current_note_id.as_ref() == Some(&note_id) {
                        self.dirty = true;
                        if self.conflict.is_some() {
                            self.save_state = SaveState::Conflict;
                        } else {
                            self.save_state = SaveState::Error(error.clone());
                        }
                        self.last_doc_changed = Some(Instant::now());
                        self.auto_save_retry_at = Some(Instant::now() + AUTO_SAVE_RETRY_DELAY);
                    } else if let Some((_, _, dirty)) = self
                        .note_cache
                        .iter_mut()
                        .find(|(cached, _, _)| cached == &path)
                    {
                        *dirty = true;
                    }
                    self.error_message = Some(format!("保存失败（{}）：{error}", path.display()));
                }
                BackendEvent::ClipImported { note_id } => {
                    self.push_toast("已剪藏", super::ToastLevel::Info);
                    self.submit_intent(backend, Intent::RefreshNoteList);
                    // M7b：剪藏后自动请求排版建议（未配置模型/关闭自动时应用层静默 no-op）
                    self.ai_inflight.insert(note_id.clone());
                    self.submit_intent(
                        backend,
                        Intent::RequestAiProposal {
                            note_id,
                            auto: true,
                            snapshot: None,
                        },
                    );
                }
                BackendEvent::AiProposalReady { note_id, proposal } => {
                    self.ai_inflight.remove(&note_id);
                    self.handle_ai_proposal_ready(note_id, proposal);
                }
                BackendEvent::AiRequestFinished { note_id } => {
                    self.ai_inflight.remove(&note_id);
                    if self
                        .ai_request
                        .as_ref()
                        .is_some_and(|(requested, _)| requested == &note_id)
                    {
                        self.ai_request = None;
                    }
                }
                BackendEvent::AiProposalUnavailable { note_id, reason } => {
                    self.ai_inflight.remove(&note_id);
                    let message = format!("AI 建议不可用：{reason}");
                    self.push_toast(message.clone(), super::ToastLevel::Warn);
                    // 生成失败（非"无建议"）同时写入持久错误条，避免 3 秒 Toast 一闪而过
                    // 让用户误以为"没有反应"。
                    if !reason.contains("没有可应用的") {
                        if self
                            .ai_request
                            .as_ref()
                            .is_some_and(|(requested, _)| requested == &note_id)
                        {
                            self.ai_request = None;
                        }
                        self.error_message = Some(message);
                    } else if self
                        .ai_request
                        .as_ref()
                        .is_some_and(|(requested, _)| requested == &note_id)
                    {
                        self.ai_request = None;
                    }
                }
            }
        }
    }

    fn submit_intent(&mut self, backend: &Arc<dyn Backend>, intent: Intent) {
        self.submitted.push(intent.clone());
        backend.submit(intent);
    }

    /// 记录一次 AI 提案结局到全局历史（容量 20；最新在前）。
    pub(crate) fn record_ai_history(
        &mut self,
        note_id: NoteId,
        proposal: &AiProposal,
        status: AiProposalStatus,
    ) {
        self.ai_proposal_history.push_front(AiProposalHistoryEntry {
            note_id,
            proposal_id: proposal.id,
            summary: proposal.summary.clone(),
            source: proposal.source.clone(),
            status,
        });
        while self.ai_proposal_history.len() > AI_PROPOSAL_HISTORY_CAPACITY {
            self.ai_proposal_history.pop_back();
        }
    }

    /// M7c：手动请求 AI 排版建议（携带当前编辑器快照，含未保存修改）。
    pub(crate) fn request_ai_proposal(&mut self, backend: &Arc<dyn Backend>) {
        let Some(note_id) = self.current_note_id.clone() else {
            self.push_toast("当前没有打开的笔记", super::ToastLevel::Warn);
            return;
        };
        let snapshot = self.editor.document().clone();
        self.ai_request = Some((note_id.clone(), self.editor.document_revision()));
        self.ai_inflight.insert(note_id.clone());
        self.submit_intent(
            backend,
            Intent::RequestAiProposal {
                note_id,
                auto: false,
                snapshot: Some(snapshot),
            },
        );
        self.push_toast("正在生成 AI 排版建议…", super::ToastLevel::Info);
    }

    /// 处理后台 AI 提案：当前笔记校验后展示卡片；非当前笔记暂存，打开时再校验展示。
    pub(crate) fn handle_ai_proposal_ready(&mut self, note_id: NoteId, proposal: AiProposal) {
        if proposal.summary.trim().is_empty()
            || proposal.commands.is_empty()
            || proposal.diff_preview.is_empty()
        {
            self.push_toast("AI 建议无效，已忽略", super::ToastLevel::Error);
            self.record_ai_history(note_id, &proposal, AiProposalStatus::Invalid);
            return;
        }
        if self.current_note_id.as_ref() == Some(&note_id) {
            self.show_ai_proposal_for_current(note_id, proposal);
            return;
        }
        // M7b：剪藏自动生成的提案通常属于新笔记（非当前）；暂存到打开该笔记时展示。
        self.pending_ai_proposals.insert(
            note_id.clone(),
            PendingAiProposal {
                note_id,
                proposal,
                base_revision: 0,
            },
        );
        self.push_toast("AI 排版建议已生成，打开笔记后查看", super::ToastLevel::Info);
    }

    fn show_ai_proposal_for_current(&mut self, note_id: NoteId, proposal: AiProposal) {
        if let Err(err) = self.editor.validate_batch(&proposal.commands) {
            self.push_toast(
                format!("AI 建议无效，已忽略：{err}"),
                super::ToastLevel::Error,
            );
            if self
                .ai_request
                .as_ref()
                .is_some_and(|(requested, _)| requested == &note_id)
            {
                self.ai_request = None;
            }
            self.record_ai_history(note_id, &proposal, AiProposalStatus::Invalid);
            return;
        }
        self.close_all_modals();
        let base_revision = self
            .ai_request
            .take()
            .filter(|(id, _)| id == &note_id)
            .map(|(_, revision)| revision)
            .unwrap_or_else(|| self.editor.document_revision());
        self.ai_proposal = Some(PendingAiProposal {
            note_id,
            proposal,
            base_revision,
        });
    }

    /// 当前笔记加载/切换完成后，展示为该笔记暂存的 AI 提案（M7b 剪藏自动建议）。
    fn maybe_show_pending_ai_proposal(&mut self) {
        let Some(note_id) = self.current_note_id.clone() else {
            return;
        };
        if let Some(pending) = self.pending_ai_proposals.remove(&note_id) {
            self.show_ai_proposal_for_current(note_id, pending.proposal);
        }
    }

    /// 提案相对当前编辑器是否已过期（revision 与语义内容哈希双校验）。
    pub(crate) fn ai_proposal_is_stale(&self, pending: &PendingAiProposal) -> bool {
        self.current_note_id.as_ref() != Some(&pending.note_id)
            || self.editor.document_revision() != pending.base_revision
            || document_content_hash(self.editor.document()) != pending.proposal.base_content_hash
    }

    /// 接受当前 AI 提案：先校验基线与内容哈希，再作为一个原子命令批次应用（含 AI 标记）。
    ///
    /// 成功时进入同一撤销栈、mark dirty 并由既有自动保存/journal 路径落盘；
    /// 过期或命令失败时零改动（`apply_batch` 原子回滚），并记录历史。
    pub(crate) fn accept_ai_proposal(&mut self) -> Result<(), UiError> {
        let Some(pending) = self.ai_proposal.take() else {
            return Ok(());
        };
        self.pending_ai_proposals.remove(&pending.note_id);
        if self.current_note_id.as_ref() != Some(&pending.note_id) {
            return Err(UiError::new("提案不属于当前笔记，已丢弃"));
        }
        if self.ai_proposal_is_stale(&pending) {
            self.record_ai_history(
                pending.note_id,
                &pending.proposal,
                AiProposalStatus::Expired,
            );
            return Err(UiError::new("提案已过期，请重新生成"));
        }
        let effects = match self
            .editor
            .apply_ai_batch(pending.proposal.commands.clone())
        {
            Ok(effects) => effects,
            Err(e) => {
                self.record_ai_history(
                    pending.note_id,
                    &pending.proposal,
                    AiProposalStatus::Invalid,
                );
                return Err(UiError::new(format!("应用 AI 建议失败（文档未改变）：{e}")));
            }
        };
        self.record_ai_history(
            pending.note_id,
            &pending.proposal,
            AiProposalStatus::Accepted,
        );
        if effects.iter().any(|effect| effect.content_changed) {
            self.mark_content_changed();
            self.sync_current_note_title();
            let title = self.current_note_title();
            let meta = self.editor.document().meta.clone();
            let mut updated_note = false;
            if let Some(path) = self.current_note_path.clone()
                && let Some(note) = self.note_list.iter_mut().find(|note| note.path == path)
            {
                note.title = title;
                note.tags = meta.tags.clone();
                note.updated = meta.updated;
                updated_note = true;
            }
            if updated_note {
                self.note_list_revision = self.note_list_revision.wrapping_add(1);
            }
            let existing_tags: std::collections::BTreeSet<String> = self
                .note_list
                .iter()
                .flat_map(|note| note.tags.iter().cloned())
                .collect();
            self.tags_filter.retain(|tag| existing_tags.contains(tag));
            self.push_toast("已应用 AI 建议", super::ToastLevel::Info);
        } else {
            self.push_toast("AI 建议没有产生变化", super::ToastLevel::Info);
        }
        self.editor.request_focus();
        Ok(())
    }

    /// 拒绝/关闭当前 AI 提案：零改动；已过期的提案记为“已过期”，否则“已拒绝”。
    pub(crate) fn reject_ai_proposal(&mut self) {
        if let Some(pending) = self.ai_proposal.take() {
            let status = if self.ai_proposal_is_stale(&pending) {
                AiProposalStatus::Expired
            } else {
                AiProposalStatus::Rejected
            };
            self.record_ai_history(pending.note_id, &pending.proposal, status);
        }
        self.editor.request_focus();
    }

    /// 过期/历史提案“重新生成”：把当前过期待确认提案记入历史后，用当前文档触发新请求。
    pub(crate) fn regenerate_ai_proposal(&mut self, backend: &Arc<dyn Backend>) {
        if let Some(pending) = self.ai_proposal.clone()
            && self.ai_proposal_is_stale(&pending)
        {
            self.ai_proposal = None;
            self.record_ai_history(
                pending.note_id,
                &pending.proposal,
                AiProposalStatus::Expired,
            );
        }
        self.request_ai_proposal(backend);
    }

    /// 查看当前笔记暂存的待确认提案（右侧面板“查看”）。
    pub(crate) fn open_pending_ai_proposal(&mut self, note_id: &NoteId) {
        if self.current_note_id.as_ref() != Some(note_id) {
            return;
        }
        self.maybe_show_pending_ai_proposal();
    }

    /// 一键移除当前笔记所有 AI 标记（一个可撤销批次，走正常 journal/自动保存）。
    pub(crate) fn remove_ai_markers(&mut self) -> Result<bool, UiError> {
        if self.current_note_id.is_none() {
            return Err(UiError::new("当前没有打开的笔记"));
        }
        let commands = remove_ai_markers_commands(&self.editor.document().blocks);
        if commands.is_empty() {
            self.push_toast("当前笔记没有 AI 标记", super::ToastLevel::Info);
            return Ok(false);
        }
        let effects = self
            .editor
            .apply_batch(commands)
            .map_err(|e| UiError::new(format!("移除 AI 标记失败：{e}")))?;
        if effects.iter().any(|effect| effect.content_changed) {
            self.mark_content_changed();
            self.push_toast("已移除 AI 标记", super::ToastLevel::Info);
            self.editor.request_focus();
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn clear_search(&mut self) {
        self.search_query.clear();
        self.search_results = None;
        self.pending_search_request_id = None;
        self.search_deadline = None;
    }

    /// 刷新 Wikilink 补全候选（render 开头调用；测试可直接调用）。
    pub(crate) fn refresh_wikilink_suggestions(&mut self) {
        super::wikilink::refresh_wikilink_suggestions(self);
    }

    /// 处理编辑器 Ctrl/Cmd+Click 的标准链接：仅允许 http/https/mailto；
    /// 相对 `.md` 尝试在 vault 内打开对应笔记，危险 scheme 拒绝并 Toast。
    pub(crate) fn open_link_request(&mut self, backend: &Arc<dyn Backend>, target: &str) {
        let target = target.trim();
        if target.is_empty() {
            return;
        }
        if target.starts_with('#') {
            self.push_toast("暂不支持笔记内锚点链接", super::ToastLevel::Warn);
            return;
        }
        let scheme = target.find(':').and_then(|index| {
            let prefix = &target[..index];
            (!prefix.is_empty()
                && prefix
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
            .then(|| prefix.to_ascii_lowercase())
        });
        if let Some(scheme) = scheme {
            if matches!(scheme.as_str(), "http" | "https" | "mailto") {
                if let Err(e) = self.window_host.open_url(target) {
                    self.error_message = Some(format!("打开链接失败：{e}"));
                }
            } else {
                self.push_toast(
                    format!("已拒绝不安全的链接：{target}"),
                    super::ToastLevel::Error,
                );
            }
            return;
        }
        // 相对路径：先尝试当前笔记目录，再尝试 vault 内路径后缀匹配。
        let candidate = self
            .current_note_path
            .as_ref()
            .and_then(|path| path.parent())
            .map(|dir| dir.join(target));
        let found = self
            .note_list
            .iter()
            .find(|note| {
                candidate
                    .as_ref()
                    .is_some_and(|candidate| &note.path == candidate)
                    || note.path.ends_with(target.trim_start_matches("./"))
            })
            .map(|note| note.path.clone());
        if let Some(path) = found {
            if let Err(e) = self.switch_note(backend, path) {
                self.error_message = Some(format!("打开链接失败：{e}"));
            }
        } else {
            self.push_toast(format!("未找到链接目标：{target}"), super::ToastLevel::Warn);
        }
    }

    /// Ctrl/Cmd+Click 行内标签：多选语义切换 `tags_filter` 并给出 Toast。
    pub(crate) fn toggle_tag_filter(&mut self, tag: &str) {
        let tag = tag.trim().trim_start_matches('#').trim();
        if tag.is_empty() {
            return;
        }
        if let Some(index) = self.tags_filter.iter().position(|item| item == tag) {
            self.tags_filter.remove(index);
            self.push_toast(format!("已取消筛选 #{tag}"), super::ToastLevel::Info);
        } else {
            self.tags_filter.push(tag.to_owned());
            self.push_toast(format!("已筛选 #{tag}"), super::ToastLevel::Info);
        }
    }

    /// 按标题打开 Wikilink 指向的笔记（M5）；未找到返回错误。
    pub fn open_wikilink(
        &mut self,
        backend: &Arc<dyn Backend>,
        target: &str,
    ) -> Result<(), UiError> {
        let target = target.trim();
        if target.is_empty() {
            return Err(UiError::new("Wikilink 目标为空"));
        }
        let path = self
            .note_list
            .iter()
            .find(|note| {
                note.title.trim().eq_ignore_ascii_case(target)
                    || note.id.as_str().eq_ignore_ascii_case(target)
            })
            .map(|note| note.path.clone());
        let Some(path) = path else {
            return Err(UiError::new(format!("未找到笔记：{target}")));
        };
        self.switch_note(backend, path)
    }

    /// 切换到另一篇笔记：先异步保存当前（若 dirty），命中缓存立即切换，否则后台加载。
    pub fn switch_note(
        &mut self,
        backend: &Arc<dyn Backend>,
        path: PathBuf,
    ) -> Result<(), UiError> {
        if self.conflict.is_some() {
            return Err(UiError::new("存在未解决的外部修改冲突，请先选择处理方式"));
        }
        self.pending_restore_cursor = None;
        if self.dirty {
            save_current_note_async(backend, self)?;
        }
        if let Some((editor, cached_dirty)) = self.take_cached_editor(&path) {
            self.pending_open = None;
            self.push_current_to_cache();
            self.install_cached_editor(path, editor, cached_dirty);
            self.clear_search();
            return Ok(());
        }
        let request_id = self.next_open_request_id;
        self.next_open_request_id = self.next_open_request_id.wrapping_add(1);
        self.pending_open = Some(PendingOpen {
            request_id,
            path: path.clone(),
        });
        backend.submit(Intent::OpenNote {
            path: path.clone(),
            request_id,
        });
        // 同步/缓存型后端会立即产生事件；真实后台任务则保持当前视图等待下一帧事件。
        let events = backend.poll_events();
        if !events.is_empty() {
            self.handle_backend_events(backend, events);
        }
        if self.current_note_path.as_ref() == Some(&path) {
            self.clear_search();
            Ok(())
        } else if self.pending_open.is_none() {
            Err(UiError::new(
                self.error_message
                    .clone()
                    .unwrap_or_else(|| "打开笔记失败".to_owned()),
            ))
        } else {
            Ok(())
        }
    }

    /// 防抖自动保存：只在 dirty 时保存；返回 `Ok(true)` 表示实际保存了一次。
    ///
    /// 失败时也清 `last_doc_changed`（避免 `about_to_wait` 无限重试；等下一次
    /// `doc_changed` 再触发新的 deadline）。
    pub fn auto_save(&mut self, backend: &Arc<dyn Backend>) -> Result<bool, UiError> {
        if self.conflict.is_some() {
            self.save_state = SaveState::Conflict;
            self.last_doc_changed = None;
            self.auto_save_retry_at = None;
            return Ok(false);
        }
        // 非 dirty 也清残留 deadline（M2 Step 6 确认）
        if !self.dirty {
            self.last_doc_changed = None;
            self.auto_save_retry_at = None;
            return Ok(false);
        }
        let (Some(note_id), Some(path)) = (&self.current_note_id, &self.current_note_path) else {
            self.last_doc_changed = None;
            self.auto_save_retry_at = None;
            return Ok(false);
        };
        let document = self.editor.document();
        match backend.save_note_now_async(note_id, path, &document.meta, &document.blocks) {
            Ok(()) => {
                self.dirty = false;
                self.save_state = SaveState::Saving;
                self.last_doc_changed = None;
                self.auto_save_retry_at = None;
                Ok(true)
            }
            Err(e) => {
                // 失败后清 debounce 时间戳，改用重试退避 deadline，避免立即无限重试。
                self.last_doc_changed = None;
                self.auto_save_retry_at = Some(Instant::now() + AUTO_SAVE_RETRY_DELAY);
                self.save_state = SaveState::Error(e.to_string());
                Err(e)
            }
        }
    }

    /// 下一个自动保存 deadline：正常防抖与失败重试取较早者；冲突/非 dirty 无 deadline。
    pub fn next_auto_save_deadline(&self) -> Option<Instant> {
        if self.conflict.is_some() || !self.dirty {
            return None;
        }
        let normal = self.last_doc_changed.map(|last| last + AUTO_SAVE_DEBOUNCE);
        match (normal, self.auto_save_retry_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// 按 `tags_filter` 过滤笔记列表（纯函数）；空 filter 返回全部。
    pub fn filter_notes_by_tags(&self) -> Vec<NoteSummary> {
        filter_notes_by_tags(&self.note_list, &self.tags_filter)
    }
}

/// 转义 Markdown 链接/图片标签中的 `]` 与换行，避免拖入文件名破坏语法。
fn escape_markdown_label(label: &str) -> String {
    label
        .replace('\\', "\\\\")
        .replace('[', "\\[")
        .replace(']', "\\]")
        .replace(['\n', '\r'], " ")
}

/// 读取系统剪贴板的 HTML 表示；单元测试中不访问真实剪贴板，避免环境依赖。
fn clipboard_html() -> Option<String> {
    #[cfg(test)]
    {
        None
    }
    #[cfg(not(test))]
    {
        let mut clipboard = arboard::Clipboard::new().ok()?;
        clipboard.get().html().ok()
    }
}
