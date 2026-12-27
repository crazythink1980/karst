//! 文本插入、删除与拆块/合并命令。

use karst_core::{
    AI_MARKER, Block, BlockId, BlockKind, Command, CommandEffect, Cursor, KarstError,
    has_ai_marker, kind_supports_ai_marker, strip_ai_marker, visible_char_len,
};

use super::DocHandler;
use super::validation::{byte_pos, char_count, split_at_char};

impl DocHandler {
    pub(crate) fn cmd_insert_text(
        &mut self,
        at: &Cursor,
        text: &str,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        let idx = self.validate_cursor(at)?;
        // Divider 没有可编辑文本（不变量 3）：任何 InsertText（含空文本）都拒绝
        if self.document.blocks[idx].kind.is_divider() {
            return Err(KarstError::InvalidCommand {
                reason: "Divider 不能 InsertText".to_owned(),
            });
        }
        if at.offset > visible_char_len(&self.document.blocks[idx].text) {
            return Err(KarstError::InvalidCommand {
                reason: "InsertText 不能落在 AI 标记内部".to_owned(),
            });
        }
        let allows_newline = self.document.blocks[idx].kind.allows_newline();
        if text.contains('\n') && !allows_newline {
            return Err(KarstError::InvalidCommand {
                reason: "InsertText 的文本含换行：仅 CodeBlock、Quote 与 Table 允许".to_owned(),
            });
        }
        if text.is_empty() {
            // 空文本：无操作
            let effect = CommandEffect {
                cursor_hint: Some(*at),
                ..CommandEffect::default()
            };
            return Ok((effect, Vec::new()));
        }

        let added = char_count(text);
        let block = &mut self.document.blocks[idx];
        let pos = byte_pos(&block.text, at.offset);
        block.text.insert_str(pos, text);

        let end = Cursor {
            block: at.block,
            offset: at.offset + added,
        };
        let effect = CommandEffect {
            cursor_hint: Some(end),
            content_changed: true,
            ..CommandEffect::default()
        };
        let inverse = vec![Command::DeleteRange { start: *at, end }];
        Ok((effect, inverse))
    }

    pub(crate) fn cmd_delete_range(
        &mut self,
        start: &Cursor,
        end: &Cursor,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        let s_idx = self.validate_cursor(start)?;
        let e_idx = self.validate_cursor(end)?;
        if (s_idx, start.offset) > (e_idx, end.offset) {
            return Err(KarstError::InvalidCommand {
                reason: "DeleteRange 的 start 在 end 之后".to_owned(),
            });
        }
        if s_idx == e_idx && start.offset == end.offset {
            // 空范围：无操作
            let effect = CommandEffect {
                cursor_hint: Some(*start),
                ..CommandEffect::default()
            };
            return Ok((effect, Vec::new()));
        }
        // 端点不能是 Divider（无文本块不能定义删除范围）
        if matches!(self.document.blocks[s_idx].kind, BlockKind::Divider)
            || matches!(self.document.blocks[e_idx].kind, BlockKind::Divider)
        {
            return Err(KarstError::InvalidCommand {
                reason: "DeleteRange 的端点不能位于 Divider 块上".to_owned(),
            });
        }

        if s_idx == e_idx {
            // 同一块内删除
            let block = &mut self.document.blocks[s_idx];
            let (bs, be) = (
                byte_pos(&block.text, start.offset),
                byte_pos(&block.text, end.offset),
            );
            let deleted: String = block.text[bs..be].to_owned();
            block.text.replace_range(bs..be, "");
            let effect = CommandEffect {
                cursor_hint: Some(*start),
                content_changed: true,
                ..CommandEffect::default()
            };
            let inverse = vec![Command::InsertText {
                at: *start,
                text: deleted,
            }];
            return Ok((effect, inverse));
        }

        // 跨块删除：先做不改动的校验与取材（按去 AI 标记后的可见文本计算，
        // 保留 AI 标记语义：合并结果末尾最多一个标记，逆操作精确恢复原文本）。
        let start_kind = self.document.blocks[s_idx].kind.clone();
        let start_allows_newline = start_kind.allows_newline();
        let start_raw = self.document.blocks[s_idx].text.clone();
        let end_raw = self.document.blocks[e_idx].text.clone();
        let start_visible = strip_ai_marker(&start_raw).to_owned();
        let end_visible = strip_ai_marker(&end_raw).to_owned();
        let had_start_marker = has_ai_marker(&start_raw);
        let had_end_marker = has_ai_marker(&end_raw);
        let start_offset = start.offset.min(char_count(&start_visible));
        let end_offset = end.offset.min(char_count(&end_visible));
        let (prefix, start_rest) = {
            let (p, r) = split_at_char(&start_visible, start_offset);
            (p.to_owned(), r.to_owned())
        };
        let end_suffix = {
            let (_, s) = split_at_char(&end_visible, end_offset);
            s.to_owned()
        };
        let removed_blocks: Vec<Block> = self.document.blocks[s_idx + 1..=e_idx].to_vec();
        if end_suffix.contains('\n') && !start_allows_newline {
            return Err(KarstError::InvalidCommand {
                reason: "DeleteRange 合并后会把换行留在不支持换行的块中".to_owned(),
            });
        }
        let merged_visible = format!("{prefix}{end_suffix}");
        let merged_has_marker = (had_start_marker || had_end_marker)
            && kind_supports_ai_marker(&start_kind)
            && !merged_visible.is_empty();
        let merged_text = if merged_has_marker {
            format!("{merged_visible}{AI_MARKER}")
        } else {
            merged_visible
        };

        // 执行：start 块保留 prefix + end_suffix (+ AI 标记)；其后的块（含 end 块）全部移除
        self.document.blocks[s_idx].text = merged_text;
        self.document.blocks.drain(s_idx + 1..=e_idx);

        let start_block_id = self.document.blocks[s_idx].id;
        let removed_ids: Vec<BlockId> = removed_blocks.iter().map(|b| b.id).collect();
        let effect = CommandEffect {
            created_blocks: Vec::new(),
            removed_blocks: removed_ids,
            cursor_hint: Some(Cursor {
                block: start_block_id,
                offset: start_offset,
            }),
            content_changed: true,
        };

        // 撤销序列（按应用顺序）：
        // 1) 从 start 块删掉并入的 end 后缀（及合并产生的标记）；
        // 2) 还原 start 块被删的剩余文本；3) 补回 start 块原有的 AI 标记；
        // 4) 依次把被移除的块（中间块 + end 块）插回原位置（保持原 ID/类型/文本）。
        let mut inverse = Vec::new();
        let suffix_chars = char_count(&end_suffix)
            + if merged_has_marker {
                char_count(AI_MARKER)
            } else {
                0
            };
        if suffix_chars > 0 {
            inverse.push(Command::DeleteRange {
                start: Cursor {
                    block: start_block_id,
                    offset: start_offset,
                },
                end: Cursor {
                    block: start_block_id,
                    offset: start_offset + suffix_chars,
                },
            });
        }
        if !start_rest.is_empty() {
            inverse.push(Command::InsertText {
                at: Cursor {
                    block: start_block_id,
                    offset: start_offset,
                },
                text: start_rest.clone(),
            });
        }
        if had_start_marker {
            inverse.push(Command::InsertText {
                at: Cursor {
                    block: start_block_id,
                    offset: start_offset + char_count(&start_rest),
                },
                text: AI_MARKER.to_owned(),
            });
        }
        let mut prev = start_block_id;
        for block in &removed_blocks {
            inverse.push(Command::InsertBlock {
                after: Some(prev),
                block: block.clone(),
            });
            prev = block.id;
        }
        Ok((effect, inverse))
    }

    pub(crate) fn cmd_split_block(
        &mut self,
        at: &Cursor,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        let idx = self.validate_cursor(at)?;
        let original_kind = self.document.blocks[idx].kind.clone();
        if matches!(original_kind, BlockKind::Divider) {
            return Err(KarstError::InvalidCommand {
                reason: "Divider 不能 SplitBlock".to_owned(),
            });
        }
        let new_id = self.block_ids.alloc();
        let new_kind = crate::block_policy::next_kind_after_split(&original_kind);
        let raw = self.document.blocks[idx].text.clone();
        let visible = strip_ai_marker(&raw).to_owned();
        let had_marker = raw.len() != visible.len();
        let offset = at.offset.min(char_count(&visible));
        let (left, right) = {
            let (l, r) = split_at_char(&visible, offset);
            (l.to_owned(), r.to_owned())
        };
        // 原块保留 AI 标记（它被 AI 修改过）；拆出的新块是用户拆分结果，不带标记。
        let original_text = if had_marker && kind_supports_ai_marker(&original_kind) {
            format!("{left}{AI_MARKER}")
        } else {
            left.clone()
        };
        self.document.blocks[idx].text = original_text;
        self.document.blocks.insert(
            idx + 1,
            Block {
                id: new_id,
                kind: new_kind,
                text: right.clone(),
            },
        );

        let effect = CommandEffect {
            created_blocks: vec![new_id],
            removed_blocks: Vec::new(),
            cursor_hint: Some(Cursor {
                block: new_id,
                offset: 0,
            }),
            content_changed: true,
        };
        // 撤销序列：把右半可见文本插回原块（位于原标记之前），再删除新块。
        let mut inverse = Vec::new();
        if !right.is_empty() {
            inverse.push(Command::InsertText {
                at: Cursor {
                    block: at.block,
                    offset,
                },
                text: right,
            });
        }
        inverse.push(Command::DeleteBlock { block: new_id });
        Ok((effect, inverse))
    }

    pub(crate) fn cmd_merge_block(
        &mut self,
        block: &BlockId,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        let idx = self.find_block(*block)?;
        if self.document.blocks[idx].kind.is_divider() {
            return Err(KarstError::InvalidCommand {
                reason: "MergeBlock 的前块不能是 Divider".to_owned(),
            });
        }
        if idx + 1 >= self.document.blocks.len() {
            return Err(KarstError::InvalidCommand {
                reason: "MergeBlock 需要后继块".to_owned(),
            });
        }
        let successor = self.document.blocks[idx + 1].clone();
        let first_kind = self.document.blocks[idx].kind.clone();
        let first_raw = self.document.blocks[idx].text.clone();
        let first_visible = strip_ai_marker(&first_raw).to_owned();
        let had_first_marker = has_ai_marker(&first_raw);
        let boundary = char_count(&first_visible);
        let cursor_hint = Some(Cursor {
            block: *block,
            offset: boundary,
        });

        if matches!(successor.kind, BlockKind::Divider) {
            // 后继是 Divider：只删 Divider，不合并文本
            self.document.blocks.remove(idx + 1);
            let effect = CommandEffect {
                removed_blocks: vec![successor.id],
                cursor_hint,
                content_changed: true,
                ..CommandEffect::default()
            };
            let inverse = vec![Command::InsertBlock {
                after: Some(*block),
                block: successor,
            }];
            return Ok((effect, inverse));
        }

        let successor_visible = strip_ai_marker(&successor.text).to_owned();
        let had_successor_marker = has_ai_marker(&successor.text);
        let block_allows_newline = first_kind.allows_newline();
        if successor_visible.contains('\n') && !block_allows_newline {
            return Err(KarstError::InvalidCommand {
                reason: "MergeBlock 会把换行带入不支持换行的块".to_owned(),
            });
        }

        let merged_visible = format!("{first_visible}{successor_visible}");
        let merged_has_marker = (had_first_marker || had_successor_marker)
            && kind_supports_ai_marker(&first_kind)
            && !merged_visible.is_empty();
        let merged_text = if merged_has_marker {
            format!("{merged_visible}{AI_MARKER}")
        } else {
            merged_visible
        };
        self.document.blocks[idx].text = merged_text;
        self.document.blocks.remove(idx + 1);

        let effect = CommandEffect {
            removed_blocks: vec![successor.id],
            cursor_hint,
            content_changed: true,
            ..CommandEffect::default()
        };
        // 撤销序列：1) 从合并后的块里删掉追加的后继可见文本与合并标记；
        // 2) 恢复前块原有 AI 标记；3) 把后继块（含其原有标记）插回后面。
        let mut inverse = Vec::new();
        let suffix_chars = char_count(&successor_visible)
            + if merged_has_marker {
                char_count(AI_MARKER)
            } else {
                0
            };
        if suffix_chars > 0 {
            inverse.push(Command::DeleteRange {
                start: Cursor {
                    block: *block,
                    offset: boundary,
                },
                end: Cursor {
                    block: *block,
                    offset: boundary + suffix_chars,
                },
            });
        }
        if had_first_marker {
            inverse.push(Command::InsertText {
                at: Cursor {
                    block: *block,
                    offset: boundary,
                },
                text: AI_MARKER.to_owned(),
            });
        }
        inverse.push(Command::InsertBlock {
            after: Some(*block),
            block: successor,
        });
        Ok((effect, inverse))
    }
}
