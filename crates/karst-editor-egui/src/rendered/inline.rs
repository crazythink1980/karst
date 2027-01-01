//! 行内 Markdown 的 rich text 布局与绘制数据（非当前块）。

use std::ops::Range;

use egui::text::{LayoutJob, TextFormat};
use egui::{FontFamily, FontId, Stroke};
use karst_core::{AI_MARKER, Block, BlockKind, has_ai_marker, strip_ai_marker};
use karst_editor::{BlockLayout, LineBox, Style};
use karst_markdown::{
    InlineRun, InlineRunKind, InlineStyle, inline_display, insert_reveal_markers, parse_inline,
    parse_inline_multiline,
};

use crate::render::text_offset_x;

use super::{RenderPalette, RenderedPaint};

pub(crate) fn format_for(
    run: &InlineRun,
    base_size: f32,
    line_height: f32,
    palette: &RenderPalette,
    force_strong: bool,
    use_strong_family: bool,
) -> TextFormat {
    if run.is_reveal_marker() {
        return TextFormat {
            font_id: FontId::proportional(base_size * 0.95),
            color: palette.marker,
            line_height: Some(line_height),
            ..Default::default()
        };
    }
    let strong_font = use_strong_family || run.has_style(InlineStyle::BOLD);
    let mut format = TextFormat {
        font_id: if strong_font {
            FontId::new(
                base_size,
                FontFamily::Name(crate::STRONG_FONT_FAMILY.into()),
            )
        } else {
            FontId::proportional(base_size)
        },
        color: if force_strong || run.has_style(InlineStyle::BOLD) {
            palette.strong
        } else {
            palette.text
        },
        line_height: Some(line_height),
        ..Default::default()
    };
    if run.has_style(InlineStyle::ITALIC) {
        format.italics = true;
    }
    if run.has_style(InlineStyle::CODE) {
        // 行内代码与正文使用同一字号，避免与相邻英文文本的字高/基线视觉不齐。
        format.font_id = FontId::monospace(base_size);
    }
    if run.has_style(InlineStyle::LINK) {
        // 下划线由渲染层按行统一自绘（避免中英文 fallback 字形底线高度不一致）。
        format.color = palette.link;
    }
    if run.has_style(InlineStyle::STRIKE) {
        format.strikethrough = Stroke::new(1.0, palette.text);
    }
    if run.has_style(InlineStyle::HIGHLIGHT) {
        format.background = palette.highlight_bg;
    }
    if run.has_style(InlineStyle::SUPERSCRIPT) {
        format.font_id.size = base_size * 0.72;
        // 显式 line_height 会让 epaint 忽略 valign；置空后 TOP/BOTTOM 才能真正抬高/下沉。
        format.line_height = None;
        format.valign = egui::Align::TOP;
    }
    if run.has_style(InlineStyle::SUBSCRIPT) {
        format.font_id.size = base_size * 0.72;
        format.line_height = None;
        format.valign = egui::Align::BOTTOM;
    }
    match run.kind {
        InlineRunKind::Math => {
            // M5：公式先降级显示源码（等宽 + 代码底色 + 次要文本色），不做排版。
            format.font_id = FontId::monospace(base_size * 0.9);
            format.color = palette.text_secondary;
            format.background = palette.code_bg;
        }
        InlineRunKind::WikiLink | InlineRunKind::Image => {
            format.color = palette.link;
        }
        InlineRunKind::FootnoteRef => {
            format.color = palette.link;
            format.font_id.size *= 0.8;
            format.valign = egui::Align::TOP;
        }
        InlineRunKind::Tag => {
            format.color = palette.link;
        }
        InlineRunKind::Comment => {
            format.color = palette.marker;
            format.italics = true;
        }
        InlineRunKind::Text | InlineRunKind::TaskListMarker(_) | InlineRunKind::RevealMarker => {}
    }
    format
}

/// 构造行内 LayoutJob，返回：
/// - 行内代码 byte 范围（自绘圆角背景）；
/// - 链接/图片/Wikilink 的 char 范围（渲染层按行统一自绘下划线）。
pub(crate) fn inline_job(
    runs: &[InlineRun],
    base_size: f32,
    line_height: f32,
    max_width: f32,
    palette: &RenderPalette,
    force_strong: bool,
    use_strong_family: bool,
) -> (LayoutJob, Vec<Range<usize>>, Vec<Range<usize>>) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width.max(1.0);
    let mut code_ranges = Vec::new();
    let mut underline_ranges = Vec::new();
    let mut byte_offset = 0usize;
    let mut char_offset = 0usize;
    for run in runs {
        let len = run.text.len();
        let chars = run.text.chars().count();
        if run.has_style(InlineStyle::CODE) && len > 0 {
            code_ranges.push(byte_offset..byte_offset + len);
        }
        if chars > 0
            && (run.has_style(InlineStyle::LINK)
                || matches!(run.kind, InlineRunKind::WikiLink | InlineRunKind::Image))
        {
            underline_ranges.push(char_offset..char_offset + chars);
        }
        job.append(
            &run.text,
            0.0,
            format_for(
                run,
                base_size,
                line_height,
                palette,
                force_strong,
                use_strong_family,
            ),
        );
        byte_offset += len;
        char_offset += chars;
    }
    (job, code_ranges, underline_ranges)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn inline_layout_and_paint(
    block: &Block,
    width: f32,
    style: &Style,
    palette: &RenderPalette,
    ctx: &egui::Context,
    reveal: Option<(usize, usize)>,
    show_ai_marker: bool,
    show_comments: bool,
) -> (BlockLayout, RenderedPaint) {
    let visible_text = strip_ai_marker(&block.text);
    let text_len = visible_text.chars().count();
    let runs = if matches!(block.kind, BlockKind::Quote { .. }) && visible_text.contains('\n') {
        parse_inline_multiline(visible_text)
    } else {
        parse_inline(visible_text)
    };
    let mut runs = runs;
    if !show_comments {
        runs.retain(|run| run.kind != InlineRunKind::Comment);
    }
    insert_reveal_markers(&mut runs, visible_text, reveal);
    if show_ai_marker && has_ai_marker(&block.text) {
        // 当前光标所在块：以灰色揭示显示 AI 标记（其他块隐藏）。
        runs.push(InlineRun {
            text: AI_MARKER.to_owned(),
            style: InlineStyle::empty(),
            kind: InlineRunKind::RevealMarker,
            image: None,
            marker: None,
            source_start: text_len,
            source_end: text_len + AI_MARKER.chars().count(),
        });
    }
    let (display, source_map) = inline_display(&runs, text_len);
    let (base_size, line_height) = match &block.kind {
        BlockKind::Heading(level) => {
            let idx = usize::from((*level).clamp(1, 6) - 1);
            let scale = style.heading_scale[idx];
            (style.font_size * scale, style.line_height * scale)
        }
        _ => (style.font_size, style.line_height),
    };
    let force_strong = block.kind.is_heading();
    let (galley, code_ranges, underline_ranges) = if display.is_empty() {
        (None, Vec::new(), Vec::new())
    } else {
        let (job, code_ranges, underline_ranges) = inline_job(
            &runs,
            base_size,
            line_height,
            width,
            palette,
            force_strong,
            force_strong,
        );
        (
            Some(ctx.fonts_mut(|fonts| fonts.layout_job(job))),
            code_ranges,
            underline_ranges,
        )
    };

    let top_pad = if block.kind.is_heading() {
        style.heading_gap_before.max(0.0)
    } else {
        0.0
    };
    let mut lines = Vec::new();
    if let Some(galley) = &galley {
        let total_chars = display.chars().count();
        let mut cursor = 0usize;
        for placed in &galley.rows {
            let incl = placed.char_count_including_newline().0;
            let excl = placed.char_count_excluding_newline().0;
            let start = cursor.min(total_chars);
            let end = (cursor + excl).min(total_chars);
            lines.push(LineBox {
                char_start: source_map.get(start).copied().unwrap_or(text_len),
                char_end: source_map.get(end).copied().unwrap_or(text_len),
                y: top_pad + placed.pos.y,
                height: placed.row.size.y.max(1.0),
                width: placed.row.size.x,
            });
            cursor += incl;
        }
    }
    if lines.is_empty() {
        lines.push(LineBox {
            char_start: 0,
            char_end: 0,
            y: top_pad,
            height: line_height,
            width: 0.0,
        });
    }
    let text_height = galley
        .as_ref()
        .map(|g| g.size().y)
        .unwrap_or(line_height)
        .max(line_height);
    let gap = if block.kind.is_list_item() {
        style.list_gap
    } else {
        style.paragraph_gap
    };
    let content_height = top_pad + text_height;
    let layout = BlockLayout {
        height: content_height + gap,
        lines,
        width,
    };
    let block_width = width + text_offset_x(block);
    (
        layout,
        RenderedPaint::Inline {
            galley,
            code_ranges,
            underline_ranges,
            source_map,
            text_len,
            top_pad,
            block_width,
            content_height,
        },
    )
}
