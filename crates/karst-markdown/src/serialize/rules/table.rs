//! Table 序列化规则：保留原始 Markdown 表格源码。

use karst_core::Block;

pub(crate) fn markdown(block: &Block) -> String {
    block.text.clone()
}
