//! 撤销/重做栈（DESIGN.md §8.4，D-1 已确认方案）。
//!
//! 撤销栈以 [`AppliedRecord`] 为粒度（一次原子批次 = 一条记录），
//! 不使用 `CommandHandler::invert` 的“单条逆”查询。
//!
//! `AppliedRecord::inverse` 的约定：**已按撤销时的应用顺序排列**
//! （批次内各命令的逆按 forward 的逆序拼接，单条命令的复合逆自身按应用顺序排列），
//! 因此 `DocHandler::undo` 按 `Vec` 顺序逐条 apply `inverse` 即可。

use std::collections::VecDeque;

use karst_core::AppliedRecord;

/// 撤销栈默认最大深度（内存保护）
pub const DEFAULT_UNDO_DEPTH: usize = 1000;

/// 撤销/重做栈。
#[derive(Clone, Debug)]
pub struct UndoStack {
    undo: VecDeque<AppliedRecord>,
    redo: Vec<AppliedRecord>,
    max_depth: usize,
}

impl UndoStack {
    /// 创建栈；`max_depth == 0` 视为 1（至少保留最近一条）。
    pub fn new(max_depth: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            max_depth: max_depth.max(1),
        }
    }

    /// 使用默认深度（[`DEFAULT_UNDO_DEPTH`]）。
    pub fn with_default_depth() -> Self {
        Self::new(DEFAULT_UNDO_DEPTH)
    }

    /// 推入新的 undo 记录：清空 redo；超过 `max_depth` 时丢弃最旧记录。
    pub fn push(&mut self, record: AppliedRecord) {
        self.redo.clear();
        self.undo.push_back(record);
        while self.undo.len() > self.max_depth {
            let _ = self.undo.pop_front();
        }
    }

    /// 最近一条 undo 记录（用于“先试算、成功再弹出”）。
    pub fn last_undo(&self) -> Option<&AppliedRecord> {
        self.undo.back()
    }

    /// 最近一条 redo 记录。
    pub fn last_redo(&self) -> Option<&AppliedRecord> {
        self.redo.last()
    }

    /// 弹出最近一条 undo 记录。
    pub fn pop_undo(&mut self) -> Option<AppliedRecord> {
        self.undo.pop_back()
    }

    /// 弹出最近一条 redo 记录（弹出后该记录不再在 redo 栈中，不能重复 redo 同一条）。
    pub fn pop_redo(&mut self) -> Option<AppliedRecord> {
        self.redo.pop()
    }

    /// 把一条记录推入 redo 栈（`DocHandler::undo` 成功后调用）。
    pub fn push_redo(&mut self, record: AppliedRecord) {
        self.redo.push(record);
    }

    /// redo 完成后把**重新生成 inverse** 的记录推回 undo 栈。
    ///
    /// 不触碰 redo 栈（其余 redo 记录仍可继续 redo）；遵守 `max_depth`，不清空 redo。
    pub fn push_after_redo(&mut self, record: AppliedRecord) {
        self.undo.push_back(record);
        while self.undo.len() > self.max_depth {
            let _ = self.undo.pop_front();
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }

    /// 清空 undo 与 redo（如外部整篇替换文档后调用）。
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

#[cfg(test)]
#[path = "undo_tests.rs"]
mod tests;
