//! 光标、选区与编辑器选择快照（DESIGN.md §7.3、§8.4）。

use serde::{Deserialize, Serialize};

use crate::ids::BlockId;

/// 光标：块 + 字符偏移（`offset` 为 char 偏移，不是字节偏移）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cursor {
    pub block: BlockId,
    pub offset: usize,
}

/// 选区：`anchor` 为固定端，`focus` 为移动端；允许 `anchor` 在 `focus` 之后。
///
/// 文档顺序归一化（取 min/max）由 `karst-editor` 在写入/绘制时处理（不变量 6）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub anchor: Cursor,
    pub focus: Cursor,
}

/// 编辑器选择快照：用于撤销/重做时恢复光标与选区。
///
/// 仅运行期使用，**不序列化**（不进入 session.json / journal）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EditorSelectionSnapshot {
    pub cursor: Option<Cursor>,
    pub selection: Option<Selection>,
}
