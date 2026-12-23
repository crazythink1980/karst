//! Paragraph 序列化规则。

use karst_core::Block;

use crate::block::EMPTY_PARAGRAPH_MARKER;

pub(crate) fn markdown(block: &Block) -> String {
    // 空段落用占位注释行，否则空白行在解析时会被丢弃（按 Enter 产生的空行无法往返）
    if block.text.is_empty() {
        EMPTY_PARAGRAPH_MARKER.to_owned()
    } else {
        block.text.clone()
    }
}
