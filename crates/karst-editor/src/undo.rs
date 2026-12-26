//! 撤销/重做栈（DESIGN.md §8.4，D-1 已确认方案）。
//!
//! 撤销栈以 [`AppliedRecord`] 为粒度（一次原子批次 = 一条记录），
//! 不使用 `CommandHandler::invert` 的“单条逆”查询。
//!
//! `AppliedRecord::inverse` 的约定：**已按撤销时的应用顺序排列**
//! （批次内各命令的逆按 forward 的逆序拼接，单条命令的复合逆自身按应用顺序排列），
//! 因此 `DocHandler::undo` 按 `Vec` 顺序逐条 apply `inverse` 即可。

use std::collections::VecDeque;

use karst_core::{AppliedRecord, Command};

/// 撤销栈默认最大深度（内存保护）
pub const DEFAULT_UNDO_DEPTH: usize = 256;
/// 撤销栈默认字节预算（命令文本粗估，避免大段粘贴长期占内存）
pub const DEFAULT_UNDO_BYTES: usize = 8 * 1024 * 1024;

/// 撤销/重做栈。
#[derive(Clone, Debug)]
pub struct UndoStack {
    undo: VecDeque<AppliedRecord>,
    redo: Vec<AppliedRecord>,
    max_depth: usize,
    max_bytes: usize,
    /// 当前 undo + redo 中命令文本的粗估字节数
    bytes: usize,
}

fn command_bytes(command: &Command) -> usize {
    let fixed = std::mem::size_of::<Command>() + 32;
    match command {
        Command::InsertText { text, .. } => fixed + text.len(),
        Command::InsertBlock { block, .. } => fixed + block.text.len() + 64,
        Command::SetMeta { key, value, .. } => fixed + key.len() + value.to_string().len(),
        _ => fixed,
    }
}

fn record_bytes(record: &AppliedRecord) -> usize {
    std::mem::size_of::<AppliedRecord>()
        + 64
        + record.forward.iter().map(command_bytes).sum::<usize>()
        + record.inverse.iter().map(command_bytes).sum::<usize>()
}

impl UndoStack {
    /// 创建栈；`max_depth == 0` 视为 1（至少保留最近一条），使用默认字节预算。
    pub fn new(max_depth: usize) -> Self {
        Self::with_budget(max_depth, DEFAULT_UNDO_BYTES)
    }

    /// 创建带字节预算的栈（测试与特殊场景）。
    pub fn with_budget(max_depth: usize, max_bytes: usize) -> Self {
        Self {
            undo: VecDeque::new(),
            redo: Vec::new(),
            max_depth: max_depth.max(1),
            max_bytes: max_bytes.max(1),
            bytes: 0,
        }
    }

    /// 使用默认深度（[`DEFAULT_UNDO_DEPTH`]）。
    pub fn with_default_depth() -> Self {
        Self::new(DEFAULT_UNDO_DEPTH)
    }

    fn trim_undo(&mut self) {
        while self.undo.len() > self.max_depth
            || (self.bytes > self.max_bytes && self.undo.len() > 1)
        {
            let Some(record) = self.undo.pop_front() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(record_bytes(&record));
        }
    }

    /// 推入新的 undo 记录：清空 redo；超过深度/字节预算时丢弃最旧记录。
    pub fn push(&mut self, record: AppliedRecord) {
        self.redo.clear();
        self.bytes = 0;
        for kept in &self.undo {
            self.bytes += record_bytes(kept);
        }
        self.bytes += record_bytes(&record);
        self.undo.push_back(record);
        self.trim_undo();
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
        let record = self.undo.pop_back()?;
        self.bytes = self.bytes.saturating_sub(record_bytes(&record));
        Some(record)
    }

    /// 弹出最近一条 redo 记录（弹出后该记录不再在 redo 栈中，不能重复 redo 同一条）。
    pub fn pop_redo(&mut self) -> Option<AppliedRecord> {
        let record = self.redo.pop()?;
        self.bytes = self.bytes.saturating_sub(record_bytes(&record));
        Some(record)
    }

    /// 把一条记录推入 redo 栈（`DocHandler::undo` 成功后调用）。
    pub fn push_redo(&mut self, record: AppliedRecord) {
        self.bytes += record_bytes(&record);
        self.redo.push(record);
    }

    /// redo 完成后把**重新生成 inverse** 的记录推回 undo 栈。
    ///
    /// 不触碰 redo 栈（其余 redo 记录仍可继续 redo）；遵守深度/字节预算。
    pub fn push_after_redo(&mut self, record: AppliedRecord) {
        self.bytes += record_bytes(&record);
        self.undo.push_back(record);
        self.trim_undo();
    }

    /// 当前命令文本粗估占用字节数（测试/诊断用）。
    pub fn estimated_bytes(&self) -> usize {
        self.bytes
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
        self.bytes = 0;
    }
}

#[cfg(test)]
#[path = "undo_tests.rs"]
mod tests;
