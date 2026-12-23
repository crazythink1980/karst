//! 解析后的笔记数据（M2 从 `karst-editor::markdown` 移入 core）。
//!
//! `karst-index` 需要接收“已解析的笔记”但不依赖 `karst-editor`（编辑器依赖 egui 体系），
//! 因此把纯数据类型 `ParsedNote` 放在 core，`karst-editor` re-export 同一类型。

use crate::{Block, Frontmatter};

/// Markdown 解析结果：`Block.id` 为占位 `BlockId(0)`，由调用方用 `match_block_ids` 重写。
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedNote {
    pub frontmatter: Frontmatter,
    pub blocks: Vec<Block>,
}
