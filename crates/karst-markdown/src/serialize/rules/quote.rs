//! Quote 序列化规则。

use karst_core::Block;

pub(crate) fn markdown(block: &Block) -> String {
    block
        .text
        .split('\n')
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}
