//! 渲染态块坐标 → 源码 char 偏移命中测试。

use egui::Pos2;
use karst_core::Block;

use crate::render::text_offset_x;

use super::RenderedPaint;
use super::table::CELL_PAD_Y;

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
            let row = table
                .rows
                .iter()
                .find(|row| y_rel >= row.y && y_rel < row.y + row.height)?;
            let col = if x_rel <= 0.0 {
                0
            } else {
                table
                    .col_xs
                    .iter()
                    .enumerate()
                    .rev()
                    .find(|(_, x)| x_rel >= **x)
                    .map(|(index, _)| index)
                    .unwrap_or(0)
                    .min(row.cells.len().saturating_sub(1))
            };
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
