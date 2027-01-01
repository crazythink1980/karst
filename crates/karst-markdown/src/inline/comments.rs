//! 注释语义：`%%...%%` 与 HTML `<!--...-->`。
//!
//! 源码保留；解析阶段把整个注释范围替换成 [`InlineRunKind::Comment`]，覆盖内部的
//! Markdown 语义（注释中的标记不再生效）。渲染层在非活动块隐藏、当前块灰色显示。

use std::ops::Range;

use super::protect::{escaped, is_protected, protected_ranges, replace_span};
use super::run::{InlineRun, InlineRunKind};

pub(super) fn apply_comments(runs: &mut Vec<InlineRun>, source: &str) {
    let len = source.chars().count();
    apply_comments_in(runs, source, 0..len);
}

/// 只扫描 `scan` 范围内的注释（供表格单元格等局部源码使用；偏移仍是整段源码偏移）。
pub(super) fn apply_comments_in(runs: &mut Vec<InlineRun>, source: &str, scan: Range<usize>) {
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
        if chars[i] == '<'
            && chars.get(i + 1) == Some(&'!')
            && chars.get(i + 2) == Some(&'-')
            && chars.get(i + 3) == Some(&'-')
        {
            let start = i;
            let mut j = i + 4;
            let mut end = None;
            while j + 2 < scan_end {
                if chars[j] == '-' && chars[j + 1] == '-' && chars[j + 2] == '>' {
                    end = Some(j + 3);
                    break;
                }
                j += 1;
            }
            if let Some(end) = end {
                spans.push(start..end);
                i = end;
                continue;
            }
            i = start + 1;
            continue;
        }
        if chars[i] == '%' && chars.get(i + 1) == Some(&'%') && !escaped(&chars, i) {
            let start = i;
            let mut j = i + 2;
            let mut end = None;
            while j + 1 < scan_end {
                if is_protected(&protected, j) {
                    j += 1;
                    continue;
                }
                if chars[j] == '%' && chars[j + 1] == '%' && !escaped(&chars, j) {
                    end = Some(j + 2);
                    break;
                }
                j += 1;
            }
            if let Some(end) = end {
                spans.push(start..end);
                i = end;
                continue;
            }
            i = start + 2;
            continue;
        }
        i += 1;
    }
    for span in spans {
        replace_span(runs, &chars, span, InlineRunKind::Comment, false);
    }
}
