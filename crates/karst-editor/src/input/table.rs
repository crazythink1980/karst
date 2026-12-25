//! 手工输入表格的表头/分隔行识别辅助。

use karst_core::{Block, BlockKind};

/// 生成与列数匹配的 Markdown 表格分隔行（如 `| --- | --- |`）。
pub(super) fn table_delimiter_row(columns: usize) -> String {
    let mut row = String::from("|");
    for _ in 0..columns {
        row.push_str(" --- |");
    }
    row
}

/// 生成与列数匹配的空数据行（如 `|  |  |`），供手工创建表格时直接得到一个空白数据行。
pub(super) fn table_empty_row(columns: usize) -> String {
    let mut row = String::from("|");
    for _ in 0..columns {
        row.push_str("  |");
    }
    row
}

/// 判断一个段落文本是否像手工输入的表格表头行（以 `|` 开头和结尾、至少 1 列），
/// 返回列数。使用与解析器一致的 `parse_table` 校验，避免与真实表格语法不一致。
pub(super) fn table_header_columns(text: &str) -> Option<usize> {
    let trimmed = text.trim();
    if trimmed.len() < 2 || !trimmed.starts_with('|') || !trimmed.ends_with('|') {
        return None;
    }
    // 分隔行（如 |---|---|）本身不是表头：只有单元格里都是 `-`/`:`/空白时才允许。
    let is_delimiter_cell = |cell: &str| {
        !cell.trim().is_empty()
            && cell
                .chars()
                .all(|c| c == '-' || c == ':' || c.is_whitespace())
            && cell.chars().any(|c| c == '-')
    };
    let first_cells: Vec<&str> = trimmed.trim_matches('|').split('|').collect();
    if first_cells.iter().all(|cell| is_delimiter_cell(cell)) {
        return None;
    }
    let mut pipes = 0usize;
    let mut escaped = false;
    for ch in trimmed.chars() {
        if ch == '|' && !escaped {
            pipes += 1;
        }
        escaped = ch == '\\' && !escaped;
    }
    let columns = pipes.saturating_sub(1);
    if columns == 0 {
        return None;
    }
    let delimiter = table_delimiter_row(columns);
    let candidate = format!("{trimmed}\n{delimiter}");
    let table = karst_markdown::parse_table(&candidate)?;
    (table.headers.len() == columns).then_some(columns)
}

/// 判断“前一段是表头、当前段是分隔行”的手工表格写法。
pub(super) fn forms_table_with_previous(prev: &Block, current_text: &str) -> bool {
    if !matches!(prev.kind, BlockKind::Paragraph)
        || prev.text.trim().is_empty()
        || current_text.trim().is_empty()
    {
        return false;
    }
    let candidate = format!("{}\n{}", prev.text, current_text);
    match karst_markdown::parse_table(&candidate) {
        Some(table) => !table.headers.is_empty() && table.headers.len() == table.alignments.len(),
        None => false,
    }
}
