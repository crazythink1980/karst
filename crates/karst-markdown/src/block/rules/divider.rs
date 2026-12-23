//! Divider 规则。

use karst_core::{Block, BlockId, BlockKind};

pub(crate) fn divider_block() -> Block {
    Block {
        id: BlockId(0),
        kind: BlockKind::Divider,
        text: String::new(),
    }
}
