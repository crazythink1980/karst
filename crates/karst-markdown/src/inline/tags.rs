//! 行内标签语义：`#tag`、`#父/子`（M8 参考 Hortus 的 Obsidian 风格标签）。
//!
//! 标签本身保留 `#` 显示；`extract_inline_tags*` 供笔记列表把正文标签并入
//! `NoteSummary.tags`，从而复用侧栏标签筛选与搜索框 `#标签` 过滤。

use std::ops::Range;

use karst_core::BlockKind;

use super::protect::{escaped, is_protected, protected_ranges, replace_span};
use super::run::{InlineRun, InlineRunKind};
use super::table::parse_table_with;
use super::{parse_inline_multiline_with, parse_inline_with};
use crate::options::ParseOptions;

pub(super) fn apply_tags(runs: &mut Vec<InlineRun>, source: &str) {
    let len = source.chars().count();
    apply_tags_in(runs, source, 0..len);
}

/// 只扫描 `scan` 范围内的标签（偏移仍是整段源码偏移）。
pub(super) fn apply_tags_in(runs: &mut Vec<InlineRun>, source: &str, scan: Range<usize>) {
    let chars: Vec<char> = source.chars().collect();
    let protected = protected_ranges(runs, source);
    let scan_end = scan.end.min(chars.len());
    let mut spans: Vec<Range<usize>> = Vec::new();
    let mut i = scan.start.min(chars.len());
    while i < scan_end {
        if is_protected(&protected, i) {
            i += 1;
            continue;
        }
        if chars[i] == '#' && !escaped(&chars, i) {
            let prev_ok = i == 0 || {
                let prev = chars[i - 1];
                !(prev.is_alphanumeric() || matches!(prev, '_' | '/' | '\\'))
            };
            let next_ok = chars
                .get(i + 1)
                .is_some_and(|c| c.is_alphanumeric() || *c == '_');
            if prev_ok && next_ok {
                let mut j = i + 1;
                while j < scan_end {
                    let c = chars[j];
                    if c.is_alphanumeric() || matches!(c, '_' | '-' | '/') {
                        j += 1;
                    } else {
                        break;
                    }
                }
                let mut end = j;
                while end > i + 1 && matches!(chars[end - 1], '/' | '-') {
                    end -= 1;
                }
                let value: String = chars[i + 1..end].iter().collect();
                let all_digits = !value.is_empty() && value.chars().all(|c| c.is_ascii_digit());
                let intersects_protected =
                    (i + 1..end).any(|index| is_protected(&protected, index));
                if end > i + 1 && !all_digits && !intersects_protected {
                    spans.push(i..end);
                    i = end;
                    continue;
                }
            }
        }
        i += 1;
    }
    for span in spans {
        replace_span(runs, &chars, span, InlineRunKind::Tag, true);
    }
}

fn push_tag_runs(runs: &[InlineRun], out: &mut Vec<String>) {
    for run in runs {
        if run.kind != InlineRunKind::Tag {
            continue;
        }
        let tag = run.text.trim().trim_start_matches('#').trim();
        if !tag.is_empty() && !out.iter().any(|existing| existing == tag) {
            out.push(tag.to_owned());
        }
    }
}

/// 提取 Markdown 正文中的行内标签（不含 frontmatter；忽略代码/注释/链接目标等）。
///
/// 返回按首次出现顺序去重、去掉前导 `#` 的标签；层级标签保留 `父/子`。
pub fn extract_inline_tags(body: &str) -> Vec<String> {
    extract_inline_tags_with(body, &ParseOptions::default())
}

pub fn extract_inline_tags_with(body: &str, options: &ParseOptions) -> Vec<String> {
    if !options.inline_tags {
        return Vec::new();
    }
    let mut out = Vec::new();
    for block in crate::block::parse_fragment_with(body, options) {
        if block.kind.is_text_container() {
            let runs = if matches!(block.kind, BlockKind::Quote { .. }) && block.text.contains('\n')
            {
                parse_inline_multiline_with(&block.text, options)
            } else {
                parse_inline_with(&block.text, options)
            };
            push_tag_runs(&runs, &mut out);
        } else if block.kind.is_table()
            && let Some(table) = parse_table_with(&block.text, options)
        {
            for cell in &table.headers {
                push_tag_runs(&cell.runs, &mut out);
            }
            for row in &table.rows {
                for cell in row {
                    push_tag_runs(&cell.runs, &mut out);
                }
            }
        }
    }
    out
}
