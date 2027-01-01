//! 渲染态表格网格的布局与单元格测量。

use egui::{Color32, FontId};
use karst_core::Block;
use karst_editor::{BlockLayout, LineBox, Style};
use karst_markdown::{InlineRunKind, TableAlign, TableCell, inline_display, parse_table};

use super::inline::inline_job;
use super::{RenderPalette, RenderedPaint, TableCellPaint, TablePaint, TableRowPaint};

/// 表格单元格内边距（逻辑像素）
pub(crate) const CELL_PAD_X: f32 = 12.0;
pub(crate) const CELL_PAD_Y: f32 = 10.0;
/// 表格列宽约束与最小行高
pub(crate) const TABLE_MIN_COL_WIDTH: f32 = 72.0;
pub(crate) const TABLE_MIN_ROW_HEIGHT: f32 = 40.0;
pub(crate) const TABLE_HEADER_ROW_HEIGHT: f32 = 44.0;
pub(crate) const TABLE_RADIUS: f32 = 8.0;

pub(crate) fn table_layout_and_paint(
    block: &Block,
    width: f32,
    style: &Style,
    palette: &RenderPalette,
    ctx: &egui::Context,
) -> Option<(BlockLayout, RenderedPaint)> {
    let table = parse_table(&block.text)?;
    let columns = table
        .headers
        .len()
        .max(table.rows.iter().map(Vec::len).max().unwrap_or(0))
        .max(1);
    let available_width = width.max(1.0);
    let text_len = block.text.chars().count();
    let source_chars: Vec<char> = block.text.chars().collect();

    let mut all_rows: Vec<(bool, &[TableCell])> = Vec::new();
    if !table.headers.is_empty() {
        all_rows.push((true, table.headers.as_slice()));
    }
    for row in &table.rows {
        all_rows.push((false, row.as_slice()));
    }

    // 列宽权重：按单元格内容测量，统一占满阅读列。
    let mut weights = vec![24.0_f32; columns];
    for (_, cells) in &all_rows {
        for (col, cell) in cells.iter().enumerate() {
            let (display, _) = inline_display(&cell.runs, text_len);
            let measured = ctx.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap(
                        display,
                        FontId::proportional(style.font_size),
                        Color32::WHITE,
                    )
                    .size()
                    .x
            }) + 2.0 * CELL_PAD_X;
            weights[col] = weights[col].max(measured);
        }
    }
    let col_widths = allocate_column_widths(&weights, available_width);
    let total_width = available_width;
    let mut numeric_cols = vec![true; columns];
    let mut numeric_seen = vec![false; columns];
    for row in &table.rows {
        for (col, cell) in row.iter().enumerate() {
            let (display, _) = inline_display(&cell.runs, text_len);
            let text = display.trim();
            if text.is_empty() {
                continue;
            }
            numeric_seen[col] = true;
            if !text.chars().all(|ch| {
                ch.is_ascii_digit() || matches!(ch, '.' | ',' | '%' | '+' | '-' | ':' | '/' | ' ')
            }) {
                numeric_cols[col] = false;
            }
        }
    }
    let mut col_xs = Vec::with_capacity(columns);
    let mut x_acc = 0.0_f32;
    for col_width in &col_widths {
        col_xs.push(x_acc);
        x_acc += *col_width;
    }

    let mut rows_paint = Vec::new();
    let mut y = 0.0_f32;
    for (is_header, cells) in all_rows {
        let mut cell_paints = Vec::with_capacity(columns);
        let mut row_height = if is_header {
            TABLE_HEADER_ROW_HEIGHT
        } else {
            TABLE_MIN_ROW_HEIGHT
        };
        for col in 0..columns {
            let cell = cells.get(col);
            let visible_runs: Vec<_> = cell
                .map(|c| {
                    c.runs
                        .iter()
                        .filter(|run| run.kind != InlineRunKind::Comment)
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            let runs = visible_runs.as_slice();
            let (char_start, char_end) = cell
                .map(|cell| {
                    let start = cell.source_start.min(source_chars.len());
                    let end = cell.source_end.min(source_chars.len()).max(start);
                    let mut start = start;
                    let mut end = end;
                    while start < end && source_chars[start].is_whitespace() {
                        start += 1;
                    }
                    while end > start && source_chars[end - 1].is_whitespace() {
                        end -= 1;
                    }
                    (start, end)
                })
                .unwrap_or((0, 0));
            let (display, mut source_map) = inline_display(runs, text_len);
            if source_map.len() <= 1 {
                let source_start = cell.map(|c| c.source_start).unwrap_or(0).min(text_len);
                source_map = vec![source_start];
            }
            let col_width = col_widths.get(col).copied().unwrap_or(TABLE_MIN_COL_WIDTH);
            let inner_width = (col_width - 2.0 * CELL_PAD_X).max(1.0);
            let (galley, code_ranges, underline_ranges) = if display.is_empty() {
                (None, Vec::new(), Vec::new())
            } else {
                let base_size = if is_header {
                    (style.font_size - 2.0).max(12.0)
                } else {
                    style.font_size
                };
                let (job, code_ranges, underline_ranges) = inline_job(
                    runs,
                    base_size,
                    style.line_height,
                    inner_width,
                    palette,
                    is_header,
                    is_header,
                );
                (
                    Some(ctx.fonts_mut(|fonts| fonts.layout_job(job))),
                    code_ranges,
                    underline_ranges,
                )
            };
            let cell_height = galley
                .as_ref()
                .map(|g| g.size().y)
                .unwrap_or(style.line_height);
            row_height = row_height.max(cell_height + 2.0 * CELL_PAD_Y);
            cell_paints.push(TableCellPaint {
                x: col_xs.get(col).copied().unwrap_or(0.0) + CELL_PAD_X,
                col_width,
                align: {
                    let explicit = table
                        .alignments
                        .get(col)
                        .copied()
                        .unwrap_or(TableAlign::None);
                    if explicit == TableAlign::None && numeric_cols[col] && numeric_seen[col] {
                        TableAlign::Center
                    } else {
                        explicit
                    }
                },
                galley,
                code_ranges,
                underline_ranges,
                source_map,
                text_len,
                char_start,
                char_end,
            });
        }
        rows_paint.push(TableRowPaint {
            is_header,
            y,
            height: row_height,
            cells: cell_paints,
        });
        y += row_height;
    }

    let table_height = y.max(style.line_height);
    let layout = BlockLayout {
        height: table_height + style.paragraph_gap,
        // 表格作为整体参与垂直移动：落在块首（offset 0）。
        lines: vec![LineBox {
            char_start: 0,
            char_end: 0,
            y: 0.0,
            height: table_height,
            width: total_width,
        }],
        width: total_width,
    };
    let paint = TablePaint {
        col_xs,
        width: total_width,
        height: table_height,
        rows: rows_paint,
    };
    Some((layout, RenderedPaint::Table(paint)))
}

/// 把阅读列宽度按内容权重分配给各列（统一占满阅读列，最小列宽 72px）。
fn allocate_column_widths(weights: &[f32], available: f32) -> Vec<f32> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    let available = available.max(1.0);
    let mut widths = vec![0.0_f32; n];
    let mut fixed = vec![false; n];
    loop {
        let fixed_total: f32 = widths
            .iter()
            .zip(&fixed)
            .filter(|(_, is_fixed)| **is_fixed)
            .map(|(width, _)| *width)
            .sum();
        let remaining = (available - fixed_total).max(0.0);
        let flex_weight: f32 = weights
            .iter()
            .enumerate()
            .filter(|(index, _)| !fixed[*index])
            .map(|(_, weight)| weight.max(1.0))
            .sum();
        if flex_weight <= 0.0 {
            break;
        }
        let mut changed = false;
        for index in 0..n {
            if fixed[index] {
                continue;
            }
            let share = remaining * weights[index].max(1.0) / flex_weight;
            if share < TABLE_MIN_COL_WIDTH {
                widths[index] = TABLE_MIN_COL_WIDTH;
                fixed[index] = true;
                changed = true;
            } else {
                widths[index] = share;
            }
        }
        if !changed {
            break;
        }
    }
    let sum: f32 = widths.iter().sum();
    if sum > 0.0 && (sum - available).abs() > 0.01 {
        // 仅当阅读列窄到无法满足每列最小宽度时整体等比缩小。
        let scale = available / sum;
        for width in &mut widths {
            *width *= scale;
        }
    }
    widths
}
