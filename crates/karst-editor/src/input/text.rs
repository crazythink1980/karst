//! 字符输入与删除的 Markdown 块级拦截（标题/列表/引用/普通字符）。

use karst_core::{BlockKind, Command};

use super::{InputContext, cursor_at};

pub(super) fn translate_char(ctx: &InputContext<'_>, c: char) -> Option<Vec<Command>> {
    let block = ctx.block;
    let cursor = *ctx.cursor;

    // 任务项刚由 `- [ ]` / `- [x]` 转换而来时，吞掉紧跟的分隔空格，避免正文带前导空格。
    if c == ' ' && block.kind.is_task_list_item() && block.text.is_empty() && cursor.offset == 0 {
        return Some(Vec::new());
    }

    // 输入 `]` 完成 `[ ]` / `[x]`：立即把当前列表项（或段落）转为任务项，无需再按空格。
    if c == ']' {
        let mut prefix: String = block.text.chars().take(cursor.offset).collect();
        prefix.push(']');
        if let Some(marker_kind) = marker_kind_for_space(&prefix)
            && marker_kind.is_task_list_item()
            && let Some(kind) = task_target_kind(&block.kind, marker_kind)
        {
            return Some(vec![
                Command::SetBlockKind {
                    block: block.id,
                    kind,
                },
                Command::DeleteRange {
                    start: cursor_at(block.id, 0),
                    end: cursor,
                },
            ]);
        }
    }

    // 空格触发块级标记转换：Paragraph + 光标前文本恰为标记；
    // 光标后的既有正文保留（支持“先输入正文，再在行首补 # 标记”）。
    // ListItem 在块首输入另一种列表标记时，可切换有序/无序并保留缩进与正文；
    // 输入 `[ ]` / `[x]` 可把当前列表项设为任务项。
    if c == ' ' {
        let prefix: String = block.text.chars().take(cursor.offset).collect();
        if let Some(marker_kind) = marker_kind_for_space(&prefix)
            && let Some(kind) = task_target_kind(&block.kind, marker_kind)
        {
            return Some(vec![
                Command::SetBlockKind {
                    block: block.id,
                    kind,
                },
                Command::DeleteRange {
                    start: cursor_at(block.id, 0),
                    end: cursor,
                },
            ]);
        }
    }

    Some(vec![Command::InsertText {
        at: cursor,
        text: c.to_string(),
    }])
}

/// 根据当前块类型与标记类型计算转换后的目标块类型；不适用时返回 `None`。
fn task_target_kind(current: &BlockKind, marker_kind: BlockKind) -> Option<BlockKind> {
    match current {
        BlockKind::Paragraph => Some(marker_kind),
        BlockKind::ListItem {
            ordered,
            indent,
            checked,
            ..
        } => match marker_kind {
            BlockKind::ListItem {
                ordered: target_ordered,
                number,
                checked: target_checked,
                ..
            } => {
                if target_checked.is_some() {
                    // `[ ]` / `[x]`：设为任务项（保留缩进，任务项必须无序）。
                    Some(BlockKind::ListItem {
                        ordered: false,
                        indent: *indent,
                        number: 0,
                        checked: target_checked,
                    })
                } else if target_ordered != *ordered {
                    Some(BlockKind::ListItem {
                        ordered: target_ordered,
                        indent: *indent,
                        number,
                        checked: if target_ordered { None } else { *checked },
                    })
                } else {
                    None
                }
            }
            _ => None,
        },
        _ => None,
    }
}

/// 空格到达时（块文本即标记本身）判定要转换成的块类型。
fn marker_kind_for_space(text: &str) -> Option<BlockKind> {
    if text.is_empty() {
        return None;
    }
    // "#".."######" → Heading(1..=6)；7 个及以上不触发
    if text.chars().all(|c| c == '#') {
        let n = text.chars().count();
        return if (1..=6).contains(&n) {
            Some(BlockKind::Heading(n as u8))
        } else {
            None
        };
    }
    // 任务列表标记：`[ ]` / `[]` / `[x]` / `[X]`
    match text {
        "[ ]" | "[]" => {
            return Some(BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: Some(false),
            });
        }
        "[x]" | "[X]" => {
            return Some(BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: Some(true),
            });
        }
        _ => {}
    }
    // 无序列表
    if text == "-" || text == "*" {
        return Some(BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        });
    }
    // 引用
    if text == ">" {
        return Some(BlockKind::Quote { callout: None });
    }
    // 有序列表：一位或多位 ASCII 数字后跟 '.'（如 "1."、"12."）
    if let Some(digits) = text.strip_suffix('.')
        && !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
    {
        return Some(BlockKind::ListItem {
            ordered: true,
            indent: 0,
            number: digits.parse().unwrap_or(1),
            checked: None,
        });
    }
    None
}

pub(super) fn translate_delete(ctx: &InputContext<'_>, text_len: usize) -> Option<Vec<Command>> {
    let cursor = *ctx.cursor;
    if cursor.offset >= text_len {
        // 块尾的 Delete：跨块合并留给上层（M1）
        return None;
    }
    Some(vec![Command::DeleteRange {
        start: cursor,
        end: cursor_at(ctx.block.id, cursor.offset + 1),
    }])
}
