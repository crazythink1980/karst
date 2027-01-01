use std::path::PathBuf;
use std::sync::Arc;

use karst_core::{Block, BlockId, BlockKind, Document, EditorSelectionSnapshot, Frontmatter};
use karst_editor::BlockIdAllocator;
use karst_editor_egui::EditorView;
use karst_editor_egui::WindowHost;

use crate::backend::{Backend, Intent};
use crate::design::{self, Theme};

use super::{PendingOpen, RightPanelTab, UiState, WINDOW_ID};

/// 启动流程（M2）：读 session → 打开 `active_note_path` → 加载笔记列表 → 恢复光标/侧边栏宽度。
///
/// 不会失败：全部环节出错时退化为"内存空文档 + `error_message`"。
pub fn init(backend: &Arc<dyn Backend>, window_host: Arc<dyn WindowHost>) -> UiState {
    let session = backend.load_session(WINDOW_ID).unwrap_or(None);
    let mut error_message: Option<String> = None;

    // 1) 优先打开 session 记录的上一篇笔记
    let mut opened: Option<(PathBuf, Document, BlockIdAllocator)> = None;
    if let Some(path) = session.as_ref().and_then(|s| s.active_note_path.clone()) {
        match backend.open_note(&path) {
            Ok((doc, alloc)) => opened = Some((path, doc, alloc)),
            Err(e) => error_message = Some(format!("打开上次的笔记失败：{e}")),
        }
    }

    // 2) 无有效目标：让应用层选最新一篇或新建
    if opened.is_none() {
        match backend.first_or_create_note_path() {
            Ok(path) => match backend.open_note(&path) {
                Ok((doc, alloc)) => {
                    opened = Some((path, doc, alloc));
                    error_message = None;
                }
                Err(e) => error_message = Some(format!("打开笔记失败：{e}")),
            },
            Err(e) => error_message = Some(format!("找不到可打开的笔记：{e}")),
        }
    }

    // 3) 全部失败：内存空文档兜底
    let (path, document, block_ids) = match opened {
        Some(x) => x,
        None => {
            let document = Document {
                meta: Frontmatter::default(),
                blocks: vec![Block {
                    id: BlockId(1),
                    kind: BlockKind::Paragraph,
                    text: String::new(),
                }],
            };
            (PathBuf::new(), document, BlockIdAllocator::new(2))
        }
    };

    let theme = session
        .as_ref()
        .map(|s| Theme::from_storage(&s.theme))
        .unwrap_or_default();
    let tokens = theme.tokens();
    let vault_root = backend.vault_root();

    let mut editor = EditorView::new(document, block_ids, design::editor_style(&tokens));
    editor.set_render_style(design::render_style(&tokens));
    editor.set_window_host(window_host.clone());
    editor.set_attachment_root(vault_root.clone());

    if let Some(sess) = &session
        && (sess.cursor.is_some() || sess.selection.is_some())
    {
        editor.set_cursor(EditorSelectionSnapshot {
            cursor: sess.cursor,
            selection: sess.selection.clone(),
        });
    }

    let current_note_path = if path.as_os_str().is_empty() {
        None
    } else {
        Some(path)
    };
    let current_note_id = current_note_path
        .as_ref()
        .map(|_| editor.document().id().clone());

    let (sidebar_width, note_list, notebook_list) = {
        let w = session.as_ref().map(|s| s.sidebar_width).unwrap_or(0.0);
        let list = backend.list_notes().unwrap_or_else(|e| {
            error_message = Some(format!("读取笔记列表失败：{e}"));
            Vec::new()
        });
        let notebooks = backend.list_notebooks().unwrap_or_else(|e| {
            error_message = Some(format!("读取笔记本列表失败：{e}"));
            Vec::new()
        });
        (w, list, notebooks)
    };
    let right_panel_open = session.as_ref().is_some_and(|s| s.right_panel_open);
    UiState {
        editor,
        theme,
        tokens,
        vault_root,
        applied_theme: None,
        current_note_path,
        current_note_id,
        error_message,
        toasts: std::collections::VecDeque::new(),
        save_state: super::SaveState::Saved,
        conflict: None,
        window_host,
        dirty: false,
        note_list,
        note_list_revision: 0,
        notebook_list,
        notebook_list_revision: 0,
        sidebar_model: None,
        sidebar_model_key: None,
        #[cfg(test)]
        sidebar_model_build_count: 0,
        collapsed_notebooks: std::collections::BTreeSet::new(),
        search_open: false,
        new_notebook_open: false,
        new_notebook_name: String::new(),
        new_notebook_icon: "folder".to_owned(),
        new_notebook_needs_focus: false,
        new_notebook_error: None,
        sidebar_width: if sidebar_width >= 150.0 {
            sidebar_width
        } else {
            260.0
        },
        find_open: false,
        find_query: String::new(),
        find_replace: String::new(),
        find_case_sensitive: false,
        find_replace_visible: false,
        find_matches: Vec::new(),
        find_current: 0,
        find_last_key: None,
        find_original_cursor: None,
        find_needs_focus: None,
        find_focused: false,
        search_query: String::new(),
        search_results: None,
        search_highlight_query: None,
        search_highlight_key: None,
        search_highlight_matches: Vec::new(),
        pending_search_highlight: None,
        search_result_selected: 0,
        search_result_scroll_to: None,
        next_search_request_id: 0,
        pending_search_request_id: None,
        search_deadline: None,
        search_focused: false,
        search_suggestion_selected: 0,
        search_completion_dismissed: false,
        search_completion_visible: false,
        search_ime_rect: None,
        theme_button_rect: None,
        tags_filter: Vec::new(),
        last_doc_changed: None,
        auto_save_retry_at: None,
        submitted: Vec::new(),
        derived_title_cache: None,
        note_cache: Vec::new(),
        pending_open: None,
        next_open_request_id: 0,
        pending_restore_cursor: None,
        palette_open: false,
        palette_query: String::new(),
        palette_selected: 0,
        palette_needs_focus: false,
        orphan_attachments: None,
        wikilink_suggestions: Vec::new(),
        wikilink_selected: 0,
        wikilink_popup_open: false,
        confirm_delete_note: None,
        properties_open: false,
        properties_needs_focus: false,
        properties_title: String::new(),
        properties_tags: Vec::new(),
        properties_tag_input: String::new(),
        properties_source_url: String::new(),
        rename_note_id: None,
        rename_title: String::new(),
        rename_needs_focus: false,
        sidebar_focused: false,
        sidebar_selected: None,
        settings_open: false,
        settings_section: super::SettingsSection::default(),
        clipper_port_input: String::new(),
        clipper_token: String::new(),
        clipper_token_loaded: false,
        clipper_regenerate_confirm: false,
        help_open: false,
        ai_proposal: None,
        ai_request: None,
        pending_ai_proposals: std::collections::HashMap::new(),
        ai_config: crate::backend::AiConfigView::default(),
        ai_config_loaded: false,
        right_panel_open,
        right_panel_tab: RightPanelTab::Ai,
        ai_proposal_history: std::collections::VecDeque::new(),
        ai_inflight: std::collections::HashSet::new(),
        modal_was_open: false,
    }
}

/// 异步初始化：窗口先显示，session 记录的笔记通过 `Intent::OpenNote` 后台加载。
///
/// 与同步 [`init`] 的区别：不阻塞等待笔记读盘/索引；加载结果经 `BackendEvent::NoteLoaded`
/// 在后续帧安装。加载完成前显示空编辑器并保留当前路径用于侧栏高亮。
pub fn init_async(backend: &Arc<dyn Backend>, window_host: Arc<dyn WindowHost>) -> UiState {
    let session = backend.load_session(WINDOW_ID).unwrap_or(None);
    let theme = session
        .as_ref()
        .map(|s| Theme::from_storage(&s.theme))
        .unwrap_or_default();
    let tokens = theme.tokens();
    let vault_root = backend.vault_root();
    let mut error_message: Option<String> = None;

    let target_path = session.as_ref().and_then(|s| s.active_note_path.clone());
    let pending_restore_cursor = session.as_ref().and_then(|sess| {
        (sess.cursor.is_some() || sess.selection.is_some()).then(|| EditorSelectionSnapshot {
            cursor: sess.cursor,
            selection: sess.selection.clone(),
        })
    });

    let mut editor = EditorView::new(
        Document {
            meta: Frontmatter::default(),
            blocks: vec![Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: String::new(),
            }],
        },
        BlockIdAllocator::new(2),
        design::editor_style(&tokens),
    );
    editor.set_render_style(design::render_style(&tokens));
    editor.set_window_host(window_host.clone());
    editor.set_attachment_root(vault_root.clone());

    let (sidebar_width, note_list, notebook_list) = {
        let w = session.as_ref().map(|s| s.sidebar_width).unwrap_or(0.0);
        let list = backend.list_notes().unwrap_or_else(|e| {
            error_message = Some(format!("读取笔记列表失败：{e}"));
            Vec::new()
        });
        let notebooks = backend.list_notebooks().unwrap_or_else(|e| {
            error_message = Some(format!("读取笔记本列表失败：{e}"));
            Vec::new()
        });
        (w, list, notebooks)
    };

    let pending_open = Some(PendingOpen {
        request_id: 0,
        path: target_path.clone().unwrap_or_default(),
    });
    let current_note_path = target_path.clone();
    let right_panel_open = session.as_ref().is_some_and(|s| s.right_panel_open);
    let state = UiState {
        editor,
        theme,
        tokens,
        vault_root,
        applied_theme: None,
        current_note_path,
        current_note_id: None,
        error_message,
        toasts: std::collections::VecDeque::new(),
        save_state: super::SaveState::Saved,
        conflict: None,
        window_host,
        dirty: false,
        note_list,
        note_list_revision: 0,
        notebook_list,
        notebook_list_revision: 0,
        sidebar_model: None,
        sidebar_model_key: None,
        #[cfg(test)]
        sidebar_model_build_count: 0,
        collapsed_notebooks: std::collections::BTreeSet::new(),
        search_open: false,
        new_notebook_open: false,
        new_notebook_name: String::new(),
        new_notebook_icon: "folder".to_owned(),
        new_notebook_needs_focus: false,
        new_notebook_error: None,
        sidebar_width: if sidebar_width >= 150.0 {
            sidebar_width
        } else {
            260.0
        },
        find_open: false,
        find_query: String::new(),
        find_replace: String::new(),
        find_case_sensitive: false,
        find_replace_visible: false,
        find_matches: Vec::new(),
        find_current: 0,
        find_last_key: None,
        find_original_cursor: None,
        find_needs_focus: None,
        find_focused: false,
        search_query: String::new(),
        search_results: None,
        search_highlight_query: None,
        search_highlight_key: None,
        search_highlight_matches: Vec::new(),
        pending_search_highlight: None,
        search_result_selected: 0,
        search_result_scroll_to: None,
        next_search_request_id: 0,
        pending_search_request_id: None,
        search_deadline: None,
        search_focused: false,
        search_suggestion_selected: 0,
        search_completion_dismissed: false,
        search_completion_visible: false,
        search_ime_rect: None,
        theme_button_rect: None,
        tags_filter: Vec::new(),
        last_doc_changed: None,
        auto_save_retry_at: None,
        submitted: Vec::new(),
        derived_title_cache: None,
        note_cache: Vec::new(),
        pending_open: pending_open.clone(),
        next_open_request_id: u64::from(pending_open.is_some()),
        pending_restore_cursor,
        palette_open: false,
        palette_query: String::new(),
        palette_selected: 0,
        palette_needs_focus: false,
        orphan_attachments: None,
        wikilink_suggestions: Vec::new(),
        wikilink_selected: 0,
        wikilink_popup_open: false,
        confirm_delete_note: None,
        properties_open: false,
        properties_needs_focus: false,
        properties_title: String::new(),
        properties_tags: Vec::new(),
        properties_tag_input: String::new(),
        properties_source_url: String::new(),
        rename_note_id: None,
        rename_title: String::new(),
        rename_needs_focus: false,
        sidebar_focused: false,
        sidebar_selected: None,
        settings_open: false,
        settings_section: super::SettingsSection::default(),
        clipper_port_input: String::new(),
        clipper_token: String::new(),
        clipper_token_loaded: false,
        clipper_regenerate_confirm: false,
        help_open: false,
        ai_proposal: None,
        ai_request: None,
        pending_ai_proposals: std::collections::HashMap::new(),
        ai_config: crate::backend::AiConfigView::default(),
        ai_config_loaded: false,
        right_panel_open,
        right_panel_tab: RightPanelTab::Ai,
        ai_proposal_history: std::collections::VecDeque::new(),
        ai_inflight: std::collections::HashSet::new(),
        modal_was_open: false,
    };
    match pending_open {
        Some(pending) if target_path.is_some() => backend.submit(Intent::OpenNote {
            path: pending.path,
            request_id: pending.request_id,
        }),
        Some(pending) => backend.submit(Intent::OpenInitialNote {
            request_id: pending.request_id,
        }),
        None => {}
    }
    state
}
