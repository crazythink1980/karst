//! 行内事件捕获与文本折叠辅助。

use std::ops::Range;

use pulldown_cmark::{Event, Tag, TagEnd};

use crate::block::state::TextAcc;

pub(crate) fn is_inline_container(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
            | Tag::Image { .. }
    )
}

pub(crate) fn is_inline_container_end(end: &TagEnd) -> bool {
    matches!(
        end,
        TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
            | TagEnd::Image
    )
}

/// 把行内事件的结果喂给累加器。
pub(crate) fn feed_inline(acc: &mut TextAcc, event: &Event<'_>, range: &Range<usize>, body: &str) {
    match event {
        Event::Start(tag) if is_inline_container(tag) => {
            if acc.inline_skip == 0
                && let Some(slice) = body.get(range.clone())
            {
                acc.text.push_str(slice);
            }
            acc.inline_skip += 1;
        }
        Event::End(end) if is_inline_container_end(end) => {
            acc.inline_skip = acc.inline_skip.saturating_sub(1);
        }
        Event::Text(_)
        | Event::Code(_)
        | Event::InlineMath(_)
        | Event::DisplayMath(_)
        | Event::InlineHtml(_)
        | Event::FootnoteReference(_) => {
            if acc.inline_skip == 0
                && let Some(slice) = body.get(range.clone())
            {
                acc.text.push_str(slice);
            }
        }
        // M2.5/MD-7：Paragraph 保留换行。硬换行（行尾两空格/反斜杠）写成 `"  \n"`，
        // 软换行写成 `"\n"`，渲染时分别显示为换行/空格，序列化可 roundtrip。
        // Heading / ListItem 仍保持单行，折叠为空格。
        Event::SoftBreak if acc.inline_skip == 0 => {
            acc.text.push(if acc.preserve_breaks { '\n' } else { ' ' });
        }
        Event::HardBreak if acc.inline_skip == 0 => {
            if acc.preserve_breaks {
                acc.text.push_str("  \n");
            } else {
                acc.text.push(' ');
            }
        }
        _ => {}
    }
}

/// 收尾：去掉首尾空白（内部空白保留）。
pub(crate) fn finish_text(s: &str) -> String {
    s.trim().to_owned()
}

/// 折叠文本行：每行 trim、丢空行，用单个空格连接（HTML 块降级与词法兜底用）。
pub(crate) fn collapse_lines(s: &str) -> String {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// 把引用源文本按行去掉一个 `>` 前缀（及紧随的一个空格），保留原始行序。
fn quote_lines(raw: &str) -> Vec<String> {
    raw.lines()
        .map(|line| {
            let line = line.trim_start();
            let stripped = match line.strip_prefix('>') {
                Some(rest) => rest.strip_prefix(' ').unwrap_or(rest),
                None => line,
            };
            stripped.trim_end().to_owned()
        })
        .collect()
}

fn trim_empty_lines(mut lines: Vec<String>) -> Vec<String> {
    while lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    while lines.first().is_some_and(|l| l.is_empty()) {
        lines.remove(0);
    }
    lines
}

/// 引用块源文本 → `Quote.text`：每行去一个 `>` 前缀（及紧随的一个空格），
/// 去掉首尾空行，行间用 `\n` 连接。
pub(crate) fn quote_text(raw: &str) -> String {
    trim_empty_lines(quote_lines(raw)).join("\n")
}

/// Callout 源文本 → `Quote.text`：去掉 `[!TYPE]` 首行后的引用正文。
pub(crate) fn callout_text(raw: &str) -> String {
    let mut lines = quote_lines(raw);
    if !lines.is_empty() {
        lines.remove(0);
    }
    trim_empty_lines(lines).join("\n")
}
