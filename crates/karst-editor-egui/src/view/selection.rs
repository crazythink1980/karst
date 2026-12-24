//! 选区、剪贴板与列表缩进等编辑辅助。

use karst_core::{Block, BlockKind, Command, Cursor, EditorSelectionSnapshot};
use karst_markdown::parse_fragment;

use super::EditorView;

impl EditorView {
    /// 当前同块选区的文本；跨块或空选区返回 `None`。
    pub(crate) fn selected_text(&self) -> Option<String> {
        let selection = self.session.cursor().selection.as_ref()?;
        if selection.anchor.block != selection.focus.block {
            return None;
        }
        let block = self
            .session
            .document()
            .blocks
            .iter()
            .find(|b| b.id == selection.anchor.block)?;
        let len = block.text.chars().count();
        let lo = selection.anchor.offset.min(selection.focus.offset).min(len);
        let hi = selection.anchor.offset.max(selection.focus.offset).min(len);
        if lo >= hi {
            return None;
        }
        Some(block.text.chars().skip(lo).take(hi - lo).collect())
    }

    pub(crate) fn copy_selection(&self, ctx: &egui::Context) -> bool {
        if let Some(text) = self.selected_text() {
            ctx.copy_text(text);
            true
        } else {
            false
        }
    }

    /// 删除当前同块选区；成功返回是否有文档变更。
    pub(crate) fn delete_selection(&mut self) -> bool {
        let Some(selection) = self.session.cursor().selection.clone() else {
            return false;
        };
        if selection.anchor.block != selection.focus.block {
            return false;
        }
        let block_id = selection.anchor.block;
        let Some(block) = self
            .session
            .document()
            .blocks
            .iter()
            .find(|b| b.id == block_id)
        else {
            return false;
        };
        let len = block.text.chars().count();
        let lo = selection.anchor.offset.min(selection.focus.offset).min(len);
        let hi = selection.anchor.offset.max(selection.focus.offset).min(len);
        if lo >= hi {
            return false;
        }
        let start = Cursor {
            block: block_id,
            offset: lo,
        };
        let end = Cursor {
            block: block_id,
            offset: hi,
        };
        let changed = self.apply_and_report(vec![Command::DeleteRange { start, end }]);
        if changed {
            self.session.set_cursor(EditorSelectionSnapshot {
                cursor: Some(start),
                selection: None,
            });
        }
        changed
    }

    /// 列表项缩进/反缩进（Tab / Shift+Tab）；子树一起移动。
    ///
    /// - 前进一级要求前面有同层或更浅层的前一个列表项，避免首项凭空缩进；
    /// - 后退一级在顶层无操作；
    /// - 有序项进入新层级时编号从 1 开始；其余项保留存储序号，显示编号由
    ///   `list_item_numbers` 重新派生。
    pub(crate) fn indent_list_item(&mut self, delta: i8) -> bool {
        if delta == 0 {
            return false;
        }
        let Some(cursor) = self.current_cursor() else {
            return false;
        };
        let blocks = &self.session.document().blocks;
        let Some(index) = blocks.iter().position(|b| b.id == cursor.block) else {
            return false;
        };
        let BlockKind::ListItem {
            ordered,
            indent,
            checked,
            ..
        } = &blocks[index].kind
        else {
            return false;
        };
        let ordered = *ordered;
        let checked = *checked;
        let current_indent = *indent;
        if delta > 0 {
            if current_indent == u8::MAX {
                return false;
            }
            let Some(previous) = index.checked_sub(1).and_then(|idx| blocks.get(idx)) else {
                return false;
            };
            let previous_indent = match &previous.kind {
                BlockKind::ListItem { indent, .. } => *indent,
                _ => return false,
            };
            if previous_indent < current_indent {
                return false;
            }
        } else if current_indent == 0 {
            return false;
        }

        let new_indent = if delta > 0 {
            current_indent + 1
        } else {
            current_indent - 1
        };
        let mut commands = vec![Command::SetBlockKind {
            block: cursor.block,
            kind: BlockKind::ListItem {
                ordered,
                indent: new_indent,
                number: if ordered { 1 } else { 0 },
                checked: if ordered { None } else { checked },
            },
        }];
        // 当前项的后代（后续且 indent > 当前层）随它一起迁移一级。
        for block in blocks.iter().skip(index + 1) {
            match &block.kind {
                BlockKind::ListItem {
                    ordered,
                    indent,
                    number,
                    checked,
                    ..
                } if *indent > current_indent => {
                    let target_indent = if delta > 0 {
                        indent.saturating_add(1)
                    } else {
                        indent.saturating_sub(1)
                    };
                    commands.push(Command::SetBlockKind {
                        block: block.id,
                        kind: BlockKind::ListItem {
                            ordered: *ordered,
                            indent: target_indent,
                            number: *number,
                            checked: *checked,
                        },
                    });
                }
                _ => break,
            }
        }
        self.apply_and_report(commands)
    }

    pub(crate) fn paste_text(&mut self, text: &str) -> bool {
        let mut changed = self.delete_selection();
        if text.is_empty() {
            return changed;
        }
        if !text.contains('\n') {
            changed |= self.apply_text_at_cursor(text);
            return changed;
        }
        changed |= self.paste_markdown_blocks(text);
        changed
    }

    /// 把一段 Markdown 作为块插入当前光标位置（即使只有一行也走块解析）。
    pub fn insert_markdown(&mut self, text: &str) -> bool {
        let mut changed = self.delete_selection();
        if text.is_empty() {
            return changed;
        }
        changed |= self.paste_markdown_blocks(text);
        changed
    }

    fn paste_markdown_blocks(&mut self, text: &str) -> bool {
        let mut changed = false;
        let Some(cursor) = self.current_cursor() else {
            return changed;
        };
        let (current_kind, prefix, suffix, old_len) = {
            let document = self.session.document();
            let Some(block) = document.blocks.iter().find(|b| b.id == cursor.block) else {
                return changed;
            };
            let len = block.text.chars().count();
            let offset = cursor.offset.min(len);
            (
                block.kind.clone(),
                block.text.chars().take(offset).collect::<String>(),
                block.text.chars().skip(offset).collect::<String>(),
                len,
            )
        };
        if matches!(
            current_kind,
            BlockKind::CodeBlock { .. } | BlockKind::Quote { .. } | BlockKind::Table
        ) {
            changed |= self.apply_text_at_cursor(text);
            return changed;
        }

        // 多行 Markdown 粘贴：解析成块，用一次批次替换当前块前后文并插入这些块。
        // 这样大段粘贴只克隆一次 DocHandler / 写一条 journal，且标题/列表/代码块
        // 等会按 Markdown 结构出现，而不是成为一大段纯文本。
        let parsed = parse_fragment(text);
        if parsed.is_empty() {
            changed |= self.apply_text_at_cursor(text);
            return changed;
        }
        let block_id = cursor.block;
        let use_current_as_first = prefix.is_empty();
        let prefix_len = prefix.chars().count();
        let suffix_id = if suffix.is_empty() {
            None
        } else {
            Some(self.session.alloc_block_id())
        };
        let mut parsed_ids = Vec::with_capacity(parsed.len());
        if use_current_as_first {
            parsed_ids.push(block_id);
            for _ in 1..parsed.len() {
                parsed_ids.push(self.session.alloc_block_id());
            }
        } else {
            for _ in 0..parsed.len() {
                parsed_ids.push(self.session.alloc_block_id());
            }
        }

        let mut commands = Vec::new();
        if use_current_as_first {
            if old_len > 0 {
                commands.push(Command::DeleteRange {
                    start: Cursor {
                        block: block_id,
                        offset: 0,
                    },
                    end: Cursor {
                        block: block_id,
                        offset: old_len,
                    },
                });
            }
            commands.push(Command::SetBlockKind {
                block: block_id,
                kind: parsed[0].kind.clone(),
            });
            if !parsed[0].text.is_empty() {
                commands.push(Command::InsertText {
                    at: Cursor {
                        block: block_id,
                        offset: 0,
                    },
                    text: parsed[0].text.clone(),
                });
            }
        } else if !suffix.is_empty() {
            commands.push(Command::DeleteRange {
                start: Cursor {
                    block: block_id,
                    offset: prefix_len,
                },
                end: Cursor {
                    block: block_id,
                    offset: old_len,
                },
            });
        }

        let mut last_id = block_id;
        let mut last_kind = if use_current_as_first {
            parsed[0].kind.clone()
        } else {
            current_kind.clone()
        };
        let mut last_text_len = if use_current_as_first {
            parsed[0].text.chars().count()
        } else {
            prefix_len
        };
        let first_insert = usize::from(use_current_as_first);
        for (index, parsed_block) in parsed.iter().enumerate().skip(first_insert) {
            let id = parsed_ids[index];
            commands.push(Command::InsertBlock {
                after: Some(last_id),
                block: Block {
                    id,
                    kind: parsed_block.kind.clone(),
                    text: parsed_block.text.clone(),
                },
            });
            last_id = id;
            last_kind = parsed_block.kind.clone();
            last_text_len = parsed_block.text.chars().count();
        }
        if let Some(id) = suffix_id {
            commands.push(Command::InsertBlock {
                after: Some(last_id),
                block: Block {
                    id,
                    kind: current_kind,
                    text: suffix,
                },
            });
        } else if !matches!(last_kind, BlockKind::Divider) {
            // 最后一条命令带 cursor hint；空 InsertText 不改变内容，只把光标放到粘贴末尾。
            commands.push(Command::InsertText {
                at: Cursor {
                    block: last_id,
                    offset: last_text_len,
                },
                text: String::new(),
            });
        }

        changed |= self.apply_and_report(commands);
        changed
    }
}
