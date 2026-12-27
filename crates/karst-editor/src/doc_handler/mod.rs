//! `DocHandler`：命令处理器、撤销/重做与文档不变量（DESIGN.md §8）。

use karst_core::{
    AI_MARKER, AppliedRecord, BlockId, Command, CommandEffect, CommandHandler, Cursor, Document,
    EditorSelectionSnapshot, KarstError, has_ai_marker, kind_supports_ai_marker, now_utc,
    strip_ai_marker, visible_char_len,
};

use crate::ids::BlockIdAllocator;
use crate::undo::UndoStack;

mod block;
mod inline;
mod meta;
mod text;
mod validation;

#[cfg(test)]
mod tests;

use validation::char_count;
pub use validation::check_invariants;

/// 命令处理器：持有文档、撤销栈、`BlockId` 分配器、最近一次记录与编辑器光标状态。
#[derive(Clone, Debug)]
pub struct DocHandler {
    document: Document,
    undo_stack: UndoStack,
    last_applied: Option<AppliedRecord>,
    block_ids: BlockIdAllocator,
    /// 编辑器光标/选区状态（由 `set_cursor` 与 apply/undo/redo 的 `cursor_hint` 维护）
    current_cursor: EditorSelectionSnapshot,
    /// 最近一次成功 apply/apply_batch/undo/redo 实际提交的批次（供上层写 journal）
    last_applied_batch: Option<Vec<Command>>,
}

impl DocHandler {
    /// 用给定文档与 `BlockId` 分配器创建处理器（撤销栈使用默认深度，光标为空）。
    pub fn new(document: Document, block_ids: BlockIdAllocator) -> Self {
        Self {
            document,
            undo_stack: UndoStack::with_default_depth(),
            last_applied: None,
            block_ids,
            current_cursor: EditorSelectionSnapshot::default(),
            last_applied_batch: None,
        }
    }

    /// 用指定撤销栈深度创建（测试/特殊场景，光标为空）。
    pub fn with_undo_depth(
        document: Document,
        block_ids: BlockIdAllocator,
        max_depth: usize,
    ) -> Self {
        Self {
            document,
            undo_stack: UndoStack::new(max_depth),
            last_applied: None,
            block_ids,
            current_cursor: EditorSelectionSnapshot::default(),
            last_applied_batch: None,
        }
    }

    /// 原子试算副本：只复制文档/分配器/光标，不复制撤销栈（撤销栈可能有上千条记录）。
    fn trial(&self) -> Self {
        Self {
            document: self.document.clone(),
            undo_stack: UndoStack::new(1),
            last_applied: None,
            block_ids: self.block_ids.clone(),
            current_cursor: self.current_cursor.clone(),
            last_applied_batch: None,
        }
    }

    /// 当前光标/选区快照。
    pub fn cursor(&self) -> &EditorSelectionSnapshot {
        &self.current_cursor
    }

    /// UI 层的点击/方向键等光标移动通过此方法告知 `DocHandler`。
    ///
    /// 只改光标状态：不推撤销栈、不更新 `last_applied`、不把文档标脏。
    pub fn set_cursor(&mut self, snapshot: EditorSelectionSnapshot) {
        self.current_cursor = snapshot;
    }

    /// 当前文档（只读）。
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// 当前文档（可变）：仅供外部整篇替换（如 M2 外部变更重载）。
    /// 替换后调用方应调用 [`DocHandler::reset_history`] 清空撤销栈。
    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.document
    }

    /// 清空撤销/重做栈与 `last_applied`（外部整篇替换文档后调用）。
    pub fn reset_history(&mut self) {
        self.undo_stack.clear();
        self.last_applied = None;
        self.last_applied_batch = None;
    }

    /// 最近一次成功 `apply` / `apply_batch` / `undo` / `redo` 实际提交到文档的命令批次
    /// （`apply_batch` 的 forward；`undo` 的 inverse 应用序列；`redo` 的 forward）。
    /// 上层（`karst-ui`）据此调用 `Backend::record_applied` 写 journal。
    pub fn last_applied_batch(&self) -> Option<&[Command]> {
        self.last_applied_batch.as_deref()
    }

    /// 下一个将分配的 BlockId 原始值（随 journal 记录，用于回放时对齐分配器）。
    pub fn next_block_id(&self) -> u64 {
        self.block_ids.current()
    }

    /// 把 `BlockId` 分配器对齐到 `next`（journal 回放用）。
    ///
    /// 不会低于“文档现有最大 BlockId + 1”，避免回放时分配到已存在的块 ID；
    /// 正常运行时分配器由 `SplitBlock`/`alloc_block_id`/撤销回退维护，不需要调用本方法。
    pub fn sync_block_id_allocator(&mut self, next: u64) {
        let max_existing = self
            .document
            .blocks
            .iter()
            .map(|b| b.id.0)
            .max()
            .unwrap_or(0);
        let min_next = max_existing.saturating_add(1);
        self.block_ids.set_next(next.max(min_next));
    }

    /// 预分配一个 `BlockId`（供 `InputContext::new_block_id` 等调用方在构造命令批次前使用）。
    ///
    /// 注意：预分配会推进分配器；若该 ID 最终没有被放进命令，它只是被跳过（不影响正确性）。
    /// `undo` 的分配器回退只按 forward 中 `SplitBlock` 的个数计数，不包含预分配。
    pub fn alloc_block_id(&mut self) -> BlockId {
        self.block_ids.alloc()
    }

    pub fn can_undo(&self) -> bool {
        self.undo_stack.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.undo_stack.can_redo()
    }

    /// 在克隆的试算处理器上验证批次（不改变文档、撤销栈、分配器、光标或 last_applied）。
    ///
    /// 供 AI 提案/外部批次预览使用：任一命令非法即整体失败，调用方不得据此修改真实文档。
    pub fn validate_batch(&self, commands: Vec<Command>) -> Result<Vec<CommandEffect>, KarstError> {
        let mut trial = self.trial();
        trial.apply_batch(commands)
    }

    /// 原子批次应用：要么全成功要么文档不变。成功后作为**一条** `AppliedRecord`
    /// 推入撤销栈（`forward` = `commands`）。
    ///
    /// 返回每条命令的 `CommandEffect`（顺序与 `commands` 一致）。
    /// 空批次：直接返回空 `Vec`，不推撤销栈，不改 `last_applied`。
    ///
    /// 实现（M0）：克隆当前处理器做试算，全部成功后再替换文档与分配器；
    /// 任一命令失败则整体回滚（原状态不变）。
    pub fn apply_batch(
        &mut self,
        commands: Vec<Command>,
    ) -> Result<Vec<CommandEffect>, KarstError> {
        if commands.is_empty() {
            return Ok(Vec::new());
        }
        let cursor_before = self.current_cursor.clone();
        let mut trial = self.trial();
        let alloc_before = trial.block_ids.current();
        let mut effects = Vec::with_capacity(commands.len());
        let mut inverses_per_cmd: Vec<Vec<Command>> = Vec::with_capacity(commands.len());
        for cmd in &commands {
            let (effect, inverse) = trial.apply_one(cmd)?;
            effects.push(effect);
            inverses_per_cmd.push(inverse);
        }
        let allocated_block_ids = trial.block_ids.current().saturating_sub(alloc_before);
        // 全部成功：提交 trial 的文档与分配器状态（无操作批次也不会改变它们）
        self.document = trial.document;
        self.block_ids = trial.block_ids;

        // 整批都没有实际变化：不入撤销栈、不更新 last_applied、不改光标（上一条有效记录保持不变）
        if !effects.iter().any(|e| e.content_changed) {
            return Ok(effects);
        }

        // 光标：若最后一个 effect 带 cursor_hint 则移到该处（清空选区），否则保持不变
        if let Some(hint) = effects.last().and_then(|e| e.cursor_hint) {
            self.current_cursor = EditorSelectionSnapshot {
                cursor: Some(hint),
                selection: None,
            };
        }
        let cursor_after = self.current_cursor.clone();
        self.last_applied_batch = Some(commands.clone());

        // 撤销序列：批次内各命令的逆按 forward 的逆序拼接
        let inverse: Vec<Command> = inverses_per_cmd.into_iter().rev().flatten().collect();
        let record = AppliedRecord {
            forward: commands.clone(),
            inverse,
            cursor_before,
            cursor_after,
            allocated_block_ids,
        };
        // invert 的单条查询只对“最近一次成功且有变化的单条命令”有效
        if commands.len() == 1 {
            self.undo_stack.push(record.clone());
            self.last_applied = Some(record);
        } else {
            self.undo_stack.push(record);
            self.last_applied = None;
        }
        Ok(effects)
    }

    /// 应用 AI 提案批次：在同一个原子撤销记录中为被 AI 修改/拆出的块追加
    /// `<!-- karst:ai -->` 标记（仅 Paragraph/Heading/ListItem/Quote 且非空、未带标记）。
    ///
    /// 先克隆试算取得每条命令的效果与新建块 ID，再拼上标记命令一次性提交，
    /// 因此撤销/重做/journal 回放都作为完整批次重现。
    pub fn apply_ai_batch(
        &mut self,
        commands: Vec<Command>,
    ) -> Result<Vec<CommandEffect>, KarstError> {
        if commands.is_empty() {
            return Ok(Vec::new());
        }
        let mut trial = self.trial();
        let mut effects = Vec::with_capacity(commands.len());
        for cmd in &commands {
            let (effect, _inverse) = trial.apply_one(cmd)?;
            effects.push(effect);
        }
        let mut targets: Vec<BlockId> = Vec::new();
        let mut add_target = |id: BlockId| {
            if !targets.contains(&id) {
                targets.push(id);
            }
        };
        for (cmd, effect) in commands.iter().zip(effects.iter()) {
            if !effect.content_changed {
                continue;
            }
            match cmd {
                Command::SetBlockKind { block, .. }
                | Command::MergeBlock { block }
                | Command::ExitBlock { block } => add_target(*block),
                Command::InsertText { at, .. } => add_target(at.block),
                Command::DeleteRange { start, .. } => add_target(start.block),
                Command::SplitBlock { at } => {
                    add_target(at.block);
                    for id in &effect.created_blocks {
                        add_target(*id);
                    }
                }
                Command::InsertBlock { block, .. } => add_target(block.id),
                _ => {}
            }
        }
        let mut marker_commands = Vec::new();
        for id in targets {
            let Some(block) = trial.document.blocks.iter().find(|b| b.id == id) else {
                continue;
            };
            if !kind_supports_ai_marker(&block.kind) || has_ai_marker(&block.text) {
                continue;
            }
            let visible = strip_ai_marker(&block.text);
            if visible.is_empty() {
                continue;
            }
            marker_commands.push(Command::InsertText {
                at: Cursor {
                    block: id,
                    offset: char_count(visible),
                },
                text: AI_MARKER.to_owned(),
            });
        }
        let mut final_commands = commands;
        final_commands.extend(marker_commands);
        let effects = self.apply_batch(final_commands)?;
        // 标记命令的 cursor_hint 落在标记之后；把光标夹回可见文本末尾（标记区间不可落光标）。
        if let Some(cursor) = self.current_cursor.cursor.as_mut()
            && let Some(block) = self.document.blocks.iter().find(|b| b.id == cursor.block)
        {
            cursor.offset = cursor.offset.min(visible_char_len(&block.text));
        }
        if let Some(selection) = self.current_cursor.selection.as_mut() {
            for endpoint in [&mut selection.anchor, &mut selection.focus] {
                if let Some(block) = self.document.blocks.iter().find(|b| b.id == endpoint.block) {
                    endpoint.offset = endpoint.offset.min(visible_char_len(&block.text));
                }
            }
        }
        Ok(effects)
    }

    /// 撤销一层。没有可撤销记录时返回 `Ok(None)`。
    ///
    /// 应用栈顶记录的 `inverse`（按 `Vec` 顺序逐条 apply；不再入撤销栈），
    /// 成功后将原记录推入 redo 栈，并把 `last_applied` 清空。
    /// 若 `inverse` 中任一命令 apply 失败，文档、撤销栈均保持调用前状态，返回错误。
    pub fn undo(&mut self) -> Result<Option<Vec<CommandEffect>>, KarstError> {
        let Some(record) = self.undo_stack.last_undo().cloned() else {
            return Ok(None);
        };
        let mut trial = self.trial();
        let mut effects = Vec::with_capacity(record.inverse.len());
        for cmd in &record.inverse {
            let (effect, _) = trial.apply_one(cmd)?;
            effects.push(effect);
        }
        // 成功：提交文档，把记录从 undo 弹到 redo。
        // 同时把分配器计数回退（记录批次实际消耗的 ID 数，含 SplitBlock/ExitBlock）：
        // 这样 redo 重放 forward 时会重新得到与原先相同的 BlockId，
        // 后续 forward 命令对该 ID 的引用才能继续有效。
        self.document = trial.document;
        self.block_ids = trial.block_ids;
        self.block_ids.rewind(record.allocated_block_ids);
        // 光标恢复到应用该记录之前的状态
        self.current_cursor = record.cursor_before.clone();
        // 撤销实际应用的批次 = record.inverse（用于 journal）
        self.last_applied_batch = Some(record.inverse.clone());
        if let Some(rec) = self.undo_stack.pop_undo() {
            self.undo_stack.push_redo(rec);
        }
        self.last_applied = None;
        Ok(Some(effects))
    }

    /// 重做一层。没有可重做记录时返回 `Ok(None)`。
    ///
    /// 应用栈顶 redo 记录的 `forward`，重新生成 inverse 后经 `push_after_redo`
    /// 推回 undo 栈（redo 栈中其余记录保持可用）；`last_applied` 清空。
    /// 任一命令失败时文档、撤销/重做栈保持调用前状态，返回错误。
    pub fn redo(&mut self) -> Result<Option<Vec<CommandEffect>>, KarstError> {
        let Some(record) = self.undo_stack.last_redo().cloned() else {
            return Ok(None);
        };
        let mut trial = self.trial();
        let alloc_before = trial.block_ids.current();
        let mut effects = Vec::with_capacity(record.forward.len());
        let mut inverses_per_cmd: Vec<Vec<Command>> = Vec::with_capacity(record.forward.len());
        for cmd in &record.forward {
            let (effect, inverse) = trial.apply_one(cmd)?;
            effects.push(effect);
            inverses_per_cmd.push(inverse);
        }
        let allocated_block_ids = trial.block_ids.current().saturating_sub(alloc_before);
        self.document = trial.document;
        self.block_ids = trial.block_ids;
        // 光标恢复到该记录应用之后的状态
        self.current_cursor = record.cursor_after.clone();
        // 重做实际应用的批次 = record.forward（用于 journal）
        self.last_applied_batch = Some(record.forward.clone());
        if let Some(rec) = self.undo_stack.pop_redo() {
            let inverse: Vec<Command> = inverses_per_cmd.into_iter().rev().flatten().collect();
            let new_record = AppliedRecord {
                forward: rec.forward,
                inverse,
                cursor_before: rec.cursor_before,
                cursor_after: rec.cursor_after,
                allocated_block_ids,
            };
            self.undo_stack.push_after_redo(new_record);
        }
        self.last_applied = None;
        Ok(Some(effects))
    }

    /// 单条命令 apply 的统一入口：先执行命令逻辑，再按需更新时间戳并校验不变量。
    fn apply_one(&mut self, cmd: &Command) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        let (effect, inverse) = self.apply_inner(cmd)?;
        if effect.content_changed {
            self.document.meta.updated = now_utc();
            debug_assert!(
                check_invariants(&self.document).is_ok(),
                "内部错误：命令 {cmd:?} 破坏了文档不变量：{:?}",
                check_invariants(&self.document)
            );
        }
        Ok((effect, inverse))
    }

    fn apply_inner(&mut self, cmd: &Command) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        match cmd {
            Command::InsertText { at, text } => self.cmd_insert_text(at, text),
            Command::DeleteRange { start, end } => self.cmd_delete_range(start, end),
            Command::SplitBlock { at } => self.cmd_split_block(at),
            Command::MergeBlock { block } => self.cmd_merge_block(block),
            Command::SetBlockKind { block, kind } => self.cmd_set_block_kind(block, kind),
            Command::InsertBlock { after, block } => self.cmd_insert_block(after, block),
            Command::DeleteBlock { block } => self.cmd_delete_block(block),
            Command::MoveBlock { block, to } => self.cmd_move_block(block, to),
            Command::SetMeta { key, value } => self.cmd_set_meta(key, value),
            Command::ToggleInlineFormat { kind } => self.cmd_toggle_inline_format(*kind),
            Command::SetListItemChecked { block, checked } => {
                self.cmd_set_list_item_checked(block, *checked)
            }
            Command::ExitBlock { block } => self.cmd_exit_block(block),
        }
    }

    pub(crate) fn find_block(&self, block: BlockId) -> Result<usize, KarstError> {
        self.document
            .blocks
            .iter()
            .position(|b| b.id == block)
            .ok_or(KarstError::BlockNotFound { block })
    }

    /// 校验光标：块存在且 `offset <= 块文本字符数`；返回块下标。
    pub(crate) fn validate_cursor(&self, cursor: &Cursor) -> Result<usize, KarstError> {
        let idx = self.find_block(cursor.block)?;
        let len = char_count(&self.document.blocks[idx].text);
        if cursor.offset > len {
            return Err(KarstError::CursorOutOfBounds {
                block: cursor.block,
                offset: cursor.offset,
                len,
            });
        }
        Ok(idx)
    }
}

impl CommandHandler for DocHandler {
    /// 单条命令应用：成功时作为“1 条命令的批次”推入撤销栈并成为 `last_applied`。
    fn apply(&mut self, cmd: &Command) -> Result<CommandEffect, KarstError> {
        let cursor_before = self.current_cursor.clone();
        let alloc_before = self.block_ids.current();
        let (effect, inverse) = self.apply_one(cmd)?;
        let allocated_block_ids = self.block_ids.current().saturating_sub(alloc_before);
        if !effect.content_changed {
            // 无操作：不入撤销栈、不更新 last_applied、不改光标（上一条有效记录保持不变）
            return Ok(effect);
        }
        // 光标：有 cursor_hint 则移到该处（清空选区），否则保持不变
        if let Some(hint) = effect.cursor_hint {
            self.current_cursor = EditorSelectionSnapshot {
                cursor: Some(hint),
                selection: None,
            };
        }
        let cursor_after = self.current_cursor.clone();
        self.last_applied_batch = Some(vec![cmd.clone()]);
        let record = AppliedRecord {
            forward: vec![cmd.clone()],
            inverse,
            cursor_before,
            cursor_after,
            allocated_block_ids,
        };
        self.undo_stack.push(record.clone());
        self.last_applied = Some(record);
        Ok(effect)
    }

    /// 仅当最近一次成功应用是单条命令且等于 `cmd`，且其逆恰好是单条命令时返回该逆；
    /// 复合逆、历史命令、非单条批次之后一律返回 `None`（撤销栈不使用本方法）。
    fn invert(&self, cmd: &Command) -> Option<Command> {
        let rec = self.last_applied.as_ref()?;
        if rec.forward.len() != 1 || rec.forward.first()? != cmd {
            return None;
        }
        if rec.inverse.len() == 1 {
            rec.inverse.first().cloned()
        } else {
            None
        }
    }
}
