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

#[test]
fn footnote_definition_and_reference_parse() {
    let blocks = parse_fragment("正文[^1]\n\n[^1]: 注释内容\n");
    assert_eq!(blocks.len(), 2, "blocks={blocks:?}");
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(blocks[0].text, "正文[^1]");
    assert_eq!(
        blocks[1].kind,
        BlockKind::FootnoteDef {
            label: "1".to_owned()
        }
    );
    assert_eq!(blocks[1].text, "注释内容");
}

#[test]
fn footnotes_can_be_disabled_by_options() {
    let options = ParseOptions {
        footnotes: false,
        ..ParseOptions::default()
    };
    let blocks = parse_fragment_with("正文[^1]\n\n[^1]: 注释\n", &options);
    assert!(
        blocks
            .iter()
            .all(|block| !matches!(block.kind, BlockKind::FootnoteDef { .. }))
    );
    assert!(blocks.iter().any(|block| block.text.contains("[^1]")));
}

#[test]
fn reference_link_definition_is_preserved_as_paragraph() {
    let blocks = parse_fragment("[text][ref]\n\n[ref]: https://example.com\n");
    assert_eq!(blocks.len(), 2, "blocks={blocks:?}");
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(blocks[0].text, "[text][ref]");
    assert_eq!(blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(blocks[1].text, "[ref]: https://example.com");
}

#[test]
fn display_math_parses_as_math_block() {
    let blocks = parse_fragment("$$\nx^2 + y^2\n$$\n");
    assert_eq!(blocks.len(), 1, "blocks={blocks:?}");
    assert_eq!(blocks[0].kind, BlockKind::MathBlock);
    assert!(
        blocks[0].text.contains("x^2 + y^2"),
        "text={:?}",
        blocks[0].text
    );

    let blocks = parse_fragment("inline $x$ in paragraph\n");
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);

    let options = ParseOptions {
        math: false,
        ..ParseOptions::default()
    };
    let blocks = parse_fragment_with("$$\nx\n$$\n", &options);
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
}

#[test]
fn performance_guidelines_markdown_starts_with_heading_not_code() {
    let doc = include_str!("../../../../docs/PERFORMANCE-GUIDELINES.md");
    let blocks = parse_fragment(doc);
    assert!(
        matches!(blocks[0].kind, BlockKind::Heading(1)),
        "规约文档首块应为 H1，而不是代码块: {:?}",
        blocks[0]
    );
    assert_eq!(blocks[0].text, "内存、CPU 与空闲开销工程规约");
    assert!(
        !blocks
            .iter()
            .any(|block| matches!(&block.kind, BlockKind::CodeBlock { lang } if lang.as_deref() == Some("language"))),
        "文档中不应出现 language 代码块"
    );
}

#[test]
fn paragraph_with_standalone_image_line_splits_into_image_block() {
    let blocks = parse_fragment("[链接](https://example.com)\n![图表](attachments/a.png)\n");
    assert_eq!(blocks.len(), 2, "blocks={blocks:?}");
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(blocks[0].text, "[链接](https://example.com)");
    assert_eq!(
        blocks[1].kind,
        BlockKind::Image {
            url: "attachments/a.png".to_owned(),
            alt: "图表".to_owned(),
        }
    );
    assert_eq!(blocks[1].text, "![图表](attachments/a.png)");
}

#[test]
fn paragraph_with_multiple_standalone_image_lines_splits_all() {
    let blocks = parse_fragment("说明\n![一](attachments/a.png)\n![二](attachments/b.png)\n尾注\n");
    assert_eq!(blocks.len(), 4, "blocks={blocks:?}");
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(
        blocks[1].kind,
        BlockKind::Image {
            url: "attachments/a.png".to_owned(),
            alt: "一".to_owned()
        }
    );
    assert_eq!(
        blocks[2].kind,
        BlockKind::Image {
            url: "attachments/b.png".to_owned(),
            alt: "二".to_owned()
        }
    );
    assert_eq!(blocks[3].kind, BlockKind::Paragraph);
    assert_eq!(blocks[3].text, "尾注");
}

#[test]
fn html_br_separated_image_and_figure_parse_as_image_blocks() {
    let md = crate::html_to_markdown(
        r#"<p><a href="https://example.com">参考</a><br><img src="attachments/a.png" alt="图表"></p>"#,
    );
    let blocks = parse_fragment(&md);
    assert_eq!(blocks.len(), 2, "md={md:?} blocks={blocks:?}");
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(
        blocks[1].kind,
        BlockKind::Image {
            url: "attachments/a.png".to_owned(),
            alt: "图表".to_owned()
        }
    );

    let md = crate::html_to_markdown(
        r#"<figure><img src="attachments/b.png" alt="图"><figcaption>说明文字</figcaption></figure>"#,
    );
    let blocks = parse_fragment(&md);
    assert_eq!(blocks.len(), 2, "md={md:?} blocks={blocks:?}");
    assert_eq!(
        blocks[0].kind,
        BlockKind::Image {
            url: "attachments/b.png".to_owned(),
            alt: "图".to_owned()
        }
    );
    assert_eq!(blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(blocks[1].text, "说明文字");
}

#[test]
fn linked_standalone_image_parses_as_image_block_and_preserves_source() {
    let source = "[![图](attachments/a.png)](https://example.com/full.png)";
    let blocks = parse_fragment(&format!("{source}\n"));
    assert_eq!(blocks.len(), 1, "blocks={blocks:?}");
    assert_eq!(
        blocks[0].kind,
        BlockKind::Image {
            url: "attachments/a.png".to_owned(),
            alt: "图".to_owned(),
        }
    );
    assert_eq!(blocks[0].text, source);
}
