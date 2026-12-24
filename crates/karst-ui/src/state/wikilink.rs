//! Wikilink `[[` 自动补全（M5）：候选来自当前笔记列表，Enter/Tab 接受，Esc 关闭。

use egui::{Context, Key, Modifiers};

use super::UiState;

/// 每帧根据光标前文本刷新补全候选（仅在可编辑文本块内、未闭合的 `[[` 后）。
pub(crate) fn refresh_wikilink_suggestions(state: &mut UiState) {
    let mut suggestions: Vec<String> = Vec::new();
    if state.editor.is_focused()
        && !state.palette_open
        && let Some(cursor) = state.editor.cursor().cursor
        && let Some(block) = state
            .editor
            .document()
            .blocks
            .iter()
            .find(|block| block.id == cursor.block)
        && matches!(
            block.kind,
            karst_core::BlockKind::Paragraph
                | karst_core::BlockKind::Heading(_)
                | karst_core::BlockKind::ListItem { .. }
                | karst_core::BlockKind::Quote { .. }
                | karst_core::BlockKind::FootnoteDef { .. }
        )
    {
        let chars: Vec<char> = block.text.chars().collect();
        let offset = cursor.offset.min(chars.len());
        let before: String = chars[..offset].iter().collect();
        if let Some(open) = before.rfind("[[") {
            let after = &before[open + 2..];
            if !after.contains("]]")
                && !after.contains('[')
                && !after.contains(']')
                && !after.contains('\n')
            {
                let query = after.trim().to_lowercase();
                for note in &state.note_list {
                    if state.current_note_path.as_ref() == Some(&note.path) {
                        continue;
                    }
                    let title = if note.title.trim().is_empty() {
                        "无标题笔记"
                    } else {
                        note.title.trim()
                    };
                    if query.is_empty()
                        || title.to_lowercase().contains(&query)
                        || note.id.as_str().to_lowercase().contains(&query)
                    {
                        suggestions.push(title.to_owned());
                        if suggestions.len() >= 8 {
                            break;
                        }
                    }
                }
            }
        }
    }
    if suggestions != state.wikilink_suggestions {
        state.wikilink_selected = 0;
    }
    state.wikilink_popup_open = !suggestions.is_empty();
    state.wikilink_suggestions = suggestions;
}

/// 处理补全弹窗内的 Up/Down/Enter/Tab/Esc（在编辑器处理按键前调用）。
pub(crate) fn handle_wikilink_shortcut(ctx: &Context, state: &mut UiState) {
    if !state.wikilink_popup_open || state.wikilink_suggestions.is_empty() || state.palette_open {
        return;
    }
    let escape = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    if escape {
        state.wikilink_popup_open = false;
        return;
    }
    let down = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
    let up = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
    let len = state.wikilink_suggestions.len();
    if down {
        state.wikilink_selected = (state.wikilink_selected + 1) % len;
    }
    if up {
        state.wikilink_selected = state.wikilink_selected.saturating_sub(1);
    }
    state.wikilink_selected = state.wikilink_selected.min(len - 1);
    let accept = ctx.input_mut(|i| {
        i.consume_key(Modifiers::NONE, Key::Enter) || i.consume_key(Modifiers::NONE, Key::Tab)
    });
    if accept {
        let title = state.wikilink_suggestions[state.wikilink_selected].clone();
        if state.editor.complete_wikilink(&title) {
            state.mark_content_changed();
        }
        state.wikilink_popup_open = false;
    }
}

/// 渲染补全候选弹窗（定位在光标下方）。
pub(crate) fn render_wikilink_popup(ctx: &Context, state: &mut UiState) {
    if !state.wikilink_popup_open || state.wikilink_suggestions.is_empty() || state.palette_open {
        return;
    }
    let Some(caret) = state.editor.caret_screen_rect() else {
        return;
    };
    let tokens = state.tokens.clone();
    let pos = egui::pos2(caret.left(), caret.bottom() + 4.0);
    let mut chosen: Option<String> = None;
    egui::Area::new(egui::Id::unique("karst_wikilink_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(tokens.colors.bg_content)
                .stroke(egui::Stroke::new(1.0, tokens.colors.border))
                .corner_radius(tokens.radius.md)
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.set_min_width(200.0);
                    for (index, title) in state.wikilink_suggestions.iter().enumerate() {
                        let selected = index == state.wikilink_selected;
                        let text = egui::RichText::new(title).color(if selected {
                            tokens.colors.accent
                        } else {
                            tokens.colors.text_primary
                        });
                        let row = egui::Button::new(text)
                            .fill(if selected {
                                tokens.colors.accent_weak
                            } else {
                                egui::Color32::TRANSPARENT
                            })
                            .stroke(egui::Stroke::NONE)
                            .corner_radius(tokens.radius.sm)
                            .min_size(egui::vec2(ui.available_width(), 26.0));
                        if ui.add(row).clicked() {
                            chosen = Some(title.clone());
                        }
                    }
                });
        });
    if let Some(title) = chosen {
        if state.editor.complete_wikilink(&title) {
            state.mark_content_changed();
        }
        state.wikilink_popup_open = false;
    }
}
