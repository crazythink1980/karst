use super::*;
use karst_core::{Block, BlockId, BlockKind, Command, CommandHandler, Document, Frontmatter};

fn para(id: u64, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
    }
}

#[test]
fn alloc_block_id_preallocates_and_split_uses_next() {
    let doc = Document {
        meta: Frontmatter::default(),
        blocks: vec![para(1, "abcd")],
    };
    let mut h = DocHandler::new(doc, BlockIdAllocator::new(100));
    // 预分配一个 ID（如 Divider 自动段落用），它只是被消耗掉
    let pre = h.alloc_block_id();
    assert_eq!(pre, BlockId(100));
    // 后续 SplitBlock 使用下一个 ID
    h.apply(&Command::SplitBlock {
        at: karst_core::Cursor {
            block: BlockId(1),
            offset: 2,
        },
    })
    .unwrap();
    let ids: Vec<u64> = h.document().blocks.iter().map(|b| b.id.0).collect();
    assert_eq!(ids, vec![1, 101]);
}
