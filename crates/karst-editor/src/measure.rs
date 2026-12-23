//! 文本测量抽象与固定宽度测量器（供 `LayoutCache` 使用，不依赖任何 UI 框架）。
//!
//! 真实字体测量（egui 的字体系统）由 `karst-editor-egui` 在 M1 实现
//! `TextMeasurer`；M0 提供可预测的 [`FixedWidthMeasurer`] 用于布局内核的测试。

/// 块级样式参数（由调用方/主题传入；内核不关心具体字体）。
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    /// 正文字号（逻辑像素）
    pub font_size: f32,
    /// 正文行高（逻辑像素）
    pub line_height: f32,
    /// 块与块之间的下间距（逻辑像素；计入 `BlockLayout::height`）
    pub paragraph_gap: f32,
    /// 标题块上方的额外留白（逻辑像素；计入 `BlockLayout::height`，标题行从该偏移开始）
    pub heading_gap_before: f32,
    /// 列表项的下间距（逻辑像素；列表项之间更紧凑，计入 `BlockLayout::height`）
    pub list_gap: f32,
    /// Heading 1..=6 相对正文字号的倍率（索引 = level - 1）
    pub heading_scale: [f32; 6],
    /// 代码块字号（逻辑像素）
    pub code_font_size: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            font_size: 16.0,
            line_height: 24.0,
            paragraph_gap: 12.0,
            heading_gap_before: 0.0,
            list_gap: 4.0,
            heading_scale: [2.0, 1.75, 1.5, 1.3, 1.15, 1.0],
            code_font_size: 14.0,
        }
    }
}

/// 交给 `TextMeasurer::measure` 的文本样式。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub font_size: f32,
    pub line_height: f32,
    /// 是否使用等宽字体（M1 新增）：`CodeBlock` 为 `true`，其余块为 `false`。
    /// `FixedWidthMeasurer` 忽略此字段；egui 侧据此选 `FontId::monospace` / `proportional`。
    pub monospace: bool,
}

/// 一行换行后的文本度量。
#[derive(Clone, Debug, PartialEq)]
pub struct MeasuredLine {
    /// 该行对应原文本的字符片段
    pub text: String,
    /// 原文本中的起始 char 偏移（含）
    pub char_start: usize,
    /// 原文本中的结束 char 偏移（不含）
    pub char_end: usize,
    /// 该行宽度
    pub width: f32,
}

/// 一次 `measure` 调用的结果。
#[derive(Clone, Debug, PartialEq)]
pub struct MeasuredText {
    /// 至少 1 行（空文本也返回 1 个空行）
    pub lines: Vec<MeasuredLine>,
    /// 最宽行的宽度
    pub total_width: f32,
    /// 总高度 = 行数 × `TextStyle::line_height`
    pub total_height: f32,
}

/// 文本测量抽象：给定文本、样式与可用宽度，返回按宽度折行的结果。
pub trait TextMeasurer {
    fn measure(&self, text: &str, style: &TextStyle, max_width: f32) -> MeasuredText;
}

/// 固定字符宽度的测量器（测试用）：每个 char 宽度相同，按 `max_width` 贪心折行。
///
/// - 每行最多容纳 `floor(max_width / char_width)` 个 char（至少 1 个）；
/// - `max_width` 非正或非有限时按“不折行”（单行）处理；
/// - 空文本返回 1 个空行（`char_start = char_end = 0`）。
#[derive(Clone, Debug, PartialEq)]
pub struct FixedWidthMeasurer {
    pub char_width: f32,
}

impl FixedWidthMeasurer {
    pub fn new(char_width: f32) -> Self {
        Self { char_width }
    }
}

impl TextMeasurer for FixedWidthMeasurer {
    fn measure(&self, text: &str, style: &TextStyle, max_width: f32) -> MeasuredText {
        let cw = self.char_width;
        let chars: Vec<char> = text.chars().collect();
        let lines = if chars.is_empty() {
            vec![MeasuredLine {
                text: String::new(),
                char_start: 0,
                char_end: 0,
                width: 0.0,
            }]
        } else {
            let per_line = if cw > 0.0 && max_width.is_finite() && max_width > 0.0 {
                ((max_width / cw).floor() as usize).max(1)
            } else {
                usize::MAX
            };
            let mut lines = Vec::new();
            let mut start = 0usize;
            while start < chars.len() {
                let end = start.saturating_add(per_line).min(chars.len());
                let line_text: String = chars[start..end].iter().collect();
                lines.push(MeasuredLine {
                    width: (end - start) as f32 * cw,
                    text: line_text,
                    char_start: start,
                    char_end: end,
                });
                start = end;
            }
            lines
        };

        let total_width = lines.iter().map(|l| l.width).fold(0.0_f32, f32::max);
        let total_height = lines.len() as f32 * style.line_height;
        MeasuredText {
            lines,
            total_width,
            total_height,
        }
    }
}

#[cfg(test)]
#[path = "measure_tests.rs"]
mod tests;
