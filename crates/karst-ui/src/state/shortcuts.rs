use std::sync::Arc;

use egui::{Context, Key, Modifiers};

use crate::backend::Backend;

use super::persistence::save_current_note;
use super::{ToastLevel, UiState};

/// 精确消费 Ctrl/Cmd+<key>（忽略 Alt/Shift 的额外组合，避免抢占 Ctrl+Shift+H 高亮）。
fn consume_find_shortcut(ctx: &Context, key: Key) -> bool {
    let mut hit = false;
    ctx.input_mut(|input| {
        if let Some(index) = input.events.iter().position(|event| {
            matches!(
                event,
                egui::Event::Key {
                    key: pressed_key,
                    pressed: true,
                    modifiers,
                    ..
                } if *pressed_key == key
                    && modifiers.matches_logically(Modifiers::COMMAND)
                    && !modifiers.shift
                    && !modifiers.alt
            )
        }) {
            input.events.remove(index);
            hit = true;
        }
    });
    hit
}

pub(crate) fn handle_shortcuts(ctx: &Context, backend: &Arc<dyn Backend>, state: &mut UiState) {
    // 模态弹窗打开时，主界面快捷键全部失效；只允许当前弹窗自身的导航。
    // Esc/遮罩关闭由统一 Modal 处理（删除确认等不可关闭）。
    if state.has_modal() {
        if state.palette_open {
            super::palette::handle_palette_modal_keys(ctx, backend, state);
        }
        return;
    }
    // 当前笔记查找替换：Ctrl/Cmd+F 打开并按需聚焦查找框，Ctrl/Cmd+H 聚焦替换框；
    // Esc 关闭查找浮层并恢复打开前光标。放在其它快捷键前，避免被编辑器格式化快捷键占用。
    let open_find = consume_find_shortcut(ctx, Key::F);
    let open_replace = consume_find_shortcut(ctx, Key::H);
    if state.find_open && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.close_find();
    }
    if open_find {
        state.open_find(false);
        ctx.request_repaint();
    } else if open_replace {
        state.open_find(true);
        ctx.request_repaint();
    }
    // M7c：Ctrl/Cmd+Shift+\ 切换右侧 AI 面板（仅右侧面板；Ctrl/Cmd+\ 留待后续）。
    let toggle_right_panel = ctx.input_mut(|i| {
        i.consume_key(
            Modifiers {
                shift: true,
                ..Modifiers::COMMAND
            },
            Key::Backslash,
        )
    });
    if toggle_right_panel {
        state.right_panel_open = !state.right_panel_open;
    }
    // 必须早于命令面板处理：Ctrl/Cmd+Shift+P 不能被 Ctrl/Cmd+P 的 consume_key 吃掉。
    let properties = ctx.input_mut(|i| {
        i.consume_key(
            Modifiers {
                shift: true,
                ..Modifiers::COMMAND
            },
            Key::P,
        )
    });
    if properties
        && state.current_note_id.is_some()
        && state.confirm_delete_note.is_none()
        && state.rename_note_id.is_none()
    {
        state.open_note_properties();
    }
    super::palette::handle_palette_shortcut(ctx, backend, state);
    if state.has_modal() {
        return;
    }
    super::wikilink::handle_wikilink_shortcut(ctx, state);
    let modal_open = state.confirm_delete_note.is_some()
        || state.properties_open
        || state.rename_note_id.is_some()
        || state.settings_open;
    if !modal_open {
        // F2：侧栏选中项优先，否则当前笔记。
        let rename = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F2));
        if rename {
            let target = if state.sidebar_focused {
                state.sidebar_selected.clone()
            } else {
                state.current_note_id.clone()
            };
            if let Some(id) = target {
                state.open_rename_note(id);
            }
        }
        // 侧栏最小键盘导航：上下选择、Enter 打开、Delete 删除（仅侧栏焦点）。
        if state.sidebar_focused && !state.search_focused {
            let down = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
            let up = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
            if down || up {
                let filtered = state.filter_notes_by_tags();
                if !filtered.is_empty() {
                    let current = state
                        .sidebar_selected
                        .as_ref()
                        .and_then(|id| filtered.iter().position(|note| &note.id == id));
                    let next = if down {
                        match current {
                            Some(index) => (index + 1).min(filtered.len() - 1),
                            None => 0,
                        }
                    } else {
                        match current {
                            Some(index) => index.saturating_sub(1),
                            None => filtered.len() - 1,
                        }
                    };
                    state.sidebar_selected = Some(filtered[next].id.clone());
                }
            }
            let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            if enter
                && let Some(id) = state.sidebar_selected.clone()
                && let Some(path) = state
                    .note_list
                    .iter()
                    .find(|note| note.id == id)
                    .map(|note| note.path.clone())
            {
                if let Err(e) = state.switch_note(backend, path) {
                    state.error_message = Some(format!("打开笔记失败：{e}"));
                }
                state.sidebar_focused = false;
            }
            let delete = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete));
            if delete && let Some(id) = state.sidebar_selected.clone() {
                state.begin_delete_note(id);
            }
        }
    }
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
                state.push_toast("已保存", ToastLevel::Info);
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
