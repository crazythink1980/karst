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
