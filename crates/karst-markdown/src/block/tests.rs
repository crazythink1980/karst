use super::*;
use crate::options::ParseOptions;
use karst_core::BlockKind;

#[test]
fn parse_fragment_with_default_options_parses_tables() {
    let blocks = parse_fragment("| a | b |\n|---|---|\n| 1 | 2 |\n");
    assert!(
        blocks
            .iter()
            .any(|block| matches!(block.kind, BlockKind::Table))
    );
}

#[test]
fn parse_fragment_with_options_can_disable_tables() {
    let options = ParseOptions {
        tables: false,
        ..ParseOptions::default()
    };
    let blocks = parse_fragment_with("| a | b |\n|---|---|\n| 1 | 2 |\n", &options);
    assert!(
        blocks
            .iter()
            .all(|block| !matches!(block.kind, BlockKind::Table))
    );
}

#[test]
fn parses_task_list_items_with_checked_state() {
    let blocks = parse_fragment("- [ ] todo\n- [x] done\n- normal\n");
    assert_eq!(blocks.len(), 3, "blocks={blocks:?}");
    assert_eq!(
        blocks[0].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(false),
        }
    );
    assert_eq!(blocks[0].text, "todo");
    assert_eq!(
        blocks[1].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(true),
        }
    );
    assert_eq!(blocks[1].text, "done");
    assert_eq!(
        blocks[2].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        }
    );
    assert_eq!(blocks[2].text, "normal");
}

#[test]
fn task_list_can_be_disabled_by_options() {
    let options = ParseOptions {
        task_lists: false,
        ..ParseOptions::default()
    };
    let blocks = parse_fragment_with("- [ ] todo\n", &options);
    assert_eq!(
        blocks[0].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        }
    );
    assert_eq!(blocks[0].text, "[ ] todo");
}

#[test]
fn ordered_task_marker_is_normalized_to_unordered_task_item() {
    let blocks = parse_fragment("1. [x] done\n");
    assert_eq!(
        blocks[0].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(true),
        }
    );
    assert_eq!(blocks[0].text, "done");
}

#[test]
fn parses_callout_quotes_with_types_and_content() {
    let blocks = parse_fragment("> [!NOTE]\n> first line\n> second line\n");
    assert_eq!(blocks.len(), 1);
    assert_eq!(
        blocks[0].kind,
        BlockKind::Quote {
            callout: Some(karst_core::CalloutKind::Note)
        }
    );
    assert_eq!(blocks[0].text, "first line\nsecond line");

    let blocks = parse_fragment("> [!CAUTION]\n> careful\n");
    assert_eq!(
        blocks[0].kind,
        BlockKind::Quote {
            callout: Some(karst_core::CalloutKind::Caution)
        }
    );
    assert_eq!(blocks[0].text, "careful");
}

#[test]
fn unknown_callout_tag_falls_back_to_plain_quote() {
    let blocks = parse_fragment("> [!FOO]\n> text\n");
    assert_eq!(blocks[0].kind, BlockKind::Quote { callout: None });
    assert_eq!(blocks[0].text, "[!FOO]\ntext");
}

#[test]
fn callouts_can_be_disabled_by_options() {
    let options = ParseOptions {
        callouts: false,
        ..ParseOptions::default()
    };
    let blocks = parse_fragment_with("> [!NOTE]\n> text\n", &options);
    assert_eq!(blocks[0].kind, BlockKind::Quote { callout: None });
    assert_eq!(blocks[0].text, "[!NOTE]\ntext");
}

#[test]
fn standalone_image_parses_as_image_block() {
    let blocks = parse_fragment("![替代文本](attachments/abc.png)\n");
    assert_eq!(blocks.len(), 1);
    assert_eq!(
        blocks[0].kind,
        BlockKind::Image {
            url: "attachments/abc.png".to_owned(),
            alt: "替代文本".to_owned(),
        }
    );
    assert_eq!(blocks[0].text, "![替代文本](attachments/abc.png)");
}

#[test]
fn image_mixed_with_text_stays_paragraph() {
    let blocks = parse_fragment("见 ![图](attachments/a.png) 说明\n");
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
}

#[test]
fn remote_image_parses_as_image_block_without_network() {
    let blocks = parse_fragment("![远程](https://example.com/a.png)\n");
    assert_eq!(
        blocks[0].kind,
        BlockKind::Image {
            url: "https://example.com/a.png".to_owned(),
            alt: "远程".to_owned(),
        }
    );
}
