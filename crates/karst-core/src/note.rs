//! 解析后的笔记数据（M2 从 `karst-editor::markdown` 移入 core）。
//!
//! `karst-index` 需要接收“已解析的笔记”但不依赖 `karst-editor`（编辑器依赖 egui 体系），
//! 因此把纯数据类型 `ParsedNote` 放在 core，`karst-editor` re-export 同一类型。

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{Block, Frontmatter, NoteId};

/// Markdown 解析结果：`Block.id` 为占位 `BlockId(0)`，由调用方用 `match_block_ids` 重写。
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedNote {
    pub frontmatter: Frontmatter,
    pub blocks: Vec<Block>,
}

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
    /// 所属笔记本（`notes/<notebook>/<id>.md` 的第一层目录）；根目录旧笔记为 None。
    #[serde(default)]
    pub notebook: Option<String>,
}

/// 笔记本（`notes/` 下的顶层文件夹）及其图标。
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
