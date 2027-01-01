//! 右侧“大纲”标签页：从当前 `Document.blocks` 提取 Heading(1..=6)，
//! 按 level 缩进显示；点击跳转到标题块；按光标所在块 scroll-spy 高亮当前标题。

use egui::Sense;
use karst_core::{BlockId, BlockKind, strip_ai_marker};

use crate::icons::Icon;
use crate::widgets;

use super::UiState;
use super::format::truncate_to_width;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OutlineEntry {
    pub block: BlockId,
    pub level: u8,
    pub text: String,
}

pub(crate) fn extract_outline(document: &karst_core::Document) -> Vec<OutlineEntry> {
    document
        .blocks
        .iter()
        .filter_map(|block| {
            let BlockKind::Heading(level) = block.kind else {
                return None;
            };
            let level = level.clamp(1, 6);
            let text = strip_ai_marker(&block.text).trim().to_owned();
            Some(OutlineEntry {
                block: block.id,
                level,
                text: if text.is_empty() {
                    "无标题".to_owned()
                } else {
                    text
                },
            })
        })
        .collect()
}

/// 当前光标所在/之前最近的标题索引（文档顺序）；光标在所有标题之前返回 `None`。
pub(crate) fn current_outline_index(
    entries: &[OutlineEntry],
    cursor_block: Option<BlockId>,
    document: &karst_core::Document,
) -> Option<usize> {
    let cursor_block = cursor_block?;
    let cursor_pos = document
        .blocks
        .iter()
        .position(|block| block.id == cursor_block)?;
    let mut active = None;
    for (index, entry) in entries.iter().enumerate() {
        let Some(pos) = document
            .blocks
            .iter()
            .position(|block| block.id == entry.block)
        else {
            continue;
        };
        if pos <= cursor_pos {
            active = Some(index);
        } else {
            break;
        }
    }
    active
}

impl UiState {
    /// 当前大纲高亮索引：优先按编辑器滚动视口顶部块定位（仅滚动也会更新），
    /// 尚未布局/无滚动信息时回退到光标块。
    pub(crate) fn outline_active_index(&self) -> Option<usize> {
        let document = self.editor.document();
        let entries = extract_outline(document);
        if entries.is_empty() {
            return None;
        }
        let anchor = self.editor.top_visible_block().or_else(|| {
            self.editor
                .cursor()
                .cursor
                .as_ref()
                .map(|cursor| cursor.block)
        });
        current_outline_index(&entries, anchor, document)
    }
}

pub(crate) fn render_outline_panel(ui: &mut egui::Ui, state: &mut UiState) {
    let tokens = state.tokens.clone();
    let document = state.editor.document();
    let entries = extract_outline(document);
    if entries.is_empty() {
        widgets::empty_state(
            ui,
            &tokens,
            Icon::Book,
            "无标题大纲",
            "在笔记中使用 # 标题后，这里会列出大纲",
        );
        return;
    }
    let active = state.outline_active_index();
    let mut clicked: Option<BlockId> = None;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for (index, entry) in entries.iter().enumerate() {
                let indent = f32::from(entry.level.saturating_sub(1)) * 12.0;
                let width = ui.available_width();
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(width, 28.0), Sense::click());
                let selected = Some(index) == active;
                if selected {
                    ui.painter()
                        .rect_filled(rect, tokens.radius.sm, tokens.colors.bg_selected);
                    ui.painter()
                        .rect_filled(rect, tokens.radius.sm, tokens.colors.accent_weak);
                } else if response.hovered() {
                    ui.painter()
                        .rect_filled(rect, tokens.radius.sm, tokens.colors.bg_hover);
                }
                let text_left = rect.left() + 8.0 + indent;
                let text_width = (rect.right() - text_left - 8.0).max(20.0);
                let font = if selected {
                    egui::FontId::new(
                        12.5,
                        egui::FontFamily::Name(crate::STRONG_FONT_FAMILY.into()),
                    )
                } else {
                    egui::FontId::proportional(12.5)
                };
                let text = truncate_to_width(ui.ctx(), &entry.text, font.clone(), text_width);
                ui.painter().text(
                    egui::pos2(text_left, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    text,
                    font,
                    if selected {
                        tokens.colors.accent
                    } else {
                        tokens.colors.text_primary
                    },
                );
                if response.clicked() {
                    clicked = Some(entry.block);
                }
                if response.hovered() {
                    response.on_hover_text(&entry.text);
                }
            }
        });

    if let Some(block) = clicked {
        let _ = state.editor.scroll_to_block(block);
    }
}
