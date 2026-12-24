//! 命令模型（DESIGN.md §8.1、§8.3）。

use serde::{Deserialize, Serialize};

use crate::block::{Block, BlockKind};
use crate::cursor::Cursor;
use crate::ids::BlockId;

/// 可切换的行内格式（M2.5）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InlineKind {
    Bold,
    Italic,
    Code,
    Link,
    Strikethrough,
    /// 高亮（`==text==`；M4）
    Highlight,
}

/// 对 `Document` 的唯一合法写操作描述（与 DESIGN.md §8.1 一致）。
///
/// 命令语义与前置条件由 `karst-editor` 的 `DocHandler::apply` 负责。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    InsertText {
        at: Cursor,
        text: String,
    },
    DeleteRange {
        start: Cursor,
        end: Cursor,
    },
    SplitBlock {
        at: Cursor,
    },
    MergeBlock {
        block: BlockId,
    },
    SetBlockKind {
        block: BlockId,
        kind: BlockKind,
    },
    InsertBlock {
        after: Option<BlockId>,
        block: Block,
    },
    DeleteBlock {
        block: BlockId,
    },
    MoveBlock {
        block: BlockId,
        to: usize,
    },
    /// 设置 frontmatter 字段（`key` 为字段名）。
    ///
    /// **受保护字段**：`id` 与 `updated` 不得通过本命令修改——`id` 是笔记身份，
    /// `updated` 由 `CommandHandler` 在内容变更时自动维护。
    /// `apply` 对这两个 key 必须返回
    /// `Err(KarstError::InvalidCommand { .. })`，不得写入。
    ///
    /// 已知字段（`title` / `tags` / `source_url` / `created`）按类型校验；
    /// 其余 key 写入 frontmatter 的 `extra` 保留区，值为 `null` 表示删除该字段。
    SetMeta {
        key: String,
        value: serde_json::Value,
    },
    /// 切换行内格式（M2.5）：作用于当前选区；无选区时作用于光标所在词。
    ToggleInlineFormat {
        kind: InlineKind,
    },
    /// 设置任务列表项的勾选状态（M3a）；仅作用于 `checked = Some(_)` 的 ListItem。
    SetListItemChecked {
        block: BlockId,
        checked: bool,
    },
    /// 块空行退出（M5）：列表项顶层转 Paragraph/嵌套回退上一级；引用/Callout 尾随空行
    /// 去掉换行并拆出普通段落（空块转 Paragraph）。由 DocHandler 按块类型解析。
    ExitBlock {
        block: BlockId,
    },
}

/// 命令执行效果（供编辑器更新光标、撤销栈与脏标记使用）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandEffect {
    /// 命令新建的块（如 `SplitBlock` 的新块、`InsertBlock` 插入的块）
    pub created_blocks: Vec<BlockId>,
    /// 命令移除的块
    pub removed_blocks: Vec<BlockId>,
    /// 自然的光标落点提示（由编辑器决定是否采用）
    pub cursor_hint: Option<Cursor>,
    /// 文档内容是否发生变化（决定是否写 journal / 标脏）
    pub content_changed: bool,
}
