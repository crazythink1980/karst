//! 选区绘制（同块与跨块）。

use egui::{Color32, Painter, Rect};
use karst_core::{Document, Selection};
use karst_editor::MemoryLayoutCache;

use super::text_offset_x;

/// 绘制选区（支持跨块；Divider 不绘制）。
pub(crate) fn paint_selection(
    painter: &Painter,
    content_rect: Rect,
    text_left: f32,
    selection: &Selection,
    document: &Document,
    cache: &MemoryLayoutCache,
    color: Color32,
) {
    let Some(ai) = document
        .blocks
        .iter()
        .position(|b| b.id == selection.anchor.block)
    else {
        return;
    };
    let Some(fi) = document
        .blocks
        .iter()
        .position(|b| b.id == selection.focus.block)
    else {
        return;
    };
    let (start, end) = if ai < fi || (ai == fi && selection.anchor.offset <= selection.focus.offset)
    {
        (selection.anchor, selection.focus)
    } else {
        (selection.focus, selection.anchor)
    };
    let si = document
        .blocks
        .iter()
        .position(|b| b.id == start.block)
        .unwrap_or(ai);
    let ei = document
        .blocks
        .iter()
        .position(|b| b.id == end.block)
        .unwrap_or(fi);
    for (idx, block) in document.blocks.iter().enumerate().take(ei + 1).skip(si) {
        if block.kind.is_divider() {
            continue;
        }
        let (Some(layout), Some(top)) = (cache.block_layout(block.id), cache.block_top(block.id))
        else {
            continue;
        };
        let len = block.text.chars().count();
        let lo = if idx == si { start.offset.min(len) } else { 0 };
        let hi = if idx == ei { end.offset.min(len) } else { len };
        if lo >= hi {
            continue;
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
}
