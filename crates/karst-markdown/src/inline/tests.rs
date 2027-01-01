use super::*;
use crate::options::ParseOptions;

#[test]
fn inline_runs_strip_markers_and_keep_styles() {
    let runs = parse_inline("**bold** *italic* `code` [link](https://x) ~~strike~~");
    let plain: String = runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(plain, "bold italic code link strike");
    assert!(
        runs.iter()
            .any(|run| run.text == "bold" && run.has_style(InlineStyle::BOLD))
    );
    assert!(
        runs.iter()
            .any(|run| run.text == "italic" && run.has_style(InlineStyle::ITALIC))
    );
    assert!(
        runs.iter()
            .any(|run| run.text == "code" && run.has_style(InlineStyle::CODE))
    );
    assert!(
        runs.iter()
            .any(|run| run.text == "link" && run.has_style(InlineStyle::LINK))
    );
    assert!(
        runs.iter()
            .any(|run| run.text == "strike" && run.has_style(InlineStyle::STRIKE))
    );
}

#[test]
fn inline_display_maps_render_offsets_back_to_source() {
    let text = "**ab** c";
    let runs = parse_inline(text);
    let (display, map) = inline_display(&runs, text.chars().count());
    assert_eq!(display, "ab c");
    // 'a' 在源码中的偏移为 2（跳过 "**"）
    assert_eq!(map[0], 2);
    assert_eq!(map[1], 3);
    // 空格来自源码偏移 6
    assert_eq!(map[2], 6);
    assert_eq!(map[3], 7);
    assert_eq!(*map.last().unwrap(), 8);
}

#[test]
fn table_parse_keeps_header_rows_and_inline_cells() {
    let text =
        "| Name | Value |\n|---|---|\n| **bold** | `code` |\n| plain | [link](https://x) |\n";
    let table = parse_table(text).expect("应解析为表格");
    assert_eq!(table.headers.len(), 2);
    assert_eq!(table.headers[0].runs[0].text, "Name");
    assert_eq!(table.headers[1].runs[0].text, "Value");
    assert_eq!(table.rows.len(), 2);
    assert!(
        table.rows[0][0]
            .runs
            .iter()
            .any(|run| run.text == "bold" && run.has_style(InlineStyle::BOLD))
    );
    assert!(
        table.rows[0][1]
            .runs
            .iter()
            .any(|run| run.text == "code" && run.has_style(InlineStyle::CODE))
    );
    assert!(
        table.rows[1][1]
            .runs
            .iter()
            .any(|run| run.text == "link" && run.has_style(InlineStyle::LINK))
    );
}

#[test]
fn inline_keeps_leading_list_and_block_like_markers() {
    for text in [
        "1. 安装",
        "2) 说明",
        "- 项目",
        "* 项目",
        "+ 项目",
        "# 标题",
        "## 标题",
        "> 引用",
        "---",
    ] {
        let runs = parse_inline(text);
        let display: String = runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(display, text, "行内文本不应吞掉行首标记: {text:?}");
        assert_eq!(
            runs.first().map(|r| r.source_start),
            Some(0),
            "源码偏移应从 0 开始: {runs:?}"
        );
        assert_eq!(
            runs.last().map(|r| r.source_end),
            Some(text.chars().count()),
            "源码偏移应覆盖整段文本: {runs:?}"
        );
    }
}

#[test]
fn inline_guard_still_parses_inline_styles() {
    let runs = parse_inline("1. **粗体** 与 `code`");
    assert_eq!(runs.first().map(|r| r.text.as_str()), Some("1. "));
    assert!(
        runs.iter()
            .any(|r| r.text == "粗体" && r.has_style(InlineStyle::BOLD))
    );
    assert!(
        runs.iter()
            .any(|r| r.text == "code" && r.has_style(InlineStyle::CODE))
    );
}

#[test]
fn table_cells_keep_list_like_prefixes() {
    let table = parse_table("| 1. A | - B |\n|---|---|\n| 1. C | - D |").expect("应解析为表格");
    let text = |cell: &TableCell| -> String { cell.runs.iter().map(|r| r.text.as_str()).collect() };
    assert_eq!(text(&table.headers[0]), "1. A");
    assert_eq!(text(&table.headers[1]), "- B");
    assert_eq!(text(&table.rows[0][0]), "1. C");
    assert_eq!(text(&table.rows[0][1]), "- D");
}

#[test]
fn plain_text_without_markup_is_single_run() {
    let runs = parse_inline("hello world");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].text, "hello world");
    assert!(
        !runs[0].has_style(InlineStyle::BOLD)
            && !runs[0].has_style(InlineStyle::ITALIC)
            && !runs[0].has_style(InlineStyle::CODE)
    );
}

#[test]
fn inline_multiline_keeps_newlines_and_offsets() {
    let text = "**bold** line1\nline2 `code`";
    let runs = parse_inline_multiline(text);
    let display: String = runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(display, "bold line1\nline2 code");
    let newline = runs
        .iter()
        .find(|run| run.text == "\n")
        .expect("多行解析应产生换行 run");
    assert!(!newline.is_reveal_marker());
    assert_eq!(newline.source_start, 14);
    assert!(
        runs.iter()
            .all(|run| run.source_end <= text.chars().count())
    );
}

#[test]
fn reveal_markers_find_bold_delimiters_and_insert_marker_runs() {
    let text = "**bold** text";
    let mut runs = parse_inline(text);
    let bold = runs
        .iter()
        .find(|run| run.has_style(InlineStyle::BOLD))
        .cloned()
        .expect("应解析出 bold run");
    let (before, after) = reveal_marker_runs(&bold, text);
    assert_eq!(
        before
            .iter()
            .map(|run| run.text.as_str())
            .collect::<Vec<_>>(),
        vec!["**"]
    );
    assert_eq!(
        after
            .iter()
            .map(|run| run.text.as_str())
            .collect::<Vec<_>>(),
        vec!["**"]
    );
    assert!(before.iter().all(|run| run.is_reveal_marker()));
    assert!(after.iter().all(|run| run.is_reveal_marker()));

    insert_reveal_markers(&mut runs, text, Some((bold.source_start, bold.source_end)));
    assert!(
        runs.iter()
            .any(|run| run.is_reveal_marker() && run.text == "**")
    );
}

#[test]
fn inline_options_can_disable_strikethrough() {
    let options = ParseOptions {
        strikethrough: false,
        ..ParseOptions::default()
    };
    let runs = parse_inline_with("~~strike~~", &options);
    let display: String = runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(display, "~~strike~~");
}

#[test]
fn reveal_run_at_accepts_cursor_near_markers_only() {
    let text = "**bold** plain";
    let runs = parse_inline(text);
    let inside = reveal_run_at(&runs, 4, text.chars().count());
    assert!(inside.is_some_and(|run| run.has_style(InlineStyle::BOLD)));
    let outside = reveal_run_at(&runs, 10, text.chars().count());
    assert!(outside.is_none());
}

#[test]
fn parsed_runs_include_marker_metadata() {
    let text = "**bold** and `code`";
    let runs = parse_inline(text);
    let bold = runs
        .iter()
        .find(|run| run.has_style(InlineStyle::BOLD))
        .expect("应解析出 bold run");
    let info = bold.marker.as_ref().expect("bold run 应带标记元数据");
    assert_eq!(info.before.text, "**");
    assert_eq!(info.after.text, "**");
    assert_eq!((info.before.source_start, info.before.source_end), (0, 2));
    let code = runs
        .iter()
        .find(|run| run.has_style(InlineStyle::CODE))
        .expect("应解析出 code run");
    let code_info = code.marker.as_ref().expect("code run 应带标记元数据");
    assert_eq!(code_info.before.text, "`");
    assert_eq!(code_info.after.text, "`");
}

#[test]
fn inline_style_flags_are_composable() {
    let mut style = InlineStyle::empty();
    assert!(style.is_empty());
    style.insert(InlineStyle::BOLD);
    style.insert(InlineStyle::ITALIC);
    assert!(style.contains(InlineStyle::BOLD));
    assert!(style.contains(InlineStyle::ITALIC));
    assert!(!style.contains(InlineStyle::CODE));
    let combined = InlineStyle::BOLD.union(InlineStyle::CODE);
    assert!(combined.contains(InlineStyle::BOLD));
    assert!(combined.contains(InlineStyle::CODE));
    assert_eq!(
        combined.bits(),
        InlineStyle::BOLD.bits() | InlineStyle::CODE.bits()
    );
}

#[test]
fn inline_image_keeps_url_alt_and_source_range() {
    let text = "见 ![替代](attachments/a.png) 结束";
    let runs = parse_inline(text);
    let image = runs
        .iter()
        .find(|run| run.kind == InlineRunKind::Image)
        .expect("应解析出行内图片");
    assert_eq!(image.text, "替代");
    let info = image.image.as_ref().expect("应带图片元数据");
    assert_eq!(info.url, "attachments/a.png");
    assert_eq!(info.alt, "替代");
    assert_eq!(image.source_start, 2);
    assert_eq!(
        image.source_end,
        2 + "![替代](attachments/a.png)".chars().count()
    );
}

#[test]
fn inline_image_marker_metadata_reveals_syntax() {
    let text = "![替代](attachments/a.png)";
    let runs = parse_inline(text);
    let image = &runs[0];
    let info = image.marker.as_ref().expect("图片应带标记元数据");
    assert_eq!(info.before.text, "![");
    assert_eq!(info.after.text, "](attachments/a.png)");
}

#[test]
fn empty_alt_image_uses_placeholder_display_text() {
    let runs = parse_inline("![](attachments/a.png)");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].kind, InlineRunKind::Image);
    assert_eq!(runs[0].image.as_ref().unwrap().alt, "");
    assert_eq!(runs[0].text, "image");
}

#[test]
fn highlight_splits_runs_and_keeps_styles() {
    let runs = parse_inline("a ==hi== b");
    let display: String = runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(display, "a hi b");
    let highlighted = runs
        .iter()
        .find(|run| run.has_style(InlineStyle::HIGHLIGHT))
        .expect("应解析出高亮 run");
    assert_eq!(highlighted.text, "hi");
    let info = highlighted
        .marker
        .as_ref()
        .expect("高亮 run 应带标记元数据");
    assert_eq!(info.before.text, "==");
    assert_eq!(info.after.text, "==");

    let runs = parse_inline("==**bold**==");
    let bold = runs
        .iter()
        .find(|run| run.has_style(InlineStyle::BOLD))
        .expect("粗体 run 应存在");
    assert!(bold.has_style(InlineStyle::HIGHLIGHT));
}

#[test]
fn highlight_can_be_disabled_by_options() {
    let options = ParseOptions {
        highlight: false,
        ..ParseOptions::default()
    };
    let runs = parse_inline_with("==hi==", &options);
    let display: String = runs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(display, "==hi==");
    assert!(!runs.iter().any(|r| r.has_style(InlineStyle::HIGHLIGHT)));
}

#[test]
fn superscript_and_subscript_parse_with_markers() {
    let runs = parse_inline("x ^2^ H ~2~ O");
    let sup = runs
        .iter()
        .find(|run| run.has_style(InlineStyle::SUPERSCRIPT))
        .expect("应解析出上标");
    assert_eq!(sup.text, "2");
    assert_eq!(sup.marker.as_ref().unwrap().before.text, "^");
    let sub = runs
        .iter()
        .find(|run| run.has_style(InlineStyle::SUBSCRIPT))
        .expect("应解析出下标");
    assert_eq!(sub.text, "2");
    assert_eq!(sub.marker.as_ref().unwrap().before.text, "~");

    let options = ParseOptions {
        superscript: false,
        subscript: false,
        ..ParseOptions::default()
    };
    let runs = parse_inline_with("x ^2^", &options);
    assert!(!runs.iter().any(|r| r.has_style(InlineStyle::SUPERSCRIPT)));
}

#[test]
fn footnote_reference_parses_as_superscript_kind() {
    let runs = parse_inline("text[^1]");
    let note = runs
        .iter()
        .find(|run| run.kind == InlineRunKind::FootnoteRef)
        .expect("应解析出脚注引用");
    assert_eq!(note.text, "1");
    let info = note.marker.as_ref().expect("脚注引用应带标记元数据");
    assert_eq!(info.before.text, "[^");
    assert_eq!(info.after.text, "]");
}

#[test]
fn reference_link_parses_with_link_style_and_markers() {
    let runs = parse_inline("see [text][ref] end");
    let link = runs
        .iter()
        .find(|run| run.has_style(InlineStyle::LINK))
        .expect("引用式链接应渲染为链接");
    assert_eq!(link.text, "text");
    let info = link.marker.as_ref().expect("引用式链接应带标记元数据");
    assert_eq!(info.before.text, "[");
    assert_eq!(info.after.text, "][ref]");
}

#[test]
fn autolink_and_multibacktick_code_parse() {
    let runs = parse_inline("<https://example.com>");
    assert!(
        runs.iter()
            .any(|run| run.has_style(InlineStyle::LINK) && run.text == "https://example.com")
    );
    let runs = parse_inline("``a ` b``");
    let code = runs
        .iter()
        .find(|run| run.has_style(InlineStyle::CODE))
        .expect("多反引号行内代码应解析");
    assert_eq!(code.text, "a ` b");
}

#[test]
fn inline_math_parses_with_degraded_markers() {
    let runs = parse_inline("math $x^2$ end");
    let math = runs
        .iter()
        .find(|run| run.kind == InlineRunKind::Math)
        .expect("应解析出行内数学");
    assert_eq!(math.text, "x^2");
    let info = math.marker.as_ref().expect("数学 run 应带标记元数据");
    assert_eq!(info.before.text, "$");
    assert_eq!(info.after.text, "$");

    let options = ParseOptions {
        math: false,
        ..ParseOptions::default()
    };
    let runs = parse_inline_with("math $x^2$ end", &options);
    assert!(!runs.iter().any(|run| run.kind == InlineRunKind::Math));
}

#[test]
fn wikilink_parses_kind_and_markers() {
    let runs = parse_inline("see [[Note Name|Display]] and [[Page]] end");
    let display = runs
        .iter()
        .find(|run| run.kind == InlineRunKind::WikiLink && run.text == "Display")
        .expect("应解析出带显示文本的 wikilink");
    let info = display.marker.as_ref().expect("wikilink 应带标记元数据");
    assert_eq!(info.before.text, "[[Note Name|");
    assert_eq!(info.after.text, "]]");
    let page = runs
        .iter()
        .find(|run| run.kind == InlineRunKind::WikiLink && run.text == "Page")
        .expect("应解析出 wikilink");
    let info = page.marker.as_ref().unwrap();
    assert_eq!(info.before.text, "[[");
    assert_eq!(info.after.text, "]]");

    let options = ParseOptions {
        wikilinks: false,
        ..ParseOptions::default()
    };
    let runs = parse_inline_with("[[Page]]", &options);
    assert!(!runs.iter().any(|run| run.kind == InlineRunKind::WikiLink));
}

#[test]
fn table_cells_report_source_ranges_for_editing() {
    let text = "| A | **B** |\n|---|---|\n| 1 | 2 |";
    let table = parse_table(text).expect("应解析为表格");
    let chars: Vec<char> = text.chars().collect();
    let cell = &table.headers[0];
    assert_eq!(
        chars[cell.source_start..cell.source_end]
            .iter()
            .collect::<String>(),
        " A "
    );
    let cell = &table.headers[1];
    assert_eq!(
        chars[cell.source_start..cell.source_end]
            .iter()
            .collect::<String>(),
        " **B** "
    );
    let cell = &table.rows[0][1];
    assert_eq!(
        chars[cell.source_start..cell.source_end]
            .iter()
            .collect::<String>(),
        " 2 "
    );
}

// ---------- M8（参考 Hortus）：注释与行内标签 ----------

#[test]
fn percent_comment_suppresses_inner_markdown_semantics() {
    let text = "前 %%**不是粗体** [[no]]%% 后";
    let runs = parse_inline(text);
    let comment = runs
        .iter()
        .find(|run| run.kind == InlineRunKind::Comment)
        .expect("应解析出注释 run");
    assert_eq!(comment.text, "%%**不是粗体** [[no]]%%");
    assert!(comment.style.is_empty());
    assert!(!runs.iter().any(|run| run.has_style(InlineStyle::BOLD)));
    assert!(!runs.iter().any(|run| run.kind == InlineRunKind::WikiLink));
    let plain: String = runs
        .iter()
        .filter(|run| run.kind != InlineRunKind::Comment)
        .map(|run| run.text.as_str())
        .collect();
    assert_eq!(plain, "前  后");
}

#[test]
fn html_comments_parse_and_code_blocks_are_protected() {
    let runs = parse_inline("a <!-- note --> b `<!-- code -->` c");
    let comments: Vec<_> = runs
        .iter()
        .filter(|run| run.kind == InlineRunKind::Comment)
        .map(|run| run.text.as_str())
        .collect();
    assert_eq!(comments, vec!["<!-- note -->"]);
    assert!(
        runs.iter()
            .any(|run| run.text == "<!-- code -->" && run.has_style(InlineStyle::CODE)),
        "行内代码中的 HTML 注释不应变成注释 run"
    );
    let runs = parse_inline("前 <!-- 多行\n注释 --> 后");
    assert!(runs.iter().any(|run| {
        run.kind == InlineRunKind::Comment && run.text == "<!-- 多行\n注释 -->"
    }));
}

#[test]
fn comments_skip_link_targets_and_honor_options_and_escapes() {
    let runs = parse_inline("看 [链接](https://example.com/%%not-comment%%) 结束");
    assert!(
        !runs.iter().any(|run| run.kind == InlineRunKind::Comment),
        "链接目标里的 %% 不应被当作注释"
    );
    let runs = parse_inline("值 \\%%不是注释%% 结束");
    assert!(!runs.iter().any(|run| run.kind == InlineRunKind::Comment));

    let unclosed = parse_inline("前 %%未闭合 后");
    assert!(
        !unclosed
            .iter()
            .any(|run| run.kind == InlineRunKind::Comment)
    );

    let options = ParseOptions {
        comments: false,
        ..ParseOptions::default()
    };
    let runs = parse_inline_with("前 %%注释%% 后", &options);
    assert!(!runs.iter().any(|run| run.kind == InlineRunKind::Comment));
}

#[test]
fn inline_tags_parse_and_skip_protected_contexts() {
    let runs = parse_inline("正文 #rust 和 #笔记/方法，C# 和 #123 忽略");
    let tags: Vec<&str> = runs
        .iter()
        .filter(|run| run.kind == InlineRunKind::Tag)
        .map(|run| run.text.as_str())
        .collect();
    assert_eq!(tags, vec!["#rust", "#笔记/方法"]);

    let runs = parse_inline("# 标题不是标签");
    assert!(!runs.iter().any(|run| run.kind == InlineRunKind::Tag));

    let runs = parse_inline("`#code` %%#hidden%% [x](#anchor) [[#doc]] <!-- #html --> #real");
    let tags: Vec<&str> = runs
        .iter()
        .filter(|run| run.kind == InlineRunKind::Tag)
        .map(|run| run.text.as_str())
        .collect();
    assert_eq!(
        tags,
        vec!["#real"],
        "代码/注释/链接目标/双链中的 # 不应成为标签"
    );

    let options = ParseOptions {
        inline_tags: false,
        ..ParseOptions::default()
    };
    let runs = parse_inline_with("#rust", &options);
    assert!(!runs.iter().any(|run| run.kind == InlineRunKind::Tag));
}

#[test]
fn extract_inline_tags_skips_code_blocks_and_dedupes() {
    let body = "# 标题\n\n正文 #alpha #beta/child #alpha\n\n```text\n#fenced\n```\n\n行内 `#code` 和 %%#hidden%% 与 #gamma\n\n| A |\n|---|\n| #cell |\n";
    assert_eq!(
        extract_inline_tags(body),
        vec![
            "alpha".to_owned(),
            "beta/child".to_owned(),
            "gamma".to_owned(),
            "cell".to_owned()
        ]
    );
    let options = ParseOptions {
        inline_tags: false,
        ..ParseOptions::default()
    };
    assert!(extract_inline_tags_with(body, &options).is_empty());
}

#[test]
fn table_cell_pipe_escape_keeps_existing_escapes() {
    assert_eq!(escape_table_cell_pipes("a | b"), "a \\| b");
    assert_eq!(escape_table_cell_pipes("a \\| b"), "a \\| b");
    assert_eq!(escape_table_cell_pipes("a \\\\| b"), "a \\\\\\| b");
    let text = "| A | B |\n|---|---|\n| 1 | 2 |";
    let table = parse_table(text).unwrap();
    assert_eq!(table.headers.len(), 2);
}

#[test]
fn semantic_matrix_comments_suppress_nested_tag_highlight_footnote_and_bold() {
    let runs = parse_inline("前 %%#hidden ==hi== [^n] **粗**%% 后 #shown");
    let comment = runs
        .iter()
        .find(|run| run.kind == InlineRunKind::Comment)
        .expect("应解析出注释");
    assert_eq!(comment.text, "%%#hidden ==hi== [^n] **粗**%%");
    assert!(
        !runs
            .iter()
            .any(|run| run.kind == InlineRunKind::Tag && run.text == "#hidden")
    );
    assert!(!runs.iter().any(|run| run.has_style(InlineStyle::HIGHLIGHT)));
    assert!(
        !runs
            .iter()
            .any(|run| run.kind == InlineRunKind::FootnoteRef)
    );
    assert!(!runs.iter().any(|run| run.has_style(InlineStyle::BOLD)));
    assert!(
        runs.iter()
            .any(|run| run.kind == InlineRunKind::Tag && run.text == "#shown")
    );

    let runs = parse_inline("**a %%comment%% b**");
    assert!(runs.iter().any(|run| run.kind == InlineRunKind::Comment));
    assert_eq!(
        runs.iter()
            .filter(|run| run.has_style(InlineStyle::BOLD))
            .map(|run| run.text.as_str())
            .collect::<String>(),
        "a  b",
        "注释两侧的粗体文本仍应保留"
    );
}

#[test]
fn semantic_matrix_code_link_urls_and_cross_run_markers_are_protected() {
    let runs = parse_inline("`#tag ==x== %%c%% [^n]` #real");
    assert!(
        runs.iter()
            .any(|run| run.has_style(InlineStyle::CODE) && run.text.contains("#tag"))
    );
    assert!(!runs.iter().any(|run| run.kind == InlineRunKind::Comment));
    assert!(
        !runs
            .iter()
            .any(|run| run.kind == InlineRunKind::Tag && run.text == "#tag"),
        "行内代码里的 #tag 不应成为标签"
    );
    assert!(!runs.iter().any(|run| run.has_style(InlineStyle::HIGHLIGHT)));
    assert_eq!(
        runs.iter()
            .filter(|run| run.kind == InlineRunKind::Tag)
            .map(|run| run.text.as_str())
            .collect::<Vec<_>>(),
        vec!["#real"]
    );

    let runs = parse_inline("[label](https://x/#tag?q=%%c%%)");
    assert!(!runs.iter().any(|run| run.kind == InlineRunKind::Tag));
    assert!(!runs.iter().any(|run| run.kind == InlineRunKind::Comment));
    assert!(
        !runs
            .iter()
            .any(|run| run.kind == InlineRunKind::FootnoteRef)
    );

    let runs = parse_inline("#a==b==");
    assert!(
        runs.iter()
            .any(|run| run.kind == InlineRunKind::Tag && run.text == "#a")
    );
    assert!(
        runs.iter()
            .any(|run| run.text == "b" && run.has_style(InlineStyle::HIGHLIGHT))
    );
}
