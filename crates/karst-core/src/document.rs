//! 文档类型（DESIGN.md §7.3）。

use crate::block::Block;
use crate::frontmatter::Frontmatter;
use crate::ids::NoteId;

/// 一篇笔记的完整文档模型。
///
/// 文档不变量（由 `karst-editor::DocHandler` 保证，见 DESIGN.md §7.3）：
/// 1. `blocks` 非空；
/// 2. `Heading(n)` 的 `n ∈ 1..=6`；
/// 3. `Divider` 的 `text` 为空；`CodeBlock` 与 `Quote` 的 `text` 可含 `\n`，
///    其余块（Paragraph / Heading / ListItem）不含 `\n`；
/// 4. 同一文档内 `BlockId` 唯一；
/// 5. `Cursor.offset <= block.text.chars().count()`；
/// 6. 选区端点按文档顺序归一化（由编辑器状态负责）。
///
/// 笔记身份只在 frontmatter（`meta.id`）中保存一份（文件系统是真相源，
/// 不做冗余副本），通过 [`Document::id`] 读取。
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub meta: Frontmatter,
    pub blocks: Vec<Block>,
}

impl Document {
    /// 返回文档的唯一标识（来自 frontmatter，真相源）。
    pub fn id(&self) -> &NoteId {
        &self.meta.id
    }
}
