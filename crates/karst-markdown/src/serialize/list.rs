//! 列表编号推导。

use karst_core::{Block, BlockKind};

#[derive(Clone, Copy)]
struct ListNumberLevel {
    ordered: bool,
    next: u64,
    active: bool,
}

/// 为每个块计算有序列表项的显示编号；无序列表项与非列表块返回 `None`。
///
/// 扁平模型不保存列表树，因此按 `indent` 维护层级栈：
/// - 同层连续有序项递增；
/// - 进入子层不影响父层编号，返回父层后继续；
/// - 类型切换（有序↔无序）或遇到非列表块时重新开始；
/// - 每层首项使用 `ListItem.number`（保留原始起始编号，如 `0.`）。
pub fn list_item_numbers(blocks: &[Block]) -> Vec<Option<u64>> {
    let mut numbers = vec![None; blocks.len()];
    let mut levels: Vec<ListNumberLevel> = Vec::new();
    let mut in_list = false;
    for (index, block) in blocks.iter().enumerate() {
        let BlockKind::ListItem {
            ordered,
            indent,
            number,
            ..
        } = &block.kind
        else {
            in_list = false;
            levels.clear();
            continue;
        };
        if !in_list {
            levels.clear();
            in_list = true;
        }
        let depth = usize::from(*indent);
        if levels.len() > depth + 1 {
            levels.truncate(depth + 1);
        }
        while levels.len() <= depth {
            levels.push(ListNumberLevel {
                ordered: false,
                next: 1,
                active: false,
            });
        }
        let level = &mut levels[depth];
        if !level.active || level.ordered != *ordered {
            level.active = true;
            level.ordered = *ordered;
            level.next = *number;
        }
        if *ordered {
            numbers[index] = Some(level.next);
            level.next = level.next.saturating_add(1);
        }
    }
    numbers
}
