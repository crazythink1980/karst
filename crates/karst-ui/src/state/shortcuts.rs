use std::sync::Arc;
use std::time::Instant;

use egui::{Context, Key, Modifiers};

use crate::backend::Backend;

use super::persistence::save_current_note;
use super::{Toast, ToastLevel, UiState};

pub(crate) fn handle_shortcuts(ctx: &Context, backend: &Arc<dyn Backend>, state: &mut UiState) {
    super::palette::handle_palette_shortcut(ctx, backend, state);
    super::wikilink::handle_wikilink_shortcut(ctx, state);
    let redo_shift = ctx.input_mut(|i| {
        i.consume_key(
            Modifiers {
                shift: true,
                ..Modifiers::COMMAND
            },
            Key::Z,
        )
    });
    let redo_y = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Y));
    if redo_shift || redo_y {
        match state.editor.redo() {
            Ok(Some(effects)) if effects.iter().any(|e| e.content_changed) => {
                state.mark_content_changed();
            }
            Ok(_) => {}
            Err(e) => state.error_message = Some(format!("重做失败：{e}")),
        }
    }

    let undo = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z));
    if undo {
        match state.editor.undo() {
            Ok(Some(effects)) if effects.iter().any(|e| e.content_changed) => {
                state.mark_content_changed();
            }
            Ok(_) => {}
            Err(e) => state.error_message = Some(format!("撤销失败：{e}")),
        }
    }

    let new_note = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::N));
    if new_note {
        match state.create_note(backend) {
            Ok(()) => {}
            Err(e) => state.error_message = Some(format!("新建笔记失败：{e}")),
        }
    }

    let save = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::S));
    if save {
        match save_current_note(backend, state) {
            Ok(()) => {
                state.dirty = false;
                state.last_doc_changed = None;
                state.toast = Some(Toast {
                    message: "已保存".to_owned(),
                    level: ToastLevel::Info,
                    created_at: Instant::now(),
                });
            }
            Err(e) => state.error_message = Some(format!("保存失败：{e}")),
        }
    }

    // M2.5：Ctrl/Cmd+Shift+T 切换主题（零布局偏移）。
    let toggle_theme = ctx.input_mut(|i| {
        i.consume_key(
            Modifiers {
                shift: true,
                ..Modifiers::COMMAND
            },
            Key::T,
        )
    });
    if toggle_theme {
        state.toggle_theme(ctx);
    }
}
