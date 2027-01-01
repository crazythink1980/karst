//! Markdown 表格解析与单元格行内 run。

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

use crate::inline::markers;
use crate::inline::run::{InlineBuilder, InlineRun, char_range};
use crate::options::ParseOptions;

/// 表格列对齐方式。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableAlign {
    #[default]
    None,
    Left,
    Center,
    Right,
}

/// 表格单元格：渲染 run + 单元格内容在整张表源码中的起始 char 偏移。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableCell {
    pub runs: Vec<InlineRun>,
    /// 单元格在整张表源码中的起止 char 偏移（含两侧空格与边界，用于点击落点/单元格编辑）。
    pub source_start: usize,
    pub source_end: usize,
}

/// 解析后的表格。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableData {
    pub alignments: Vec<TableAlign>,
    pub headers: Vec<TableCell>,
    pub rows: Vec<Vec<TableCell>>,
}

/// 解析 Markdown 表格源码；不是表格或没有列时返回 `None`。
pub fn parse_table(text: &str) -> Option<TableData> {
    parse_table_with(text, &ParseOptions::default())
}

pub fn parse_table_with(text: &str, options: &ParseOptions) -> Option<TableData> {
    let mut data = TableData::default();
    let mut in_table = false;
    let mut current_row: Option<Vec<TableCell>> = None;
    let mut current_cell: Option<(TableCell, InlineBuilder)> = None;

    for (event, range) in Parser::new_ext(text, options.table_cmark_options()).into_offset_iter() {
        let (source_start, source_end) = char_range(text, &range);
        match event {
            Event::Start(Tag::Table(alignments)) => {
                in_table = true;
                data.alignments = alignments
                    .into_iter()
                    .map(|a| match a {
                        pulldown_cmark::Alignment::None => TableAlign::None,
                        pulldown_cmark::Alignment::Left => TableAlign::Left,
                        pulldown_cmark::Alignment::Center => TableAlign::Center,
                        pulldown_cmark::Alignment::Right => TableAlign::Right,
                    })
                    .collect();
            }
            Event::Start(Tag::TableHead) => current_row = Some(Vec::new()),
            Event::End(TagEnd::TableHead) => {
                if let Some(row) = current_row.take() {
                    data.headers = row;
                }
            }
            Event::Start(Tag::TableRow) => current_row = Some(Vec::new()),
            Event::End(TagEnd::TableRow) => {
                if let Some(row) = current_row.take() {
                    data.rows.push(row);
                }
            }
            Event::Start(Tag::TableCell) => {
                let cell = TableCell {
                    runs: Vec::new(),
                    source_start,
                    source_end,
                };
                current_cell = Some((cell, InlineBuilder::default()));
            }
            Event::End(TagEnd::TableCell) => {
                if let (Some((mut cell, builder)), Some(row)) =
                    (current_cell.take(), current_row.as_mut())
                {
                    let mut runs = builder.runs;
                    if options.comments {
                        super::comments::apply_comments_in(
                            &mut runs,
                            text,
                            cell.source_start..cell.source_end,
                        );
                    }
                    if options.inline_tags {
                        super::tags::apply_tags_in(
                            &mut runs,
                            text,
                            cell.source_start..cell.source_end,
                        );
                    }
                    cell.runs = runs;
                    markers::attach_marker_info(&mut cell.runs, text);
                    row.push(cell);
                }
            }
            Event::End(TagEnd::Table) => break,
            other if current_cell.is_some() => {
                if let Some((_, builder)) = current_cell.as_mut() {
                    builder.handle(other, text, source_start, source_end);
                }
            }
            _ => {}
        }
    }
    if !in_table {
        return None;
    }
    let columns = data
        .headers
        .len()
        .max(data.rows.iter().map(Vec::len).max().unwrap_or(0));
    if columns == 0 {
        return None;
    }
    Some(data)
}

/// 转义 GFM 表格单元格中的未转义 `|`（已有反斜杠转义的保持不变）。
///
/// 单元格内联编辑提交时使用，避免用户输入的 `|` 把单元格拆成新列。
pub fn escape_table_cell_pipes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut backslashes = 0usize;
    for ch in text.chars() {
        if ch == '|' && backslashes % 2 == 0 {
            out.push('\\');
        }
        out.push(ch);
        if ch == '\\' {
            backslashes += 1;
        } else {
            backslashes = 0;
        }
    }
    out
}
