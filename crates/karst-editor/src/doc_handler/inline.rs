//! 行内格式切换命令与标记辅助。

use karst_core::{Command, CommandEffect, Cursor, InlineKind, KarstError};

use super::DocHandler;

impl DocHandler {
    pub(crate) fn cmd_toggle_inline_format(
        &mut self,
        kind: InlineKind,
    ) -> Result<(CommandEffect, Vec<Command>), KarstError> {
        let snapshot = self.current_cursor.clone();
        let cursor = snapshot.cursor.ok_or_else(|| KarstError::InvalidCommand {
            reason: "ToggleInlineFormat 需要光标".to_owned(),
        })?;
        let idx = self.find_block(cursor.block)?;
        let old_text = self.document.blocks[idx].text.clone();
        let chars: Vec<char> = old_text.chars().collect();
        let len = chars.len();

        let mut start = cursor.offset.min(len);
        let mut end = start;
        if let Some(selection) = snapshot.selection.as_ref() {
            if selection.anchor.block != cursor.block || selection.focus.block != cursor.block {
                return Err(KarstError::InvalidCommand {
                    reason: "ToggleInlineFormat 只支持同一块内的选区".to_owned(),
                });
            }
            start = selection.anchor.offset.min(selection.focus.offset).min(len);
            end = selection.anchor.offset.max(selection.focus.offset).min(len);
        }
        if start == end {
            (start, end) = inline_word_range(&chars, cursor.offset.min(len));
        }
        let inner: String = chars[start..end].iter().collect();

        let (new_text, cursor_offset) = if kind == InlineKind::Link {
            toggle_link(&chars, start, end, &inner, cursor.offset.min(len))
        } else {
            toggle_inline_marker(&chars, start, end, &inner, kind)
        };

        if new_text == old_text {
            return Ok((
                CommandEffect {
                    cursor_hint: Some(Cursor {
                        block: cursor.block,
                        offset: cursor_offset,
                    }),
                    ..CommandEffect::default()
                },
                Vec::new(),
            ));
        }

        self.document.blocks[idx].text = new_text.clone();
        let new_len = new_text.chars().count();
        let effect = CommandEffect {
            cursor_hint: Some(Cursor {
                block: cursor.block,
                offset: cursor_offset.min(new_len),
            }),
            content_changed: true,
            ..CommandEffect::default()
        };
        // 整块文本替换的逆：删除新文本、写回旧文本（两条已足够且保持不变量）。
        let inverse = vec![
            Command::DeleteRange {
                start: Cursor {
                    block: cursor.block,
                    offset: 0,
                },
                end: Cursor {
                    block: cursor.block,
                    offset: new_len,
                },
            },
            Command::InsertText {
                at: Cursor {
                    block: cursor.block,
                    offset: 0,
                },
                text: old_text,
            },
        ];
        Ok((effect, inverse))
    }
}
/// 光标所在的“词”范围：字母/数字/下划线/CJK/连字符连续段；不在词中则返回空区间。
fn inline_word_range(chars: &[char], offset: usize) -> (usize, usize) {
    let len = chars.len();
    let offset = offset.min(len);
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    if offset < len && is_word(chars[offset]) {
        let mut start = offset;
        while start > 0 && is_word(chars[start - 1]) {
            start -= 1;
        }
        let mut end = offset;
        while end < len && is_word(chars[end]) {
            end += 1;
        }
        (start, end)
    } else if offset > 0 && is_word(chars[offset - 1]) {
        let mut start = offset - 1;
        while start > 0 && is_word(chars[start - 1]) {
            start -= 1;
        }
        let mut end = offset;
        while end < len && is_word(chars[end]) {
            end += 1;
        }
        (start, end)
    } else {
        (offset, offset)
    }
}

fn chars_range(chars: &[char], start: usize, end: usize) -> String {
    chars
        .get(start.min(chars.len())..end.min(chars.len()))
        .map(|s| s.iter().collect())
        .unwrap_or_default()
}

/// 切换 `**`/`*`/`` ` ``/`~~` 等对称包裹标记。
fn toggle_inline_marker(
    chars: &[char],
    start: usize,
    end: usize,
    inner: &str,
    kind: InlineKind,
) -> (String, usize) {
    let marker = match kind {
        InlineKind::Bold => "**",
        InlineKind::Italic => "*",
        InlineKind::Code => "`",
        InlineKind::Strikethrough => "~~",
        InlineKind::Highlight => "==",
        InlineKind::Link => unreachable!("link 走 toggle_link"),
    };
    let marker_chars: Vec<char> = marker.chars().collect();
    let mlen = marker_chars.len();

    // 1) 选区本身包含标记：`**text**` 选中整段 → 去掉首尾标记。
    if end >= start + 2 * mlen
        && chars[start..start + mlen] == marker_chars[..]
        && chars[end - mlen..end] == marker_chars[..]
    {
        let mut out = chars_range(chars, 0, start);
        out.push_str(&chars_range(chars, start + mlen, end - mlen));
        out.push_str(&chars_range(chars, end, chars.len()));
        return (out, start + end.saturating_sub(start + 2 * mlen));
    }

    // 2) 选区外侧已有标记：`**|text|**` → 去掉外侧标记。
    if start >= mlen
        && end + mlen <= chars.len()
        && chars[start - mlen..start] == marker_chars[..]
        && chars[end..end + mlen] == marker_chars[..]
    {
        let mut out = chars_range(chars, 0, start - mlen);
        out.push_str(inner);
        out.push_str(&chars_range(chars, end + mlen, chars.len()));
        return (out, start - mlen + inner.chars().count());
    }

    // 3) 不存在则插入：选区/词落在标记中间。
    let mut out = chars_range(chars, 0, start);
    out.push_str(marker);
    out.push_str(inner);
    out.push_str(marker);
    out.push_str(&chars_range(chars, end, chars.len()));
    (out, start + mlen + inner.chars().count())
}

/// 切换链接：`[text](url)`；无选区无词时插入 `[]()` 并把光标放进 `[]`。
fn toggle_link(
    chars: &[char],
    start: usize,
    end: usize,
    inner: &str,
    cursor: usize,
) -> (String, usize) {
    // 选区就是完整的 `[text](url)`。
    if end > start && chars[start] == '[' {
        if let Some(close) = chars[start..end].iter().position(|c| *c == ']') {
            let close = start + close;
            if close + 1 < end && chars[close + 1] == '(' && chars[end - 1] == ')' {
                let mut out = chars_range(chars, 0, start);
                out.push_str(&chars_range(chars, start + 1, close));
                out.push_str(&chars_range(chars, end, chars.len()));
                return (out, start + close.saturating_sub(start + 1));
            }
        }
    }
    // 选区位于 `[text](url)` 内部：去掉外侧链接标记。
    if start > 0 && chars[start - 1] == '[' {
        if let Some(close) = chars[end..].iter().position(|c| *c == ']') {
            let close = end + close;
            if close + 1 < chars.len() && chars[close + 1] == '(' {
                if let Some(paren) = chars[close + 2..].iter().position(|c| *c == ')') {
                    let paren = close + 2 + paren;
                    let mut out = chars_range(chars, 0, start - 1);
                    out.push_str(inner);
                    out.push_str(&chars_range(chars, paren + 1, chars.len()));
                    return (out, start - 1 + inner.chars().count());
                }
            }
        }
    }
    // 无选区/空词：插入 `[]()`，光标在 `[]` 内。
    if start == end {
        let mut out = chars_range(chars, 0, start);
        out.push_str("[]()");
        out.push_str(&chars_range(chars, end, chars.len()));
        return (out, cursor.min(start) + 1);
    }
    // 包裹选区/词。
    let mut out = chars_range(chars, 0, start);
    out.push('[');
    out.push_str(inner);
    out.push_str("]()");
    out.push_str(&chars_range(chars, end, chars.len()));
    (out, start + 1)
}
