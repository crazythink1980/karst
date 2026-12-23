//! 外部修改后的 BlockId 内容匹配（DESIGN.md §7.5）。
//!
//! 纯逻辑、无 IO：输入旧块、新块与分配器闭包，输出带最终 BlockId 的新块序列。
//! M2 接入 notify 时直接调用；M2 换成读 `index.db` 的分配器只需替换 `alloc` 闭包。

use crate::block::{Block, content_hash};
use crate::ids::BlockId;

/// 按内容哈希把旧块 ID 尽量复用到新块上（两轮贪心）。
///
/// - `old`：修改前的块（带原 `BlockId`）
/// - `new_blocks`：修改后的块（其中的 `id` 是占位，返回值会被最终 ID 覆盖）
/// - `alloc`：分配器；只对未匹配到旧块的新块按出现顺序调用
///
/// 算法（对应 DESIGN.md §7.5 的两轮贪心）：
/// 1. **顺序轮**：按新块顺序扫描旧块（双指针），找到尚未使用且 `content_hash`
///    相同、顺序一致的旧块即复用其 `BlockId`；
/// 2. **近邻轮**：剩余未匹配的新块，在尚未使用的旧块中找同哈希的，选择
///    `|旧索引 − 新索引|` 最小者（平局取旧索引较小者）；
/// 3. **分配轮**：仍未匹配的新块按顺序调用 `alloc()` 获得新 ID。
///
/// 未匹配到的旧块被丢弃（其上的光标失效，由调用方按 §7.5 规则处理）。
/// 复杂度 O(n·m)（n = 新块数，m = 旧块数）。
pub fn match_block_ids(
    old: &[Block],
    new_blocks: &[Block],
    alloc: &mut dyn FnMut() -> BlockId,
) -> Vec<Block> {
    let assigned = match_assigned(old, new_blocks);
    new_blocks
        .iter()
        .enumerate()
        .map(|(i, block)| {
            let mut out = block.clone();
            out.id = match assigned[i] {
                Some(id) => id,
                None => alloc(),
            };
            out
        })
        .collect()
}

/// 与 [`match_block_ids`] 相同，但未匹配块的数量确定后一次性批量分配 ID。
///
/// 适合索引层单事务批量分配；`alloc_many(n)` 应返回至少 `n` 个新 ID。
pub fn match_block_ids_with_batch_alloc(
    old: &[Block],
    new_blocks: &[Block],
    alloc_many: &mut dyn FnMut(usize) -> Vec<BlockId>,
) -> Vec<Block> {
    let mut assigned = match_assigned(old, new_blocks);
    let need = assigned.iter().filter(|slot| slot.is_none()).count();
    let mut fresh = if need == 0 {
        Vec::new().into_iter()
    } else {
        alloc_many(need).into_iter()
    };
    for slot in &mut assigned {
        if slot.is_none() {
            *slot = fresh.next();
        }
    }
    new_blocks
        .iter()
        .enumerate()
        .map(|(i, block)| {
            let mut out = block.clone();
            out.id = assigned[i].unwrap_or(BlockId(0));
            out
        })
        .collect()
}

/// 前两轮内容匹配：返回每个新块匹配到的旧 BlockId（未匹配为 `None`）。
fn match_assigned(old: &[Block], new_blocks: &[Block]) -> Vec<Option<BlockId>> {
    let old_hashes: Vec<u64> = old.iter().map(content_hash).collect();
    let new_hashes: Vec<u64> = new_blocks.iter().map(content_hash).collect();

    let mut used = vec![false; old.len()];
    let mut assigned: Vec<Option<BlockId>> = vec![None; new_blocks.len()];

    // 第一轮：顺序一致的贪心匹配
    let mut j = 0usize;
    for (i, &h) in new_hashes.iter().enumerate() {
        while j < old.len() {
            if !used[j] && old_hashes[j] == h {
                used[j] = true;
                assigned[i] = Some(old[j].id);
                j += 1;
                break;
            }
            j += 1;
        }
    }

    // 第二轮：剩余新块按“近邻优先”复用尚未使用的同哈希旧块
    for (i, &h) in new_hashes.iter().enumerate() {
        if assigned[i].is_some() {
            continue;
        }
        let mut best: Option<usize> = None;
        for k in 0..old.len() {
            if used[k] || old_hashes[k] != h {
                continue;
            }
            best = match best {
                None => Some(k),
                Some(b) => {
                    let new_dist = (k as isize - i as isize).abs();
                    let best_dist = (b as isize - i as isize).abs();
                    if new_dist < best_dist {
                        Some(k)
                    } else {
                        Some(b)
                    }
                }
            };
        }
        if let Some(k) = best {
            used[k] = true;
            assigned[i] = Some(old[k].id);
        }
    }
    assigned
}

#[cfg(test)]
#[path = "matching_tests.rs"]
mod tests;
