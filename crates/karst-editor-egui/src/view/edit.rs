//! 文本批量输入与行内格式切换辅助。

use karst_core::{Block, BlockId, BlockKind, Command, Cursor};

use crate::input::block_allows_newline;

use super::EditorView;

impl EditorView {
    /// 当前 Enter 是否会自动补新 Paragraph：Divider 转换，或表格源码末尾空行退出表格。
    pub(crate) fn enter_needs_new_block_id(&self, cursor: &Cursor) -> bool {
        self.session
            .document()
            .blocks
            .iter()
            .find(|b| b.id == cursor.block)
            .is_some_and(|b| {
                let len = b.text.chars().count();
                (matches!(b.kind, BlockKind::Paragraph)
                    && (b.text == "---" || b.text == "***")
                    && cursor.offset == len)
                    || (matches!(b.kind, BlockKind::Table)
                        && b.text.ends_with('\n')
                        && cursor.offset == len)
            })
    }

    /// 手工输入转换出 Table/CodeBlock 时，如果转换后的块位于文件末尾，
    /// 在同一批命令里补一个空 Paragraph（表格语义上还要求后续可继续输入）。
    pub(crate) fn append_trailing_paragraph_to_conversion_batch(
        &mut self,
        cmds: &mut Vec<Command>,
    ) -> bool {
        let target = cmds.iter().rev().find_map(|command| match command {
            Command::SetBlockKind { block, kind }
                if matches!(kind, BlockKind::Table | BlockKind::CodeBlock { .. }) =>
            {
                Some((*block, kind.clone()))
            }
            _ => None,
        });
        let Some((target_id, kind)) = target else {
            return false;
        };
        let blocks = &self.session.document().blocks;
        let Some(index) = blocks.iter().position(|block| block.id == target_id) else {
            return false;
        };
        let deleted = |id: BlockId| {
            cmds.iter()
                .any(|command| matches!(command, Command::DeleteBlock { block } if *block == id))
        };
        if !blocks.iter().skip(index + 1).all(|block| deleted(block.id)) {
            return false;
        }
        let new_id = self.session.alloc_block_id();
        cmds.push(Command::InsertBlock {
            after: Some(target_id),
            block: Block {
                id: new_id,
                kind: BlockKind::Paragraph,
                text: String::new(),
            },
        });
        if matches!(kind, BlockKind::CodeBlock { .. }) {
            // 代码块创建后光标留在代码块内以继续输入代码；空段落只是出口。
            cmds.push(Command::InsertText {
                at: Cursor {
                    block: target_id,
                    offset: 0,
                },
                text: String::new(),
            });
        }
        true
    }

    /// 多行文本插入（IME Commit 含 `\n` 且当前块不允许换行时走这里）：
    /// 按 `\n` 拆段，逐段 `InsertText` / `SplitBlock`，每步从 `DocHandler` 读回最新光标。
    /// 返回是否有文档变更。
    pub(crate) fn apply_text_at_cursor(&mut self, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        let Some(cursor) = self.current_cursor() else {
            return false;
        };
        let allows_newline = self
            .session
            .document()
            .blocks
            .iter()
            .find(|b| b.id == cursor.block)
            .is_some_and(block_allows_newline);
        if allows_newline || !text.contains('\n') {
            return self.apply_and_report(vec![Command::InsertText {
                at: cursor,
                text: text.to_owned(),
            }]);
        }

        let mut changed = false;
        for (i, part) in text.split('\n').enumerate() {
            if i > 0 {
                let Some(c) = self.current_cursor() else {
                    return changed;
                };
                if !self.apply_and_report(vec![Command::SplitBlock { at: c }]) {
                    return changed;
                }
                changed = true;
            }
            if !part.is_empty() {
                let Some(c) = self.current_cursor() else {
                    return changed;
                };
                if !self.apply_and_report(vec![Command::InsertText {
                    at: c,
                    text: part.to_owned(),
                }]) {
                    return changed;
                }
                changed = true;
            }
        }
        changed
    }

    /// 切换当前任务列表项的勾选状态（Ctrl/Cmd+Shift+Enter）。
    pub(crate) fn toggle_current_task_checked(&mut self) -> bool {
        let Some(cursor) = self.current_cursor() else {
            return false;
        };
        let Some(block) = self.block_by_id(cursor.block) else {
            return false;
        };
        let BlockKind::ListItem {
            checked: Some(checked),
            ..
        } = &block.kind
        else {
            return false;
        };
        let new_checked = !*checked;
        self.apply_and_report(vec![Command::SetListItemChecked {
            block: cursor.block,
            checked: new_checked,
        }])
    }

    /// 应用一个批次并报告是否有内容变化（失败时返回 `false`；M1 不向上层暴露 show 内错误）。
    pub(crate) fn apply_and_report(&mut self, cmds: Vec<Command>) -> bool {
        match self.session.apply_batch(cmds) {
            Ok(effects) => effects.iter().any(|e| e.content_changed),
            Err(_) => false,
        }
    }

    /// 应用行内格式切换快捷键；返回是否发生内容变化。
    pub(crate) fn toggle_inline_format(&mut self, kind: karst_core::InlineKind) -> bool {
        self.apply_and_report(vec![Command::ToggleInlineFormat { kind }])
    }
}
