//! `karst-ai`：本地优先 AI 与确认层（M7a：提案校验 + MockProvider）。
//!
//! 职责（DESIGN.md §4.2/§13）：`AiProposal` 确认层流程、检索查询构造、模型适配
//! （ONNX embedding / Candle / Ollama / 远程 opt-in）、降级。
//!
//! 没有任何绕过 `Command` 的写权限（不依赖 `karst-vault`，也不依赖编辑器/UI）。
//! 命令批次是否可应用由 `karst-editor`/`EditorView::validate_batch` 在克隆文档上校验；
//! 本 crate 负责提案结构校验与模型/Mock 输出。

use std::fmt;

use karst_core::serde_json::json;
use karst_core::{
    AiProposal, AiSource, BlockId, BlockKind, Command, DiffHunk, DiffOp, Document, NoteId,
    ProposalId, now_utc,
};

/// 单个提案允许的最大命令数（防止模型输出超大/失控批次）。
pub const MAX_PROPOSAL_COMMANDS: usize = 200;

/// AI 适配层错误（M7a：无模型/无效输出/超时等降级原因）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiError {
    /// 模型/生成器输出结构非法，必须丢弃。
    InvalidOutput(String),
    /// 当前无可用模型或没有建议。
    Unavailable(String),
    /// 生成超时。
    Timeout,
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOutput(message) => write!(f, "AI 输出无效：{message}"),
            Self::Unavailable(message) => write!(f, "AI 不可用：{message}"),
            Self::Timeout => f.write_str("AI 生成超时"),
        }
    }
}

impl std::error::Error for AiError {}

/// 一次提案生成请求（纯数据；由 `karst-app` 组装后交给 provider）。
#[derive(Clone, Debug)]
pub struct AiRequest {
    pub note_id: NoteId,
    pub proposal_id: ProposalId,
    /// 当前笔记的文档快照（provider 不得修改它）。
    pub document: Document,
}

impl AiRequest {
    pub fn new(note_id: NoteId, proposal_id: ProposalId, document: Document) -> Self {
        Self {
            note_id,
            proposal_id,
            document,
        }
    }
}

/// 模型适配抽象（M7a 用 MockProvider；M7b 接 Ollama/本地/远程）。
pub trait AiProvider: Send + Sync {
    /// 返回 `Ok(None)` 表示没有可应用的建议（降级/静默 no-op）。
    fn propose(&self, request: &AiRequest) -> Result<Option<AiProposal>, AiError>;
}

/// 提案结构校验（非法输出在进入 UI 前丢弃）。
///
/// 命令语义（BlockId 是否存在、偏移是否合法、受保护字段等）由
/// `EditorView::validate_batch` 在克隆文档上进一步校验。
pub fn validate_proposal(proposal: &AiProposal) -> Result<(), AiError> {
    if proposal.summary.trim().is_empty() {
        return Err(AiError::InvalidOutput("summary 为空".to_owned()));
    }
    if proposal.commands.is_empty() {
        return Err(AiError::InvalidOutput("commands 为空".to_owned()));
    }
    if proposal.commands.len() > MAX_PROPOSAL_COMMANDS {
        return Err(AiError::InvalidOutput(format!(
            "commands 数量超过上限 {MAX_PROPOSAL_COMMANDS}"
        )));
    }
    if proposal.diff_preview.is_empty() {
        return Err(AiError::InvalidOutput("diff_preview 为空".to_owned()));
    }
    if matches!(proposal.source, AiSource::LocalEmbedding) {
        return Err(AiError::InvalidOutput(
            "LocalEmbedding 只用于检索，不能产生写提案".to_owned(),
        ));
    }
    for command in &proposal.commands {
        if let Command::SetMeta { key, .. } = command
            && matches!(key.as_str(), "id" | "updated")
        {
            return Err(AiError::InvalidOutput(format!("不得修改受保护字段 {key}")));
        }
    }
    Ok(())
}

/// M7a 演示用 MockProvider：不需要任何模型/网络依赖。
///
/// 规则（确定性、可测试）：
/// - 若存在非一级标题，建议改为一级标题（`SetBlockKind`）；
/// - 若 frontmatter tags 缺少 `ai-demo`，建议补充该演示标签（`SetMeta`）；
/// - 没有可建议项时返回 `Ok(None)`（模拟无模型/无建议时的静默降级）。
#[derive(Clone, Copy, Debug, Default)]
pub struct MockProvider;

impl AiProvider for MockProvider {
    fn propose(&self, request: &AiRequest) -> Result<Option<AiProposal>, AiError> {
        let document = &request.document;
        let mut commands = Vec::new();
        let mut diff_preview = Vec::new();

        if let Some(block) = document
            .blocks
            .iter()
            .find(|block| matches!(block.kind, BlockKind::Heading(level) if level != 1))
            && let BlockKind::Heading(level) = block.kind
        {
            commands.push(Command::SetBlockKind {
                block: block.id,
                kind: BlockKind::Heading(1),
            });
            diff_preview.push(DiffHunk {
                block: block.id,
                before: format!("H{level}：{}", block.text),
                after: format!("H1：{}", block.text),
                op: DiffOp::KindChange,
            });
        }

        if !document.meta.tags.iter().any(|tag| tag == "ai-demo") {
            let mut tags = document.meta.tags.clone();
            tags.push("ai-demo".to_owned());
            commands.push(Command::SetMeta {
                key: "tags".to_owned(),
                value: json!(tags),
            });
            diff_preview.push(DiffHunk {
                block: BlockId(0),
                before: document.meta.tags.join(", "),
                after: tags.join(", "),
                op: DiffOp::Replace,
            });
        }

        if commands.is_empty() {
            return Ok(None);
        }
        let has_heading_change = diff_preview
            .iter()
            .any(|hunk| hunk.op == DiffOp::KindChange);
        let has_tag_change = diff_preview.iter().any(|hunk| hunk.block.0 == 0);
        let summary = match (has_heading_change, has_tag_change) {
            (true, true) => "规范标题层级并补充演示标签 ai-demo".to_owned(),
            (true, false) => "规范标题层级".to_owned(),
            (false, true) => "补充演示标签 ai-demo".to_owned(),
            (false, false) => "整理笔记".to_owned(),
        };
        let proposal = AiProposal {
            id: request.proposal_id,
            summary,
            commands,
            diff_preview,
            source: AiSource::LocalModel {
                model: "mock-m7a".to_owned(),
            },
            created_at: now_utc(),
        };
        validate_proposal(&proposal)?;
        Ok(Some(proposal))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use karst_core::{Block, Frontmatter};

    fn sample_doc(blocks: Vec<Block>, tags: Vec<String>) -> Document {
        Document {
            meta: Frontmatter {
                tags,
                ..Frontmatter::default()
            },
            blocks,
        }
    }

    fn request(document: Document) -> AiRequest {
        AiRequest::new(document.meta.id.clone(), ProposalId::new(7), document)
    }

    #[test]
    fn mock_provider_suggests_heading_and_tag_then_no_proposal_when_clean() {
        let doc = sample_doc(
            vec![Block {
                id: BlockId(3),
                kind: BlockKind::Heading(2),
                text: "标题".to_owned(),
            }],
            Vec::new(),
        );
        let proposal = MockProvider
            .propose(&request(doc))
            .unwrap()
            .expect("应生成演示提案");
        assert_eq!(proposal.id, ProposalId::new(7));
        assert_eq!(proposal.commands.len(), 2);
        assert_eq!(proposal.diff_preview.len(), 2);
        assert!(
            matches!(proposal.source, AiSource::LocalModel { ref model } if model == "mock-m7a")
        );
        assert!(proposal.commands.iter().any(|cmd| matches!(
            cmd,
            Command::SetBlockKind {
                block: BlockId(3),
                kind: BlockKind::Heading(1)
            }
        )));
        assert!(proposal.commands.iter().any(|cmd| matches!(
            cmd,
            Command::SetMeta { key, .. } if key == "tags"
        )));
        validate_proposal(&proposal).unwrap();

        let clean = sample_doc(
            vec![Block {
                id: BlockId(3),
                kind: BlockKind::Heading(1),
                text: "标题".to_owned(),
            }],
            vec!["ai-demo".to_owned()],
        );
        assert_eq!(MockProvider.propose(&request(clean)).unwrap(), None);
    }

    #[test]
    fn validate_proposal_rejects_invalid_shapes() {
        let base = AiProposal {
            id: ProposalId::new(1),
            summary: "ok".to_owned(),
            commands: vec![Command::SetMeta {
                key: "tags".to_owned(),
                value: json!(["a"]),
            }],
            diff_preview: vec![DiffHunk {
                block: BlockId(0),
                before: String::new(),
                after: "a".to_owned(),
                op: DiffOp::Insert,
            }],
            source: AiSource::LocalModel {
                model: "mock".to_owned(),
            },
            created_at: now_utc(),
        };
        validate_proposal(&base).unwrap();

        let mut empty_summary = base.clone();
        empty_summary.summary = "   ".to_owned();
        assert!(matches!(
            validate_proposal(&empty_summary),
            Err(AiError::InvalidOutput(_))
        ));

        let mut empty_commands = base.clone();
        empty_commands.commands.clear();
        assert!(validate_proposal(&empty_commands).is_err());

        let mut empty_diff = base.clone();
        empty_diff.diff_preview.clear();
        assert!(validate_proposal(&empty_diff).is_err());

        let mut embedding = base.clone();
        embedding.source = AiSource::LocalEmbedding;
        assert!(validate_proposal(&embedding).is_err());

        let mut protected = base;
        protected.commands = vec![Command::SetMeta {
            key: "updated".to_owned(),
            value: json!("x"),
        }];
        assert!(validate_proposal(&protected).is_err());
    }
}
