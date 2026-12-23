use super::*;

fn ts(line_height: f32) -> TextStyle {
    TextStyle {
        font_size: 10.0,
        line_height,
        monospace: false,
    }
}

#[test]
fn empty_text_yields_one_empty_line() {
    let m = FixedWidthMeasurer::new(10.0);
    let out = m.measure("", &ts(12.0), 100.0);
    assert_eq!(out.lines.len(), 1);
    assert_eq!(out.lines[0].text, "");
    assert_eq!(out.lines[0].char_start, 0);
    assert_eq!(out.lines[0].char_end, 0);
    assert_eq!(out.lines[0].width, 0.0);
    assert_eq!(out.total_width, 0.0);
    assert_eq!(out.total_height, 12.0);
}

#[test]
fn greedy_wrap_by_fixed_char_width() {
    let m = FixedWidthMeasurer::new(10.0);
    // max_width=25 → 每行 2 个 char
    let out = m.measure("abcd", &ts(20.0), 25.0);
    assert_eq!(out.lines.len(), 2);
    assert_eq!(out.lines[0].text, "ab");
    assert_eq!((out.lines[0].char_start, out.lines[0].char_end), (0, 2));
    assert_eq!(out.lines[0].width, 20.0);
    assert_eq!(out.lines[1].text, "cd");
    assert_eq!((out.lines[1].char_start, out.lines[1].char_end), (2, 4));
    assert_eq!(out.total_width, 20.0);
    assert_eq!(out.total_height, 40.0);
}

#[test]
fn exactly_fitting_text_is_one_line() {
    let m = FixedWidthMeasurer::new(10.0);
    let out = m.measure("abcde", &ts(12.0), 50.0);
    assert_eq!(out.lines.len(), 1);
    assert_eq!(out.lines[0].text, "abcde");
    assert_eq!(out.total_height, 12.0);
    assert_eq!(out.total_width, 50.0);
}

#[test]
fn cjk_chars_count_as_single_char_and_ranges_match() {
    let m = FixedWidthMeasurer::new(8.0);
    // max_width = 17 → 每行 2 个 char
    let out = m.measure("中文abc", &ts(10.0), 17.0);
    let texts: Vec<&str> = out.lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, vec!["中文", "ab", "c"]);
    let ranges: Vec<(usize, usize)> = out
        .lines
        .iter()
        .map(|l| (l.char_start, l.char_end))
        .collect();
    assert_eq!(ranges, vec![(0, 2), (2, 4), (4, 5)]);
    assert_eq!(out.total_height, 30.0);
}

#[test]
fn tiny_max_width_still_puts_at_least_one_char_per_line() {
    let m = FixedWidthMeasurer::new(10.0);
    let out = m.measure("abc", &ts(10.0), 1.0);
    assert_eq!(out.lines.len(), 3);
    assert_eq!(out.lines[0].text, "a");
    assert_eq!(out.lines[2].text, "c");
}

#[test]
fn non_positive_or_non_finite_width_means_no_wrap() {
    let m = FixedWidthMeasurer::new(10.0);
    for w in [0.0, -5.0, f32::INFINITY] {
        let out = m.measure("abcdef", &ts(10.0), w);
        assert_eq!(out.lines.len(), 1, "width={w}");
        assert_eq!(out.lines[0].text, "abcdef");
    }
}
