//! 非当前块的绘制（行内 galley、表格网格、列表 marker、行内代码背景）。

use egui::{FontId, Painter, Pos2, Rect, Stroke};
use karst_core::{Block, BlockKind};
use karst_editor::Style;
use karst_markdown::TableAlign;

use crate::measurer::layout_galley;
use crate::render::{
    CalloutPalette, callout_colors, paint_callout_chrome, paint_task_checkbox, task_checkbox_rect,
    text_offset_x,
};

use super::code::paint_code_backgrounds;
use super::table::{CELL_PAD_X, CELL_PAD_Y, TABLE_RADIUS};
use super::{RenderPalette, RenderedPaint};

/// 绘制参数（样式、主题色、列表 marker、是否为当前选中的表格）。
pub(crate) struct PaintParams<'a> {
    pub style: &'a Style,
    pub palette: RenderPalette,
    pub list_marker: Option<&'a str>,
    pub selected: bool,
    /// 菜单/模态/遮罩打开时为 false：不读取全局指针做行 hover 高亮。
    pub hover_enabled: bool,
}

/// 绘制一个非当前块（`pos` 为块左上的屏幕坐标）。
pub(crate) fn paint_rendered_block(
    painter: &Painter,
    block: &Block,
    paint: &RenderedPaint,
    pos: Pos2,
    params: &PaintParams<'_>,
) {
    let style = params.style;
    let palette = &params.palette;
    let list_marker = params.list_marker;
    let x_off = text_offset_x(block);
    let text_pos = egui::pos2(pos.x + x_off, pos.y);
    match paint {
        RenderedPaint::Inline {
            galley,
            code_ranges,
            underline_ranges,
            top_pad,
            block_width,
            content_height,
            ..
        } => {
            let text_pos = egui::pos2(text_pos.x, text_pos.y + *top_pad);
            match &block.kind {
                BlockKind::Quote { callout } => {
                    if let Some(kind) = callout {
                        let chrome = callout_colors(
                            *kind,
                            CalloutPalette {
                                accent: palette.accent,
                                accent_weak: palette.accent_weak,
                                warning: palette.warning,
                                warning_bg: palette.warning_bg,
                                error: palette.error,
                                error_weak: palette.error_weak,
                            },
                        );
                        paint_callout_chrome(
                            painter,
                            pos,
                            *block_width,
                            *content_height,
                            *kind,
                            chrome,
                            style.line_height,
                        );
                    } else {
                        let text_height = galley
                            .as_ref()
                            .map(|g| g.size().y)
                            .unwrap_or(style.line_height);
                        let bar_h = (text_height + style.paragraph_gap).max(style.line_height);
                        painter.rect_filled(
                            Rect::from_min_size(pos, egui::vec2(3.0, bar_h)),
                            1.0,
                            palette.link,
                        );
                    }
                }
                BlockKind::ListItem {
                    indent, checked, ..
                } => {
                    if let Some(checked) = checked {
                        let rect = task_checkbox_rect(pos, *indent, style.line_height);
                        paint_task_checkbox(
                            painter,
                            rect,
                            *checked,
                            palette.accent,
                            palette.border,
                            palette.bg_content,
                        );
                    } else if let Some(marker) = list_marker {
                        let font_id = FontId::proportional(style.font_size);
                        let marker_galley = layout_galley(
                            painter.ctx(),
                            marker,
                            font_id,
                            style.line_height,
                            f32::INFINITY,
                            palette.text,
                        );
                        let marker_pos = egui::pos2(pos.x + f32::from(*indent) * 16.0, pos.y);
                        painter.galley(marker_pos, marker_galley, palette.text);
                    }
                }
                _ => {}
            }
            if let Some(galley) = galley {
                paint_code_backgrounds(painter, galley, code_ranges, text_pos, palette.code_bg);
                painter.galley(text_pos, galley.clone(), palette.text);
                paint_link_underlines(painter, galley, underline_ranges, text_pos, palette.link);
            }
        }
        RenderedPaint::Table(table) => {
            let table_rect = Rect::from_min_size(text_pos, egui::vec2(table.width, table.height));
            if params.selected {
                painter.rect_filled(table_rect, TABLE_RADIUS, palette.accent_weak);
            }
            let hovered_row = if params.hover_enabled {
                painter
                    .ctx()
                    .input(|input| input.pointer.hover_pos())
                    .filter(|pointer| table_rect.contains(*pointer))
                    .and_then(|pointer| {
                        let y = pointer.y - text_pos.y;
                        table
                            .rows
                            .iter()
                            .position(|row| y >= row.y && y < row.y + row.height)
                    })
            } else {
                None
            };
            for (row_index, row) in table.rows.iter().enumerate() {
                let row_rect = Rect::from_min_size(
                    egui::pos2(text_pos.x, text_pos.y + row.y),
                    egui::vec2(table.width, row.height),
                );
                if row.is_header {
                    painter.rect_filled(
                        row_rect,
                        egui::CornerRadius {
                            nw: TABLE_RADIUS as u8,
                            ne: TABLE_RADIUS as u8,
                            sw: 0,
                            se: 0,
                        },
                        palette.table_header_bg,
                    );
                } else if hovered_row == Some(row_index) {
                    painter.rect_filled(row_rect, 0.0, palette.table_row_hover);
                }
                for cell in &row.cells {
                    if let Some(galley) = &cell.galley {
                        let inner_width = (cell.col_width - 2.0 * CELL_PAD_X).max(0.0);
                        let align_offset = match cell.align {
                            TableAlign::Center => ((inner_width - galley.size().x) / 2.0).max(0.0),
                            TableAlign::Right => (inner_width - galley.size().x).max(0.0),
                            TableAlign::None | TableAlign::Left => 0.0,
                        };
                        let cell_pos = egui::pos2(
                            text_pos.x + cell.x + align_offset,
                            text_pos.y + row.y + CELL_PAD_Y,
                        );
                        paint_code_backgrounds(
                            painter,
                            galley,
                            &cell.code_ranges,
                            cell_pos,
                            palette.code_bg,
                        );
                        painter.galley(cell_pos, galley.clone(), palette.text);
                        paint_link_underlines(
                            painter,
                            galley,
                            &cell.underline_ranges,
                            cell_pos,
                            palette.link,
                        );
                    }
                }
                // 不再画全网格：表头下方一条分隔线，表体行之间极淡分隔线。
                if row.is_header || row_index + 1 < table.rows.len() {
                    let color = if row.is_header {
                        palette.table_border
                    } else {
                        palette.table_border.gamma_multiply(0.6)
                    };
                    painter.line_segment(
                        [row_rect.left_bottom(), row_rect.right_bottom()],
                        Stroke::new(1.0, color),
                    );
                }
            }
            painter.rect_stroke(
                table_rect,
                TABLE_RADIUS,
                if params.selected {
                    Stroke::new(1.5, palette.link)
                } else {
                    Stroke::new(1.0, palette.table_outer_border)
                },
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// 按行统一绘制链接下划线：同一行内所有字形共用固定 y，避免中英文 fallback
/// 字体底线高度不一致导致下划线高低错位。
fn paint_link_underlines(
    painter: &Painter,
    galley: &std::sync::Arc<egui::Galley>,
    ranges: &[std::ops::Range<usize>],
    origin: Pos2,
    color: egui::Color32,
) {
    if ranges.is_empty() {
        return;
    }
    let mut char_index = 0usize;
    for row in &galley.rows {
        let y = origin.y + row.pos.y + row.row.size.y - 4.0;
        let mut run_start: Option<f32> = None;
        let mut run_end = 0.0_f32;
        for glyph in &row.row.glyphs {
            let in_range = ranges
                .iter()
                .any(|range| char_index >= range.start && char_index < range.end);
            let x = origin.x + row.pos.x + glyph.pos.x;
            if in_range {
                if run_start.is_none() {
                    run_start = Some(x);
                }
                run_end = x + glyph.advance_width;
            } else if let Some(start) = run_start.take() {
                if run_end > start {
                    painter.line_segment(
                        [egui::pos2(start, y), egui::pos2(run_end, y)],
                        egui::Stroke::new(1.0, color),
                    );
                }
            }
            char_index += 1;
        }
        if let Some(start) = run_start.take()
            && run_end > start
        {
            painter.line_segment(
                [egui::pos2(start, y), egui::pos2(run_end, y)],
                egui::Stroke::new(1.0, color),
            );
        }
        if row.ends_with_newline {
            char_index += 1;
        }
    }
}
