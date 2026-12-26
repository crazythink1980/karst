//! 搜索与笔记列表共享数据类型（M2 从 `karst-vault` / `karst-index` 移入 core）。
//!
//! `karst-ui::Backend` 需要这些类型，但 `karst-ui` 不能依赖 `karst-vault` / `karst-index`；
//! 与 M1 的 `SessionState` 同构，原 crate 继续 re-export 同一类型。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::NoteId;

pub use crate::note::{NoteSummary, NotebookInfo};

/// 全文搜索命中结果。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub note_id: NoteId,
    pub path: PathBuf,
    pub title: String,
    /// 命中片段摘要（前后各约 50 字符；M2 不做高亮）
    pub snippet: String,
    /// bm25 分数（FTS5）；LIKE 回退时为 0.0
    pub score: f32,
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
