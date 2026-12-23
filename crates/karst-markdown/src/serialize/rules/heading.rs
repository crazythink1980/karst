//! Heading 序列化规则。

use karst_core::Block;

pub(crate) fn markdown(block: &Block, level: u8) -> String {
    let n = usize::from(level.clamp(1, 6));
    format!("{} {}", "#".repeat(n), block.text)
}
