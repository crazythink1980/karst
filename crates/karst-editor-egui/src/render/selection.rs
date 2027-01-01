//! 选区绘制（同块与跨块；文本行内按行，图片/表格等块按块高亮）。

use egui::{Color32, Painter, Rect, Stroke};
use karst_core::{BlockKind, Document, Selection, visible_char_len};
use karst_editor::{MemoryLayoutCache, Style};

use super::text_offset_x;

/// 把块源码 char 范围映射为行内渲染 galleys 中的逐行矩形（相对 galley 左上角）。
///
/// 优先按真实字形 advance 计算：CJK/等宽/比例混排不会按“行宽均分”切到半个字。
/// `source_map` 为 `Some` 时表示 galley 文本是隐藏 Markdown 标记后的显示文本，
/// 值为显示边界 → 源码 char 偏移；`None` 时直接按 galley 文本 char 偏移。
pub(crate) fn galley_char_rects(
    galley: &egui::Galley,
    source_map: Option<&[usize]>,
    start: usize,
    end: usize,
) -> Vec<Rect> {
    let text_chars = galley.job.text.chars().count();
    let (display_start, display_end) = match source_map {
        Some(map) => {
            let map_offset = |offset: usize| -> usize {
                map.iter()
                    .position(|&source| source >= offset)
                    .unwrap_or(map.len().saturating_sub(1))
                    .min(text_chars)
            };
            (map_offset(start), map_offset(end))
        }
        None => (start.min(text_chars), end.min(text_chars)),
    };
    if display_start >= display_end {
        return Vec::new();
    }
    let mut rects = Vec::new();
    let mut char_cursor = 0usize;
    for placed in &galley.rows {
        let glyphs = &placed.row.glyphs;
        let row_start = char_cursor;
        let row_end = row_start + glyphs.len();
        let s = display_start.max(row_start);
        let e = display_end.min(row_end);
        if s < e {
            let x_at = |index: usize| -> f32 {
                if let Some(glyph) = glyphs.get(index) {
                    glyph.pos.x
                } else if let Some(last) = glyphs.last() {
                    last.pos.x + last.advance_width
                } else {
                    0.0
                }
            };
            let x1 = x_at(s - row_start);
            let x2 = x_at(e - row_start);
            if x2 > x1 {
                let y1 = placed.pos.y;
                let y2 = y1 + placed.row.size.y.max(1.0);
                rects.push(Rect::from_min_max(egui::pos2(x1, y1), egui::pos2(x2, y2)));
            }
        }
        char_cursor += placed.char_count_including_newline().0;
        if char_cursor >= display_end && row_end >= display_end {
            break;
        }
    }
    rects
}

/// 按 `galley_char_rects` 的结果在屏幕坐标绘制一段字符范围高亮。
pub(crate) fn paint_galley_char_range(
    painter: &Painter,
    galley: &egui::Galley,
    origin: egui::Pos2,
    source_map: Option<&[usize]>,
    start: usize,
    end: usize,
    fill: Color32,
) {
    for rect in galley_char_rects(galley, source_map, start, end) {
        painter.rect_filled(rect.translate(origin.to_vec2()), 0.0, fill);
    }
}

/// 文字范围高亮绘制回调（由 `EditorView` 提供 galley 字形精确绘制）。
pub(crate) type TextRangePainter<'a> =
    &'a dyn Fn(&Painter, &karst_core::Block, f32, usize, usize, Color32);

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
    text_range_painter: Option<TextRangePainter<'_>>,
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
        if let Some(paint_range) = text_range_painter {
            paint_range(painter, block, top, lo, hi, fill);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn galley_char_rects_use_real_glyph_advances_and_source_map() {
        let ctx = egui::Context::default();
        let out = ctx.run_pass(egui::RawInput::default(), |_| {});
        out.drop_without_applying_deltas();
        let galley = crate::measurer::layout_galley(
            &ctx,
            "iiWW中文mix",
            egui::FontId::proportional(16.0),
            20.0,
            f32::INFINITY,
            Color32::BLACK,
        );
        let total_chars = galley.job.text.chars().count();
        let row = &galley.rows[0];
        assert!(row.row.glyphs.len() >= 8, "测试字体应逐个字符产生 glyph");

        // 选中单个宽字符 "W"（char 2..3）：左右边界必须等于实际字形位置，而不是行宽/字符数均分。
        let rects = galley_char_rects(&galley, None, 2, 3);
        assert_eq!(rects.len(), 1);
        let expected_x1 = row.row.glyphs[2].pos.x;
        let expected_x2 = row.row.glyphs[3].pos.x;
        assert!((rects[0].min.x - expected_x1).abs() < 0.01);
        assert!((rects[0].max.x - expected_x2).abs() < 0.01);
        assert!(
            ((rects[0].width()) - row.row.glyphs[2].advance_width).abs() < 0.01,
            "选中宽度应等于字形 advance_width（不是按行宽/字符数均分）"
        );
        let ww = galley_char_rects(&galley, None, 2, 4);
        assert_eq!(ww.len(), 1);
        assert!((ww[0].min.x - row.row.glyphs[2].pos.x).abs() < 0.01);
        assert!((ww[0].max.x - row.row.glyphs[4].pos.x).abs() < 0.01);

        // 选中 "中文"（char 4..6）：边界仍按真实字形位置。
        let cjk = galley_char_rects(&galley, None, 4, 6);
        assert_eq!(cjk.len(), 1);
        assert!((cjk[0].min.x - row.row.glyphs[4].pos.x).abs() < 0.01);
        assert!((cjk[0].max.x - row.row.glyphs[6].pos.x).abs() < 0.01);

        // source_map：显示文本省略了 2 个源码标记字符；源码范围 2..4 映射到显示 0..2。
        let map = vec![2, 3, 4, 5, 6, 7, 8, 9, 10, total_chars + 2];
        let mapped = galley_char_rects(&galley, Some(&map), 2, 4);
        assert_eq!(mapped.len(), 1);
        assert!((mapped[0].min.x - row.row.glyphs[0].pos.x).abs() < 0.01);
        assert!((mapped[0].max.x - row.row.glyphs[2].pos.x).abs() < 0.01);

        assert!(galley_char_rects(&galley, None, 5, 5).is_empty());
    }
}
