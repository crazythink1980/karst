//! 行内灰色揭示状态（光标进入 run 时显示源码标记）。

use karst_core::{Block, BlockId, InlineKind, strip_ai_marker};
use karst_markdown::{InlineRunKind, InlineStyle, parse_inline, reveal_run_at};

/// 行内灰色揭示状态（M2.5 / Bear 规则）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RevealState {
    /// 编辑器聚焦时，光标所在块。
    pub source_block: Option<BlockId>,
    /// 光标命中的行内 run 源码范围（含边缘），`None` 表示不揭示。
    pub inline_reveal: Option<(usize, usize)>,
    /// 命中的 run 类型（决定标记颜色/类型）。
    pub reveal_kind: Option<InlineKind>,
}

impl RevealState {
    /// 计算光标所在块的行内揭示状态。
    ///
    /// 仅当光标落在某个 `InlineRun` 的源码范围（含首尾边缘）内时揭示该 run。
    pub fn compute(block: &Block, cursor_offset: usize) -> Self {
        let visible = strip_ai_marker(&block.text);
        let runs = parse_inline(visible);
        let source_len = visible.chars().count();
        if let Some(run) = reveal_run_at(&runs, cursor_offset, source_len) {
            let kind = if run.has_style(InlineStyle::CODE) || run.kind == InlineRunKind::Math {
                Some(InlineKind::Code)
            } else if run.has_style(InlineStyle::LINK)
                || matches!(
                    run.kind,
                    InlineRunKind::WikiLink | InlineRunKind::FootnoteRef | InlineRunKind::Image
                )
            {
                Some(InlineKind::Link)
            } else if run.has_style(InlineStyle::HIGHLIGHT) {
                Some(InlineKind::Highlight)
            } else if run.has_style(InlineStyle::STRIKE) {
                Some(InlineKind::Strikethrough)
            } else if run.has_style(InlineStyle::BOLD) {
                Some(InlineKind::Bold)
            } else if run.has_style(InlineStyle::ITALIC) {
                Some(InlineKind::Italic)
            } else {
                None
            };
            return Self {
                source_block: Some(block.id),
                inline_reveal: Some((run.source_start, run.source_end)),
                reveal_kind: kind,
            };
        }
        Self {
            source_block: Some(block.id),
            inline_reveal: None,
            reveal_kind: None,
        }
    }
}
