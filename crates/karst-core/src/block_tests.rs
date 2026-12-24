use super::*;

fn block(kind: BlockKind, text: &str) -> Block {
    Block {
        id: BlockId(1),
        kind,
        text: text.to_owned(),
    }
}

#[test]
fn kind_tags_are_fixed() {
    assert_eq!(kind_tag(&BlockKind::Paragraph), 0);
    assert_eq!(kind_tag(&BlockKind::Heading(2)), 1);
    assert_eq!(
        kind_tag(&BlockKind::ListItem {
            ordered: true,
            indent: 1,
            number: 1,
            checked: None,
        }),
        2
    );
    assert_eq!(kind_tag(&BlockKind::CodeBlock { lang: None }), 3);
    assert_eq!(kind_tag(&BlockKind::Quote { callout: None }), 4);
    assert_eq!(kind_tag(&BlockKind::Divider), 5);
    assert_eq!(kind_tag(&BlockKind::Table), 6);
}

#[test]
fn same_kind_and_text_has_same_hash() {
    let a = block(BlockKind::Paragraph, "hello");
    let b = block(BlockKind::Paragraph, "hello");
    assert_eq!(content_hash(&a), content_hash(&b));
    // BlockId 不参与哈希
    let mut c = a.clone();
    c.id = BlockId(999);
    assert_eq!(content_hash(&a), content_hash(&c));
}

#[test]
fn kind_distinguishes_hash() {
    // Paragraph vs Quote（同文本）
    assert_ne!(
        content_hash(&block(BlockKind::Paragraph, "x")),
        content_hash(&block(BlockKind::Quote { callout: None }, "x"))
    );
    // Divider（空文本）与空 Paragraph 不同
    assert_ne!(
        content_hash(&block(BlockKind::Divider, "")),
        content_hash(&block(BlockKind::Paragraph, ""))
    );
    // Heading 级别进哈希：# X 与 ## X 不撞
    assert_ne!(
        content_hash(&block(BlockKind::Heading(1), "X")),
        content_hash(&block(BlockKind::Heading(2), "X"))
    );
    // Heading(0) 与 Heading(1) 也不同（合法性由不变量另行保证）
    assert_ne!(
        content_hash(&block(BlockKind::Heading(0), "X")),
        content_hash(&block(BlockKind::Heading(1), "X"))
    );
}

#[test]
fn list_item_fields_enter_hash() {
    let unordered_0 = block(
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        },
        "item",
    );
    let ordered_0 = block(
        BlockKind::ListItem {
            ordered: true,
            indent: 0,
            number: 1,
            checked: None,
        },
        "item",
    );
    let ordered_5 = block(
        BlockKind::ListItem {
            ordered: true,
            indent: 0,
            number: 5,
            checked: None,
        },
        "item",
    );
    let unordered_1 = block(
        BlockKind::ListItem {
            ordered: false,
            indent: 1,
            number: 0,
            checked: None,
        },
        "item",
    );
    assert_ne!(content_hash(&unordered_0), content_hash(&ordered_0));
    assert_ne!(content_hash(&unordered_0), content_hash(&unordered_1));
    assert_ne!(content_hash(&ordered_0), content_hash(&ordered_5));
}

#[test]
fn old_list_item_without_number_deserializes_as_start_one() {
    let old =
        serde_json::from_str::<BlockKind>(r#"{"ListItem":{"ordered":true,"indent":0}}"#).unwrap();
    assert_eq!(
        old,
        BlockKind::ListItem {
            ordered: true,
            indent: 0,
            number: 1,
            checked: None,
        }
    );
}

#[test]
fn code_block_lang_enters_hash_without_ambiguity() {
    let none = block(BlockKind::CodeBlock { lang: None }, "let x = 1;");
    let empty_lang = block(
        BlockKind::CodeBlock {
            lang: Some(String::new()),
        },
        "let x = 1;",
    );
    let rs = block(
        BlockKind::CodeBlock {
            lang: Some("rs".to_owned()),
        },
        "let x = 1;",
    );
    assert_ne!(content_hash(&none), content_hash(&empty_lang));
    assert_ne!(content_hash(&none), content_hash(&rs));
    assert_ne!(content_hash(&empty_lang), content_hash(&rs));

    // 分隔符避免 “lang 与 text 拼接” 歧义：lang="a" text="b" 不等于 lang="ab" text=""
    let a_b = block(
        BlockKind::CodeBlock {
            lang: Some("a".to_owned()),
        },
        "b",
    );
    let ab_empty = block(
        BlockKind::CodeBlock {
            lang: Some("ab".to_owned()),
        },
        "",
    );
    assert_ne!(content_hash(&a_b), content_hash(&ab_empty));
}

#[test]
fn text_enters_hash() {
    assert_ne!(
        content_hash(&block(BlockKind::Paragraph, "a")),
        content_hash(&block(BlockKind::Paragraph, "b"))
    );
}

#[test]
fn block_kind_capabilities_match_structural_rules() {
    let newline_ok = [
        BlockKind::Paragraph,
        BlockKind::CodeBlock { lang: None },
        BlockKind::Quote { callout: None },
        BlockKind::Table,
        BlockKind::FootnoteDef {
            label: "1".to_owned(),
        },
        BlockKind::MathBlock,
    ];
    let newline_denied = [
        BlockKind::Heading(1),
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        },
        BlockKind::Divider,
        BlockKind::Image {
            url: "attachments/a.png".to_owned(),
            alt: "alt".to_owned(),
        },
    ];
    for kind in newline_ok {
        assert!(kind.allows_newline(), "{kind:?} 应允许换行");
    }
    for kind in newline_denied {
        assert!(!kind.allows_newline(), "{kind:?} 不应允许换行");
    }
    assert_eq!(BlockKind::Heading(3).heading_level(), Some(3));
    assert_eq!(BlockKind::Paragraph.heading_level(), None);
    assert!(BlockKind::Heading(2).is_heading());
    assert!(BlockKind::Table.is_table());
    assert!(BlockKind::Divider.is_divider());
    assert!(BlockKind::CodeBlock { lang: None }.is_source_render());
    assert!(BlockKind::Divider.is_source_render());
    assert!(BlockKind::MathBlock.is_source_render());
    assert!(BlockKind::MathBlock.is_math_block());
    assert!(
        BlockKind::Image {
            url: "a".to_owned(),
            alt: "b".to_owned()
        }
        .is_source_render()
    );
    assert!(!BlockKind::Paragraph.is_source_render());
}

#[test]
fn legacy_quote_json_deserializes_as_plain_quote() {
    let old: BlockKind = serde_json::from_str(r#""Quote""#).unwrap();
    assert_eq!(old, BlockKind::Quote { callout: None });
    let wrapped: BlockKind = serde_json::from_str(r#"{"Quote":{"callout":null}}"#).unwrap();
    assert_eq!(wrapped, BlockKind::Quote { callout: None });
    let callout: BlockKind = serde_json::from_str(r#"{"Quote":{"callout":"Warning"}}"#).unwrap();
    assert_eq!(
        callout,
        BlockKind::Quote {
            callout: Some(crate::CalloutKind::Warning)
        }
    );
}

#[test]
fn task_checked_and_callout_kind_enter_hash() {
    let unchecked = block(
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        },
        "item",
    );
    let task_open = block(
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(false),
        },
        "item",
    );
    let task_done = block(
        BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: Some(true),
        },
        "item",
    );
    assert_ne!(content_hash(&unchecked), content_hash(&task_open));
    assert_ne!(content_hash(&task_open), content_hash(&task_done));

    let plain = block(BlockKind::Quote { callout: None }, "q");
    let note = block(
        BlockKind::Quote {
            callout: Some(crate::CalloutKind::Note),
        },
        "q",
    );
    let warning = block(
        BlockKind::Quote {
            callout: Some(crate::CalloutKind::Warning),
        },
        "q",
    );
    assert_ne!(content_hash(&plain), content_hash(&note));
    assert_ne!(content_hash(&note), content_hash(&warning));
}

#[test]
fn image_block_serde_and_hash_include_url_and_alt() {
    let kind = BlockKind::Image {
        url: "attachments/a.png".to_owned(),
        alt: "图".to_owned(),
    };
    let json = serde_json::to_string(&kind).unwrap();
    let back: BlockKind = serde_json::from_str(&json).unwrap();
    assert_eq!(back, kind);

    let a = block(kind.clone(), "![图](attachments/a.png)");
    let b = block(
        BlockKind::Image {
            url: "attachments/b.png".to_owned(),
            alt: "图".to_owned(),
        },
        "![图](attachments/a.png)",
    );
    let c = block(
        BlockKind::Image {
            url: "attachments/a.png".to_owned(),
            alt: "别的".to_owned(),
        },
        "![图](attachments/a.png)",
    );
    assert_ne!(content_hash(&a), content_hash(&b));
    assert_ne!(content_hash(&a), content_hash(&c));
}

#[test]
fn footnote_def_serde_and_hash_include_label() {
    let kind = BlockKind::FootnoteDef {
        label: "note".to_owned(),
    };
    let json = serde_json::to_string(&kind).unwrap();
    let back: BlockKind = serde_json::from_str(&json).unwrap();
    assert_eq!(back, kind);
    let a = block(kind.clone(), "content");
    let b = block(
        BlockKind::FootnoteDef {
            label: "other".to_owned(),
        },
        "content",
    );
    assert_ne!(content_hash(&a), content_hash(&b));
}

#[test]
fn math_block_serde_and_tag() {
    let kind = BlockKind::MathBlock;
    let json = serde_json::to_string(&kind).unwrap();
    let back: BlockKind = serde_json::from_str(&json).unwrap();
    assert_eq!(back, kind);
    assert_eq!(crate::block::kind_tag(&kind), 9);
}
