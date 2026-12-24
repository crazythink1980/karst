//! 块级序列化规则：一种块类型一个模块，`block_markdown` 只负责调度。

use karst_core::{Block, BlockKind};

pub(crate) mod code_block;
pub(crate) mod divider;
pub(crate) mod footnote;
pub(crate) mod heading;
pub(crate) mod image;
pub(crate) mod list;
pub(crate) mod math;
pub(crate) mod paragraph;
pub(crate) mod quote;
pub(crate) mod table;

/// 单个块的 Markdown 文本（不含块尾换行）；`indent_spaces` 为列表项累计缩进列数。
pub(crate) fn block_markdown(
    block: &Block,
    list_number: Option<u64>,
    indent_spaces: usize,
) -> String {
    match &block.kind {
        BlockKind::Paragraph => paragraph::markdown(block),
        BlockKind::Heading(level) => heading::markdown(block, *level),
        BlockKind::ListItem {
            ordered, checked, ..
        } => list::markdown(block, *ordered, indent_spaces, list_number, *checked),
        BlockKind::CodeBlock { lang } => code_block::markdown(block, lang.as_deref()),
        BlockKind::Quote { callout } => quote::markdown(block, *callout),
        BlockKind::Divider => divider::markdown(),
        BlockKind::Table => table::markdown(block),
        BlockKind::Image { url, alt } => image::markdown(block, url, alt),
        BlockKind::FootnoteDef { label } => footnote::markdown(block, label),
        BlockKind::MathBlock => math::markdown(block),
    }
}
