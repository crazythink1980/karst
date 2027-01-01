//! 行内灰色揭示标记（Bear 规则）的语法解析。
//!
//! 标记源码范围的判断属于 Markdown 语法知识，集中在本模块；解析时把标记范围
//! 写入 [`InlineRun::marker`]，渲染层只负责按元数据画灰色文本。

use super::run::{InlineRun, InlineRunKind, InlineStyle, MarkerInfo, MarkerSpan};

/// 为一批 run 计算并写入标记元数据（解析阶段调用）。
pub(super) fn attach_marker_info(runs: &mut [InlineRun], source: &str) {
    for run in runs.iter_mut() {
        if run.is_reveal_marker()
            || matches!(run.kind, InlineRunKind::Comment | InlineRunKind::Tag)
            || (run.style.is_empty()
                && !matches!(
                    run.kind,
                    InlineRunKind::Image
                        | InlineRunKind::FootnoteRef
                        | InlineRunKind::Math
                        | InlineRunKind::WikiLink
                ))
        {
            continue;
        }
        if let Some(info) = marker_info_for_run(run, source) {
            run.marker = Some(info);
        }
    }
}

fn span(text: String, source_start: usize, source_end: usize) -> MarkerSpan {
    MarkerSpan {
        text,
        source_start,
        source_end,
    }
}

/// 从源码推导当前 run 前后应显示的标记（灰显）。按 code/strike/bold/italic/link 优先级。
fn marker_info_for_run(run: &InlineRun, source: &str) -> Option<MarkerInfo> {
    let chars: Vec<char> = source.chars().collect();
    let start = run.source_start.min(chars.len());
    let end = run.source_end.min(chars.len());
    if run.kind == InlineRunKind::Math {
        // InlineMath/DisplayMath 的源码范围包含 `$` 分隔符。
        if start < end && chars[start] == '$' {
            let open_len = if start + 1 < end && chars[start + 1] == '$' {
                2
            } else {
                1
            };
            if end >= start + 2 * open_len && chars[end - open_len..end].iter().all(|c| *c == '$') {
                return Some(MarkerInfo {
                    before: span("$".repeat(open_len), start, start + open_len),
                    after: span("$".repeat(open_len), end - open_len, end),
                });
            }
        }
        return None;
    }
    if run.kind == InlineRunKind::WikiLink {
        let open = (0..start.saturating_sub(1))
            .rev()
            .find(|i| chars[*i] == '[' && chars[*i + 1] == '[');
        let close =
            (end..chars.len().saturating_sub(1)).find(|i| chars[*i] == ']' && chars[*i + 1] == ']');
        if let (Some(open), Some(close)) = (open, close) {
            return Some(MarkerInfo {
                before: span(chars[open..start].iter().collect(), open, start),
                after: span(chars[end..close + 2].iter().collect(), end, close + 2),
            });
        }
        return None;
    }
    if run.kind == InlineRunKind::FootnoteRef {
        if start + 2 <= end
            && chars[start] == '['
            && chars[start + 1] == '^'
            && chars[end - 1] == ']'
        {
            return Some(MarkerInfo {
                before: span("[^".to_owned(), start, start + 2),
                after: span("]".to_owned(), end - 1, end),
            });
        }
        return None;
    }
    if run.kind == InlineRunKind::Image && start + 2 <= end {
        // 用源码中的 `](` 定位 alt 结束位置，避免 alt 内含行内格式时字符数不一致。
        let alt_end = chars[start + 2..end]
            .windows(2)
            .position(|pair| pair[0] == ']' && pair[1] == '(')
            .map(|offset| start + 2 + offset)
            .unwrap_or(end);
        let after: String = chars[alt_end..end].iter().collect();
        return Some(MarkerInfo {
            before: span("![".to_owned(), start, start + 2),
            after: span(after, alt_end, end),
        });
    }
    if run.has_style(InlineStyle::CODE)
        && start > 0
        && end < chars.len()
        && chars[start - 1] == '`'
        && chars[end] == '`'
    {
        return Some(MarkerInfo {
            before: span("`".to_owned(), start - 1, start),
            after: span("`".to_owned(), end, end + 1),
        });
    }
    if run.has_style(InlineStyle::HIGHLIGHT)
        && start >= 2
        && end + 2 <= chars.len()
        && chars[start - 2] == '='
        && chars[start - 1] == '='
        && chars[end] == '='
        && chars[end + 1] == '='
    {
        return Some(MarkerInfo {
            before: span("==".to_owned(), start - 2, start),
            after: span("==".to_owned(), end, end + 2),
        });
    }
    if run.has_style(InlineStyle::SUPERSCRIPT)
        && start > 0
        && end < chars.len()
        && chars[start - 1] == '^'
        && chars[end] == '^'
    {
        return Some(MarkerInfo {
            before: span("^".to_owned(), start - 1, start),
            after: span("^".to_owned(), end, end + 1),
        });
    }
    if run.has_style(InlineStyle::SUBSCRIPT)
        && start > 0
        && end < chars.len()
        && chars[start - 1] == '~'
        && chars[end] == '~'
    {
        return Some(MarkerInfo {
            before: span("~".to_owned(), start - 1, start),
            after: span("~".to_owned(), end, end + 1),
        });
    }
    if run.has_style(InlineStyle::STRIKE)
        && start >= 2
        && end + 2 <= chars.len()
        && chars[start - 2] == '~'
        && chars[start - 1] == '~'
        && chars[end] == '~'
        && chars[end + 1] == '~'
    {
        return Some(MarkerInfo {
            before: span("~~".to_owned(), start - 2, start),
            after: span("~~".to_owned(), end, end + 2),
        });
    }
    if run.has_style(InlineStyle::BOLD) && start >= 2 && end + 2 <= chars.len() {
        if chars[start - 2] == '*'
            && chars[start - 1] == '*'
            && chars[end] == '*'
            && chars[end + 1] == '*'
        {
            return Some(MarkerInfo {
                before: span("**".to_owned(), start - 2, start),
                after: span("**".to_owned(), end, end + 2),
            });
        }
        if chars[start - 2] == '_'
            && chars[start - 1] == '_'
            && chars[end] == '_'
            && chars[end + 1] == '_'
        {
            return Some(MarkerInfo {
                before: span("__".to_owned(), start - 2, start),
                after: span("__".to_owned(), end, end + 2),
            });
        }
    }
    if run.has_style(InlineStyle::ITALIC) && start > 0 && end < chars.len() {
        let before = chars[start - 1];
        if (before == '*' || before == '_') && chars[end] == before {
            return Some(MarkerInfo {
                before: span(before.to_string(), start - 1, start),
                after: span(before.to_string(), end, end + 1),
            });
        }
    }
    if run.has_style(InlineStyle::LINK) && start > 0 && chars[start - 1] == '[' {
        if let Some(close) = chars[end..].iter().position(|c| *c == ']') {
            let close = end + close;
            if close + 1 < chars.len() && chars[close + 1] == '(' {
                if let Some(paren) = chars[close + 2..].iter().position(|c| *c == ')') {
                    let paren = close + 2 + paren;
                    let after: String = chars[end..=paren].iter().collect();
                    return Some(MarkerInfo {
                        before: span("[".to_owned(), start - 1, start),
                        after: span(after, end, paren + 1),
                    });
                }
            }
        }
    }
    None
}

fn marker_run(span: &MarkerSpan) -> InlineRun {
    InlineRun {
        text: span.text.clone(),
        style: InlineStyle::empty(),
        kind: InlineRunKind::RevealMarker,
        image: None,
        marker: None,
        source_start: span.source_start,
        source_end: span.source_end,
    }
}

/// 在命中的 InlineRun 前后插入灰色标记 run（只影响渲染文本，不改文档）。
pub fn insert_reveal_markers(
    runs: &mut Vec<InlineRun>,
    source: &str,
    reveal: Option<(usize, usize)>,
) {
    let Some((start, end)) = reveal else {
        return;
    };
    let Some(index) = runs.iter().position(|run| {
        !run.is_reveal_marker() && run.source_start == start && run.source_end == end
    }) else {
        return;
    };
    let run = runs[index].clone();
    let (before, after) = reveal_marker_runs(&run, source);
    let mut insert_at = index;
    for marker in before {
        runs.insert(insert_at, marker);
        insert_at += 1;
    }
    let after_index = insert_at + 1;
    for (i, marker) in after.into_iter().enumerate() {
        runs.insert(after_index + i, marker);
    }
}

/// 从源码/已解析的标记元数据推导当前 run 前后应显示的标记 run（灰显）。
pub fn reveal_marker_runs(run: &InlineRun, source: &str) -> (Vec<InlineRun>, Vec<InlineRun>) {
    let info = run
        .marker
        .clone()
        .or_else(|| marker_info_for_run(run, source));
    match info {
        Some(info) => (
            vec![marker_run(&info.before)],
            vec![marker_run(&info.after)],
        ),
        None => (Vec::new(), Vec::new()),
    }
}

/// 找到光标所在的、可灰显标记的行内 run。
///
/// 容差为 run 源码范围前后各 2 个字符（覆盖 `**`/`~~`/`[]()` 等标记），仅返回
/// 带行内样式的 run；没有命中时返回 `None`。
pub fn reveal_run_at(
    runs: &[InlineRun],
    cursor_offset: usize,
    source_len: usize,
) -> Option<&InlineRun> {
    runs.iter().find(|run| {
        if !run.is_revealable() {
            return false;
        }
        let outer_start = run.source_start.saturating_sub(2);
        let outer_end = run.source_end.saturating_add(2).min(source_len);
        cursor_offset >= outer_start && cursor_offset <= outer_end
    })
}
