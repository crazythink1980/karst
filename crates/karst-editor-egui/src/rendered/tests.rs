use super::code::code_chip_rects;
use super::table::CELL_PAD_Y;
use super::*;
use crate::render::text_offset_x;
use egui::FontId;
use karst_editor::Style;

impl RenderPalette {
    pub fn from_visuals(visuals: &egui::Visuals) -> Self {
        Self {
            text: visuals.text_color(),
            text_secondary: visuals
                .weak_text_color
                .unwrap_or_else(|| visuals.text_color()),
            strong: visuals.strong_text_color(),
            code_bg: visuals.code_bg_color,
            link: visuals.hyperlink_color,
            marker: visuals.weak_text_color.unwrap_or(visuals.text_color()),
            table_header_bg: visuals.faint_bg_color,
            table_border: visuals.widgets.noninteractive.bg_stroke.color,
            table_outer_border: visuals.widgets.noninteractive.bg_stroke.color,
            table_row_hover: visuals.faint_bg_color,
            highlight_bg: visuals.selection.bg_fill,
            accent: visuals.hyperlink_color,
            accent_weak: visuals.selection.bg_fill,
            border: visuals.widgets.noninteractive.bg_stroke.color,
            bg_content: visuals.panel_fill,
            warning: visuals.warn_fg_color,
            warning_bg: visuals.warn_fg_color.gamma_multiply(0.2),
            error: visuals.error_fg_color,
            error_weak: visuals.error_fg_color.gamma_multiply(0.2),
        }
    }
}
use crate::measurer::EguiTextMeasurer;
use crate::render::font_and_line_height;
use karst_core::{Block, BlockId, BlockKind};
use karst_editor::{LayoutCache, MemoryLayoutCache};

fn para(id: u64, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
    }
}

#[test]
fn inline_rendered_layout_hides_markers_and_maps_offsets() {
    let ctx = egui::Context::default();
    // 触发一次 pass 以初始化字体
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();

    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = para(1, "**ab** c");
    let style = Style::default();
    let (layout, paint) =
        rendered_layout_and_paint(&block, 500.0, &style, &palette, &ctx, None, false, false)
            .expect("应渲染");
    let RenderedPaint::Inline {
        galley,
        source_map,
        text_len,
        ..
    } = paint
    else {
        panic!("应为行内渲染");
    };
    let galley = galley.expect("非空文本应有 galley");
    assert_eq!(galley.text(), "ab c");
    assert_eq!(text_len, 8);
    assert_eq!(source_map[0], 2);
    assert!(layout.height >= style.line_height);
}

#[test]
fn table_rendered_layout_has_grid_and_cell_galley() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();

    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = Block {
        id: BlockId(1),
        kind: BlockKind::Table,
        text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
    };
    let style = Style::default();
    let (layout, paint) =
        rendered_layout_and_paint(&block, 400.0, &style, &palette, &ctx, None, false, false)
            .expect("应渲染表格");
    let RenderedPaint::Table(table) = paint else {
        panic!("应为表格渲染");
    };
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[0].cells.len(), 2);
    assert_eq!(table.rows[0].cells[0].galley.as_ref().unwrap().text(), "A");
    assert!(table.height > style.line_height);
    assert!(layout.height > table.height);
}

#[test]
fn table_columns_follow_content_width_and_stay_within_column() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();
    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = Block {
        id: BlockId(1),
        kind: BlockKind::Table,
        text: "| 很长的第一列表头 | B |\n|---|---|\n| 短 | 一个明显更长的第二列内容 |".to_owned(),
    };
    let style = Style::default();
    let (_, paint) =
        rendered_layout_and_paint(&block, 500.0, &style, &palette, &ctx, None, false, false)
            .expect("应渲染表格");
    let RenderedPaint::Table(table) = paint else {
        panic!("应为表格渲染");
    };
    let first = table.rows[0].cells[0].col_width;
    let second = table.rows[0].cells[1].col_width;
    assert!(
        (first - second).abs() > 1.0,
        "列宽应按内容权重分配，而不是均分: first={first} second={second}"
    );
    assert_eq!(table.width, 500.0, "表格应统一占满阅读列宽度");
    assert!(
        (first + second - 500.0).abs() < 0.5,
        "列宽之和应等于表格宽度"
    );
}

#[test]
fn table_source_editing_and_rendered_cells_use_same_font() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();

    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = Block {
        id: BlockId(1),
        kind: BlockKind::Table,
        text: "| A | B |\n|---|---|\n| 1 | 2 |".to_owned(),
    };
    let style = Style::default();
    let (_, paint) =
        rendered_layout_and_paint(&block, 400.0, &style, &palette, &ctx, None, false, false)
            .unwrap();
    let RenderedPaint::Table(table) = paint else {
        panic!("应为表格渲染");
    };
    let cell = &table.rows[1].cells[0];
    let cell_galley = cell.galley.as_ref().expect("表体单元格应渲染文本");
    let cell_font = &cell_galley.job.sections[0].format.font_id;
    let (source_font, source_line_height) = font_and_line_height(&block, &style);
    assert_eq!(
        cell_font, &source_font,
        "表格源码编辑与表体渲染网格应使用相同字体"
    );
    assert_eq!(source_font, FontId::proportional(style.font_size));
    assert_eq!(source_line_height, style.line_height);
}

#[test]
fn rendered_hit_test_maps_click_to_source_offset() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();

    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = para(1, "**ab** c");
    let style = Style::default();
    let (_, paint) =
        rendered_layout_and_paint(&block, 500.0, &style, &palette, &ctx, None, false, false)
            .unwrap();
    let hit = rendered_hit_test(&block, &paint, egui::pos2(0.0, 5.0), egui::pos2(0.0, 0.0));
    assert_eq!(hit, Some(2), "点击行首应落在源码 'a'（偏移 2）");
}

#[test]
fn rendered_plain_text_layout_matches_raw_height() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();

    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = para(
        1,
        "plain text that may wrap across several lines when narrow",
    );
    let style = Style::default();
    let (rendered, _) =
        rendered_layout_and_paint(&block, 200.0, &style, &palette, &ctx, None, false, false)
            .unwrap();
    let measurer = EguiTextMeasurer::new(ctx.clone());
    let mut cache = MemoryLayoutCache::new();
    let raw = cache.layout_block(&block, 200.0, &style, &measurer).clone();
    assert!(
        (rendered.height - raw.height).abs() < 0.01,
        "rendered height={} raw height={}",
        rendered.height,
        raw.height
    );
}

#[test]
fn table_hit_test_maps_to_cell_source_offset() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();

    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = Block {
        id: BlockId(1),
        kind: BlockKind::Table,
        text: "| A | B |\n|---|---|\n| **bold** | 2 |".to_owned(),
    };
    let style = Style::default();
    let (_, paint) =
        rendered_layout_and_paint(&block, 400.0, &style, &palette, &ctx, None, false, false)
            .unwrap();
    let RenderedPaint::Table(table) = &paint else {
        panic!("应为表格渲染");
    };
    let row = &table.rows[1];
    let cell = &row.cells[0];
    let pointer = egui::pos2(
        text_offset_x(&block) + cell.x + 1.0,
        row.y + CELL_PAD_Y + 2.0,
    );
    let hit = rendered_hit_test(&block, &paint, pointer, egui::pos2(0.0, 0.0)).unwrap();
    let source: String = block.text.chars().skip(hit).take(4).collect();
    assert_eq!(source, "bold", "点击单元格应映射到单元格内容的源码偏移");
}

#[test]
fn paragraph_hard_break_renders_newline_and_soft_break_space() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();
    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let style = Style::default();

    let hard = para(1, "a  \nb");
    let (_, paint) =
        rendered_layout_and_paint(&hard, 400.0, &style, &palette, &ctx, None, false, false)
            .unwrap();
    let RenderedPaint::Inline { galley, .. } = paint else {
        panic!("应为行内渲染");
    };
    assert_eq!(galley.unwrap().text(), "a\nb");

    let soft = para(2, "a\nb");
    let (_, paint) =
        rendered_layout_and_paint(&soft, 400.0, &style, &palette, &ctx, None, false, false)
            .unwrap();
    let RenderedPaint::Inline { galley, .. } = paint else {
        panic!("应为行内渲染");
    };
    assert_eq!(galley.unwrap().text(), "a b");
}

#[test]
fn multiline_quote_keeps_line_breaks_in_rendered_galley() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();

    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = Block {
        id: BlockId(1),
        kind: BlockKind::Quote { callout: None },
        text: "first\n**second**".to_owned(),
    };
    let style = Style::default();
    let (_, paint) =
        rendered_layout_and_paint(&block, 400.0, &style, &palette, &ctx, None, false, false)
            .unwrap();
    let RenderedPaint::Inline { galley, .. } = paint else {
        panic!("引用应为行内渲染");
    };
    let galley = galley.expect("非空引用应有 galley");
    assert_eq!(galley.text(), "first\nsecond");
}

#[test]
fn inline_code_records_ranges_and_draws_chip_not_egui_background() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();

    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = para(1, "a `code` b");
    let style = Style::default();
    let (_, paint) =
        rendered_layout_and_paint(&block, 400.0, &style, &palette, &ctx, None, false, false)
            .unwrap();
    let RenderedPaint::Inline {
        galley,
        code_ranges,
        ..
    } = paint
    else {
        panic!("应为行内渲染");
    };
    let galley = galley.expect("非空文本应有 galley");
    assert_eq!(code_ranges, vec![2..6], "`code` 在渲染文本中的 byte 范围");
    assert!(
        galley
            .job
            .sections
            .iter()
            .all(|section| section.format.background == Color32::TRANSPARENT),
        "行内代码背景应改为自绘圆角矩形，不再使用 egui 矩形背景"
    );
}

#[test]
fn consecutive_code_lines_have_gap_between_rounded_chips() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();

    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = Block {
        id: BlockId(1),
        kind: BlockKind::Quote { callout: None },
        text: "`a`\n`b`".to_owned(),
    };
    let style = Style::default();
    let (_, paint) =
        rendered_layout_and_paint(&block, 400.0, &style, &palette, &ctx, None, false, false)
            .unwrap();
    let RenderedPaint::Inline {
        galley,
        code_ranges,
        ..
    } = paint
    else {
        panic!("引用应为行内渲染");
    };
    let galley = galley.expect("非空引用应有 galley");
    assert_eq!(code_ranges.len(), 2);
    let rects = code_chip_rects(&galley, &code_ranges, egui::pos2(0.0, 0.0));
    assert_eq!(rects.len(), 2, "每行代码应各有一个背景矩形");
    assert!(
        rects[0].bottom() + 1.0 < rects[1].top(),
        "连续两行代码背景不应接触: {rects:?}"
    );
    assert!(
        rects[0].height() < style.line_height,
        "代码背景高度应小于行高并留出上下间隙: {:?}",
        rects[0]
    );
}

mod palette_tests {
    use super::super::inline::format_for;
    use super::super::*;
    use crate::render::RenderStyle;
    use egui::FontFamily;
    use karst_markdown::parse_inline;

    #[test]
    fn light_and_dark_palettes_differ() {
        let light = RenderStyle {
            text_primary: Color32::from_rgb(0x37, 0x35, 0x2F),
            ..RenderStyle::default()
        };
        let dark = RenderStyle {
            text_primary: Color32::from_rgb(0xE8, 0xE8, 0xE5),
            ..RenderStyle::default()
        };
        let lp = RenderPalette::from_render_style(&light);
        let dp = RenderPalette::from_render_style(&dark);
        assert_ne!(lp, dp);
    }
    #[test]
    fn bold_and_heading_runs_use_strong_family() {
        let palette = RenderPalette::from_render_style(&RenderStyle::default());
        let normal = parse_inline("plain");
        let bold = parse_inline("**bold**");
        let code = parse_inline("`code`");
        let strong_family = FontFamily::Name(crate::STRONG_FONT_FAMILY.into());
        let normal_format = format_for(&normal[0], 15.0, 24.0, &palette, false, false);
        let bold_format = format_for(&bold[0], 15.0, 24.0, &palette, false, false);
        let heading_format = format_for(&normal[0], 20.0, 30.0, &palette, true, true);
        let code_format = format_for(&code[0], 15.0, 24.0, &palette, false, false);
        assert_eq!(normal_format.font_id.family, FontFamily::Proportional);
        assert_eq!(bold_format.font_id.family, strong_family);
        assert_eq!(heading_format.font_id.family, strong_family);
        assert_eq!(code_format.font_id.family, FontFamily::Monospace);
        assert_eq!(
            code_format.font_id.size, 15.0,
            "行内代码应与正文使用同一字号，避免英文高度不齐"
        );
        assert_eq!(
            code_format.line_height, normal_format.line_height,
            "行内代码与正文应共享行高"
        );
    }
}

#[test]
fn render_route_maps_block_kind_capabilities() {
    use karst_core::BlockKind;
    assert_eq!(route_for(&BlockKind::Paragraph), RenderRoute::Inline);
    assert_eq!(route_for(&BlockKind::Heading(2)), RenderRoute::Inline);
    assert_eq!(
        route_for(&BlockKind::ListItem {
            ordered: true,
            indent: 0,
            number: 1,
            checked: None,
        }),
        RenderRoute::Inline
    );
    assert_eq!(
        route_for(&BlockKind::Quote { callout: None }),
        RenderRoute::Inline
    );
    assert_eq!(route_for(&BlockKind::Table), RenderRoute::Table);
    assert_eq!(
        route_for(&BlockKind::CodeBlock { lang: None }),
        RenderRoute::SourceOnly
    );
    assert_eq!(route_for(&BlockKind::Divider), RenderRoute::SourceOnly);
}

#[test]
fn format_for_consumes_extended_styles_and_kinds() {
    use super::inline::format_for;
    use crate::render::RenderStyle;
    use karst_markdown::{InlineRun, InlineRunKind, InlineStyle};
    let palette = RenderPalette::from_render_style(&RenderStyle::default());
    let mut run = InlineRun {
        text: "x".to_owned(),
        style: InlineStyle::HIGHLIGHT,
        kind: InlineRunKind::Text,
        image: None,
        marker: None,
        source_start: 0,
        source_end: 1,
    };
    let highlighted = format_for(&run, 15.0, 24.0, &palette, false, false);
    assert_eq!(highlighted.background, palette.highlight_bg);

    run.style = InlineStyle::SUPERSCRIPT;
    let sup = format_for(&run, 15.0, 24.0, &palette, false, false);
    assert_eq!(sup.valign, egui::Align::TOP);
    assert_eq!(sup.line_height, None, "显式 line_height 会禁用 valign");
    assert!(sup.font_id.size < 15.0);

    run.style = InlineStyle::SUBSCRIPT;
    let sub = format_for(&run, 15.0, 24.0, &palette, false, false);
    assert_eq!(sub.valign, egui::Align::BOTTOM);

    run.style = InlineStyle::LINK;
    let link = format_for(&run, 15.0, 24.0, &palette, false, false);
    assert_eq!(link.color, palette.link);
    assert_eq!(
        link.underline,
        egui::Stroke::NONE,
        "链接下划线由渲染层统一自绘"
    );

    run.style = InlineStyle::empty();
    run.kind = InlineRunKind::Math;
    let math = format_for(&run, 15.0, 24.0, &palette, false, false);
    assert_eq!(math.font_id.family, egui::FontFamily::Monospace);
    assert_eq!(math.background, palette.code_bg);

    run.kind = InlineRunKind::WikiLink;
    let wiki = format_for(&run, 15.0, 24.0, &palette, false, false);
    assert_eq!(wiki.color, palette.link);
    assert_eq!(
        wiki.underline,
        egui::Stroke::NONE,
        "下划线改由渲染层统一自绘"
    );

    run.kind = InlineRunKind::FootnoteRef;
    let footnote = format_for(&run, 15.0, 24.0, &palette, false, false);
    assert_eq!(footnote.valign, egui::Align::TOP);
    assert_eq!(footnote.color, palette.link);
}

#[test]
fn inline_image_renders_alt_text_and_keeps_source_map() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();
    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = para(1, "见 ![图](attachments/a.png) 说明");
    let style = Style::default();
    let (_, paint) =
        rendered_layout_and_paint(&block, 500.0, &style, &palette, &ctx, None, false, false)
            .expect("应渲染");
    let RenderedPaint::Inline {
        galley,
        source_map,
        text_len,
        ..
    } = paint
    else {
        panic!("行内图片应走行内渲染");
    };
    let galley = galley.expect("非空文本应有 galley");
    assert!(galley.text().contains("图"), "text={}", galley.text());
    assert_eq!(text_len, block.text.chars().count());
    assert_eq!(*source_map.last().unwrap(), text_len);
    assert_eq!(
        route_for(&BlockKind::Image {
            url: "a".to_owned(),
            alt: "b".to_owned()
        }),
        RenderRoute::SourceOnly
    );
}

#[test]
fn link_runs_report_underline_ranges_for_custom_drawing() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();
    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = para(1, "see [link](https://x) 与 [另一个](https://y) 结束");
    let style = Style::default();
    let (_, paint) =
        rendered_layout_and_paint(&block, 500.0, &style, &palette, &ctx, None, false, false)
            .expect("应渲染");
    let RenderedPaint::Inline {
        underline_ranges, ..
    } = paint
    else {
        panic!("应为行内渲染");
    };
    assert_eq!(underline_ranges.len(), 2);
    assert!(underline_ranges.iter().all(|range| range.start < range.end));
}

#[test]
fn comments_are_hidden_when_inactive_and_shown_as_marker_when_active() {
    let ctx = egui::Context::default();
    let out = ctx.run_pass(egui::RawInput::default(), |_ctx| {});
    out.drop_without_applying_deltas();
    let palette = RenderPalette::from_visuals(&ctx.global_style().visuals);
    let block = para(1, "前 %%note%% 后");
    let style = Style::default();
    let (_, paint) =
        rendered_layout_and_paint(&block, 500.0, &style, &palette, &ctx, None, false, false)
            .expect("应渲染");
    let RenderedPaint::Inline { galley, .. } = paint else {
        panic!("应为行内渲染");
    };
    assert_eq!(
        galley.expect("非空文本应有 galley").text(),
        "前  后",
        "非活动块应隐藏注释及分隔符"
    );

    let (_, paint) =
        rendered_layout_and_paint(&block, 500.0, &style, &palette, &ctx, None, false, true)
            .expect("应渲染");
    let RenderedPaint::Inline { galley, .. } = paint else {
        panic!("应为行内渲染");
    };
    assert!(
        galley
            .expect("非空文本应有 galley")
            .text()
            .contains("%%note%%"),
        "当前活动块应显示注释源码（灰色）"
    );
}

#[test]
fn tag_and_comment_format_styles() {
    use super::inline::format_for;
    use crate::render::RenderStyle;
    use karst_markdown::{InlineRun, InlineRunKind, InlineStyle};
    let palette = RenderPalette::from_render_style(&RenderStyle::default());
    let mut run = InlineRun {
        text: "#rust".to_owned(),
        style: InlineStyle::empty(),
        kind: InlineRunKind::Tag,
        image: None,
        marker: None,
        source_start: 0,
        source_end: 5,
    };
    let tag = format_for(&run, 15.0, 24.0, &palette, false, false);
    assert_eq!(tag.color, palette.link, "行内标签使用链接色");

    run.kind = InlineRunKind::Comment;
    run.text = "%%note%%".to_owned();
    let comment = format_for(&run, 15.0, 24.0, &palette, false, false);
    assert_eq!(comment.color, palette.marker, "注释使用次要/灰色");
    assert!(comment.italics);
}
