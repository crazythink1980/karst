use super::*;
use crate::{Cursor, serde_json};

#[test]
fn proposal_id_display_and_serde() {
    let id = ProposalId::new(7);
    assert_eq!(id.get(), 7);
    assert_eq!(id.to_string(), "proposal-7");
    let json = serde_json::to_string(&id).unwrap();
    let back: ProposalId = serde_json::from_str(&json).unwrap();
    assert_eq!(back, id);
}

#[test]
fn ai_proposal_roundtrips_through_json() {
    let created = crate::parse_rfc3339_utc("2026-12-24T12:00:00Z").unwrap();
    let proposal = AiProposal {
        id: ProposalId::new(1),
        summary: "整理标题".to_owned(),
        commands: vec![Command::SetBlockKind {
            block: BlockId(1),
            kind: crate::BlockKind::Heading(2),
        }],
        diff_preview: vec![DiffHunk {
            block: BlockId(1),
            before: "旧标题".to_owned(),
            after: "新标题".to_owned(),
            op: DiffOp::Replace,
        }],
        source: AiSource::LocalModel {
            model: "local-small".to_owned(),
        },
        created_at: created,
        base_content_hash: 42,
    };
    let json = serde_json::to_string(&proposal).unwrap();
    let back: AiProposal = serde_json::from_str(&json).unwrap();
    assert_eq!(back, proposal);

    // 确认 diff 可构造 insert/delete/kind change 操作，且命令仍是普通 Command。
    let _ = DiffHunk {
        block: BlockId(2),
        before: String::new(),
        after: "新增".to_owned(),
        op: DiffOp::Insert,
    };
    let _ = Cursor {
        block: BlockId(1),
        offset: 0,
    };
}

#[test]
fn ai_source_variants_serialize() {
    for source in [
        AiSource::LocalEmbedding,
        AiSource::LocalModel {
            model: "m".to_owned(),
        },
        AiSource::Ollama {
            host: "http://127.0.0.1:11434".to_owned(),
            model: "qwen".to_owned(),
        },
        AiSource::Remote {
            provider: "p".to_owned(),
            model: "m".to_owned(),
        },
    ] {
        let json = serde_json::to_string(&source).unwrap();
        let back: AiSource = serde_json::from_str(&json).unwrap();
        assert_eq!(back, source);
    }
}

#[test]
fn ai_marker_helpers_strip_append_dedupe_and_commands() {
    use crate::{
        BlockKind, append_ai_marker, has_ai_marker, remove_ai_markers_commands, strip_ai_marker,
        visible_char_len,
    };

    let mut text = "正文".to_owned();
    assert!(!has_ai_marker(&text));
    append_ai_marker(&mut text);
    assert_eq!(text, format!("正文{AI_MARKER}"));
    append_ai_marker(&mut text);
    assert_eq!(text, format!("正文{AI_MARKER}"), "连续标记必须去重");
    assert_eq!(strip_ai_marker(&text), "正文");
    assert_eq!(visible_char_len(&text), 2);
    assert_eq!(
        strip_ai_marker("正文<!-- karst:ai --><!-- karst:ai -->"),
        "正文"
    );

    let blocks = vec![
        Block {
            id: BlockId(1),
            kind: BlockKind::Paragraph,
            text: text.clone(),
        },
        Block {
            id: BlockId(2),
            kind: BlockKind::Paragraph,
            text: "无标记".to_owned(),
        },
    ];
    let commands = remove_ai_markers_commands(&blocks);
    assert_eq!(commands.len(), 1);
    assert!(matches!(
        &commands[0],
        Command::DeleteRange { start, end }
            if start.block == BlockId(1)
                && start.offset == 2
                && end.block == BlockId(1)
                && end.offset == 2 + AI_MARKER.chars().count()
    ));
    assert!(kind_supports_ai_marker(&BlockKind::Paragraph));
    assert!(kind_supports_ai_marker(&BlockKind::Heading(2)));
    assert!(kind_supports_ai_marker(&BlockKind::ListItem {
        ordered: false,
        indent: 0,
        number: 0,
        checked: None,
    }));
    assert!(kind_supports_ai_marker(&BlockKind::Quote { callout: None }));
    assert!(!kind_supports_ai_marker(&BlockKind::FootnoteDef {
        label: "1".to_owned()
    }));
    assert!(!kind_supports_ai_marker(&BlockKind::Image {
        url: "a".to_owned(),
        alt: String::new(),
    }));
    assert!(!kind_supports_ai_marker(&BlockKind::Table));
    assert!(!kind_supports_ai_marker(&BlockKind::CodeBlock {
        lang: None
    }));
    assert!(!kind_supports_ai_marker(&BlockKind::MathBlock));
    assert!(!kind_supports_ai_marker(&BlockKind::Divider));
}

#[test]
fn document_content_hash_ignores_markers_and_meta_timestamps_but_tracks_content() {
    use crate::{BlockKind, Frontmatter, append_ai_marker, document_content_hash};

    let doc = || Document {
        meta: Frontmatter {
            title: "标题".to_owned(),
            tags: vec!["a".to_owned()],
            ..Frontmatter::default()
        },
        blocks: vec![
            Block {
                id: BlockId(1),
                kind: BlockKind::Paragraph,
                text: "第一段".to_owned(),
            },
            Block {
                id: BlockId(2),
                kind: BlockKind::Heading(2),
                text: "小节".to_owned(),
            },
        ],
    };
    let base = doc();
    let mut with_marker = doc();
    append_ai_marker(&mut with_marker.blocks[0].text);
    assert_eq!(
        document_content_hash(&base),
        document_content_hash(&with_marker),
        "AI 标记不应改变语义内容哈希"
    );

    let mut diff_id = doc();
    diff_id.blocks[0].id = BlockId(9);
    assert_ne!(
        document_content_hash(&base),
        document_content_hash(&diff_id)
    );

    let mut diff_kind = doc();
    diff_kind.blocks[1].kind = BlockKind::Heading(3);
    assert_ne!(
        document_content_hash(&base),
        document_content_hash(&diff_kind)
    );

    let mut diff_text = doc();
    diff_text.blocks[0].text = "第一段改".to_owned();
    assert_ne!(
        document_content_hash(&base),
        document_content_hash(&diff_text)
    );

    let mut diff_title = doc();
    diff_title.meta.title = "新标题".to_owned();
    assert_ne!(
        document_content_hash(&base),
        document_content_hash(&diff_title)
    );

    let mut diff_tags = doc();
    diff_tags.meta.tags.push("b".to_owned());
    assert_ne!(
        document_content_hash(&base),
        document_content_hash(&diff_tags)
    );

    let mut diff_source = doc();
    diff_source.meta.source_url = Some("https://example.com".to_owned());
    assert_ne!(
        document_content_hash(&base),
        document_content_hash(&diff_source)
    );

    let mut diff_updated = doc();
    diff_updated.meta.updated = crate::now_utc();
    assert_eq!(
        document_content_hash(&base),
        document_content_hash(&diff_updated),
        "updated 时间戳不进入语义哈希"
    );
}
