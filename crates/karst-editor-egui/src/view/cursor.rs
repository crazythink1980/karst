//! 上下方向键的块内/跨块光标移动。

use karst_core::{BlockId, Cursor, Document, visible_char_len};
use karst_editor::{LineBox, MemoryLayoutCache};

/// 上下方向键的光标目标（M1）：按行盒垂直移动，保持行内**水平比例**（x/行宽）。
///
/// - 同块内有上一行/下一行 → 移到该行对应比例位置；
/// - 在首行向上/末行向下 → 跳到前/后一个含行盒的块（跳过 `Divider`）的最后/第一行；
/// - 当前在 `Divider` 上（无行盒）→ 前/后一个文本块的末/首行（比例为 0）；
/// - 无处可去返回 `None`（调用方保持光标不动）。
pub(crate) fn vertical_cursor(
    document: &Document,
    cache: &MemoryLayoutCache,
    cursor: &Cursor,
    up: bool,
) -> Option<Cursor> {
    let blocks = &document.blocks;
    let idx = blocks.iter().position(|b| b.id == cursor.block)?;

    let cur_layout = cache.block_layout(cursor.block);
    let cur_line_idx = cur_layout.and_then(|layout| {
        if layout.lines.is_empty() {
            None
        } else {
            Some(
                layout
                    .lines
                    .iter()
                    .position(|l| cursor.offset <= l.char_end)
                    .unwrap_or(layout.lines.len() - 1),
            )
        }
    });

    // 当前行内的水平比例（无行盒 / Divider 时按 0）
    let fraction = match (cur_layout, cur_line_idx) {
        (Some(layout), Some(li)) => {
            let line = &layout.lines[li];
            let chars = line.char_end.saturating_sub(line.char_start);
            let inside = cursor.offset.saturating_sub(line.char_start).min(chars);
            if chars == 0 {
                0.0
            } else {
                inside as f32 / chars as f32
            }
        }
        _ => 0.0,
    };

    // 1) 同块内相邻行
    if let (Some(layout), Some(li)) = (cur_layout, cur_line_idx) {
        let target = if up {
            li.checked_sub(1)
        } else if li + 1 < layout.lines.len() {
            Some(li + 1)
        } else {
            None
        };
        if let Some(ti) = target {
            let target = cursor_on_line(cursor.block, &layout.lines[ti], fraction);
            return Some(Cursor {
                block: target.block,
                offset: target.offset.min(visible_char_len(&blocks[idx].text)),
            });
        }
    }

    // 2) 跨块：前/后一个含行盒的块
    if up {
        for block in blocks[..idx].iter().rev() {
            let Some(layout) = cache.block_layout(block.id) else {
                continue;
            };
            let Some(line) = layout.lines.last() else {
                continue; // Divider：无行盒，跳过
            };
            let target = cursor_on_line(block.id, line, fraction);
            return Some(Cursor {
                block: target.block,
                offset: target.offset.min(visible_char_len(&block.text)),
            });
        }
    } else {
        for block in &blocks[idx + 1..] {
            let Some(layout) = cache.block_layout(block.id) else {
                continue;
            };
            let Some(line) = layout.lines.first() else {
                continue; // Divider
            };
            let target = cursor_on_line(block.id, line, fraction);
            return Some(Cursor {
                block: target.block,
                offset: target.offset.min(visible_char_len(&block.text)),
            });
        }
    }
    None
}

/// 在指定行盒上按水平比例 `fraction ∈ [0,1]` 取字符偏移。
pub(crate) fn cursor_on_line(block: BlockId, line: &LineBox, fraction: f32) -> Cursor {
    let chars = line.char_end.saturating_sub(line.char_start);
    let inside = if chars == 0 {
        0
    } else {
        ((fraction.clamp(0.0, 1.0) * chars as f32).round() as usize).min(chars)
    };
    Cursor {
        block,
        offset: line.char_start + inside,
    }
}
