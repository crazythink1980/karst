use super::*;
use karst_editor::Style;

fn ts(line_height: f32, monospace: bool) -> TextStyle {
    TextStyle {
        font_size: 14.0,
        line_height,
        monospace,
    }
}

/// 在 `run_ui` 闭包内测：egui 的 Fonts 在首次 pass 后才可用
fn with_ctx<R>(mut f: impl FnMut(&egui::Context, &EguiTextMeasurer) -> R) -> R {
    let ctx = egui::Context::default();
    let measurer = EguiTextMeasurer::new(ctx.clone());
    let mut out: Option<R> = None;
    let full = ctx.run_ui(egui::RawInput::default(), |_ui| {
        out = Some(f(&ctx, &measurer));
    });
    // 测试里不真正上屏：显式丢弃 textures_delta（否则 epaint 在 Drop 时 panic）
    full.drop_without_applying_deltas();
    out.expect("run_ui 闭包应被执行")
}

#[test]
fn font_id_selection_respects_monospace_flag() {
    let prop = font_id_for(&ts(20.0, false));
    let mono = font_id_for(&ts(20.0, true));
    assert_eq!(prop.size, 14.0);
    assert_eq!(mono.size, 14.0);
    assert_ne!(prop.family, mono.family);
    assert_eq!(prop.family, egui::FontFamily::Proportional);
    assert_eq!(mono.family, egui::FontFamily::Monospace);
}

#[test]
fn empty_text_yields_one_empty_line_with_line_height() {
    with_ctx(|_, m| {
        let out = m.measure("", &ts(20.0, false), 200.0);
        assert_eq!(out.lines.len(), 1);
        assert_eq!(out.lines[0].text, "");
        assert_eq!(out.lines[0].char_start, 0);
        assert_eq!(out.lines[0].char_end, 0);
        assert_eq!(out.lines[0].width, 0.0);
        assert_eq!(out.total_width, 0.0);
        assert_eq!(out.total_height, 20.0);
    });
}

#[test]
fn single_line_text_covers_all_chars() {
    with_ctx(|_, m| {
        let out = m.measure("hello", &ts(20.0, false), 10_000.0);
        assert_eq!(out.lines.len(), 1);
        assert_eq!(out.lines[0].text, "hello");
        assert_eq!(out.lines[0].char_start, 0);
        assert_eq!(out.lines[0].char_end, 5);
        assert!(out.lines[0].width > 0.0);
        assert_eq!(out.total_height, 20.0);
        assert_eq!(out.total_width, out.lines[0].width);
    });
}

#[test]
fn long_text_wraps_and_char_ranges_are_contiguous() {
    with_ctx(|_, m| {
        let text = "hello world ".repeat(20);
        let total_chars = text.chars().count();
        let out = m.measure(&text, &ts(16.0, false), 60.0);
        assert!(out.lines.len() > 1, "窄宽度应折行");
        assert_eq!(out.lines[0].char_start, 0);
        let mut expected_start = 0usize;
        for line in &out.lines {
            assert_eq!(line.char_start, expected_start, "行起点应连续");
            assert!(line.char_end >= line.char_start);
            expected_start = line.char_end;
        }
        assert_eq!(out.lines.last().unwrap().char_end, total_chars);
        assert_eq!(out.total_height, out.lines.len() as f32 * 16.0);
    });
}

#[test]
fn cjk_text_offsets_are_char_based_not_bytes() {
    with_ctx(|_, m| {
        let text = "你好世界，这是中文换行测试".repeat(3);
        let total_chars = text.chars().count();
        let out = m.measure(&text, &ts(16.0, false), 50.0);
        assert!(out.lines.len() > 1);
        let mut expected_start = 0usize;
        for line in &out.lines {
            assert_eq!(line.char_start, expected_start);
            assert_eq!(
                line.char_end - line.char_start,
                line.text.chars().count(),
                "行 char 数与文本字符数一致"
            );
            expected_start = line.char_end;
        }
        assert_eq!(out.lines.last().unwrap().char_end, total_chars);
    });
}

#[test]
fn explicit_newline_advances_char_cursor_over_the_newline() {
    with_ctx(|_, m| {
        let out = m.measure("a\nb", &ts(20.0, true), 10_000.0);
        assert_eq!(out.lines.len(), 2);
        assert_eq!((out.lines[0].char_start, out.lines[0].char_end), (0, 1));
        assert_eq!(out.lines[0].text, "a");
        // 第二行起点跳过 1 个 '\n' 字符
        assert_eq!((out.lines[1].char_start, out.lines[1].char_end), (2, 3));
        assert_eq!(out.lines[1].text, "b");
        assert_eq!(out.total_height, 40.0);
    });
}

#[test]
fn very_narrow_width_still_produces_lines() {
    with_ctx(|_, m| {
        let out = m.measure("abcdef", &ts(10.0, false), 1.0);
        assert!(!out.lines.is_empty());
        let last = out.lines.last().unwrap();
        assert_eq!(last.char_end, 6);
    });
}

#[test]
fn style_default_is_sane() {
    let s = Style::default();
    assert!(s.font_size > 0.0 && s.line_height > 0.0);
}
