//! 回车与退格的块级行为（拆块、代码块、分隔线、手工表格、合并前块）。

use karst_core::{Block, BlockKind, CalloutKind, Command, Cursor};

use super::table::{forms_table_with_previous, table_delimiter_row, table_header_columns};
use super::{InputContext, cursor_at};

pub(super) fn translate_enter(ctx: &InputContext<'_>, text_len: usize) -> Option<Vec<Command>> {
    let block = ctx.block;
    let cursor = *ctx.cursor;

    match &block.kind {
        // 分隔线上回车：无操作
        BlockKind::Divider => None,
        // 代码块/表格内回车：插入换行（文本允许 \n）
        BlockKind::CodeBlock { .. } | BlockKind::Table | BlockKind::MathBlock => {
            Some(vec![Command::InsertText {
                at: cursor,
                text: "\n".to_owned(),
            }])
        }
        BlockKind::Paragraph
            if cursor.offset == text_len && (block.text == "---" || block.text == "***") =>
        {
            // 空段落输入 --- / *** + 回车 → 分隔线，并在其下方自动补一个空段落
            let mut cmds = vec![
                Command::DeleteRange {
                    start: cursor_at(block.id, 0),
                    end: cursor,
                },
                Command::SetBlockKind {
                    block: block.id,
                    kind: BlockKind::Divider,
                },
            ];
            if let Some(new_id) = ctx.new_block_id {
                cmds.push(Command::InsertBlock {
                    after: Some(block.id),
                    block: Block {
                        id: new_id,
                        kind: BlockKind::Paragraph,
                        text: String::new(),
                    },
                });
            }
            Some(cmds)
        }
        BlockKind::Paragraph if cursor.offset == text_len && block.text.starts_with("```") => {
            // 行首输入 ```（+可选语言）+ 回车 → 代码块
            let rest: String = block.text.chars().skip(3).collect();
            let lang = rest.trim();
            let lang = if lang.is_empty() {
                None
            } else {
                Some(lang.to_owned())
            };
            Some(vec![
                Command::DeleteRange {
                    start: cursor_at(block.id, 0),
                    end: cursor,
                },
                Command::SetBlockKind {
                    block: block.id,
                    kind: BlockKind::CodeBlock { lang },
                },
            ])
        }
        // 手工输入表格：前一段是表头、当前段是分隔行，回车把两段合并为 Table 块。
        BlockKind::Paragraph
            if cursor.offset == text_len
                && ctx
                    .prev_block
                    .is_some_and(|prev| forms_table_with_previous(prev, &block.text)) =>
        {
            let prev = ctx.prev_block.expect("上面已判断存在前块");
            let prev_len = prev.text.chars().count();
            let appended = format!("\n{}\n", block.text);
            let new_len = prev_len + appended.chars().count();
            Some(vec![
                Command::SetBlockKind {
                    block: prev.id,
                    kind: BlockKind::Table,
                },
                Command::InsertText {
                    at: Cursor {
                        block: prev.id,
                        offset: prev_len,
                    },
                    text: appended,
                },
                Command::DeleteBlock { block: block.id },
                Command::InsertText {
                    at: Cursor {
                        block: prev.id,
                        offset: new_len,
                    },
                    text: String::new(),
                },
            ])
        }
        // 手工输入表格：表头行 + 回车 → 转为 Table 块并自动补分隔行，
        // 光标落在新行（表格源码末尾），可继续输入数据行。
        BlockKind::Paragraph
            if cursor.offset == text_len
                && let Some(columns) = table_header_columns(&block.text) =>
        {
            let delimiter = table_delimiter_row(columns);
            let appended = format!("\n{delimiter}\n");
            Some(vec![
                Command::SetBlockKind {
                    block: block.id,
                    kind: BlockKind::Table,
                },
                Command::InsertText {
                    at: cursor,
                    text: appended,
                },
            ])
        }
        // 引用块内输入 `[!NOTE]` 等 + 回车 → 转为对应 Callout。
        BlockKind::Quote { callout: None }
            if cursor.offset == text_len
                && let Some(kind) = parse_callout_tag(&block.text) =>
        {
            Some(vec![
                Command::DeleteRange {
                    start: cursor_at(block.id, 0),
                    end: cursor,
                },
                Command::SetBlockKind {
                    block: block.id,
                    kind: BlockKind::Quote {
                        callout: Some(kind),
                    },
                },
            ])
        }
        // 段落内直接输入 `> [!NOTE]` + 回车 → 转为对应 Callout。
        BlockKind::Paragraph
            if cursor.offset == text_len
                && let Some(kind) = parse_callout_from_paragraph(&block.text) =>
        {
            Some(vec![
                Command::DeleteRange {
                    start: cursor_at(block.id, 0),
                    end: cursor,
                },
                Command::SetBlockKind {
                    block: block.id,
                    kind: BlockKind::Quote {
                        callout: Some(kind),
                    },
                },
            ])
        }
        // 引用 / Callout：
        // - 非空行 Enter 插入软换行（同一块内多行，保持类型）；
        // - 尾随空行（文本以 \n 结尾且光标在末尾空行）Enter 退出：去掉尾部换行，
        //   若块内仍有内容则在其后拆出普通 Paragraph；空块则直接退回 Paragraph；
        // - 行中间的空行仍插入换行（保持引用多段能力）。
        BlockKind::Quote { .. } => {
            let chars: Vec<char> = block.text.chars().collect();
            let offset = cursor.offset.min(chars.len());
            let line_start = chars[..offset]
                .iter()
                .rposition(|c| *c == '\n')
                .map(|i| i + 1)
                .unwrap_or(0);
            let line_end = chars[offset..]
                .iter()
                .position(|c| *c == '\n')
                .map(|i| offset + i)
                .unwrap_or(chars.len());
            let on_trailing_empty_line =
                line_start == line_end && offset == line_start && line_start == chars.len();
            if on_trailing_empty_line {
                if chars.is_empty() {
                    Some(vec![Command::SetBlockKind {
                        block: block.id,
                        kind: BlockKind::Paragraph,
                    }])
                } else if line_start == 1 && chars[0] == '\n' {
                    // 只有一个空行：删掉换行并退回普通段落。
                    Some(vec![
                        Command::DeleteRange {
                            start: cursor_at(block.id, 0),
                            end: cursor,
                        },
                        Command::SetBlockKind {
                            block: block.id,
                            kind: BlockKind::Paragraph,
                        },
                        Command::InsertText {
                            at: cursor_at(block.id, 0),
                            text: String::new(),
                        },
                    ])
                } else {
                    let split_offset = line_start - 1;
                    Some(vec![
                        Command::DeleteRange {
                            start: cursor_at(block.id, split_offset),
                            end: cursor,
                        },
                        Command::SplitBlock {
                            at: cursor_at(block.id, split_offset),
                        },
                    ])
                }
            } else {
                Some(vec![Command::InsertText {
                    at: cursor,
                    text: "\n".to_owned(),
                }])
            }
        }
        // 空列表项（无序/有序/任务）按 Enter：退出当前层级。
        // 嵌套项由 DocHandler 查找父级列表并回退一级；顶层项转为普通段落。
        // 非空列表项继续走 SplitBlock 产生下一项（沿用列表/任务状态）。
        BlockKind::ListItem { .. } if block.text.is_empty() => {
            Some(vec![Command::ExitListItem { block: block.id }])
        }
        // 其余块（Paragraph / Heading / ListItem）：拆块
        _ => Some(vec![Command::SplitBlock { at: cursor }]),
    }
}

pub(super) fn translate_backspace(ctx: &InputContext<'_>) -> Option<Vec<Command>> {
    let block = ctx.block;
    let cursor = *ctx.cursor;
    let at_start = ctx.at_block_start || cursor.offset == 0;

    if !at_start {
        // 非块首：删除前一个 char（DeleteRange 同块）
        return Some(vec![Command::DeleteRange {
            start: cursor_at(block.id, cursor.offset - 1),
            end: cursor,
        }]);
    }

    // 标题/列表/引用/Callout 在块首按 Backspace：先去掉块格式（恢复 Paragraph），
    // 再次 Backspace 才合并前块。这样用户可以直观地“删掉标记/退出块”回到普通段落。
    if matches!(
        block.kind,
        BlockKind::Heading(_) | BlockKind::ListItem { .. } | BlockKind::Quote { .. }
    ) {
        return Some(vec![Command::SetBlockKind {
            block: block.id,
            kind: BlockKind::Paragraph,
        }]);
    }

    // 块首：与前一区域合并
    let prev = ctx.prev_block?; // 文档首块：无操作
    if !matches!(prev.kind, BlockKind::Divider) {
        // 前一块可接收文本：把当前块合并进前一块
        // （当前块为空时等价于删除当前块；非空时把文本追加到前一块）
        return Some(vec![Command::MergeBlock { block: prev.id }]);
    }
    if matches!(block.kind, BlockKind::Divider) {
        // 两个相邻 Divider：删掉当前这个
        return Some(vec![Command::DeleteBlock { block: block.id }]);
    }
    // 前一块是 Divider、当前是文本块：删掉分隔线
    Some(vec![Command::DeleteBlock { block: prev.id }])
}

/// 解析 `[!NOTE]` 形式的 Callout 标签（大小写不敏感）。
fn parse_callout_tag(text: &str) -> Option<CalloutKind> {
    let inner = text.trim().strip_prefix("[!")?.strip_suffix(']')?;
    CalloutKind::from_label(inner)
}

/// 段落里的 `> [!NOTE]`（可带前导空白）→ Callout 类型。
fn parse_callout_from_paragraph(text: &str) -> Option<CalloutKind> {
    let rest = text.trim_start().strip_prefix('>')?;
    parse_callout_tag(rest)
}
