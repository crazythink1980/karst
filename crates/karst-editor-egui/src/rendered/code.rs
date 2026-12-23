//! 行内代码圆角背景绘制。

use std::ops::Range;

use egui::{Color32, Galley, Painter, Pos2, Rect};

/// 行内代码背景（圆角矩形）的横向内边距、纵向留白与圆角半径。
pub(crate) const CODE_CHIP_PAD_X: f32 = 3.0;
pub(crate) const CODE_CHIP_INSET_Y: f32 = 3.0;
pub(crate) const CODE_CHIP_RADIUS: f32 = 4.0;

/// 计算行内代码的圆角背景矩形（同一代码 run 在每行上的片段各一个矩形）。
///
/// 背景高度比行高少 `CODE_CHIP_INSET_Y` 并垂直居中，相邻两行代码背景之间保留
/// 间隙，不会粘在一起；圆角在绘制时使用 `CODE_CHIP_RADIUS`。
pub(crate) fn code_chip_rects(
    galley: &Galley,
    code_ranges: &[Range<usize>],
    origin: Pos2,
) -> Vec<Rect> {
    let mut rects = Vec::new();
    if code_ranges.is_empty() {
        return rects;
    }
    let mut byte_cursor = 0usize;
    for row in &galley.rows {
        let row_origin = egui::pos2(origin.x + row.pos.x, origin.y + row.pos.y);
        let mut run: Option<(f32, f32, f32, f32)> = None;
        for glyph in &row.glyphs {
            let start = byte_cursor;
            let end = byte_cursor + glyph.chr.len_utf8();
            byte_cursor = end;
            let in_code = code_ranges
                .iter()
                .any(|range| start >= range.start && end <= range.end);
            if in_code {
                let top = row_origin.y + glyph.pos.y - glyph.font_ascent;
                let bottom = top + glyph.line_height;
                let x0 = row_origin.x + glyph.pos.x;
                let x1 = x0 + glyph.advance_width;
                run = Some(match run {
                    Some((run_x0, _, run_top, run_bottom)) => (run_x0, x1, run_top, run_bottom),
                    None => (x0, x1, top, bottom),
                });
            } else if let Some((x0, x1, top, bottom)) = run.take() {
                rects.push(code_chip_rect(x0, x1, top, bottom));
            }
        }
        if let Some((x0, x1, top, bottom)) = run.take() {
            rects.push(code_chip_rect(x0, x1, top, bottom));
        }
        if row.ends_with_newline {
            byte_cursor += 1;
        }
    }
    rects
}

fn code_chip_rect(x0: f32, x1: f32, top: f32, bottom: f32) -> Rect {
    let height = (bottom - top - CODE_CHIP_INSET_Y).max(12.0);
    let y0 = top + (bottom - top - height) * 0.5;
    Rect::from_min_max(
        egui::pos2(x0 - CODE_CHIP_PAD_X, y0),
        egui::pos2(x1 + CODE_CHIP_PAD_X, y0 + height),
    )
}

/// 在文字下方绘制行内代码的圆角背景。
pub(super) fn paint_code_backgrounds(
    painter: &Painter,
    galley: &Galley,
    code_ranges: &[Range<usize>],
    origin: Pos2,
    color: Color32,
) {
    for rect in code_chip_rects(galley, code_ranges, origin) {
        painter.rect_filled(rect, CODE_CHIP_RADIUS, color);
    }
}
