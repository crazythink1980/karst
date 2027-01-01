//! 行内 Markdown 与表格解析。

use pulldown_cmark::{Event, Parser};

use crate::inline::run::{INLINE_GUARD, INLINE_GUARD_CHARS, InlineBuilder, char_range};
use crate::options::ParseOptions;

mod comments;
mod footnote_ref;
mod highlight;
pub mod markers;
mod protect;
mod reference;
mod run;
mod table;
mod tags;
#[cfg(test)]
mod tests;

pub use markers::{insert_reveal_markers, reveal_marker_runs, reveal_run_at};
pub use run::{InlineImage, InlineRun, InlineRunKind, InlineStyle, MarkerInfo, MarkerSpan};
pub use table::{
    TableAlign, TableCell, TableData, escape_table_cell_pipes, parse_table, parse_table_with,
};
pub use tags::{extract_inline_tags, extract_inline_tags_with};

/// 解析行内 Markdown（块级语法不会作为块生效；行首形似块标记的文字按原文保留）。
pub fn parse_inline(text: &str) -> Vec<InlineRun> {
    parse_inline_with(text, &ParseOptions::default())
}

/// 按给定配置解析行内 Markdown。
pub fn parse_inline_with(text: &str, options: &ParseOptions) -> Vec<InlineRun> {
    let guarded = format!("{INLINE_GUARD}{text}");
    let mut builder = InlineBuilder::default();
    let mut guard_left = INLINE_GUARD_CHARS;
    for (event, range) in
        Parser::new_ext(&guarded, options.inline_cmark_options()).into_offset_iter()
    {
        let (source_start, source_end) = char_range(&guarded, &range);
        let event = match event {
            Event::Text(value) if guard_left > 0 => {
                let chars: Vec<char> = value.chars().collect();
                let skip = guard_left.min(chars.len());
                guard_left -= skip;
                let rest: String = chars.into_iter().skip(skip).collect();
                if rest.is_empty() {
                    continue;
                }
                Event::Text(rest.into())
            }
            other => other,
        };
        builder.handle(event, &guarded, source_start, source_end);
    }
    for run in &mut builder.runs {
        run.source_start = run.source_start.saturating_sub(INLINE_GUARD_CHARS);
        run.source_end = run.source_end.saturating_sub(INLINE_GUARD_CHARS);
    }
    if options.comments {
        comments::apply_comments(&mut builder.runs, text);
    }
    if options.inline_tags {
        tags::apply_tags(&mut builder.runs, text);
    }
    if options.highlight {
        highlight::apply_highlights(&mut builder.runs);
    }
    if options.footnotes {
        footnote_ref::apply_footnote_refs(&mut builder.runs);
    }
    reference::apply_reference_links(&mut builder.runs);
    markers::attach_marker_info(&mut builder.runs, text);
    builder.runs
}

/// 多行引用：逐行解析行内 Markdown，并在行间插入硬换行 run（保留源偏移）。
pub fn parse_inline_multiline(text: &str) -> Vec<InlineRun> {
    parse_inline_multiline_with(text, &ParseOptions::default())
}

/// 按给定配置解析多行引用文本（每行按行内 Markdown 解析，行间插入换行 run）。
pub fn parse_inline_multiline_with(text: &str, options: &ParseOptions) -> Vec<InlineRun> {
    let mut runs = Vec::new();
    let mut offset = 0usize;
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            runs.push(InlineRun {
                text: "\n".to_owned(),
                style: InlineStyle::empty(),
                kind: InlineRunKind::Text,
                image: None,
                marker: None,
                source_start: offset.saturating_sub(1),
                source_end: offset,
            });
        }
        let line_len = line.chars().count();
        for mut run in parse_inline_with(line, options) {
            run.source_start += offset;
            run.source_end += offset;
            runs.push(run);
        }
        offset += line_len + 1;
    }
    if options.comments {
        // 允许跨行的注释在合并后的整段源码上重新配对。
        comments::apply_comments(&mut runs, text);
    }
    markers::attach_marker_info(&mut runs, text);
    runs
}

/// 把 run 列表拼成渲染文本，并给出“渲染文本 char 偏移 → 源码 char 偏移”的映射表。
///
/// 返回的 `map` 长度为 `display.chars().count() + 1`；`map[d]` 是渲染文本第 `d` 个
/// char 位置对应的源码 char 偏移（末尾为整段源码长度）。
pub fn inline_display(runs: &[InlineRun], source_len: usize) -> (String, Vec<usize>) {
    let mut display = String::new();
    let mut map: Vec<usize> = Vec::new();
    for run in runs {
        let chars: Vec<char> = run.text.chars().collect();
        let n = chars.len();
        let src_len = run.source_end.saturating_sub(run.source_start);
        for (i, ch) in chars.iter().enumerate() {
            display.push(*ch);
            let offset = if n == 0 {
                run.source_start
            } else if src_len == n {
                run.source_start + i
            } else if src_len == 0 {
                run.source_start
            } else {
                run.source_start + (i * src_len) / n
            };
            map.push(offset.min(source_len));
        }
    }
    map.push(source_len);
    (display, map)
}
