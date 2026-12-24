//! 非当前块的渲染：行内 Markdown 富文本与表格网格。

use std::ops::Range;
use std::sync::Arc;

use egui::{Color32, Galley};
use karst_markdown::TableAlign;

use crate::render::RenderStyle;

mod code;
mod dispatch;
mod hit_test;
mod inline;
mod paint;
mod table;

#[cfg(test)]
mod tests;

pub(crate) use dispatch::rendered_layout_and_paint;
#[cfg(test)]
pub(crate) use dispatch::{RenderRoute, route_for};
pub(crate) use hit_test::{rendered_hit_test, table_cell_at};
pub(crate) use paint::{PaintParams, paint_rendered_block};

/// 当前主题下的渲染颜色。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RenderPalette {
    pub text: Color32,
    pub text_secondary: Color32,
    pub strong: Color32,
    pub code_bg: Color32,
    pub link: Color32,
    pub marker: Color32,
    pub table_header_bg: Color32,
    pub table_border: Color32,
    pub table_outer_border: Color32,
    pub table_row_hover: Color32,
    pub highlight_bg: Color32,
    pub accent: Color32,
    pub accent_weak: Color32,
    pub border: Color32,
    pub bg_content: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub error: Color32,
    pub error_weak: Color32,
}

impl RenderPalette {
    pub fn from_render_style(style: &RenderStyle) -> Self {
        Self {
            text: style.text_primary,
            text_secondary: style.text_secondary,
            strong: style.text_primary,
            code_bg: style.code_bg,
            link: style.accent,
            marker: style.text_marker,
            table_header_bg: style.header_bg,
            table_border: style.border_subtle,
            table_outer_border: style.border,
            table_row_hover: style.hover_bg,
            highlight_bg: style.highlight_bg,
            accent: style.accent,
            accent_weak: style.accent_weak,
            border: style.border,
            bg_content: style.bg_content,
            warning: style.warning,
            warning_bg: style.warning_bg,
            error: style.error,
            error_weak: style.error_weak,
        }
    }
}

/// 表格渲染数据（单元格已按实际字体排好 galley）。
#[derive(Clone)]
pub(crate) struct TablePaint {
    pub col_xs: Vec<f32>,
    pub width: f32,
    pub height: f32,
    pub rows: Vec<TableRowPaint>,
}

#[derive(Clone)]
pub(crate) struct TableRowPaint {
    pub is_header: bool,
    pub y: f32,
    pub height: f32,
    pub cells: Vec<TableCellPaint>,
}

#[derive(Clone)]
pub(crate) struct TableCellPaint {
    pub x: f32,
    pub col_width: f32,
    pub align: TableAlign,
    pub galley: Option<Arc<Galley>>,
    /// 行内代码在渲染文本中的 byte 范围（用于绘制圆角背景）。
    pub code_ranges: Vec<Range<usize>>,
    /// 链接/图片/Wikilink 在渲染文本中的 char 范围（自绘统一高度下划线）。
    pub underline_ranges: Vec<Range<usize>>,
    /// 渲染文本 char 偏移 → 表格源码 char 偏移
    pub source_map: Vec<usize>,
    pub text_len: usize,
    /// 单元格在整张表源码中的内容起止 char 偏移（已去掉两侧空白，供单元格编辑替换）。
    pub char_start: usize,
    pub char_end: usize,
}

/// 一个非当前块的渲染结果。
#[derive(Clone)]
pub(crate) enum RenderedPaint {
    Inline {
        galley: Option<Arc<Galley>>,
        /// 行内代码在渲染文本中的 byte 范围（用于绘制圆角背景）。
        code_ranges: Vec<Range<usize>>,
        /// 链接/图片/Wikilink 在渲染文本中的 char 范围（自绘统一高度下划线）。
        underline_ranges: Vec<Range<usize>>,
        /// 渲染文本 char 偏移 → 块源码 char 偏移
        source_map: Vec<usize>,
        text_len: usize,
        /// 标题等块顶部的额外留白（渲染文本从 `pos.y + top_pad` 开始）。
        top_pad: f32,
        /// 块总宽（含文本列偏移；Callout 背景用）。
        block_width: f32,
        /// 块内容高度（不含尾部块间距；Callout 背景用）。
        content_height: f32,
    },
    Table(TablePaint),
}
