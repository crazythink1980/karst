//! `EguiTextMeasurer`：用 egui 的字体系统实现 `karst_editor::TextMeasurer`。
//!
//! egui 0.37 的 `FontsView::layout_job` 需要 `&mut FontsView`，因此通过
//! `ctx.fonts_mut(|fonts| fonts.layout_job(job))` 调用（不能用只读的 `ctx.fonts`）。
//! 测量与渲染共用 [`layout_galley`]：`LayoutJob::simple` + `TextFormat::line_height`。

use std::sync::Arc;

use egui::text::LayoutJob;
use egui::{Color32, FontId, Galley};
use karst_editor::{MeasuredLine, MeasuredText, TextMeasurer, TextStyle};

/// 文本度量器：持有 `egui::Context` 克隆（`Context` 内部是 Arc，克隆很便宜）。
#[derive(Clone)]
pub struct EguiTextMeasurer {
    ctx: egui::Context,
}

impl EguiTextMeasurer {
    pub fn new(ctx: egui::Context) -> Self {
        Self { ctx }
    }

    /// 借出内部的 egui 上下文
    pub fn context(&self) -> &egui::Context {
        &self.ctx
    }
}

/// 按 `TextStyle::monospace` 选 `FontId::monospace` / `FontId::proportional`。
pub(crate) fn font_id_for(style: &TextStyle) -> FontId {
    if style.monospace {
        FontId::monospace(style.font_size)
    } else {
        FontId::proportional(style.font_size)
    }
}

/// 用 egui 布局一段文本（测量与渲染共用）。
///
/// - `LayoutJob::simple(text, font_id, color, max_width)`：按 `max_width` 折行、按 `\n` 换行；
/// - 再把 `sections[0].format.line_height` 设为传入行高（保证与 `BlockLayout` 的高度一致）。
pub(crate) fn layout_galley(
    ctx: &egui::Context,
    text: &str,
    font_id: FontId,
    line_height: f32,
    max_width: f32,
    color: Color32,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font_id, color, max_width);
    if let Some(section) = job.sections.first_mut() {
        section.format.line_height = Some(line_height);
    }
    ctx.fonts_mut(|fonts| fonts.layout_job(job))
}

/// 把 `Galley` 转成内核的 `MeasuredText`：
/// 逐 `PlacedRow` 取 `text()` 与 char 数（`char_count_including_newline` 推进全局 char 游标，
/// `char_count_excluding_newline` 作为本行的 `char_end`，隐式 `\n` 归入下一行起点之前）。
fn measured_from_galley(galley: &Galley, line_height: f32) -> MeasuredText {
    let mut lines = Vec::with_capacity(galley.rows.len());
    let mut char_cursor = 0usize;
    for placed in &galley.rows {
        let incl = placed.char_count_including_newline().0;
        let excl = placed.char_count_excluding_newline().0;
        let start = char_cursor;
        let end = char_cursor + excl;
        lines.push(MeasuredLine {
            text: placed.text(),
            char_start: start,
            char_end: end,
            width: placed.row.size.x,
        });
        char_cursor += incl;
    }
    if lines.is_empty() {
        lines.push(MeasuredLine {
            text: String::new(),
            char_start: 0,
            char_end: 0,
            width: 0.0,
        });
    }
    let total_width = lines.iter().map(|l| l.width).fold(0.0_f32, f32::max);
    let total_height = lines.len() as f32 * line_height;
    MeasuredText {
        lines,
        total_width,
        total_height,
    }
}

impl TextMeasurer for EguiTextMeasurer {
    fn measure(&self, text: &str, style: &TextStyle, max_width: f32) -> MeasuredText {
        // 空文本保证返回 1 个空行（与 FixedWidthMeasurer 一致）
        if text.is_empty() {
            return MeasuredText {
                lines: vec![MeasuredLine {
                    text: String::new(),
                    char_start: 0,
                    char_end: 0,
                    width: 0.0,
                }],
                total_width: 0.0,
                total_height: style.line_height,
            };
        }
        let font_id = font_id_for(style);
        // 颜色只影响字形栅格，不影响度量；用深灰占位
        let galley = layout_galley(
            &self.ctx,
            text,
            font_id,
            style.line_height,
            max_width,
            Color32::from_gray(30),
        );
        measured_from_galley(&galley, style.line_height)
    }
}

#[cfg(test)]
#[path = "measurer_tests.rs"]
mod tests;
