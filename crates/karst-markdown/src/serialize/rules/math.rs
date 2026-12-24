//! 数学公式块序列化规则（M5 仅保留源码）。

use karst_core::Block;

pub(crate) fn markdown(block: &Block) -> String {
    if block.text.trim().is_empty() {
        "$$".to_owned()
    } else {
        block.text.clone()
    }
}
