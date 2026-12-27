//! 命中测试：屏幕坐标 → `Cursor`（基于 `MemoryLayoutCache` 的 `BlockLayout.lines`）。
//!
//! M1 简化（有意为之）：
//! - 行内 x → char 偏移按“行宽 × 比例”线性估算（`frac * 行字符数`，四舍五入）；
//!   不重新 layout 单行、不用 `Galley::cursor_from_pos`。等宽/中文等比例文本足够准确，
//!   比例字体的精确命中在 M2 用 galley 细化（M0 `BlockLayout.lines` 的 `char_start/char_end/y/height/width`
//!   已为精确命中做好准备）。
//! - 点击落在 `Divider` 上时，光标放到前一个文本块末尾（没有前块则下一个文本块开头；
//!   都没有则停在 Divider 本身 offset 0）。
//! - 坐标 `pos` 必须在 `editor_rect`（文本列区域，屏幕坐标）内，否则返回 `None`。
//! - `scroll_y` 为内容坐标系的滚动偏移；`editor_rect.top()` 是视口顶部在屏幕上的 y。

use egui::{Context, Pos2, Rect};
use karst_core::{Cursor, Document, visible_char_len};
use karst_editor::{MemoryLayoutCache, Style};

use crate::measurer::layout_galley;
use crate::render::{font_and_line_height, text_offset_x};

/// 命中测试：把屏幕坐标 `pos` 转成文档内的 `Cursor`。
pub fn hit_test(
    pos: Pos2,
    editor_rect: Rect,
    scroll_y: f32,
    document: &Document,
    cache: &MemoryLayoutCache,
) -> Option<Cursor> {
    // 只接受文本列区域内的点击
    if !editor_rect.contains(pos) {
        return None;
    }

    let content_y = (pos.y - editor_rect.top()) + scroll_y;
    let (block_id, block_top) = cache.block_at_y(content_y)?;
    let block = document.blocks.iter().find(|b| b.id == block_id)?;

    if block.kind.is_divider() {
        return cursor_adjacent_to_divider(document, block_id);
    }

    let layout = cache.block_layout(block_id)?;
    let x_off = text_offset_x(block);
    let x_rel = (pos.x - editor_rect.left() - x_off).max(0.0);
    let rel_y = (content_y - block_top).max(0.0);

    // 找包含 rel_y 的行；超出最后一行则取最后一行
    let line = layout
        .lines
        .iter()
        .find(|l| rel_y < l.y + l.height)
        .or_else(|| layout.lines.last());
    let Some(line) = line else {
        return Some(Cursor {
            block: block_id,
            offset: 0,
        });
    };

    let chars = line.char_end.saturating_sub(line.char_start);
    let offset_in_line = if chars == 0 || line.width <= 0.0 {
        0
    } else {
        let frac = (x_rel / line.width).clamp(0.0, 1.0);
        ((frac * chars as f32).round() as usize).min(chars)
    };
    Some(Cursor {
        block: block_id,
        offset: line.char_start + offset_in_line,
    })
}

/// 基于真实 egui galley 的命中测试：比例字体/CJK 下按字形实际位置定位光标，
/// 避免 `hit_test` 的“行宽 × 字符比例”在点击时落到错误的字符间隙。
pub fn hit_test_galley(
    pos: Pos2,
    editor_rect: Rect,
    scroll_y: f32,
    document: &Document,
    cache: &MemoryLayoutCache,
    ctx: &Context,
    style: &Style,
) -> Option<Cursor> {
    if !editor_rect.contains(pos) {
        return None;
    }
    let content_y = (pos.y - editor_rect.top()) + scroll_y;
    let (block_id, block_top) = cache.block_at_y(content_y)?;
    let block = document.blocks.iter().find(|b| b.id == block_id)?;
    if block.kind.is_divider() {
        return cursor_adjacent_to_divider(document, block_id);
    }
    let layout = cache.block_layout(block_id)?;
    let text_len = visible_char_len(&block.text);
    if text_len == 0 {
        return Some(Cursor {
            block: block_id,
            offset: 0,
        });
    }
    let x_off = text_offset_x(block);
    let x_rel = pos.x - editor_rect.left() - x_off;
    let y_rel = content_y - block_top;
    let (font_id, line_height) = font_and_line_height(block, style);
    let galley = layout_galley(
        ctx,
        &block.text,
        font_id,
        line_height,
        layout.width.max(1.0),
        egui::Color32::from_gray(30),
    );
    let cursor = galley.cursor_from_pos(egui::vec2(x_rel, y_rel));
    Some(Cursor {
        block: block_id,
        offset: cursor.index.0.min(text_len),
    })
}

fn cursor_adjacent_to_divider(
    document: &Document,
    divider_id: karst_core::BlockId,
) -> Option<Cursor> {
    let idx = document.blocks.iter().position(|b| b.id == divider_id)?;
    // 前一个非 Divider 块：光标放在其文本末尾
    if let Some(prev) = document.blocks[..idx]
        .iter()
        .rev()
        .find(|b| !b.kind.is_divider())
    {
        return Some(Cursor {
            block: prev.id,
            offset: visible_char_len(&prev.text),
        });
    }
    // 否则下一个非 Divider 块开头
    if let Some(next) = document.blocks[idx + 1..]
        .iter()
        .find(|b| !b.kind.is_divider())
    {
        return Some(Cursor {
            block: next.id,
            offset: 0,
        });
    }
    // 整个文档只有 Divider 块（理论上不变量允许）：停在 Divider 上
    Some(Cursor {
        block: divider_id,
        offset: 0,
    })
}

#[cfg(test)]
#[path = "hit_test_tests.rs"]
mod tests;
