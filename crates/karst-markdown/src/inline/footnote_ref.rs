//! 行内脚注引用 `[^label]` 后处理。
//!
//! pulldown-cmark 仅在整篇解析且存在对应定义时才把 `[^label]` 变成
//! `Event::FootnoteReference`；渲染层对单块调用 `parse_inline` 时没有定义表，
//! 因此这里按源码再做一次轻量扫描，让脚注引用在任意块内都能渲染为上标链接。

use super::run::{InlineRun, InlineRunKind, InlineStyle};

fn is_scanable(run: &InlineRun) -> bool {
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

pub(super) fn apply_footnote_refs(runs: &mut Vec<InlineRun>) {
    // pulldown-cmark 会把未定义的 `[^1]` 拆成 `[`、`^`、`1`、`]` 多个 Text run；
    // 先合并相邻同风格且源码连续的 run，以便按源码识别完整引用。
    let mut merged: Vec<InlineRun> = Vec::with_capacity(runs.len());
    for run in runs.iter() {
        if let Some(last) = merged.last_mut()
            && is_scanable(last)
            && is_scanable(run)
            && last.style == run.style
            && last.kind == run.kind
            && last.image == run.image
            && last.marker.is_none()
            && run.marker.is_none()
            && last.source_end == run.source_start
            && last.source_end.saturating_sub(last.source_start) == last.text.chars().count()
            && run.source_end.saturating_sub(run.source_start) == run.text.chars().count()
        {
            last.text.push_str(&run.text);
            last.source_end = run.source_end;
            continue;
        }
        merged.push(run.clone());
    }
    let mut out = Vec::with_capacity(merged.len());
    for run in merged.iter() {
        if !is_scanable(run) {
            out.push(run.clone());
            continue;
        }
        let chars: Vec<char> = run.text.chars().collect();
        let total = chars.len().max(1);
        let src_len = run.source_end.saturating_sub(run.source_start);
        let map_source = |idx: usize| -> usize {
            if run.source_end.saturating_sub(run.source_start) == chars.len() {
                run.source_start + idx
            } else if src_len == 0 {
                run.source_start
            } else {
                run.source_start + (idx * src_len) / total
            }
        };
        let mut seg_start = 0usize;
        let mut i = 0usize;
        while i + 1 < chars.len() {
            if chars[i] == '[' && chars[i + 1] == '^' {
                if let Some(rel_end) = chars[i + 2..].iter().position(|c| *c == ']') {
                    let end = i + 2 + rel_end;
                    let label: String = chars[i + 2..end].iter().collect();
                    if !label.is_empty()
                        && !label.contains(['[', '\n', '\r'])
                        && !label.chars().all(char::is_whitespace)
                    {
                        if i > seg_start {
                            out.push(split_run(run, &chars, seg_start, i, map_source));
                        }
                        let mut note = InlineRun {
                            text: label,
                            style: InlineStyle::empty(),
                            kind: InlineRunKind::FootnoteRef,
                            image: None,
                            marker: None,
                            source_start: map_source(i),
                            source_end: map_source(end + 1),
                        };
                        note.marker = None;
                        out.push(note);
                        seg_start = end + 1;
                        i = end + 1;
                        continue;
                    }
                }
            }
            i += 1;
        }
        if seg_start < chars.len() {
            out.push(split_run(run, &chars, seg_start, chars.len(), map_source));
        }
    }
    *runs = out;
}

fn split_run(
    run: &InlineRun,
    chars: &[char],
    start: usize,
    end: usize,
    map_source: impl Fn(usize) -> usize,
) -> InlineRun {
    InlineRun {
        text: chars[start..end].iter().collect(),
        style: run.style,
        kind: run.kind,
        image: run.image.clone(),
        marker: None,
        source_start: map_source(start),
        source_end: map_source(end),
    }
}
