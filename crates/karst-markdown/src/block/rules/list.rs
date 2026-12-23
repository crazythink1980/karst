//! ListItem 编号/缩进规则。

use crate::block::state::{ItemAcc, ListState, TextAcc};

/// 返回 `(ordered, number, indent)`。
pub(crate) fn next_item(list_stack: &mut [ListState]) -> (bool, u64, u8) {
    let (ordered, number) = match list_stack.last_mut() {
        Some(state) if state.ordered => {
            let number = state.next_number;
            state.next_number = number.saturating_add(1);
            (true, number)
        }
        Some(_) => (false, 0),
        None => (false, 0),
    };
    let indent = list_stack.len().saturating_sub(1).min(usize::from(u8::MAX)) as u8;
    (ordered, number, indent)
}

pub(crate) fn new_item_acc(block_index: usize) -> ItemAcc {
    ItemAcc {
        block_index,
        acc: TextAcc::new(),
    }
}
