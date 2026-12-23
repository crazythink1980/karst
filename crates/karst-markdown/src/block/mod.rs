//! 块级 Markdown 解析（DESIGN.md §9.4）。
//!
//! 范围（七类块）：`Paragraph`、`Heading(1..=6)`、`ListItem`（含任务列表 `checked`）、
//! `CodeBlock`、`Quote`（含 Callout `callout`）、`Divider`、`Table`；HTML 块等其余构造
//! 降级为 `Paragraph`。解析配置由 [`ParseOptions`](crate::options::ParseOptions) 统一控制。

pub use karst_core::ParsedNote;
use karst_core::{Block, KarstError};

use crate::frontmatter::split_frontmatter;
use crate::options::ParseOptions;

mod capture;
mod parser;
mod rules;
mod state;

#[cfg(test)]
mod tests;

/// 空 `Paragraph` 的持久化占位行（CommonMark HTML 注释，Markdown 渲染时不可见）。
pub const EMPTY_PARAGRAPH_MARKER: &str = "<!-- karst:empty -->";

/// 解析一篇笔记（frontmatter + Markdown 正文），使用默认 [`ParseOptions`]。
pub fn parse(md: &str) -> Result<ParsedNote, KarstError> {
    parse_with(md, &ParseOptions::default())
}

/// 按给定配置解析一篇笔记（frontmatter + Markdown 正文）。
pub fn parse_with(md: &str, options: &ParseOptions) -> Result<ParsedNote, KarstError> {
    let (frontmatter, body) = split_frontmatter(md)?;
    let blocks = parser::parse_body(body, options);
    Ok(ParsedNote {
        frontmatter,
        blocks,
    })
}

/// 把一段 Markdown 正文（不含 frontmatter）解析为块，使用默认配置。
pub fn parse_fragment(markdown: &str) -> Vec<Block> {
    parse_fragment_with(markdown, &ParseOptions::default())
}

/// 按给定配置解析一段 Markdown 正文（不含 frontmatter）。
pub fn parse_fragment_with(markdown: &str, options: &ParseOptions) -> Vec<Block> {
    parser::parse_body(markdown, options)
}
