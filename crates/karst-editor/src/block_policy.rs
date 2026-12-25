//! 块级输入/退出的共享策略（M5 收敛）。
//!
//! 集中维护“行边界判断”“拆块后的类型延续”“块首退格降级”“空列表项回退父级”规则，
//! 避免这些行为散落在输入层与 DocHandler 的多处 match 中。

use karst_core::{Block, BlockKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LineBounds {
    pub start: usize,
    pub end: usize,
    pub is_empty: bool,
    pub is_trailing_empty: bool,
}

/// 计算 `offset` 所在行（char 偏移）的边界与是否为空行/尾随空行。
pub(crate) fn line_bounds(text: &str, offset: usize) -> LineBounds {
    let chars: Vec<char> = text.chars().collect();
    let offset = offset.min(chars.len());
    let start = chars[..offset]
        .iter()
        .rposition(|c| *c == '\n')
        .map(|i| i + 1)
        .unwrap_or(0);
    let end = chars[offset..]
        .iter()
        .position(|c| *c == '\n')
        .map(|i| offset + i)
        .unwrap_or(chars.len());
    let is_empty = start == end && offset == start;
    LineBounds {
        start,
        end,
        is_empty,
        is_trailing_empty: is_empty && start == chars.len(),
    }
}

/// 光标是否位于块末尾的尾随空行（包括空块 offset=0）。
pub(crate) fn is_trailing_empty_line(text: &str, offset: usize) -> bool {
    line_bounds(text, offset).is_trailing_empty
}

/// Enter 是否应触发 `ExitBlock`：列表/任务项（空项退出当前层级）以及
/// 引用/Callout、表格源码（尾随空行退出为普通段落）。
pub(crate) fn should_exit_on_enter(kind: &BlockKind, text: &str, offset: usize) -> bool {
    matches!(
        kind,
        BlockKind::ListItem { .. } | BlockKind::Quote { .. } | BlockKind::Table
    ) && is_trailing_empty_line(text, offset)
}

/// 非空块按 Enter 拆块后，新块应延续的类型。
pub(crate) fn next_kind_after_split(kind: &BlockKind) -> BlockKind {
    match kind {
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
        // 引用/Callout 拆块（空行退出）产生普通段落；图片/脚注/数学块同理。
        BlockKind::Quote { .. }
        | BlockKind::Image { .. }
        | BlockKind::FootnoteDef { .. }
        | BlockKind::MathBlock => BlockKind::Paragraph,
        other => other.clone(),
    }
}

/// 块首 Backspace 是否先去掉块格式降级为 Paragraph。
pub(crate) fn demotes_to_paragraph_on_backspace(kind: &BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Heading(_) | BlockKind::ListItem { .. } | BlockKind::Quote { .. }
    )
}

/// 空列表项退出后的类型：顶层转 Paragraph；嵌套项回退到父级列表类型。
pub(crate) fn list_exit_kind(
    blocks: &[Block],
    idx: usize,
    ordered: bool,
    indent: u8,
    checked: Option<bool>,
) -> BlockKind {
    if indent == 0 {
        return BlockKind::Paragraph;
    }
    let parent = blocks[..idx]
        .iter()
        .rev()
        .find_map(|block| match &block.kind {
            BlockKind::ListItem {
                indent: parent_indent,
                ordered: parent_ordered,
                checked: parent_checked,
                ..
            } if *parent_indent < indent => {
                Some((*parent_indent, *parent_ordered, parent_checked.is_some()))
            }
            _ => None,
        });
    let (target_indent, target_ordered, parent_is_task) =
        parent.unwrap_or((indent - 1, ordered, checked.is_some()));
    BlockKind::ListItem {
        ordered: target_ordered,
        indent: target_indent,
        number: if target_ordered { 1 } else { 0 },
        checked: if parent_is_task { Some(false) } else { None },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_bounds_detects_empty_and_trailing_empty_lines() {
        let cases = [
            ("", 0, true, true),
            ("line", 4, false, false),
            ("line", 0, false, false),
            ("line\n", 5, true, true),
            ("line\n", 4, false, false),
            ("a\nb", 2, false, false),
            ("a\n\nb", 2, true, false),
            ("a\n\nb", 3, false, false),
            ("\n", 1, true, true),
            ("\n", 0, true, false),
        ];
        for (text, offset, is_empty, is_trailing_empty) in cases {
            let bounds = line_bounds(text, offset);
            assert_eq!(bounds.is_empty, is_empty, "text={text:?} offset={offset}");
            assert_eq!(
                bounds.is_trailing_empty, is_trailing_empty,
                "text={text:?} offset={offset}"
            );
        }
    }

    #[test]
    fn split_and_backspace_policy_matrix() {
        let paragraph = BlockKind::Paragraph;
        assert_eq!(next_kind_after_split(&paragraph), BlockKind::Paragraph);
        assert_eq!(
            next_kind_after_split(&BlockKind::Heading(2)),
            BlockKind::Paragraph
        );
        assert_eq!(
            next_kind_after_split(&BlockKind::Quote { callout: None }),
            BlockKind::Paragraph
        );
        assert_eq!(
            next_kind_after_split(&BlockKind::MathBlock),
            BlockKind::Paragraph
        );
        assert_eq!(
            next_kind_after_split(&BlockKind::ListItem {
                ordered: true,
                indent: 1,
                number: 3,
                checked: None,
            }),
            BlockKind::ListItem {
                ordered: true,
                indent: 1,
                number: 4,
                checked: None,
            }
        );
        assert_eq!(
            next_kind_after_split(&BlockKind::ListItem {
                ordered: false,
                indent: 1,
                number: 0,
                checked: Some(true),
            }),
            BlockKind::ListItem {
                ordered: false,
                indent: 1,
                number: 0,
                checked: Some(false),
            }
        );
        assert!(!demotes_to_paragraph_on_backspace(&paragraph));
        assert!(demotes_to_paragraph_on_backspace(&BlockKind::Heading(1)));
        assert!(demotes_to_paragraph_on_backspace(&BlockKind::Quote {
            callout: None
        }));
        assert!(demotes_to_paragraph_on_backspace(&BlockKind::ListItem {
            ordered: false,
            indent: 0,
            number: 0,
            checked: None,
        }));
        assert!(should_exit_on_enter(
            &BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: Some(false),
            },
            "",
            0
        ));
        assert!(!should_exit_on_enter(
            &BlockKind::ListItem {
                ordered: false,
                indent: 0,
                number: 0,
                checked: None,
            },
            "item",
            4
        ));
        assert!(should_exit_on_enter(
            &BlockKind::Quote { callout: None },
            "line\n",
            5
        ));
        assert!(!should_exit_on_enter(
            &BlockKind::Quote { callout: None },
            "line",
            4
        ));
        assert!(should_exit_on_enter(
            &BlockKind::Table,
            "| a |\n| --- |\n| b |\n",
            20
        ));
    }
}
