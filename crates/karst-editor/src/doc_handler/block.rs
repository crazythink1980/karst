//! 块类型转换、插入、删除与移动命令。

use karst_core::{
    AI_MARKER, Block, BlockId, BlockKind, Command, CommandEffect, Cursor, KarstError,
    has_ai_marker, kind_supports_ai_marker, strip_ai_marker, visible_char_len,
};

use super::DocHandler;
use super::validation::validate_block_shape;

impl DocHandler {
    pub(crate) fn cmd_set_block_kind(
        &mut self,
        block: &BlockId,
        kind: &BlockKind,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        let idx = self.find_block(*block)?;
        if let BlockKind::Heading(level) = kind
            && !(1..=6).contains(level)
        {
            return Err(KarstError::InvalidCommand {
                reason: format!("Heading 级别必须在 1..=6，得到 {level}"),
            });
        }
        if let BlockKind::ListItem {
            ordered: true,
            checked: Some(_),
            ..
        } = kind
        {
            return Err(KarstError::InvalidCommand {
                reason: "任务列表项必须是无序列表项（checked 仅用于 ordered = false）".to_owned(),
            });
        }
        let old_kind = self.document.blocks[idx].kind.clone();
        if old_kind == *kind {
            // 类型没变：无操作
            return Ok((CommandEffect::default(), Vec::new()));
        }
        let old_text = self.document.blocks[idx].text.clone();
        let new_text = if kind.is_divider() {
            // 转入 Divider：清空文本
            String::new()
        } else {
            let target_allows_newline = kind.allows_newline();
            if old_text.contains('\n') && !target_allows_newline {
                return Err(KarstError::InvalidCommand {
                    reason: "SetBlockKind 会把含换行的文本转入不支持换行的块".to_owned(),
                });
            }
            if kind_supports_ai_marker(kind) {
                old_text.clone()
            } else {
                // 目标块类型不能携带 AI 标记：剥离标记。
                strip_ai_marker(&old_text).to_owned()
            }
        };

        let text_changed = new_text != old_text;
        let new_len = new_text.chars().count();
        let block_ref = &mut self.document.blocks[idx];
        block_ref.kind = kind.clone();
        block_ref.text = new_text;

        let effect = CommandEffect {
            content_changed: true,
            ..CommandEffect::default()
        };
        // 撤销序列：先恢复原 kind（此时文本为空/原文本，均不违反不变量），
        // 若文本曾被清空再插入原文本。
        let mut inverse = vec![Command::SetBlockKind {
            block: *block,
            kind: old_kind,
        }];
        if text_changed {
            if new_len > 0 {
                inverse.push(Command::DeleteRange {
                    start: Cursor {
                        block: *block,
                        offset: 0,
                    },
                    end: Cursor {
                        block: *block,
                        offset: new_len,
                    },
                });
            }
            inverse.push(Command::InsertText {
                at: Cursor {
                    block: *block,
                    offset: 0,
                },
                text: old_text,
            });
        }
        Ok((effect, inverse))
    }

    pub(crate) fn cmd_set_list_item_checked(
        &mut self,
        block: &BlockId,
        checked: bool,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        let idx = self.find_block(*block)?;
        let BlockKind::ListItem {
            ordered: false,
            checked: Some(current),
            ..
        } = &mut self.document.blocks[idx].kind
        else {
            return Err(KarstError::InvalidCommand {
                reason: "SetListItemChecked 只能用于任务列表项".to_owned(),
            });
        };
        let old = *current;
        if old == checked {
            return Ok((CommandEffect::default(), Vec::new()));
        }
        *current = checked;
        let effect = CommandEffect {
            content_changed: true,
            ..CommandEffect::default()
        };
        let inverse = vec![Command::SetListItemChecked {
            block: *block,
            checked: old,
        }];
        Ok((effect, inverse))
    }

    pub(crate) fn cmd_exit_block(
        &mut self,
        block: &BlockId,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        let idx = self.find_block(*block)?;
        let old_kind = self.document.blocks[idx].kind.clone();
        let cursor_hint = Some(Cursor {
            block: *block,
            offset: 0,
        });
        match old_kind {
            BlockKind::ListItem {
                ordered,
                indent,
                checked,
                ..
            } => {
                if visible_char_len(&self.document.blocks[idx].text) != 0 {
                    return Err(KarstError::InvalidCommand {
                        reason: "ExitBlock 只能用于空列表项".to_owned(),
                    });
                }
                let new_kind = crate::block_policy::list_exit_kind(
                    &self.document.blocks,
                    idx,
                    ordered,
                    indent,
                    checked,
                );
                self.document.blocks[idx].kind = new_kind;
                let effect = CommandEffect {
                    cursor_hint,
                    content_changed: true,
                    ..CommandEffect::default()
                };
                let inverse = vec![Command::SetBlockKind {
                    block: *block,
                    kind: old_kind,
                }];
                Ok((effect, inverse))
            }
            BlockKind::Quote { .. } | BlockKind::Table => {
                let raw = self.document.blocks[idx].text.clone();
                let visible = strip_ai_marker(&raw).to_owned();
                let had_marker = has_ai_marker(&raw);
                if !visible.is_empty() && !visible.ends_with('\n') {
                    return Err(KarstError::InvalidCommand {
                        reason: "ExitBlock 的引用/Callout/表格必须以空行结尾".to_owned(),
                    });
                }
                if visible.is_empty() {
                    self.document.blocks[idx].kind = BlockKind::Paragraph;
                    let effect = CommandEffect {
                        cursor_hint,
                        content_changed: true,
                        ..CommandEffect::default()
                    };
                    let inverse = vec![Command::SetBlockKind {
                        block: *block,
                        kind: old_kind,
                    }];
                    return Ok((effect, inverse));
                }
                if visible == "\n" {
                    self.document.blocks[idx].text = if had_marker {
                        AI_MARKER.to_owned()
                    } else {
                        String::new()
                    };
                    self.document.blocks[idx].kind = BlockKind::Paragraph;
                    let effect = CommandEffect {
                        cursor_hint,
                        content_changed: true,
                        ..CommandEffect::default()
                    };
                    let inverse = vec![
                        Command::SetBlockKind {
                            block: *block,
                            kind: old_kind,
                        },
                        Command::InsertText {
                            at: Cursor {
                                block: *block,
                                offset: 0,
                            },
                            text: "\n".to_owned(),
                        },
                    ];
                    return Ok((effect, inverse));
                }
                // 尾随空行：去掉末尾换行，在其后拆出普通段落（保留 AI 标记）。
                let mut new_visible = visible;
                new_visible.pop();
                let remaining_len = new_visible.chars().count();
                self.document.blocks[idx].text = if had_marker {
                    format!("{new_visible}{AI_MARKER}")
                } else {
                    new_visible
                };
                let new_id = self.block_ids.alloc();
                self.document.blocks.insert(
                    idx + 1,
                    Block {
                        id: new_id,
                        kind: BlockKind::Paragraph,
                        text: String::new(),
                    },
                );
                let effect = CommandEffect {
                    created_blocks: vec![new_id],
                    cursor_hint: Some(Cursor {
                        block: new_id,
                        offset: 0,
                    }),
                    content_changed: true,
                    ..CommandEffect::default()
                };
                let inverse = vec![
                    Command::DeleteBlock { block: new_id },
                    Command::InsertText {
                        at: Cursor {
                            block: *block,
                            offset: remaining_len,
                        },
                        text: "\n".to_owned(),
                    },
                ];
                Ok((effect, inverse))
            }
            _ => Err(KarstError::InvalidCommand {
                reason: "ExitBlock 只能用于列表项、引用/Callout 或表格".to_owned(),
            }),
        }
    }

    pub(crate) fn cmd_insert_block(
        &mut self,
        after: &Option<BlockId>,
        block: &Block,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        validate_block_shape(block)?;
        let insert_idx = match after {
            Some(prev_id) => self.find_block(*prev_id)? + 1,
            None => 0,
        };
        if self.document.blocks.iter().any(|b| b.id == block.id) {
            return Err(KarstError::InvalidCommand {
                reason: format!("InsertBlock 的块 ID {} 在文档中已存在", block.id),
            });
        }
        self.document.blocks.insert(insert_idx, block.clone());
        let effect = CommandEffect {
            created_blocks: vec![block.id],
            removed_blocks: Vec::new(),
            cursor_hint: Some(Cursor {
                block: block.id,
                offset: 0,
            }),
            content_changed: true,
        };
        let inverse = vec![Command::DeleteBlock { block: block.id }];
        Ok((effect, inverse))
    }

    pub(crate) fn cmd_delete_block(
        &mut self,
        block: &BlockId,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        let idx = self.find_block(*block)?;

        if self.document.blocks.len() == 1 {
            // 唯一块：不产生空文档，退化为「清空并转为空 Paragraph」
            let old_kind = self.document.blocks[0].kind.clone();
            let old_text = self.document.blocks[0].text.clone();
            let changed = !matches!(old_kind, BlockKind::Paragraph) || !old_text.is_empty();
            let cursor_hint = Some(Cursor {
                block: *block,
                offset: 0,
            });
            if !changed {
                return Ok((
                    CommandEffect {
                        cursor_hint,
                        ..CommandEffect::default()
                    },
                    Vec::new(),
                ));
            }
            self.document.blocks[0].kind = BlockKind::Paragraph;
            self.document.blocks[0].text.clear();
            let effect = CommandEffect {
                cursor_hint,
                content_changed: true,
                ..CommandEffect::default()
            };
            // 撤销顺序：先恢复原 kind（此时文本为空，不违反换行约束），再插回原文本
            let mut inverse = Vec::new();
            if !matches!(old_kind, BlockKind::Paragraph) {
                inverse.push(Command::SetBlockKind {
                    block: *block,
                    kind: old_kind,
                });
            }
            if !old_text.is_empty() {
                inverse.push(Command::InsertText {
                    at: Cursor {
                        block: *block,
                        offset: 0,
                    },
                    text: old_text,
                });
            }
            return Ok((effect, inverse));
        }

        let removed = self.document.blocks.remove(idx);
        let prev = if idx == 0 {
            None
        } else {
            Some(self.document.blocks[idx - 1].id)
        };
        let effect = CommandEffect {
            created_blocks: Vec::new(),
            removed_blocks: vec![removed.id],
            cursor_hint: None,
            content_changed: true,
        };
        let inverse = vec![Command::InsertBlock {
            after: prev,
            block: removed,
        }];
        Ok((effect, inverse))
    }

    pub(crate) fn cmd_move_block(
        &mut self,
        block: &BlockId,
        to: &usize,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        let idx = self.find_block(*block)?;
        let len = self.document.blocks.len();
        if *to >= len {
            return Err(KarstError::InvalidCommand {
                reason: format!("MoveBlock 目标索引 {to} 越界（文档共 {len} 块）"),
            });
        }
        if *to == idx {
            // 原位移动：无操作（不入撤销栈、不更新 updated）
            return Ok((CommandEffect::default(), Vec::new()));
        }
        let moved = self.document.blocks.remove(idx);
        self.document.blocks.insert(*to, moved);
        let effect = CommandEffect {
            content_changed: true,
            ..CommandEffect::default()
        };
        let inverse = vec![Command::MoveBlock {
            block: *block,
            to: idx,
        }];
        Ok((effect, inverse))
    }
}
