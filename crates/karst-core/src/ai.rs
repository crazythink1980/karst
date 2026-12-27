//! AI 确认层纯类型（DESIGN.md §13.1；M7 前预置）。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::block::encode_kind_prefix;
use crate::{Block, BlockId, BlockKind, Command, Cursor, Document, fnv1a64};

/// 提案标识（仅内存/临时；本地自增分配即可）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProposalId(pub u64);

impl ProposalId {
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for ProposalId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "proposal-{}", self.0)
    }
}

/// AI 提案来源。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AiSource {
    LocalEmbedding,
    LocalModel { model: String },
    Ollama { host: String, model: String },
    Remote { provider: String, model: String },
}

/// diff 片段操作类型。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DiffOp {
    Insert,
    Replace,
    Delete,
    KindChange,
}

/// 单个块的 diff 预览片段（旧/新文本对照）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffHunk {
    /// 目标块；`BlockId(0)` 保留表示元数据/frontmatter 级变更（如 tags）。
    pub block: BlockId,
    pub before: String,
    pub after: String,
    pub op: DiffOp,
}

/// AI 提案：命令批次 + diff 预览；必须经用户确认后才可按一个原子批次应用。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiProposal {
    pub id: ProposalId,
    pub summary: String,
    pub commands: Vec<Command>,
    pub diff_preview: Vec<DiffHunk>,
    pub source: AiSource,
    pub created_at: DateTime<Utc>,
    /// 生成提案时文档的语义内容哈希（`document_content_hash`，已剥离 AI 标记）。
    /// 接受时与当前编辑器文档比较；不一致即视为提案已过期。
    pub base_content_hash: u64,
}

/// AI 来源标记（DESIGN §13.6 / D-6）：块文本末尾的不可见 HTML 注释。
pub const AI_MARKER: &str = "<!-- karst:ai -->";

/// 剥离块文本末尾的 AI 标记（连续重复标记一并剥离，防御性处理历史数据）。
pub fn strip_ai_marker(text: &str) -> &str {
    let mut visible = text;
    while let Some(stripped) = visible.strip_suffix(AI_MARKER) {
        visible = stripped;
    }
    visible
}

/// 块文本是否以 AI 标记结尾。
pub fn has_ai_marker(text: &str) -> bool {
    text.ends_with(AI_MARKER)
}

/// 可见文本的 char 长度（去掉末尾 AI 标记）。
pub fn visible_char_len(text: &str) -> usize {
    strip_ai_marker(text).chars().count()
}

/// 在块文本末尾追加 AI 标记；已有标记时不重复追加。
pub fn append_ai_marker(text: &mut String) {
    if !text.ends_with(AI_MARKER) {
        text.push_str(AI_MARKER);
    }
}

/// 哪些块类型允许携带 AI 来源标记。
///
/// 仅行内渲染的文本块（Paragraph/Heading/ListItem/Quote）；FootnoteDef 会污染
/// `[^label]: ` 语法，Image/Table/CodeBlock/MathBlock/Divider 标记会可见或破坏解析。
pub fn kind_supports_ai_marker(kind: &BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Paragraph
            | BlockKind::Heading(_)
            | BlockKind::ListItem { .. }
            | BlockKind::Quote { .. }
    )
}

/// 一键移除当前文档所有 AI 标记的命令批次（每个含标记块一个 `DeleteRange`）。
pub fn remove_ai_markers_commands(blocks: &[Block]) -> Vec<Command> {
    let mut commands = Vec::new();
    for block in blocks {
        let raw_len = block.text.chars().count();
        let visible_len = visible_char_len(&block.text);
        if raw_len > visible_len {
            commands.push(Command::DeleteRange {
                start: Cursor {
                    block: block.id,
                    offset: visible_len,
                },
                end: Cursor {
                    block: block.id,
                    offset: raw_len,
                },
            });
        }
    }
    commands
}

/// 文档语义内容哈希（用于 AI 提案过期判断）：
/// 覆盖 `title/tags/source_url` 与每个块的 `id + kind + 去 AI 标记后的 text`；
/// 排除 `updated`/`created`/`extra` 与 AI 标记本身。
pub fn document_content_hash(document: &Document) -> u64 {
    fn push_str(buf: &mut Vec<u8>, value: &str) {
        buf.extend_from_slice(&(value.len() as u64).to_le_bytes());
        buf.extend_from_slice(value.as_bytes());
    }
    let mut buf = Vec::with_capacity(64 + document.blocks.len() * 32);
    buf.extend_from_slice(b"karst-doc-v1");
    push_str(&mut buf, &document.meta.title);
    buf.extend_from_slice(&(document.meta.tags.len() as u64).to_le_bytes());
    for tag in &document.meta.tags {
        push_str(&mut buf, tag);
    }
    match &document.meta.source_url {
        Some(url) => {
            buf.push(1);
            push_str(&mut buf, url);
        }
        None => buf.push(0),
    }
    buf.extend_from_slice(&(document.blocks.len() as u64).to_le_bytes());
    for block in &document.blocks {
        buf.extend_from_slice(&block.id.0.to_le_bytes());
        encode_kind_prefix(&block.kind, &mut buf);
        push_str(&mut buf, strip_ai_marker(&block.text));
    }
    fnv1a64(&buf)
}

#[cfg(test)]
#[path = "ai_tests.rs"]
mod tests;
