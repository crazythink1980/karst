//! 引用式链接 `[text][ref]` / `[text][]` 行内后处理。
//!
//! 渲染层对单块调用 `parse_inline` 时没有整篇的引用定义表；pulldown-cmark 会把
//! 未解析的引用式链接拆成多个 Text run。这里合并连续同风格 run 并识别
//! `[text][ref]` / `[text][]`，产出与内联链接一致的 LINK 样式 run，保留源码
//! 标记元数据以便光标进入时灰显。引用定义行由块解析器保留为 Paragraph，避免丢数据。

use super::run::{InlineRun, InlineRunKind, InlineStyle, MarkerInfo, MarkerSpan};

fn is_scanable(run: &InlineRun) -> bool {
    !run.is_reveal_marker()
        && !run.has_style(InlineStyle::CODE)
        && !run.has_style(InlineStyle::LINK)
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

pub(super) fn apply_reference_links(runs: &mut Vec<InlineRun>) {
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
            if src_len == chars.len() {
                run.source_start + idx
            } else if src_len == 0 {
                run.source_start
            } else {
                run.source_start + (idx * src_len) / total
            }
        };
        let mut seg_start = 0usize;
        let mut i = 0usize;
        while i < chars.len() {
            if chars[i] == '['
                && chars.get(i + 1) != Some(&'^')
                && let Some(close_text) = chars[i + 1..].iter().position(|c| *c == ']')
            {
                let close_text = i + 1 + close_text;
                if close_text > i + 1
                    && chars.get(close_text + 1) == Some(&'[')
                    && let Some(close_ref) = chars[close_text + 2..].iter().position(|c| *c == ']')
                {
                    let close_ref = close_text + 2 + close_ref;
                    let ref_label: String = chars[close_text + 2..close_ref].iter().collect();
                    let text: String = chars[i + 1..close_text].iter().collect();
                    if !ref_label.contains(['[', '\n', '\r']) && !text.is_empty() {
                        if i > seg_start {
                            out.push(slice_run(run, &chars, seg_start, i, map_source));
                        }
                        let before = MarkerSpan {
                            text: "[".to_owned(),
                            source_start: map_source(i),
                            source_end: map_source(i + 1),
                        };
                        let after_text: String = chars[close_text..close_ref + 1].iter().collect();
                        let after = MarkerSpan {
                            text: after_text,
                            source_start: map_source(close_text),
                            source_end: map_source(close_ref + 1),
                        };
                        out.push(InlineRun {
                            text,
                            style: InlineStyle::LINK,
                            kind: InlineRunKind::Text,
                            image: None,
                            marker: Some(MarkerInfo { before, after }),
                            source_start: map_source(i + 1),
                            source_end: map_source(close_text),
                        });
                        seg_start = close_ref + 1;
                        i = close_ref + 1;
                        continue;
                    }
                }
            }
            i += 1;
        }
        if seg_start < chars.len() {
            out.push(slice_run(run, &chars, seg_start, chars.len(), map_source));
        }
    }
    *runs = out;
}

fn slice_run(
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
