//! `==text==` 高亮行内后处理。
//!
//! pulldown-cmark 不支持高亮语法；这里在事件解析得到的 run 上按源码中的 `==`
//! 分隔符做一次后处理，保留已有样式（粗体/斜体/链接等）的叠加，并跳过代码、
//! 数学、图片等受保护 run 内部的 `==`。

use super::run::{InlineRun, InlineRunKind, InlineStyle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Delimiter {
    Open,
    Close,
}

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

pub(super) fn apply_highlights(runs: &mut Vec<InlineRun>) {
    // 收集 `==` 出现位置（run 下标 + run.text 内 char 下标）。
    let mut occurrences: Vec<(usize, usize)> = Vec::new();
    for (ri, run) in runs.iter().enumerate() {
        if !is_scanable(run) {
            continue;
        }
        let chars: Vec<char> = run.text.chars().collect();
        let mut i = 0;
        while i + 1 < chars.len() {
            if chars[i] == '=' && chars[i + 1] == '=' {
                occurrences.push((ri, i));
                i += 2;
            } else {
                i += 1;
            }
        }
    }
    if occurrences.len() < 2 {
        return;
    }

    // 顺序两两配对；空内容（`====`）视为普通文本。
    let mut actions: Vec<Vec<(usize, Delimiter)>> = vec![Vec::new(); runs.len()];
    let mut i = 0;
    while i + 1 < occurrences.len() {
        let (open_run, open_idx) = occurrences[i];
        let (close_run, close_idx) = occurrences[i + 1];
        i += 2;
        if open_run == close_run && close_idx == open_idx + 2 {
            continue;
        }
        actions[open_run].push((open_idx, Delimiter::Open));
        actions[close_run].push((close_idx, Delimiter::Close));
    }
    if actions.iter().all(Vec::is_empty) {
        return;
    }

    let mut out: Vec<InlineRun> = Vec::with_capacity(runs.len());
    let mut active = false;
    for (ri, run) in runs.iter().enumerate() {
        if !is_scanable(run) || actions[ri].is_empty() {
            let mut new_run = run.clone();
            if active {
                new_run.style.insert(InlineStyle::HIGHLIGHT);
            }
            out.push(new_run);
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
        for &(idx, action) in &actions[ri] {
            let idx = idx.min(chars.len());
            if idx > seg_start {
                let text: String = chars[seg_start..idx].iter().collect();
                let mut style = run.style;
                if active {
                    style.insert(InlineStyle::HIGHLIGHT);
                }
                out.push(InlineRun {
                    text,
                    style,
                    kind: run.kind,
                    image: run.image.clone(),
                    marker: None,
                    source_start: map_source(seg_start),
                    source_end: map_source(idx),
                });
            }
            match action {
                Delimiter::Open => active = true,
                Delimiter::Close => active = false,
            }
            seg_start = (idx + 2).min(chars.len());
        }
        if seg_start < chars.len() {
            let text: String = chars[seg_start..].iter().collect();
            let mut style = run.style;
            if active {
                style.insert(InlineStyle::HIGHLIGHT);
            }
            out.push(InlineRun {
                text,
                style,
                kind: run.kind,
                image: run.image.clone(),
                marker: None,
                source_start: map_source(seg_start),
                source_end: map_source(chars.len()),
            });
        }
    }
    *runs = out;
}
