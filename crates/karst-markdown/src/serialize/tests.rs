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
                checked: None,
            },
            "item",
        ),
        block(
            BlockKind::CodeBlock {
                lang: Some("rs".to_owned()),
            },
            "fn main() {}",
        ),
        block(BlockKind::Quote { callout: None }, "quoted"),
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

#[test]
fn serializes_task_list_and_callout_markers() {
    let blocks = vec![
        block(
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: Some(false),
            },
            "todo",
        ),
        block(
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: Some(true),
            },
            "done",
        ),
        block(
            BlockKind::Quote {
                callout: Some(karst_core::CalloutKind::Warning),
            },
            "line1\nline2",
        ),
    ];
    let out = serialize_body(&blocks);
    assert!(out.contains("- [ ] todo"));
    assert!(out.contains("- [x] done"));
    assert!(out.contains("> [!WARNING]\n> line1\n> line2"), "out={out}");
}

#[test]
fn nested_list_indentation_uses_parent_marker_width() {
    let blocks = vec![
        block(
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 1,
                checked: None,
            },
            "one",
        ),
        block(
            BlockKind::ListItem {
                ordered: true,
                indent: 1,
                number: 1,
                checked: None,
            },
            "child",
        ),
        block(
            BlockKind::ListItem {
                ordered: true,
                indent: 2,
                number: 1,
                checked: None,
            },
            "deep",
        ),
        block(
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 2,
                checked: None,
            },
            "two",
        ),
    ];
    let out = serialize_body(&blocks);
    assert!(
        out.contains("1. one\n   1. child\n      1. deep\n2. two"),
        "out=\n{out}"
    );
}
