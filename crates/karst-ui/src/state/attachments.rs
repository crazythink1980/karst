//! 孤儿附件清理（M5）：扫描 → 确认弹窗 → 手动删除，不自动删除任何附件。

use std::sync::Arc;

use egui::Context;

use crate::backend::Backend;
use crate::widgets;

use super::persistence::save_current_note;
use super::{ToastLevel, UiState};

/// 扫描孤儿附件（扫描前先保存当前脏笔记，确保当前引用已落盘）。
pub(crate) fn start_orphan_cleanup(backend: &Arc<dyn Backend>, state: &mut UiState) {
    if state.dirty {
        if let Err(e) = save_current_note(backend, state) {
            state.error_message = Some(format!("保存当前笔记失败，未扫描附件：{e}"));
            return;
        }
        state.dirty = false;
        state.last_doc_changed = None;
    }
    match backend.list_orphan_attachments() {
        Ok(paths) if paths.is_empty() => {
            state.push_toast("没有孤儿附件", ToastLevel::Info);
        }
        Ok(paths) => {
            state.close_all_modals();
            state.orphan_attachments = Some(paths);
        }
        Err(e) => state.error_message = Some(format!("扫描孤儿附件失败：{e}")),
    }
}

/// 确认删除当前列出的孤儿附件。
pub(crate) fn confirm_orphan_cleanup(backend: &Arc<dyn Backend>, state: &mut UiState) {
    let Some(paths) = state.orphan_attachments.take() else {
        return;
    };
    match backend.delete_attachments(&paths) {
        Ok(deleted) => {
            state.push_toast(format!("已删除 {deleted} 个孤儿附件"), ToastLevel::Info);
        }
        Err(e) => state.error_message = Some(format!("删除孤儿附件失败：{e}")),
    }
}

/// 渲染孤儿附件确认弹窗。
pub(crate) fn render_orphan_cleanup(
    ctx: &Context,
    backend: &Arc<dyn Backend>,
    state: &mut UiState,
) {
    let Some(paths) = state.orphan_attachments.clone() else {
        return;
    };
    let tokens = state.tokens.clone();
    let mut confirm = false;
    let mut cancel = false;
    let _ = widgets::modal_dialog(
        ctx,
        &tokens,
        "karst_orphan_attachments",
        "清理孤儿附件",
        420.0,
        false,
        |ui| {
            ui.label(format!(
                "发现 {} 个未被任何已保存笔记引用的附件：",
                paths.len()
            ));
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .max_height(220.0)
                .show(ui, |ui| {
                    for path in &paths {
                        let name = path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("?");
                        ui.monospace(name);
                    }
                });
        },
        |ui| {
            if widgets::button(
                ui,
                &tokens,
                &format!("删除 {} 个附件", paths.len()),
                widgets::ButtonVariant::Danger,
            )
            .clicked()
            {
                confirm = true;
            }
            ui.add_space(8.0);
            if widgets::button(ui, &tokens, "取消", widgets::ButtonVariant::Secondary).clicked() {
                cancel = true;
            }
        },
    );
    if cancel {
        state.orphan_attachments = None;
    }
    if confirm {
        confirm_orphan_cleanup(backend, state);
    }
}
