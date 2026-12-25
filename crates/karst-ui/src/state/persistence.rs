use std::sync::Arc;

use crate::backend::{Backend, UiError};

use super::{SaveState, UiState};

/// 把 `EditorView` 待写 journal 的记录逐条交给 `Backend::record_applied`。
pub(crate) fn record_journal_batches(backend: &Arc<dyn Backend>, state: &mut UiState) {
    let records = state.editor.take_journal_records();
    if records.is_empty() {
        return;
    }
    let Some(note_id) = state.current_note_id.clone() else {
        return;
    };
    for record in records {
        if let Err(e) = backend.record_applied(&note_id, &record.cmds, Some(record.next_block_id)) {
            state.error_message = Some(format!("写入 journal 失败：{e}"));
        }
    }
}

/// 保存当前笔记（若已绑定笔记）；成功后清 dirty 与两个自动保存 deadline。
pub(crate) fn save_current_note(
    backend: &Arc<dyn Backend>,
    state: &mut UiState,
) -> Result<(), UiError> {
    if state.conflict.is_some() {
        state.save_state = SaveState::Conflict;
        return Err(UiError::new("存在未解决的外部修改冲突，请先选择处理方式"));
    }
    let (Some(note_id), Some(path)) = (&state.current_note_id, &state.current_note_path) else {
        return Ok(());
    };
    let document = state.editor.document();
    if let Err(e) = backend.save_note_now(note_id, path, &document.meta, &document.blocks) {
        state.save_state = SaveState::Error(e.to_string());
        return Err(e);
    }
    state.dirty = false;
    state.last_doc_changed = None;
    state.auto_save_retry_at = None;
    state.save_state = SaveState::Saved;
    Ok(())
}

/// 异步保存当前笔记（投递后台写线程后立即返回；失败通过 SaveFailed 事件回传）。
pub(crate) fn save_current_note_async(
    backend: &Arc<dyn Backend>,
    state: &mut UiState,
) -> Result<(), UiError> {
    if state.conflict.is_some() {
        state.save_state = SaveState::Conflict;
        return Err(UiError::new("存在未解决的外部修改冲突，请先选择处理方式"));
    }
    let (Some(note_id), Some(path)) = (&state.current_note_id, &state.current_note_path) else {
        return Ok(());
    };
    let document = state.editor.document();
    if let Err(e) = backend.save_note_now_async(note_id, path, &document.meta, &document.blocks) {
        state.save_state = SaveState::Error(e.to_string());
        return Err(e);
    }
    state.dirty = false;
    state.last_doc_changed = None;
    state.auto_save_retry_at = None;
    state.save_state = SaveState::Saving;
    Ok(())
}
