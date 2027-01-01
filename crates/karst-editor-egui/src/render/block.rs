//! 草稿/源码模式下的单个块绘制。

use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, FontId, Painter, Pos2, Rect, Stroke};
use karst_core::{AI_MARKER, Block, BlockKind, has_ai_marker, strip_ai_marker};
use karst_editor::{BlockLayout, Style};

use crate::measurer::layout_galley;

use super::code_highlight::highlighted_code_galley;
use super::{
    CalloutPalette, RenderColors, callout_colors, font_and_line_height, paint_callout_chrome,
    paint_task_checkbox, task_checkbox_rect, text_offset_x,
};

/// 当前编辑块（源码布局）的文本 galley：AI 标记后缀用次要文本色显示，其余保持原色。
fn block_text_galley(
    ctx: &egui::Context,
    text: &str,
    font_id: FontId,
    line_height: f32,
    max_width: f32,
    colors: RenderColors,
) -> std::sync::Arc<egui::Galley> {
    if !has_ai_marker(text) {
        return layout_galley(ctx, text, font_id, line_height, max_width, colors.text);
    }
    let visible = strip_ai_marker(text);
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width.max(1.0);
    if !visible.is_empty() {
        job.append(
            visible,
            0.0,
            TextFormat {
                font_id: font_id.clone(),
                color: colors.text,
                line_height: Some(line_height),
                ..Default::default()
            },
        );
    }
    job.append(
        AI_MARKER,
        0.0,
        TextFormat {
            font_id,
            color: colors.text_secondary,
            line_height: Some(line_height),
            ..Default::default()
        },
    );
    ctx.fonts_mut(|fonts| fonts.layout_job(job))
}

/// 源码/活动块的缓存绘制数据（`SourcePaint` 与渲染态 `RenderedPaint` 分开缓存）。
pub(crate) struct SourcePaint {
    pub(crate) galley: Option<std::sync::Arc<egui::Galley>>,
}

/// 构建源码块缓存（CodeBlock 走词法高亮，其余源码块使用 `block_text_galley`）。
///
/// 调用方（`view/layout.rs`）负责按块内容 hash、宽度、字体/行高、调色板与源/渲染态
/// 失效缓存；`highlight_code=false` 仅用于正在编辑的大代码块高亮防抖。
pub(crate) fn build_source_paint(
    ctx: &egui::Context,
    block: &Block,
    layout: &BlockLayout,
    style: &Style,
    colors: RenderColors,
    highlight_code: bool,
) -> SourcePaint {
    if block.kind.is_divider() || block.text.is_empty() {
        return SourcePaint { galley: None };
    }
    let avail_w = layout.width.max(1.0);
    let (font_id, line_height) = font_and_line_height(block, style);
    let galley = match &block.kind {
        BlockKind::CodeBlock { lang } => {
            if highlight_code {
                highlighted_code_galley(
                    ctx,
                    &block.text,
                    lang.as_deref(),
                    font_id,
                    line_height,
                    avail_w,
                    colors.text,
                    colors.accent,
                    colors.warning,
                    colors.text_secondary,
                )
            } else {
                layout_galley(ctx, &block.text, font_id, line_height, avail_w, colors.text)
            }
        }
        _ => block_text_galley(ctx, &block.text, font_id, line_height, avail_w, colors),
    };
    SourcePaint {
        galley: Some(galley),
    }
}

/// 绘制一个块（`pos` 为块左上的屏幕坐标；`layout_width` 为文本列总宽）。
///
/// `cached_galley` 来自 `EditorView::source_paints` 的源码块缓存；为 `None` 时按原路径重建。
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_block(
    painter: &Painter,
    block: &Block,
    layout: &BlockLayout,
    pos: Pos2,
    style: &Style,
    colors: RenderColors,
    list_marker: Option<&str>,
    cached_galley: Option<&std::sync::Arc<egui::Galley>>,
) {
    let ctx = painter.ctx();
    let x_off = text_offset_x(block);
    let top_pad = if block.kind.is_heading() {
        style.heading_gap_before.max(0.0)
    } else {
        0.0
    };
    let text_pos = egui::pos2(pos.x + x_off, pos.y + top_pad);
    // `BlockLayout.width` 是该块文本列的可用宽度（layout_width − text_offset_x）；
    // 块左缘起的总宽 = 可用宽度 + 文本列偏移（Divider 的 x_off 为 0，直接取 layout.width）。
    let avail_w = layout.width.max(1.0);
    let total_w = avail_w + x_off;

    match &block.kind {
        kind if kind.is_divider() => {
            // 水平线画在块高中央（块高 = paragraph_gap）
            let y = pos.y + layout.height * 0.5;
            painter.line_segment(
                [egui::pos2(pos.x, y), egui::pos2(pos.x + layout.width, y)],
                Stroke::new(1.0, colors.divider),
            );
        }
        BlockKind::CodeBlock { lang } => {
            let bg = Rect::from_min_size(
                pos,
                egui::vec2(total_w, layout.height.max(style.line_height)),
            );
            painter.rect_filled(bg, colors.code_radius, colors.code_bg);
            if !block.text.is_empty() {
                let galley = match cached_galley {
                    Some(galley) => galley.clone(),
                    None => {
                        let (font_id, line_height) = font_and_line_height(block, style);
                        highlighted_code_galley(
                            ctx,
                            &block.text,
                            lang.as_deref(),
                            font_id,
                            line_height,
                            avail_w,
                            colors.text,
                            colors.accent,
                            colors.warning,
                            colors.text_secondary,
                        )
                    }
                };
                painter.galley(text_pos, galley, colors.text);
            }
        }
        BlockKind::Table | BlockKind::MathBlock => {
            // 源码底色；表格正文比例字体，数学块等宽字体
            let bg = Rect::from_min_size(
                pos,
                egui::vec2(total_w, layout.height.max(style.line_height)),
            );
            painter.rect_filled(bg, colors.code_radius, colors.code_bg);
            if !block.text.is_empty() {
                let galley = match cached_galley {
                    Some(galley) => galley.clone(),
                    None => {
                        let (font_id, line_height) = font_and_line_height(block, style);
                        block_text_galley(ctx, &block.text, font_id, line_height, avail_w, colors)
                    }
                };
                painter.galley(text_pos, galley, colors.text);
            }
        }
        BlockKind::Quote { callout } => {
            if let Some(kind) = callout {
                let chrome = callout_colors(
                    *kind,
                    CalloutPalette {
                        accent: colors.accent,
                        accent_weak: colors.accent_weak,
                        warning: colors.warning,
                        warning_bg: colors.warning_bg,
                        error: colors.error,
                        error_weak: colors.error_weak,
                    },
                );
                let content_height = (layout.height - style.paragraph_gap).max(style.line_height);
                paint_callout_chrome(
                    painter,
                    pos,
                    total_w,
                    content_height,
                    *kind,
                    chrome,
                    style.line_height,
                );
            } else {
                // 左侧强调色竖线 + 文本（文本列右移见 text_offset_x）
                let bar_h = layout.height.max(style.line_height);
                painter.rect_filled(
                    Rect::from_min_size(pos, egui::vec2(3.0, bar_h)),
                    1.0,
                    colors.quote,
                );
            }
            if !block.text.is_empty() {
                let galley = match cached_galley {
                    Some(galley) => galley.clone(),
                    None => {
                        let (font_id, line_height) = font_and_line_height(block, style);
                        block_text_galley(ctx, &block.text, font_id, line_height, avail_w, colors)
                    }
                };
                painter.galley(text_pos, galley, colors.text);
            }
        }
        kind if kind.is_list_item() => {
            let BlockKind::ListItem {
                indent, checked, ..
            } = &block.kind
            else {
                unreachable!("is_list_item 保证为 ListItem");
            };
            if let Some(checked) = checked {
                let rect = task_checkbox_rect(pos, *indent, style.line_height);
                paint_task_checkbox(
                    painter,
                    rect,
                    *checked,
                    colors.accent,
                    colors.border,
                    colors.bg_content,
                );
            } else if let Some(marker) = list_marker {
                let font_id = FontId::proportional(style.font_size);
                let marker_galley = layout_galley(
                    ctx,
                    marker,
                    font_id,
                    style.line_height,
                    f32::INFINITY,
                    colors.text,
                );
                let marker_pos = egui::pos2(pos.x + f32::from(*indent) * 16.0, pos.y);
                painter.galley(marker_pos, marker_galley, colors.text);
            }
            if !block.text.is_empty() {
                let galley = match cached_galley {
                    Some(galley) => galley.clone(),
                    None => {
                        let (font_id, line_height) = font_and_line_height(block, style);
                        block_text_galley(ctx, &block.text, font_id, line_height, avail_w, colors)
                    }
                };
                painter.galley(text_pos, galley, colors.text);
            }
        }
        _ => {
            if !block.text.is_empty() {
                let galley = match cached_galley {
                    Some(galley) => galley.clone(),
                    None => {
                        let (font_id, line_height) = font_and_line_height(block, style);
                        block_text_galley(ctx, &block.text, font_id, line_height, avail_w, colors)
                    }
                };
                painter.galley(text_pos, galley, colors.text);
            }
        }
    }
}

/// 选中代码块：渲染围栏源码（前 ``` 与后 ```）并保留代码高亮/背景，
/// 顶部语言字段由 `code_edit` 覆盖编辑。
pub(crate) fn paint_selected_code_block(
    painter: &Painter,
    block: &Block,
    layout: &BlockLayout,
    pos: Pos2,
    style: &Style,
    colors: RenderColors,
    cached_galley: Option<&std::sync::Arc<egui::Galley>>,
) {
    let ctx = painter.ctx();
    let x_off = text_offset_x(block);
    let avail_w = layout.width.max(1.0);
    let total_w = avail_w + x_off;
    let line_h = style.line_height;
    let content_h = (layout.height - style.paragraph_gap).max(line_h * 2.0);
    let bg = Rect::from_min_size(pos, egui::vec2(total_w, content_h));
    painter.rect_filled(bg, colors.code_radius, colors.code_bg);

    let fence_font = FontId::monospace(style.code_font_size);
    let fence_x = pos.x + x_off;
    painter.text(
        egui::pos2(fence_x, pos.y + line_h * 0.5),
        Align2::LEFT_CENTER,
        "```",
        fence_font.clone(),
        colors.text_secondary,
    );
    if !block.text.is_empty() {
        let galley = match cached_galley {
            Some(galley) => galley.clone(),
            None => {
                let (font_id, code_line_h) = font_and_line_height(block, style);
                let lang = match &block.kind {
                    BlockKind::CodeBlock { lang } => lang.as_deref(),
                    _ => None,
                };
                highlighted_code_galley(
                    ctx,
                    &block.text,
                    lang,
                    font_id,
                    code_line_h,
                    avail_w,
                    colors.text,
                    colors.accent,
                    colors.warning,
                    colors.text_secondary,
                )
            }
        };
        painter.galley(egui::pos2(fence_x, pos.y + line_h), galley, colors.text);
    }
    let bottom_y = pos.y + content_h - line_h;
    painter.text(
        egui::pos2(fence_x, bottom_y + line_h * 0.5),
        Align2::LEFT_CENTER,
        "```",
        fence_font,
        colors.text_secondary,
    );
    painter.rect_stroke(
        Rect::from_min_size(pos, egui::vec2(total_w, content_h)),
        colors.code_radius,
        Stroke::new(1.5, colors.accent),
        egui::StrokeKind::Inside,
    );
}
