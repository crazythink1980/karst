//! 搜索与笔记列表共享数据类型（M2 从 `karst-vault` / `karst-index` 移入 core）。
//!
//! `karst-ui::Backend` 需要这些类型，但 `karst-ui` 不能依赖 `karst-vault` / `karst-index`；
//! 与 M1 的 `SessionState` 同构，原 crate 继续 re-export 同一类型。

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::NoteId;

/// 笔记列表摘要（`list_notes` 只读 frontmatter，不读全文块）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NoteSummary {
    pub id: NoteId,
    pub title: String,
    pub path: PathBuf,
    pub updated: DateTime<Utc>,
    /// 标签（M2：侧边栏标签筛选 chips 用；从 frontmatter 读取）
    #[serde(default)]
    pub tags: Vec<String>,
}

/// 笔记本（`notes/` 下的文件夹）及其图标。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookInfo {
    pub name: String,
    /// 图标名（`folder`/`book`/`briefcase`/`star`/`tag`/`heart` 等，UI 映射到矢量图标）。
    #[serde(default = "default_notebook_icon")]
    pub icon: String,
}

fn default_notebook_icon() -> String {
    "folder".to_owned()
}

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
