//! M5.5a 笔记生命周期、标签与属性编辑动作。

use std::sync::Arc;

use karst_core::Command;
use karst_core::serde_json::{self, json};

use crate::backend::{Backend, UiError};

use super::UiState;
use super::format::derive_document_title;
use super::persistence::save_current_note;

impl UiState {
    /// 新建空笔记并打开（M5.5a）：当前笔记 dirty 先保存，失败不新建。
    pub fn create_note(&mut self, backend: &Arc<dyn Backend>) -> Result<(), UiError> {
        let notebook = self.current_notebook_name();
        self.create_note_in_notebook(backend, notebook.as_deref())
    }

    /// 当前笔记所属笔记本；根目录旧笔记为 `None`。
    pub(crate) fn current_notebook_name(&self) -> Option<String> {
        self.note_list
            .iter()
            .find(|note| Some(&note.path) == self.current_note_path.as_ref())
            .and_then(|note| note.notebook.clone())
    }

    /// 在指定笔记本（`None` 为根目录“未分类”）内新建并打开笔记。
    pub fn create_note_in_notebook(
        &mut self,
        backend: &Arc<dyn Backend>,
        notebook: Option<&str>,
    ) -> Result<(), UiError> {
        if self.conflict.is_some() {
            return Err(UiError::new("存在未解决的外部修改冲突，请先选择处理方式"));
        }
        if self.dirty {
            save_current_note(backend, self)?;
        }
        let (note_id, path) = backend.create_new_note_in_notebook(notebook)?;
        match backend.list_notes() {
            Ok(notes) => {
                self.note_list = notes;
                self.note_list_revision = self.note_list_revision.wrapping_add(1);
            }
            Err(e) => self.error_message = Some(format!("刷新笔记列表失败：{e}")),
        }
        if let Ok(notebooks) = backend.list_notebooks() {
            self.notebook_list = notebooks;
            self.notebook_list_revision = self.notebook_list_revision.wrapping_add(1);
        }
        if let Some(name) = notebook {
            self.collapsed_notebooks.remove(name);
        }
        self.switch_note(backend, path)?;
        self.sidebar_selected = Some(note_id);
        self.sidebar_focused = false;
        self.clear_search();
        Ok(())
    }

    /// 创建笔记本文件夹（带图标）并刷新侧栏列表。
    pub fn create_notebook(
        &mut self,
        backend: &Arc<dyn Backend>,
        name: &str,
        icon: &str,
    ) -> Result<(), UiError> {
        let info = backend.create_notebook(name, icon)?;
        match backend.list_notebooks() {
            Ok(list) => {
                self.notebook_list = list;
                self.notebook_list_revision = self.notebook_list_revision.wrapping_add(1);
            }
            Err(e) => self.error_message = Some(format!("刷新笔记本列表失败：{e}")),
        }
        self.collapsed_notebooks.remove(&info.name);
        self.new_notebook_open = false;
        self.new_notebook_name.clear();
        self.new_notebook_error = None;
        self.push_toast(
            format!("已创建笔记本「{}」", info.name),
            super::ToastLevel::Info,
        );
        self.editor.request_focus();
        Ok(())
    }

    /// 删除笔记（M5.5a）：当前笔记有脏编辑时丢弃（清 journal），移入 trash 后清理缓存/列表。
    ///
    /// 不删除附件；空 vault 时保留内存空编辑器，不自动新建笔记。
    pub fn delete_note(
        &mut self,
        backend: &Arc<dyn Backend>,
        note_id: &karst_core::NoteId,
    ) -> Result<(), UiError> {
        if self.conflict.is_some() {
            return Err(UiError::new("存在未解决的外部修改冲突，请先选择处理方式"));
        }
        let deleting_current = self.current_note_id.as_ref() == Some(note_id);
        if deleting_current && self.dirty {
            backend.discard_unsaved(note_id)?;
            self.dirty = false;
            self.last_doc_changed = None;
            self.auto_save_retry_at = None;
        }
        let path = self
            .note_list
            .iter()
            .find(|note| &note.id == note_id)
            .map(|note| note.path.clone())
            .or_else(|| {
                deleting_current
                    .then(|| self.current_note_path.clone())
                    .flatten()
            });
        backend.delete_note(note_id)?;
        if let Some(path) = path {
            self.invalidate_cached_note(&path);
        }
        self.note_list.retain(|note| &note.id != note_id);
        self.note_list_revision = self.note_list_revision.wrapping_add(1);
        if self.sidebar_selected.as_ref() == Some(note_id) {
            self.sidebar_selected = None;
        }
        self.confirm_delete_note = None;
        if deleting_current {
            self.install_empty_editor();
            if let Some(next) = self.note_list.first().map(|note| note.path.clone()) {
                if let Err(e) = self.switch_note(backend, next) {
                    self.error_message = Some(format!("切换到剩余笔记失败：{e}"));
                }
            }
        }
        self.clear_search();
        Ok(())
    }

    /// 打开属性弹窗并用当前 frontmatter 初始化输入框。
    pub fn open_note_properties(&mut self) {
        if self.current_note_id.is_none() {
            return;
        }
        self.close_all_modals();
        let meta = self.editor.document().meta.clone();
        self.properties_title = if meta.title.trim().is_empty() {
            let derived = derive_document_title(self.editor.document());
            if derived.is_empty() {
                self.note_list
                    .iter()
                    .find(|note| Some(&note.path) == self.current_note_path.as_ref())
                    .map(|note| note.title.clone())
                    .unwrap_or_default()
            } else {
                derived
            }
        } else {
            meta.title
        };
        self.properties_tags = meta.tags;
        self.properties_tag_input.clear();
        self.properties_source_url = meta.source_url.unwrap_or_default();
        self.properties_open = true;
        self.properties_needs_focus = true;
    }

    /// 应用属性弹窗修改：当前笔记以单个 `SetMeta` 批次写回（一次撤销）。
    pub fn save_note_properties(
        &mut self,
        title: &str,
        tags: &[String],
        source_url: &str,
    ) -> Result<(), UiError> {
        let meta = self.editor.document().meta.clone();
        let new_title = title.trim().to_owned();
        let new_tags = normalize_tag_list(tags);
        let new_source = {
            let trimmed = source_url.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        };
        let mut cmds = Vec::new();
        if new_title != meta.title {
            cmds.push(Command::SetMeta {
                key: "title".to_owned(),
                value: json!(new_title),
            });
        }
        if new_tags != meta.tags {
            cmds.push(Command::SetMeta {
                key: "tags".to_owned(),
                value: json!(new_tags.clone()),
            });
        }
        if new_source != meta.source_url {
            cmds.push(Command::SetMeta {
                key: "source_url".to_owned(),
                value: match new_source {
                    Some(url) => json!(url),
                    None => serde_json::Value::Null,
                },
            });
        }
        if cmds.is_empty() {
            return Ok(());
        }
        let effects = self
            .editor
            .apply_batch(cmds)
            .map_err(|e| UiError::new(format!("更新属性失败：{e}")))?;
        if effects.iter().any(|effect| effect.content_changed) {
            self.mark_content_changed();
            self.sync_current_note_title();
            let mut updated_note = false;
            if let Some(path) = self.current_note_path.clone()
                && let Some(note) = self.note_list.iter_mut().find(|note| note.path == path)
            {
                note.tags = new_tags;
                note.updated = self.editor.document().meta.updated;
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
        }
        self.properties_open = false;
        self.editor.request_focus();
        Ok(())
    }

    /// 请求删除确认（不立即删除）。
    pub fn begin_delete_note(&mut self, note_id: karst_core::NoteId) {
        self.close_all_modals();
        self.confirm_delete_note = Some(note_id);
    }

    /// 打开重命名标题弹窗（任意笔记；当前笔记保存时走 SetMeta，非当前走 Backend）。
    pub fn open_rename_note(&mut self, note_id: karst_core::NoteId) {
        self.close_all_modals();
        let title = self
            .note_list
            .iter()
            .find(|note| note.id == note_id)
            .map(|note| note.title.clone())
            .or_else(|| {
                (self.current_note_id.as_ref() == Some(&note_id))
                    .then(|| self.editor.document().meta.title.clone())
            })
            .unwrap_or_default();
        self.rename_note_id = Some(note_id);
        self.rename_title = title;
        self.rename_needs_focus = true;
    }

    /// 保存标题重命名：当前笔记走 `SetMeta` 命令批次，非当前笔记走 Backend 直接更新并失效缓存。
    pub fn save_rename_note(
        &mut self,
        backend: &Arc<dyn Backend>,
        new_title: &str,
    ) -> Result<(), UiError> {
        let Some(target) = self.rename_note_id.clone() else {
            return Ok(());
        };
        let title = new_title.trim().to_owned();
        if self.current_note_id.as_ref() == Some(&target) {
            if self.editor.document().meta.title != title {
                let effects = self
                    .editor
                    .apply_batch(vec![Command::SetMeta {
                        key: "title".to_owned(),
                        value: json!(title),
                    }])
                    .map_err(|e| UiError::new(format!("重命名失败：{e}")))?;
                if effects.iter().any(|effect| effect.content_changed) {
                    self.mark_content_changed();
                    self.sync_current_note_title();
                }
            }
        } else {
            backend.rename_note_title(&target, &title)?;
            if let Some(path) = self
                .note_list
                .iter()
                .find(|note| note.id == target)
                .map(|note| note.path.clone())
            {
                self.invalidate_cached_note(&path);
            }
            if let Some(note) = self.note_list.iter_mut().find(|note| note.id == target) {
                note.title = title;
                self.note_list_revision = self.note_list_revision.wrapping_add(1);
            }
        }
        self.rename_note_id = None;
        self.editor.request_focus();
        Ok(())
    }
}

/// 列表形式标签归一化（属性面板 chips 保存用）：trim、去 `#`、去重、丢弃空项。
pub(crate) fn normalize_tag_list(tags: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in tags {
        let tag = raw.trim().trim_start_matches('#').trim();
        if tag.is_empty() || out.iter().any(|existing| existing == tag) {
            continue;
        }
        out.push(tag.to_owned());
    }
    out
}
