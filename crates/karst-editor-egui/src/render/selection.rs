//! 同块选区绘制。

use egui::{Color32, Painter, Rect};
use karst_core::{Document, Selection};
use karst_editor::MemoryLayoutCache;

use super::text_offset_x;

/// 绘制选区（M1：仅同块内；`anchor` 与 `focus` 在不同块时整体不画）。
pub(crate) fn paint_selection(
    painter: &Painter,
    content_rect: Rect,
    text_left: f32,
    selection: &Selection,
    document: &Document,
    cache: &MemoryLayoutCache,
    color: Color32,
) {
    if selection.anchor.block != selection.focus.block {
        return;
    }
    let block_id = selection.anchor.block;
    let Some(block) = document.blocks.iter().find(|b| b.id == block_id) else {
        return;
    };
    if block.kind.is_divider() {
        return;
    }
    let (Some(layout), Some(top)) = (cache.block_layout(block_id), cache.block_top(block_id))
    else {
        return;
    };
    let lo = selection.anchor.offset.min(selection.focus.offset);
    let hi = selection.anchor.offset.max(selection.focus.offset);
    if lo == hi {
        return;
    }
    let x_off = text_left + text_offset_x(block);
    for line in &layout.lines {
        let s = lo.max(line.char_start);
        let e = hi.min(line.char_end);
        if s >= e {
            continue;
        }
        let chars = line.char_end.saturating_sub(line.char_start);
        let x_for = |offset: usize| -> f32 {
            if chars == 0 || line.width <= 0.0 {
                0.0
            } else {
                line.width
                    * (offset.saturating_sub(line.char_start).min(chars) as f32 / chars as f32)
            }
        };
        let rect = Rect::from_min_max(
            egui::pos2(x_off + x_for(s), content_rect.top() + top + line.y),
            egui::pos2(
                x_off + x_for(e),
                content_rect.top() + top + line.y + line.height,
            ),
        );
        painter.rect_filled(rect, 0.0, color);
    }
}
