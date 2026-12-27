//! AI 确认层纯类型（DESIGN.md §13.1；M7 前预置）。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{BlockId, Command};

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
}

#[cfg(test)]
#[path = "ai_tests.rs"]
mod tests;
