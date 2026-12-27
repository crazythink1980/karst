//! 选区绘制（同块与跨块；文本行内按行，图片/表格等块按块高亮）。

use egui::{Color32, Painter, Rect, Stroke};
use karst_core::{BlockKind, Document, Selection, visible_char_len};
use karst_editor::{MemoryLayoutCache, Style};

use super::text_offset_x;

/// 绘制选区。
///
/// - 行内文本块：按行盒绘制文本范围高亮；
/// - 代码块/数学块：文本行高亮 + 块边框（整块选中时视觉明确）；
/// - 图片/表格/分隔线：绘制淡 accent 底色 + accent 边框（这些块没有文本行盒）；
/// - Divider 只有处于选区中间时才视为被选中（本身没有文本范围）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_selection(
    painter: &Painter,
    content_rect: Rect,
    text_left: f32,
    selection: &Selection,
    document: &Document,
    cache: &MemoryLayoutCache,
    style: &Style,
    fill: Color32,
    accent: Color32,
    radius: f32,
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
        let (Some(layout), Some(top)) = (cache.block_layout(block.id), cache.block_top(block.id))
        else {
            continue;
        };
        let len = visible_char_len(&block.text);
        let lo = if idx == si { start.offset.min(len) } else { 0 };
        let hi = if idx == ei { end.offset.min(len) } else { len };

        if !block.kind.is_text_container() {
            let selected = if block.kind.is_divider() {
                idx > si && idx < ei
            } else {
                lo < hi || (idx > si && idx < ei)
            };
            if !selected {
                continue;
            }
            let pos = egui::pos2(text_left, content_rect.top() + top);
            let width = layout.width.max(1.0);
            let content_height = if block.kind.is_divider() {
                layout.height.max(style.line_height * 0.6)
            } else {
                (layout.height - style.paragraph_gap).max(1.0)
            };
            let rect = Rect::from_min_size(pos, egui::vec2(width, content_height));
            let is_source_block = matches!(
                block.kind,
                BlockKind::CodeBlock { .. } | BlockKind::MathBlock
            );
            if !is_source_block {
                painter.rect_filled(rect, radius, fill);
            }
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(1.5, accent),
                egui::StrokeKind::Inside,
            );
            if !is_source_block {
                continue;
            }
        }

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
            painter.rect_filled(rect, 0.0, fill);
        }
    }
}
