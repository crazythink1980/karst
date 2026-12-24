//! 文本插入、删除与拆块/合并命令。

use karst_core::{Block, BlockId, BlockKind, Command, CommandEffect, Cursor, KarstError};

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

        // 跨块删除：先做不改动的校验与取材
        let start_allows_newline = self.document.blocks[s_idx].kind.allows_newline();
        let (prefix, start_rest, end_suffix, removed_blocks) = {
            let s_block = &self.document.blocks[s_idx];
            let e_block = &self.document.blocks[e_idx];
            let (prefix, start_rest) = split_at_char(&s_block.text, start.offset);
            let (_, end_suffix) = split_at_char(&e_block.text, end.offset);
            let removed: Vec<Block> = self.document.blocks[s_idx + 1..=e_idx].to_vec();
            (
                prefix.to_owned(),
                start_rest.to_owned(),
                end_suffix.to_owned(),
                removed,
            )
        };
        if end_suffix.contains('\n') && !start_allows_newline {
            return Err(KarstError::InvalidCommand {
                reason: "DeleteRange 合并后会把换行留在不支持换行的块中".to_owned(),
            });
        }

        // 执行：start 块保留 prefix + end_suffix；其后的块（含 end 块）全部移除
        let merged_text = format!("{prefix}{end_suffix}");
        self.document.blocks[s_idx].text = merged_text;
        self.document.blocks.drain(s_idx + 1..=e_idx);

        let start_block_id = self.document.blocks[s_idx].id;
        let removed_ids: Vec<BlockId> = removed_blocks.iter().map(|b| b.id).collect();
        let effect = CommandEffect {
            created_blocks: Vec::new(),
            removed_blocks: removed_ids,
            cursor_hint: Some(Cursor {
                block: start_block_id,
                offset: start.offset,
            }),
            content_changed: true,
        };

        // 撤销序列（按应用顺序）：
        // 1) 从 start 块删掉并入的 end 后缀；2) 还原 start 块被删的剩余文本；
        // 3) 依次把被移除的块（中间块 + end 块）插回原位置（保持原 ID/类型/文本）。
        let mut inverse = Vec::new();
        let suffix_chars = char_count(&end_suffix);
        if suffix_chars > 0 {
            inverse.push(Command::DeleteRange {
                start: Cursor {
                    block: start_block_id,
                    offset: start.offset,
                },
                end: Cursor {
                    block: start_block_id,
                    offset: start.offset + suffix_chars,
                },
            });
        }
        if !start_rest.is_empty() {
            inverse.push(Command::InsertText {
                at: Cursor {
                    block: start_block_id,
                    offset: start.offset,
                },
                text: start_rest,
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
        // 标题回车产生正文段落；有序列表续项把保存的序号加一；其余块沿用原类型
        let new_kind = match &original_kind {
            BlockKind::Heading(_) => BlockKind::Paragraph,
            BlockKind::ListItem {
                ordered: true,
                indent,
                number,
                ..
            } => BlockKind::ListItem {
                ordered: true,
                indent: *indent,
                number: number.saturating_add(1),
                checked: None,
            },
            // 任务列表项回车产生新的未勾选任务项；普通无序项保持普通列表项。
            BlockKind::ListItem {
                ordered: false,
                indent,
                checked,
                ..
            } => BlockKind::ListItem {
                ordered: false,
                indent: *indent,
                number: 0,
                checked: checked.map(|_| false),
            },
            // Callout 回车退出为普通段落（与 Heading 一致），避免一直停留在 Callout 内。
            BlockKind::Quote { callout: Some(_) } => BlockKind::Paragraph,
            // 图片块回车产生普通段落，避免继续生成图片块。
            BlockKind::Image { .. } => BlockKind::Paragraph,
            // 脚注定义回车产生普通段落（正文续写）。
            BlockKind::FootnoteDef { .. } => BlockKind::Paragraph,
            // 数学块回车退出为普通段落（数学块内 Enter 由输入层插入换行）。
            BlockKind::MathBlock => BlockKind::Paragraph,
            other => other.clone(),
        };
        let right_text = {
            let block = &mut self.document.blocks[idx];
            let (left, right) = split_at_char(&block.text, at.offset);
            let left = left.to_owned();
            let right = right.to_owned();
            block.text = left;
            right
        };
        self.document.blocks.insert(
            idx + 1,
            Block {
                id: new_id,
                kind: new_kind,
                text: right_text.clone(),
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
        // 撤销序列：先把右半文本拼回原块，再删除新块
        let mut inverse = Vec::new();
        if !right_text.is_empty() {
            inverse.push(Command::InsertText {
                at: Cursor {
                    block: at.block,
                    offset: at.offset,
                },
                text: right_text,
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
        let boundary = char_count(&self.document.blocks[idx].text);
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

        let block_allows_newline = self.document.blocks[idx].kind.allows_newline();
        if successor.text.contains('\n') && !block_allows_newline {
            return Err(KarstError::InvalidCommand {
                reason: "MergeBlock 会把换行带入不支持换行的块".to_owned(),
            });
        }

        let successor_chars = char_count(&successor.text);
        self.document.blocks[idx].text.push_str(&successor.text);
        self.document.blocks.remove(idx + 1);

        let effect = CommandEffect {
            removed_blocks: vec![successor.id],
            cursor_hint,
            content_changed: true,
            ..CommandEffect::default()
        };
        // 撤销序列：1) 从合并后的块里删掉追加的后继文本；2) 把后继块插回后面
        let mut inverse = Vec::new();
        if successor_chars > 0 {
            inverse.push(Command::DeleteRange {
                start: Cursor {
                    block: *block,
                    offset: boundary,
                },
                end: Cursor {
                    block: *block,
                    offset: boundary + successor_chars,
                },
            });
        }
        inverse.push(Command::InsertBlock {
            after: Some(*block),
            block: successor,
        });
        Ok((effect, inverse))
    }
}
