//! M5.5 笔记生命周期与属性编辑动作（新建/删除/属性）。

use karst_core::Command;
use karst_core::serde_json::{self, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::backend::{Backend, UiError};

use super::UiState;
use super::persistence::save_current_note;

/// 标签输入归一化：支持英文/中文逗号分隔、`#tag` 写法，trim/去重/丢弃空项。
pub(crate) fn normalize_tags(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in input.split([',', '，', '\n']) {
        let tag = raw.trim().trim_start_matches('#').trim();
        if tag.is_empty() {
            continue;
        }
        if !out.iter().any(|existing| existing == tag) {
            out.push(tag.to_owned());
        }
    }
    out
}

impl UiState {
    /// 新建空笔记并打开（M5.5）：先保存当前脏笔记，再创建/索引/安装。
    pub fn create_note(&mut self, backend: &Arc<dyn Backend>) -> Result<(), UiError> {
        if self.conflict.is_some() {
            return Err(UiError::new("存在未解决的外部修改冲突，请先选择处理方式"));
        }
        if self.dirty {
            save_current_note(backend, self)?;
        }
        let (path, document, block_ids) = backend.create_note()?;
        self.push_current_to_cache();
        self.install_note(path, document, block_ids);
        match backend.list_notes() {
            Ok(notes) => self.note_list = notes,
            Err(e) => self.error_message = Some(format!("刷新笔记列表失败：{e}")),
        }
        self.clear_search();
        self.editor.request_focus();
        Ok(())
    }

    /// 删除笔记（M5.5）：移入 trash 后清理缓存/列表；若为当前笔记则切到剩余笔记或空态。
    pub fn delete_note(&mut self, backend: &Arc<dyn Backend>, path: &Path) -> Result<(), UiError> {
        if self.conflict.is_some() {
            return Err(UiError::new("存在未解决的外部修改冲突，请先选择处理方式"));
        }
        let deleting_current = self.current_note_path.as_deref() == Some(path);
        backend.delete_note(path)?;
        self.invalidate_cached_note(path);
        self.note_list.retain(|note| note.path != path);
        self.confirm_delete_note = None;
        if deleting_current {
            self.install_empty_editor();
            if let Some(next) = self.note_list.first().map(|note| note.path.clone())
                && let Err(e) = self.switch_note(backend, next)
            {
                self.error_message = Some(format!("切换到剩余笔记失败：{e}"));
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
        let meta = self.editor.document().meta.clone();
        self.properties_title = meta.title;
        self.properties_tags = meta.tags.join(", ");
        self.properties_source_url = meta.source_url.unwrap_or_default();
        self.properties_open = true;
        self.properties_needs_focus = true;
    }

    /// 应用属性弹窗修改：以 `SetMeta` 命令批次写回 frontmatter（可撤销/journal/自动保存）。
    pub fn save_note_properties(
        &mut self,
        title: &str,
        tags: &str,
        source_url: &str,
    ) -> Result<(), UiError> {
        let meta = self.editor.document().meta.clone();
        let new_title = title.trim().to_owned();
        let new_tags = normalize_tags(tags);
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
                value: json!(new_tags),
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
        }
        self.properties_open = false;
        self.editor.request_focus();
        Ok(())
    }

    /// 请求删除确认（不立即删除）。
    pub fn begin_delete_note(&mut self, path: PathBuf) {
        self.confirm_delete_note = Some(path);
    }
}
