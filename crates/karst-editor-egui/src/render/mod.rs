//! egui 绘制：块样式、列表 marker、光标/选区/IME preedit。
//!
//! 模块边界：
//! - [`RevealState`]：行内灰色揭示状态（Markdown 标记判定在 `karst-markdown`）
//! - `block`：源码/草稿块绘制
//! - `selection`：同块选区绘制
//! - `preedit`：IME preedit 绘制

use egui::{Color32, FontId};
use karst_core::Block;
use karst_core::BlockKind;
use karst_editor::Style;

mod block;
mod callout;
mod code_highlight;
mod preedit;
mod reveal;
mod selection;
mod task;

#[cfg(test)]
mod tests;

pub(crate) use block::{SourcePaint, build_source_paint, paint_block, paint_selected_code_block};
pub(crate) use callout::{CalloutPalette, callout_colors, paint_callout_chrome};
pub(crate) use preedit::paint_preedit;
pub use reveal::RevealState;
pub(crate) use selection::{paint_galley_char_range, paint_selection};
pub(crate) use task::{paint_task_checkbox, task_checkbox_hit_rect, task_checkbox_rect};

/// 当前主题下绘制块所需的颜色。
#[derive(Clone, Copy)]
pub(crate) struct RenderColors {
    pub text: Color32,
    pub text_secondary: Color32,
    pub code_bg: Color32,
    pub quote: Color32,
    pub divider: Color32,
    pub code_radius: f32,
    pub accent: Color32,
    pub accent_weak: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub error: Color32,
    pub error_weak: Color32,
    pub border: Color32,
    pub bg_content: Color32,
}

impl RenderColors {
    /// 从 `RenderStyle` 派生源码块绘制颜色（与 `view::paint` 的 `render_colors` 一致）。
    pub(crate) fn from_style(style: &RenderStyle) -> Self {
        Self {
            text: style.text_primary,
            text_secondary: style.text_secondary,
            code_bg: style.code_bg,
            quote: style.accent,
            divider: style.border_subtle,
            code_radius: style.radius_md,
            accent: style.accent,
            accent_weak: style.accent_weak,
            warning: style.warning,
            warning_bg: style.warning_bg,
            error: style.error,
            error_weak: style.error_weak,
            border: style.border,
            bg_content: style.bg_content,
        }
    }
}

/// 由 `karst-ui::design::DesignTokens` 注入的渲染颜色（M2.5）。
///
/// `karst-editor-egui` 不依赖 `karst-ui`，所以这里保持与 UI 解耦的纯颜色结构。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderStyle {
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub bg_content: Color32,
    pub text_marker: Color32,
    pub accent: Color32,
    pub accent_weak: Color32,
    pub code_bg: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub error: Color32,
    pub error_weak: Color32,
    pub header_bg: Color32,
    pub hover_bg: Color32,
    pub highlight_bg: Color32,
    pub radius_md: f32,
}

impl Default for RenderStyle {
    fn default() -> Self {
        Self {
            text_primary: Color32::from_rgb(0x37, 0x35, 0x2F),
            text_secondary: Color32::from_rgb(0x78, 0x77, 0x74),
            bg_content: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            text_marker: Color32::from_rgb(0xB5, 0xB5, 0xB5),
            accent: Color32::from_rgb(0x23, 0x83, 0xE2),
            accent_weak: Color32::from_rgba_unmultiplied(0x23, 0x83, 0xE2, 38),
            code_bg: Color32::from_rgb(0xF4, 0xF3, 0xF0),
            border: Color32::from_rgba_unmultiplied(0, 0, 0, 18),
            border_subtle: Color32::from_rgba_unmultiplied(0, 0, 0, 14),
            warning: Color32::from_rgb(0xD9, 0x77, 0x06),
            warning_bg: Color32::from_rgba_unmultiplied(0xD9, 0x77, 0x06, 31),
            error: Color32::from_rgb(0xDC, 0x26, 0x26),
            error_weak: Color32::from_rgba_unmultiplied(0xDC, 0x26, 0x26, 31),
            header_bg: Color32::from_rgb(0xF1, 0xF1, 0xEE),
            hover_bg: Color32::from_rgb(0xEF, 0xEE, 0xEB),
            highlight_bg: Color32::from_rgb(0xFF, 0xF3, 0xA3),
            radius_md: 8.0,
        }
    }
}

/// 编辑器内容左右安全边距（逻辑像素）
pub(crate) const H_PADDING: f32 = 24.0;

/// 阅读列最大宽度（逻辑像素）；超过时内容列水平居中。
pub(crate) const READING_MAX_WIDTH: f32 = 800.0;

/// 给定可用宽度，返回阅读列宽度（窄窗口保留左右安全边距，宽窗口封顶）。
pub(crate) fn layout_width_for(available_width: f32) -> f32 {
    (available_width - 2.0 * H_PADDING).clamp(1.0, READING_MAX_WIDTH)
}

/// 阅读列左缘：宽窗口时水平居中，窄窗口时保留左安全边距。
pub(crate) fn column_left(content_left: f32, content_width: f32, layout_width: f32) -> f32 {
    content_left + ((content_width - layout_width) * 0.5).max(0.0)
}

/// 列表项为项目符号/编号预留的列宽（逻辑像素）。
pub(crate) const LIST_MARKER_WIDTH: f32 = 24.0;

/// 块内文本列相对块左缘的横向偏移（ListItem 缩进 / Quote 竖线 / CodeBlock 内边距）。
/// 布局宽度、渲染位置与命中测试共用同一规则。
pub(crate) fn text_offset_x(block: &Block) -> f32 {
    match &block.kind {
        BlockKind::ListItem { indent, .. } => f32::from(*indent) * 16.0 + LIST_MARKER_WIDTH,
        BlockKind::Quote { callout: Some(_) } => 28.0,
        BlockKind::Quote { callout: None } => 10.0,
        BlockKind::CodeBlock { .. } | BlockKind::MathBlock => 8.0,
        // 表格与阅读列左对齐（不再额外右移）。
        BlockKind::Table => 0.0,
        _ => 0.0,
    }
}

/// 块文本的字体与行高（必须与 `karst-editor` 的 `compute_block_layout` 保持一致）。
pub(crate) fn font_and_line_height(block: &Block, style: &Style) -> (FontId, f32) {
    if let Some(level) = block.kind.heading_level() {
        let idx = usize::from(level.clamp(1, 6) - 1);
        let scale = style.heading_scale[idx];
        return (
            FontId::proportional(style.font_size * scale),
            style.line_height * scale,
        );
    }
    match &block.kind {
        BlockKind::CodeBlock { .. } | BlockKind::MathBlock => {
            (FontId::monospace(style.code_font_size), style.line_height)
        }
        _ => (FontId::proportional(style.font_size), style.line_height),
    }
}
