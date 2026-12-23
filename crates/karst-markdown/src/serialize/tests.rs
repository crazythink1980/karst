use super::*;
use karst_core::{Block, BlockId, BlockKind};

fn block(kind: BlockKind, text: &str) -> Block {
    Block {
        id: BlockId(0),
        kind,
        text: text.to_owned(),
    }
}

#[test]
fn serialize_rules_cover_all_block_kinds() {
    let blocks = vec![
        block(BlockKind::Paragraph, "para"),
        block(BlockKind::Heading(2), "title"),
        block(
            BlockKind::ListItem {
                ordered: true,
                indent: 1,
                number: 3,
            },
            "item",
        ),
        block(
            BlockKind::CodeBlock {
                lang: Some("rs".to_owned()),
            },
            "fn main() {}",
        ),
        block(BlockKind::Quote, "quoted"),
        block(BlockKind::Divider, ""),
        block(BlockKind::Table, "| a |\n|---|\n| 1 |"),
    ];
    let out = serialize_body(&blocks);
    assert!(out.contains("para"));
    assert!(out.contains("## title"));
    assert!(out.contains("  3. item"));
    assert!(out.contains("```rs\nfn main() {}\n```"));
    assert!(out.contains("> quoted"));
    assert!(out.contains("---"));
    assert!(out.contains("| a |"));
}
