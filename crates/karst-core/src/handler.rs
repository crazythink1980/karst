//! 命令处理器 trait 与撤销记录（DESIGN.md §8.1、§8.4，D-1 已确认方案）。

use crate::command::{Command, CommandEffect};
use crate::cursor::EditorSelectionSnapshot;
use crate::error::KarstError;

/// 命令执行器：持有 `Document` 的实现负责所有写操作的落地
/// （实现位于 `karst-editor` 的 `DocHandler`）。
pub trait CommandHandler {
    /// 应用单条命令。
    ///
    /// 前置条件不满足时返回 `Err(KarstError::InvalidCommand { .. })`（或
    /// `BlockNotFound` / `CursorOutOfBounds` 等），**不得 panic，也不得留下半改状态**。
    fn apply(&mut self, cmd: &Command) -> Result<CommandEffect, KarstError>;

    /// 对「刚刚 apply 成功的那一条命令」返回其逆（单条能力范围内）。
    ///
    /// 对任意历史命令、或逆需要多条命令才能表达的场景（`MergeBlock`、
    /// 跨块 `DeleteRange` 等）返回 `None` 或语义不完整的结果——撤销栈
    /// 不以本方法为依赖，走 `AppliedRecord`（见 DESIGN.md §8.4）。
    fn invert(&self, cmd: &Command) -> Option<Command>;
}

/// 一次原子批次的撤销记录（D-1 已确认：不改 `CommandHandler` 签名，用批次记录）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppliedRecord {
    /// 正向批次（一次原子 apply 的命令列表）
    pub forward: Vec<Command>,
    /// 撤销批次：撤销时按**逆序**逐条 apply；redo 时重新 apply `forward`
    pub inverse: Vec<Command>,
    /// 批次执行前/后的光标与选区快照（由 `karst-editor` 的撤销栈填充）
    pub cursor_before: EditorSelectionSnapshot,
    pub cursor_after: EditorSelectionSnapshot,
    /// 批次执行期间内部消耗的 BlockId 数量（SplitBlock/ExitBlock 等），撤销时回退分配器。
    pub allocated_block_ids: u64,
}
