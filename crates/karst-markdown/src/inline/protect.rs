//! 行内扩展扫描的保护范围（注释 / 标签不得进入代码、数学、链接目标等）。

use std::ops::Range;

use super::run::{InlineRun, InlineRunKind, InlineStyle};

/// 基础可扫描性：后处理器（注释/标签/高亮/脚注/引用链接）只在这些 run 的文本上
/// 匹配语法。新增一个不可扫描的 run kind 时只需改这里（`protected_ranges` 也由它派生）。
pub(super) fn is_scannable(run: &InlineRun) -> bool {
    !run.is_reveal_marker()
        && !run.has_style(InlineStyle::CODE)
        && !matches!(
            run.kind,
            InlineRunKind::Math
                | InlineRunKind::WikiLink
                | InlineRunKind::FootnoteRef
                | InlineRunKind::Image
                | InlineRunKind::TaskListMarker(_)
                | InlineRunKind::Comment
                | InlineRunKind::Tag
        )
}

/// 引用式链接后处理额外排除已解析出的 LINK 样式，避免 `[text](url)` 的可见文本被再次匹配。
pub(super) fn is_reference_scannable(run: &InlineRun) -> bool {
    is_scannable(run) && !run.has_style(InlineStyle::LINK)
}

/// 返回源码 char 偏移中不应被注释/标签扫描命中的范围。
///
/// 保护：代码、数学、Wikilink、图片、脚注引用、任务标记、已有注释/标签 run；
/// 另外保护 `](...)` 链接目标、`<...>` 自动链接/行内 HTML、`[[...]]` 双链语法。
pub(super) fn protected_ranges(runs: &[InlineRun], source: &str) -> Vec<Range<usize>> {
    let chars: Vec<char> = source.chars().collect();
    let len = chars.len();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for run in runs {
        if !is_scannable(run) {
            let start = run.source_start.min(len);
            let end = run.source_end.min(len).max(start);
            if start < end {
                ranges.push(start..end);
            }
        }
    }
    let mut i = 0usize;
    while i + 1 < len {
        if chars[i] == ']' && chars[i + 1] == '(' {
            let start = i;
            let mut depth = 1i32;
            let mut j = i + 2;
            while j < len {
                match chars[j] {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            j += 1;
                            break;
                        }
                    }
                    '\\' => j += 1,
                    _ => {}
                }
                j += 1;
            }
            let end = j.min(len);
            if start < end {
                ranges.push(start..end);
            }
            i = end;
            continue;
        }
        if chars[i] == '[' && chars[i + 1] == '[' {
            if let Some(rel) = chars[i + 2..]
                .windows(2)
                .position(|pair| pair[0] == ']' && pair[1] == ']')
            {
                let end = i + 2 + rel + 2;
                ranges.push(i..end);
                i = end;
                continue;
            }
        }
        if chars[i] == '<' {
            let is_comment = chars.get(i + 1) == Some(&'!')
                && chars.get(i + 2) == Some(&'-')
                && chars.get(i + 3) == Some(&'-');
            if !is_comment && let Some(rel) = chars[i + 1..].iter().position(|c| *c == '>') {
                let end = i + 1 + rel + 1;
                ranges.push(i..end);
                i = end;
                continue;
            }
        }
        i += 1;
    }
    ranges.sort_by_key(|range| range.start);
    ranges
}

pub(super) fn is_protected(ranges: &[Range<usize>], index: usize) -> bool {
    ranges
        .iter()
        .any(|range| range.start <= index && index < range.end)
}

/// 源码 char 偏移 `index` 是否被奇数个反斜杠转义。
pub(super) fn escaped(chars: &[char], index: usize) -> bool {
    let mut backslashes = 0usize;
    let mut i = index;
    while i > 0 && chars[i - 1] == '\\' {
        backslashes += 1;
        i -= 1;
    }
    backslashes % 2 == 1
}

fn slice_run(run: &InlineRun, from: usize, to: usize) -> Option<InlineRun> {
    let src_len = run.source_end.saturating_sub(run.source_start);
    if src_len == 0 || to <= from {
        return None;
    }
    let chars: Vec<char> = run.text.chars().collect();
    let n = chars.len();
    if n == 0 {
        return None;
    }
    let start_idx = ((from - run.source_start) * n) / src_len;
    let end_idx = (((to - run.source_start) * n) / src_len).max(start_idx);
    if start_idx >= end_idx {
        return None;
    }
    Some(InlineRun {
        text: chars[start_idx..end_idx].iter().collect(),
        style: run.style,
        kind: run.kind,
        image: run.image.clone(),
        marker: None,
        source_start: from,
        source_end: to,
    })
}

/// 把源码范围 `span` 替换为指定 kind 的 run（跨多个 run 时保留两端片段）。
pub(super) fn replace_span(
    runs: &mut Vec<InlineRun>,
    chars: &[char],
    span: Range<usize>,
    kind: InlineRunKind,
    preserve_style: bool,
) {
    let raw: String = chars[span.clone()].iter().collect();
    let mut out = Vec::with_capacity(runs.len() + 1);
    let mut inserted = false;
    let mut style = InlineStyle::empty();
    let mut captured_style = false;
    for run in runs.drain(..) {
        let rs = run.source_start.min(chars.len());
        let re = run.source_end.min(chars.len());
        if re <= span.start || rs >= span.end {
            out.push(run);
            continue;
        }
        if !captured_style {
            style = run.style;
            captured_style = true;
        }
        if rs < span.start
            && let Some(prefix) = slice_run(&run, rs, span.start)
        {
            out.push(prefix);
        }
        if !inserted {
            out.push(InlineRun {
                text: raw.clone(),
                style: if preserve_style {
                    style
                } else {
                    InlineStyle::empty()
                },
                kind,
                image: None,
                marker: None,
                source_start: span.start,
                source_end: span.end,
            });
            inserted = true;
        }
        if re > span.end
            && let Some(suffix) = slice_run(&run, span.end, re)
        {
            out.push(suffix);
        }
    }
    *runs = out;
}
