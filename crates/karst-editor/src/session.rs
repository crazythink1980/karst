//! `DocumentSession`：文档编辑会话（文档 + 撤销栈 + 分配器 + 光标 + 待写 journal + 版本）。
//!
//! 独立于 egui 和文件 IO；`EditorView` 只负责输入翻译与渲染，会话层可被未来
//! AI/剪藏/同步等非 UI 路径复用。

use karst_core::{Command, CommandEffect, Document, EditorSelectionSnapshot, KarstError};

use crate::doc_handler::DocHandler;
use crate::ids::BlockIdAllocator;

/// 一条待写 journal 的记录：命令批次 + 应用后 `BlockId` 分配器的下一个值。
///
/// `next_block_id` 用于 journal 回放时对齐分配器（否则 `SplitBlock` / 撤销回退 /
/// 预分配造成的 ID 序列在回放时会与运行时不同，后续命令引用新 BlockId 就会找不到块）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JournalRecord {
    pub cmds: Vec<Command>,
    pub next_block_id: u64,
}

/// 编辑会话：封装 `DocHandler`，维护文档版本与待写 journal 队列。
#[derive(Clone, Debug)]
pub struct DocumentSession {
    handler: DocHandler,
    revision: u64,
    journal_pending: Vec<JournalRecord>,
}

impl DocumentSession {
    pub fn new(document: Document, block_ids: BlockIdAllocator) -> Self {
        Self {
            handler: DocHandler::new(document, block_ids),
            revision: 1,
            journal_pending: Vec::new(),
        }
    }

    /// 文档内容版本：每次内容变更递增，供上层缓存派生数据（标题/列表等）。
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn document(&self) -> &Document {
        self.handler.document()
    }

    pub fn document_mut(&mut self) -> &mut Document {
        self.handler.document_mut()
    }

    pub fn cursor(&self) -> &EditorSelectionSnapshot {
        self.handler.cursor()
    }

    pub fn set_cursor(&mut self, snapshot: EditorSelectionSnapshot) {
        self.handler.set_cursor(snapshot);
    }

    /// 在当前文档的克隆上试算批次（不改变真实会话、revision 或 journal 队列）。
    pub fn validate_batch(&self, commands: Vec<Command>) -> Result<Vec<CommandEffect>, KarstError> {
        self.handler.validate_batch(commands)
    }

    pub fn apply_batch(
        &mut self,
        commands: Vec<Command>,
    ) -> Result<Vec<CommandEffect>, KarstError> {
        let effects = self.handler.apply_batch(commands)?;
        if effects.iter().any(|effect| effect.content_changed) {
            self.revision = self.revision.wrapping_add(1);
            if let Some(batch) = self.handler.last_applied_batch() {
                self.journal_pending.push(JournalRecord {
                    cmds: batch.to_vec(),
                    next_block_id: self.handler.next_block_id(),
                });
            }
        }
        Ok(effects)
    }

    /// 应用 AI 提案批次（含同一个原子撤销批次内的 AI 标记写入）。
    pub fn apply_ai_batch(
        &mut self,
        commands: Vec<Command>,
    ) -> Result<Vec<CommandEffect>, KarstError> {
        let effects = self.handler.apply_ai_batch(commands)?;
        if effects.iter().any(|effect| effect.content_changed) {
            self.revision = self.revision.wrapping_add(1);
            if let Some(batch) = self.handler.last_applied_batch() {
                self.journal_pending.push(JournalRecord {
                    cmds: batch.to_vec(),
                    next_block_id: self.handler.next_block_id(),
                });
            }
        }
        Ok(effects)
    }

    pub fn undo(&mut self) -> Result<Option<Vec<CommandEffect>>, KarstError> {
        let result = self.handler.undo()?;
        if let Some(effects) = &result {
            if effects.iter().any(|effect| effect.content_changed) {
                self.revision = self.revision.wrapping_add(1);
            }
            if let Some(batch) = self.handler.last_applied_batch() {
                self.journal_pending.push(JournalRecord {
                    cmds: batch.to_vec(),
                    next_block_id: self.handler.next_block_id(),
                });
            }
        }
        Ok(result)
    }

    pub fn redo(&mut self) -> Result<Option<Vec<CommandEffect>>, KarstError> {
        let result = self.handler.redo()?;
        if let Some(effects) = &result {
            if effects.iter().any(|effect| effect.content_changed) {
                self.revision = self.revision.wrapping_add(1);
            }
            if let Some(batch) = self.handler.last_applied_batch() {
                self.journal_pending.push(JournalRecord {
                    cmds: batch.to_vec(),
                    next_block_id: self.handler.next_block_id(),
                });
            }
        }
        Ok(result)
    }

    pub fn can_undo(&self) -> bool {
        self.handler.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.handler.can_redo()
    }

    pub fn alloc_block_id(&mut self) -> karst_core::BlockId {
        self.handler.alloc_block_id()
    }

    pub fn next_block_id(&self) -> u64 {
        self.handler.next_block_id()
    }

    pub fn sync_block_id_allocator(&mut self, next: u64) {
        self.handler.sync_block_id_allocator(next);
    }

    pub fn reset_history(&mut self) {
        self.handler.reset_history();
    }

    pub fn last_applied_batch(&self) -> Option<&[Command]> {
        self.handler.last_applied_batch()
    }

    pub fn take_journal_records(&mut self) -> Vec<JournalRecord> {
        std::mem::take(&mut self.journal_pending)
    }

    pub fn take_journal_batches(&mut self) -> Vec<Vec<Command>> {
        std::mem::take(&mut self.journal_pending)
            .into_iter()
            .map(|record| record.cmds)
            .collect()
    }
}
