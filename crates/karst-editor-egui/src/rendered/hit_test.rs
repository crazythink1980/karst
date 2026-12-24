//! 渲染态块坐标 → 源码 char 偏移命中测试。

use egui::Pos2;
use karst_core::Block;

use crate::render::text_offset_x;

use super::RenderedPaint;
use super::table::CELL_PAD_Y;

/// 点击坐标落在表格的哪个单元格（`(row, col)`）；不是表格或不在单元格内返回 `None`。
pub(crate) fn table_cell_at(
    block: &Block,
    paint: &RenderedPaint,
    pointer: Pos2,
    block_pos: Pos2,
) -> Option<(usize, usize)> {
    let RenderedPaint::Table(table) = paint else {
        return None;
    };
    let x_off = text_offset_x(block);
    let x_rel = pointer.x - block_pos.x - x_off;
    let y_rel = pointer.y - block_pos.y;
    if x_rel < 0.0 || y_rel < 0.0 || x_rel > table.width || y_rel > table.height {
        return None;
    }
    let row_index = table
        .rows
        .iter()
        .position(|row| y_rel >= row.y && y_rel < row.y + row.height)?;
    let row = table.rows.get(row_index)?;
    let col = table
        .col_xs
        .iter()
        .enumerate()
        .rev()
        .find(|(_, x)| x_rel >= **x)
        .map(|(index, _)| index)
        .unwrap_or(0)
        .min(row.cells.len().saturating_sub(1));
    row.cells.get(col)?;
    Some((row_index, col))
}

/// 点击非当前块时，把屏幕坐标换算回该块源码的 char 偏移。
///
/// `block_pos` 是块左上的屏幕坐标（与绘制时一致）。
pub(crate) fn rendered_hit_test(
    block: &Block,
    paint: &RenderedPaint,
    pointer: Pos2,
    block_pos: Pos2,
) -> Option<usize> {
    let x_off = text_offset_x(block);
    let x_rel = pointer.x - block_pos.x - x_off;
    let y_rel = pointer.y - block_pos.y;
    match paint {
        RenderedPaint::Inline {
            galley,
            source_map,
            text_len,
            top_pad,
            ..
        } => {
            let galley = galley.as_ref()?;
            let y_rel = (y_rel - *top_pad).max(0.0);
            let cursor = galley.cursor_from_pos(egui::vec2(x_rel.max(0.0), y_rel));
            let index = cursor.index.0;
            Some(
                source_map
                    .get(index)
                    .copied()
                    .unwrap_or(*text_len)
                    .min(*text_len),
            )
        }
        RenderedPaint::Table(table) => {
            let (row_index, col) = table_cell_at(block, paint, pointer, block_pos)?;
            let row = table.rows.get(row_index)?;
            let cell = row.cells.get(col)?;
            if let Some(galley) = &cell.galley {
                let cursor = galley.cursor_from_pos(egui::vec2(
                    (x_rel - cell.x).max(0.0),
                    (y_rel - row.y - CELL_PAD_Y).max(0.0),
                ));
                Some(
                    cell.source_map
                        .get(cursor.index.0)
                        .copied()
                        .unwrap_or_else(|| *cell.source_map.last().unwrap_or(&0))
                        .min(cell.text_len),
                )
            } else {
                Some(
                    cell.source_map
                        .first()
                        .copied()
                        .unwrap_or(0)
                        .min(cell.text_len),
                )
            }
        }
    }
}
