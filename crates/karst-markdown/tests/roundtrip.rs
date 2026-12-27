use karst_core::serde_json;
use karst_core::serde_json::json;
use karst_core::{Block, BlockId, BlockKind, Frontmatter, KarstError, NoteId, parse_rfc3339_utc};
use karst_markdown::{
    EMPTY_PARAGRAPH_MARKER, list_item_numbers, parse_markdown as parse,
    serialize_markdown as serialize,
};

/// 合法的 frontmatter 头部（用于直接测 parse）。id 为 32 位小写 hex。
const FM_HEAD: &str = "---\n\
id: 9f2c7a1b4e8d4f60a3c5b7d9e1f20304\n\
title: 示例笔记\n\
created: 2026-12-19T14:30:00Z\n\
updated: 2026-12-19T14:30:00Z\n\
tags: [rust]\n\
---\n\n";

fn id() -> NoteId {
    NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap()
}

fn sample_fm() -> Frontmatter {
    let mut extra = serde_json::Map::new();
    extra.insert("aliases".to_owned(), json!(["a", "b"]));
    Frontmatter {
        id: id(),
        title: "示例笔记".to_owned(),
        created: parse_rfc3339_utc("2026-12-19T14:30:00Z").unwrap(),
        updated: parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap(),
        tags: vec!["rust".to_owned(), "设计".to_owned()],
        source_url: Some("https://example.com/a".to_owned()),
        extra,
    }
}

fn b(kind: BlockKind, text: &str) -> Block {
    Block {
        id: BlockId(0),
        kind,
        text: text.to_owned(),
    }
}

fn para(text: &str) -> Block {
    b(BlockKind::Paragraph, text)
}

/// 直接解析正文（自动加上合法 frontmatter 头）
fn parse_body_with_head(body: &str) -> Vec<Block> {
    let md = format!("{FM_HEAD}{body}");
    parse(&md).expect("解析应成功").blocks
}

fn pairs(blocks: &[Block]) -> Vec<(BlockKind, String)> {
    blocks
        .iter()
        .map(|b| (b.kind.clone(), b.text.clone()))
        .collect()
}

/// 序列化再解析后，块列表应保持（kind, text）一致
fn assert_roundtrip(fm: &Frontmatter, blocks: &[Block]) {
    let md = serialize(fm, blocks).expect("序列化应成功");
    let parsed = parse(&md).expect("解析应成功");
    assert_eq!(parsed.frontmatter, *fm, "frontmatter 往返不一致");
    assert_eq!(
        pairs(&parsed.blocks),
        pairs(blocks),
        "块往返不一致；md=\n{md}"
    );
}

#[test]
fn roundtrip_all_block_kinds() {
    let fm = sample_fm();
    let blocks = vec![
        b(BlockKind::Heading(1), "标题 Title"),
        para("hello **world** and `code` 中文 🙂"),
        b(
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            "first",
        ),
        b(
            BlockKind::ListItem {
                ordered: false,
                indent: 1,
                number: 0,
                checked: None,
            },
            "nested",
        ),
        b(
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 1,
                checked: None,
            },
            "one",
        ),
        b(
            BlockKind::CodeBlock {
                lang: Some("rust".to_owned()),
            },
            "fn main() {\n    println!(\"hi\");\n}",
        ),
        b(BlockKind::CodeBlock { lang: None }, "plain\ncode"),
        b(
            BlockKind::Quote { callout: None },
            "引用第一行\n引用第二行\n\n引用第三段",
        ),
        b(BlockKind::Table, "| a | b |\n|---|---|\n| 1 | 2 |"),
        b(BlockKind::Divider, ""),
        para("最后一段"),
    ];
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn each_heading_level_roundtrips() {
    for level in 1..=6u8 {
        let fm = sample_fm();
        let blocks = vec![b(BlockKind::Heading(level), "T")];
        assert_roundtrip(&fm, &blocks);
    }
}

#[test]
fn hard_and_soft_breaks_roundtrip_in_paragraph() {
    let fm = sample_fm();
    for text in ["a  \nb", "a\nb"] {
        let blocks = vec![b(BlockKind::Paragraph, text)];
        assert_roundtrip(&fm, &blocks);
    }
}

#[test]
fn heading_inline_markers_are_kept_as_source() {
    let blocks = parse_body_with_head("# **bold** and `x`\n");
    assert_eq!(
        pairs(&blocks),
        vec![(BlockKind::Heading(1), "**bold** and `x`".to_owned())]
    );
}

#[test]
fn paragraph_inline_markers_are_kept_as_source() {
    let blocks = parse_body_with_head("a `code` b **strong** [link](http://x)\n");
    assert_eq!(
        pairs(&blocks),
        vec![(
            BlockKind::Paragraph,
            "a `code` b **strong** [link](http://x)".to_owned()
        )]
    );
}

#[test]
fn paragraph_soft_and_hard_breaks_are_preserved() {
    let blocks = parse_body_with_head("line one\nline two\n");
    assert_eq!(
        pairs(&blocks),
        vec![(BlockKind::Paragraph, "line one\nline two".to_owned())]
    );

    // 硬换行（行尾两空格）保留为 `"  \n"`，渲染为换行
    let blocks = parse_body_with_head("a  \nb\n");
    assert_eq!(
        pairs(&blocks),
        vec![(BlockKind::Paragraph, "a  \nb".to_owned())]
    );

    // "__" 型等强调文本保留源码
    let blocks = parse_body_with_head("**粗体** 与 `code` 与 __下划线__\n");
    assert_eq!(
        pairs(&blocks),
        vec![(
            BlockKind::Paragraph,
            "**粗体** 与 `code` 与 __下划线__".to_owned()
        )]
    );
}

#[test]
fn list_unordered_ordered_and_nesting_to_indent() {
    let blocks = parse_body_with_head("- a\n- b\n  - c\n\n1. x\n2. y\n");
    let expected = vec![
        (
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            "a".to_owned(),
        ),
        (
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            "b".to_owned(),
        ),
        (
            BlockKind::ListItem {
                ordered: false,
                indent: 1,
                number: 0,
                checked: None,
            },
            "c".to_owned(),
        ),
        (
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 1,
                checked: None,
            },
            "x".to_owned(),
        ),
        (
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 2,
                checked: None,
            },
            "y".to_owned(),
        ),
    ];
    assert_eq!(pairs(&blocks), expected);
}

#[test]
fn list_item_nested_code_and_quote_are_collapsed_to_one_line() {
    let blocks = parse_body_with_head(
        "0. env\n   ```sh\n   uname -a\n   fcitx5 --version\n   ```\n\n- item\n  > q1\n  > q2\n",
    );
    assert!(!blocks.is_empty());
    for block in &blocks {
        if matches!(block.kind, BlockKind::ListItem { .. }) {
            assert!(
                !block.text.contains('\n'),
                "ListItem text 不得含换行：{:?}",
                block.text
            );
        }
    }
    assert!(
        blocks
            .iter()
            .any(|b| b.text == "env uname -a fcitx5 --version")
    );
    assert!(blocks.iter().any(|b| b.text == "item q1 q2"));
}

#[test]
fn ordered_list_numbers_preserve_start_and_nesting() {
    let blocks = parse_body_with_head(
        "5. a\n6. b\n\npara\n\n1. outer\n   1. inner\n   2. inner2\n2. outer2\n",
    );
    assert_eq!(
        list_item_numbers(&blocks),
        vec![Some(5), Some(6), None, Some(1), Some(1), Some(2), Some(2)]
    );
    let md = serialize(&sample_fm(), &blocks).expect("序列化应成功");
    assert!(md.contains("5. a"), "md=\n{md}");
    assert!(md.contains("6. b"), "md=\n{md}");
    assert!(md.contains("1. outer"), "md=\n{md}");
    assert!(md.contains("1. inner"), "md=\n{md}");
    assert!(md.contains("2. inner2"), "md=\n{md}");
    assert!(md.contains("2. outer2"), "md=\n{md}");
}

#[test]
fn list_item_keeps_inline_markers_and_supports_loose_lists() {
    let blocks = parse_body_with_head("1. **b** and [l](http://x)\n\n2. second\n");
    assert_eq!(
        pairs(&blocks),
        vec![
            (
                BlockKind::ListItem {
                    ordered: true,
                    indent: 0,
                    number: 1,
                    checked: None,
                },
                "**b** and [l](http://x)".to_owned()
            ),
            (
                BlockKind::ListItem {
                    ordered: true,
                    indent: 0,
                    number: 2,
                    checked: None,
                },
                "second".to_owned()
            ),
        ]
    );
}

#[test]
fn fenced_code_block_lang_and_multiline_content() {
    let blocks = parse_body_with_head("```rust\nfn a() {}\nfn b() {}\n```\n");
    assert_eq!(
        pairs(&blocks),
        vec![(
            BlockKind::CodeBlock {
                lang: Some("rust".to_owned())
            },
            "fn a() {}\nfn b() {}".to_owned()
        )]
    );
}

#[test]
fn code_block_content_is_source_slice_without_trailing_newline() {
    let blocks = parse_body_with_head("```\n**not bold** `x`\n```\n");
    assert_eq!(
        pairs(&blocks),
        vec![(
            BlockKind::CodeBlock { lang: None },
            "**not bold** `x`".to_owned()
        )]
    );
}

#[test]
fn empty_code_block_parses_to_empty_text() {
    let blocks = parse_body_with_head("```\n```\n");
    assert_eq!(
        pairs(&blocks),
        vec![(BlockKind::CodeBlock { lang: None }, String::new())]
    );
    // 空代码块往返不产生多余换行
    let fm = sample_fm();
    assert_roundtrip(&fm, &[b(BlockKind::CodeBlock { lang: None }, "")]);
    assert_roundtrip(
        &fm,
        &[b(
            BlockKind::CodeBlock {
                lang: Some("rs".to_owned()),
            },
            "",
        )],
    );
}

#[test]
fn code_block_text_preserves_internal_trailing_newline() {
    // 文本以 \n 结尾（内部空行的末尾）；序列化/解析往返保留
    let fm = sample_fm();
    let blocks = vec![b(BlockKind::CodeBlock { lang: None }, "a\n")];
    let md = serialize(&fm, &blocks).unwrap();
    let parsed = parse(&md).unwrap();
    assert_eq!(pairs(&parsed.blocks), pairs(&blocks));
}

#[test]
fn indented_code_block_is_parsed_as_code_block_and_rewritten_fenced() {
    let blocks = parse_body_with_head("    code line1\n    code line2\n");
    assert_eq!(
        pairs(&blocks),
        vec![(
            BlockKind::CodeBlock { lang: None },
            "code line1\ncode line2".to_owned()
        )]
    );
    let fm = sample_fm();
    let md = serialize(&fm, &blocks).unwrap();
    assert!(
        md.contains("```\ncode line1\ncode line2\n```\n"),
        "md=\n{md}"
    );
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn quote_multiline_strips_prefixes_and_keeps_blank_line() {
    let blocks = parse_body_with_head("> line one\n> line two\n>\n> after blank\n");
    assert_eq!(
        pairs(&blocks),
        vec![(
            BlockKind::Quote { callout: None },
            "line one\nline two\n\nafter blank".to_owned()
        )]
    );
    let fm = sample_fm();
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn quote_inline_markers_preserved() {
    let blocks = parse_body_with_head("> **bold** quote\n");
    assert_eq!(
        pairs(&blocks),
        vec![(
            BlockKind::Quote { callout: None },
            "**bold** quote".to_owned()
        )]
    );
}

#[test]
fn empty_quote_roundtrips() {
    let fm = sample_fm();
    assert_roundtrip(&fm, &[b(BlockKind::Quote { callout: None }, "")]);
}

#[test]
fn rule_parses_as_divider_and_roundtrips() {
    let blocks = parse_body_with_head("---\n\n");
    assert_eq!(pairs(&blocks), vec![(BlockKind::Divider, String::new())]);
    let fm = sample_fm();
    let blocks = vec![para("a"), b(BlockKind::Divider, ""), para("b")];
    let md = serialize(&fm, &blocks).unwrap();
    assert!(md.ends_with("a\n\n---\n\nb\n"), "md=\n{md}");
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn html_block_degrades_to_paragraph() {
    let blocks = parse_body_with_head("<div>\nhi\n</div>\n");
    assert_eq!(
        pairs(&blocks),
        vec![(BlockKind::Paragraph, "<div> hi </div>".to_owned())]
    );
}

#[test]
fn setext_heading_parses_as_heading() {
    let blocks = parse_body_with_head("Title\n=====\n");
    assert_eq!(
        pairs(&blocks),
        vec![(BlockKind::Heading(1), "Title".to_owned())]
    );
}

#[test]
fn heading_followed_by_ordered_and_unordered_lists_parses_all_blocks() {
    let blocks = parse_body_with_head("# H\n- a\n- b\n\n## 1. H2\n1. x\n2. y\n");
    assert_eq!(
        pairs(&blocks),
        vec![
            (BlockKind::Heading(1), "H".to_owned()),
            (
                BlockKind::ListItem {
                    ordered: false,
                    indent: 0,
                    number: 0,
                    checked: None,
                },
                "a".to_owned(),
            ),
            (
                BlockKind::ListItem {
                    ordered: false,
                    indent: 0,
                    number: 0,
                    checked: None,
                },
                "b".to_owned(),
            ),
            (BlockKind::Heading(2), "1. H2".to_owned()),
            (
                BlockKind::ListItem {
                    ordered: true,
                    indent: 0,
                    number: 1,
                    checked: None,
                },
                "x".to_owned(),
            ),
            (
                BlockKind::ListItem {
                    ordered: true,
                    indent: 0,
                    number: 2,
                    checked: None,
                },
                "y".to_owned(),
            ),
        ]
    );
}

#[test]
fn table_variants_are_parsed_as_table() {
    let cases = [
        "a | b\n--- | ---\n1 | 2\n",
        "intro\n| a | b |\n|---|---|\n| 1 | 2 |\n",
        "| a | b |\n|:---|:---:|\n| 1 | 2 |\n",
        "  | a | b |\n  |---|---|\n  | 1 | 2 |\n",
    ];
    for case in cases {
        let blocks = parse_body_with_head(case);
        let kinds: Vec<&BlockKind> = blocks.iter().map(|b| &b.kind).collect();
        assert!(
            kinds.contains(&&BlockKind::Table),
            "case={case:?} kinds={kinds:?}"
        );
    }
}

#[test]
fn table_syntax_is_preserved_as_raw_table_block() {
    let blocks = parse_body_with_head("| a | b |\n|---|---|\n| 1 | 2 |\n");
    assert_eq!(
        pairs(&blocks),
        vec![(
            BlockKind::Table,
            "| a | b |\n|---|---|\n| 1 | 2 |".to_owned()
        )]
    );
    assert_roundtrip(&sample_fm(), &blocks);
}

#[test]
fn empty_body_yields_single_empty_paragraph() {
    let parsed = parse(FM_HEAD).expect("解析应成功");
    assert_eq!(
        pairs(&parsed.blocks),
        vec![(BlockKind::Paragraph, String::new())]
    );

    // serialize 空块列表也给出等价结果（parse 回来是一个空 Paragraph）
    let fm = sample_fm();
    let md = serialize(&fm, &[]).unwrap();
    let back = parse(&md).expect("解析应成功");
    assert_eq!(
        pairs(&back.blocks),
        vec![(BlockKind::Paragraph, String::new())]
    );
}

#[test]
fn parsed_blocks_use_placeholder_block_id() {
    let blocks = parse_body_with_head("# T\n\npara\n\n- a\n");
    assert!(!blocks.is_empty());
    assert!(blocks.iter().all(|b| b.id == BlockId(0)));
}

#[test]
fn missing_frontmatter_is_error() {
    assert!(matches!(
        parse("# hi\n"),
        Err(KarstError::Frontmatter { .. })
    ));
    assert!(matches!(parse(""), Err(KarstError::Frontmatter { .. })));
    assert!(matches!(
        parse("--- x\n"),
        Err(KarstError::Frontmatter { .. })
    ));
}

#[test]
fn unterminated_frontmatter_is_error() {
    let md = "---\nid: 9f2c7a1b4e8d4f60a3c5b7d9e1f20304\ntitle: x\n";
    assert!(matches!(parse(md), Err(KarstError::Frontmatter { .. })));
}

#[test]
fn invalid_yaml_in_frontmatter_is_error() {
    let md = "---\ntitle: [unclosed\n---\n\nx\n";
    assert!(matches!(parse(md), Err(KarstError::Frontmatter { .. })));
}

#[test]
fn serialize_layout_is_canonical() {
    let fm = sample_fm();
    let blocks = vec![para("a"), b(BlockKind::Divider, ""), para("b")];
    let md = serialize(&fm, &blocks).unwrap();
    assert!(md.starts_with("---\n"));
    assert!(md.contains("\n---\n\n"));
    assert!(md.ends_with("a\n\n---\n\nb\n"), "md=\n{md}");
}

#[test]
fn crlf_frontmatter_is_accepted() {
    let md = "---\r\nid: 9f2c7a1b4e8d4f60a3c5b7d9e1f20304\r\ntitle: t\r\ncreated: 2026-12-19T14:30:00Z\r\nupdated: 2026-12-19T14:30:00Z\r\n---\r\n\r\nhello\r\n";
    let parsed = parse(md).expect("CRLF frontmatter 应可解析");
    assert_eq!(parsed.frontmatter.title, "t");
    assert_eq!(
        pairs(&parsed.blocks),
        vec![(BlockKind::Paragraph, "hello".to_owned())]
    );
}

#[test]
fn chinese_and_emoji_content_preserved_across_roundtrip() {
    let fm = sample_fm();
    let blocks = vec![
        para("中文段落 🙂 with émoji"),
        b(BlockKind::Heading(2), "第二章：中文与🙂"),
        b(BlockKind::Quote { callout: None }, "引用：你好\n世界"),
    ];
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn frontmatter_extra_fields_survive_roundtrip() {
    let fm = sample_fm();
    let blocks = vec![para("x")];
    let md = serialize(&fm, &blocks).unwrap();
    let parsed = parse(&md).unwrap();
    assert_eq!(
        parsed.frontmatter.extra.get("aliases"),
        Some(&json!(["a", "b"]))
    );
    assert_eq!(parsed.frontmatter, fm);
}

#[test]
fn empty_paragraphs_roundtrip_via_marker() {
    let fm = sample_fm();
    let blocks = vec![para("a"), para(""), para(""), para("b")];
    let md = serialize(&fm, &blocks).expect("序列化应成功");
    assert_eq!(md.matches(EMPTY_PARAGRAPH_MARKER).count(), 2);
    let parsed = parse(&md).expect("解析应成功");
    assert_eq!(pairs(&parsed.blocks), pairs(&blocks));
}

#[test]
fn single_empty_paragraph_roundtrips_via_marker() {
    let fm = sample_fm();
    let blocks = vec![para("")];
    let md = serialize(&fm, &blocks).unwrap();
    assert!(md.contains(EMPTY_PARAGRAPH_MARKER));
    let parsed = parse(&md).unwrap();
    assert_eq!(
        pairs(&parsed.blocks),
        vec![(BlockKind::Paragraph, String::new())]
    );
}

#[test]
fn consecutive_marker_lines_parse_as_empty_paragraphs() {
    let blocks = parse_body_with_head("<!-- karst:empty -->\n\n<!-- karst:empty -->\n");
    assert_eq!(
        pairs(&blocks),
        vec![
            (BlockKind::Paragraph, String::new()),
            (BlockKind::Paragraph, String::new()),
        ]
    );
}

#[test]
fn ordinary_html_comment_still_degrades_to_paragraph_text() {
    let blocks = parse_body_with_head("<!-- hello -->\n");
    assert_eq!(
        pairs(&blocks),
        vec![(BlockKind::Paragraph, "<!-- hello -->".to_owned())]
    );
}

#[test]
fn empty_paragraph_between_texts_survives_markdown_and_mixed_blocks() {
    let fm = sample_fm();
    let blocks = vec![
        b(BlockKind::Heading(1), "T"),
        para("first"),
        para(""),
        b(BlockKind::Quote { callout: None }, "q"),
        para(""),
        para("last"),
    ];
    let md = serialize(&fm, &blocks).unwrap();
    let parsed = parse(&md).unwrap();
    assert_eq!(pairs(&parsed.blocks), pairs(&blocks));
}

#[test]
fn task_list_and_callout_roundtrip() {
    let fm = sample_fm();
    let blocks =
        parse_body_with_head("- [ ] todo\n- [x] done\n\n> [!WARNING]\n> careful\n> second line\n");
    assert_eq!(
        blocks[0].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(false),
        }
    );
    assert_eq!(
        blocks[1].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(true),
        }
    );
    assert_eq!(
        blocks[2].kind,
        BlockKind::Quote {
            callout: Some(karst_core::CalloutKind::Warning)
        }
    );
    assert_eq!(blocks[2].text, "careful\nsecond line");
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn image_block_roundtrip() {
    let fm = sample_fm();
    let blocks = parse_body_with_head(
        "![图](attachments/abc.png)\n\n见 ![小图](attachments/def.png) 说明\n",
    );
    assert_eq!(
        blocks[0].kind,
        BlockKind::Image {
            url: "attachments/abc.png".to_owned(),
            alt: "图".to_owned(),
        }
    );
    assert_eq!(blocks[1].kind, BlockKind::Paragraph);
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn footnote_definition_roundtrip() {
    let fm = sample_fm();
    let blocks = parse_body_with_head("正文[^1]\n\n[^1]: 注释内容\n");
    assert_eq!(
        blocks[1].kind,
        BlockKind::FootnoteDef {
            label: "1".to_owned()
        }
    );
    assert_eq!(blocks[1].text, "注释内容");
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn footnote_multiline_definition_roundtrip() {
    let fm = sample_fm();
    let blocks = [b(
        BlockKind::FootnoteDef {
            label: "a".to_owned(),
        },
        "line one\nline two",
    )];
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn reference_link_definition_roundtrip() {
    let fm = sample_fm();
    let blocks = parse_body_with_head("[text][ref]\n\n[ref]: https://example.com\n");
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[1].text, "[ref]: https://example.com");
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn math_block_roundtrip() {
    let fm = sample_fm();
    let blocks = parse_body_with_head("$$\nx^2 + y^2\n$$\n");
    assert_eq!(blocks[0].kind, BlockKind::MathBlock);
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn ordered_nested_lists_roundtrip_indent() {
    let fm = sample_fm();
    let blocks = vec![
        b(
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 1,
                checked: None,
            },
            "one",
        ),
        b(
            BlockKind::ListItem {
                ordered: true,
                indent: 1,
                number: 1,
                checked: None,
            },
            "nested one",
        ),
        b(
            BlockKind::ListItem {
                ordered: true,
                indent: 2,
                number: 1,
                checked: None,
            },
            "deep",
        ),
        b(
            BlockKind::ListItem {
                ordered: true,
                indent: 1,
                number: 2,
                checked: None,
            },
            "nested two",
        ),
        b(
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 2,
                checked: None,
            },
            "two",
        ),
    ];
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn mixed_ordered_unordered_nested_lists_roundtrip_indent() {
    let fm = sample_fm();
    let blocks = vec![
        b(
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            "parent",
        ),
        b(
            BlockKind::ListItem {
                ordered: true,
                indent: 1,
                number: 1,
                checked: None,
            },
            "child one",
        ),
        b(
            BlockKind::ListItem {
                ordered: true,
                indent: 1,
                number: 2,
                checked: None,
            },
            "child two",
        ),
        b(
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 1,
                checked: None,
            },
            "ordered parent",
        ),
        b(
            BlockKind::ListItem {
                ordered: false,
                indent: 1,
                number: 0,
                checked: None,
            },
            "bullet child",
        ),
        b(
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: Some(false),
            },
            "task parent",
        ),
        b(
            BlockKind::ListItem {
                ordered: false,
                indent: 1,
                number: 0,
                checked: None,
            },
            "task child",
        ),
    ];
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn ordered_list_with_multi_digit_parent_roundtrips_nesting() {
    let fm = sample_fm();
    let blocks = vec![
        b(
            BlockKind::ListItem {
                ordered: true,
                indent: 0,
                number: 10,
                checked: None,
            },
            "ten",
        ),
        b(
            BlockKind::ListItem {
                ordered: true,
                indent: 1,
                number: 1,
                checked: None,
            },
            "child",
        ),
    ];
    assert_roundtrip(&fm, &blocks);
}

#[test]
fn roundtrip_preserves_ai_marker_suffix_on_inline_blocks() {
    let fm = sample_fm();
    let marker = karst_core::AI_MARKER;
    let blocks = vec![
        para(&format!("段落{marker}")),
        b(BlockKind::Heading(2), &format!("标题{marker}")),
        b(
            BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            &format!("列表项{marker}"),
        ),
        b(BlockKind::Quote { callout: None }, &format!("引用{marker}")),
        // 未带标记的块保持原样
        para("普通段落"),
    ];
    assert_roundtrip(&fm, &blocks);
}
