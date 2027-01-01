//! 块级渲染分发：按 `BlockKind` 的结构能力选择渲染通道。
//!
//! 新增块类型时：
//! 1. 在 `karst-core` 给 `BlockKind` 增加能力方法或渲染路由；
//! 2. 为其增加对应渲染模块（如 `rendered/blocks/<kind>.rs`）；
//! 3. 在 `route_for` 中把它指向新模块，而不修改行内/表格渲染实现。

use karst_core::{Block, BlockKind};
use karst_editor::{BlockLayout, Style};

use super::inline::inline_layout_and_paint;
use super::table::table_layout_and_paint;
use super::{RenderPalette, RenderedPaint};

/// 块使用的渲染通道。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RenderRoute {
    /// 行内 Markdown 富文本（Paragraph/Heading/ListItem/Quote）。
    Inline,
    /// 表格网格。
    Table,
    /// 保持源码布局/绘制（CodeBlock/Divider 及未识别块）。
    SourceOnly,
}

pub(crate) fn route_for(kind: &BlockKind) -> RenderRoute {
    if kind.is_text_container() {
        RenderRoute::Inline
    } else if kind.is_table() {
        RenderRoute::Table
    } else {
        RenderRoute::SourceOnly
    }
}

/// 计算一个非当前块的渲染布局与绘制数据。
///
/// 返回 `None` 表示该块保持源码布局/绘制。
#[allow(clippy::too_many_arguments)]
pub(crate) fn rendered_layout_and_paint(
    block: &Block,
    width: f32,
    style: &Style,
    palette: &RenderPalette,
    ctx: &egui::Context,
    reveal: Option<(usize, usize)>,
    show_ai_marker: bool,
    show_comments: bool,
) -> Option<(BlockLayout, RenderedPaint)> {
    match route_for(&block.kind) {
        RenderRoute::Inline => Some(inline_layout_and_paint(
            block,
            width,
            style,
            palette,
            ctx,
            reveal,
            show_ai_marker,
            show_comments,
        )),
        RenderRoute::Table => table_layout_and_paint(block, width, style, palette, ctx),
        RenderRoute::SourceOnly => None,
    }
}
