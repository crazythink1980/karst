//! `karst-markdown`：Markdown 块级解析/序列化与行内/表格解析的纯函数库。
//!
//! 不依赖编辑器状态机、文件 IO 或 GUI 框架；供 `karst-editor`、`karst-vault`、
//! `karst-editor-egui` 等共享，避免存储层反向依赖编辑器内核。
//!
//! 模块边界：
//! - [`block`]：frontmatter 之后的块级解析（事件循环 + 捕获状态 + 规则辅助）
//! - [`serialize`]：块级 Markdown 序列化与列表编号
//! - [`inline`]：行内 Markdown、表格与灰色揭示标记解析
//! - [`frontmatter`]：frontmatter 与正文拆分
//! - [`options`]：统一解析配置
//!
//! # 行内解析管线
//!
//! `parse_inline_with` / `parse_inline_multiline_with` 固定按以下顺序处理（与代码一致）：
//!
//! 1. `pulldown-cmark` 事件 → 基础 [`InlineRun`]（含 INLINE_GUARD 前缀与源码 char 范围）；
//! 2. `comments::apply_comments`（`ParseOptions.comments`）：`%%...%%` / HTML 注释遮蔽内部语义；
//! 3. `tags::apply_tags`（`ParseOptions.inline_tags`）：`#tag` / `#父/子`；
//! 4. `highlight::apply_highlights`：`==text==`；
//! 5. `footnote_ref::apply_footnote_refs`：`[^label]`；
//! 6. `reference::apply_reference_links`：`[text][ref]` / `[text][]`；
//! 7. `markers::attach_marker_info`：为可揭示 run 写入源码标记元数据。
//!
//! 代码/数学/Wikilink/图片/脚注引用/任务标记/注释/标签的受保护判定统一由
//! `inline::protect::is_scannable` / `is_reference_scannable` 提供；引用式链接额外排除 LINK。

pub mod block;
pub mod frontmatter;
pub mod html;
pub mod inline;
pub mod options;
pub mod paste;
pub mod serialize;

pub use block::{
    EMPTY_PARAGRAPH_MARKER, ParsedNote, parse as parse_markdown, parse_fragment,
    parse_fragment_with, parse_with,
};
pub use frontmatter::split_frontmatter;
pub use html::{html_to_markdown, looks_like_html};
pub use inline::{
    InlineImage, InlineRun, InlineRunKind, InlineStyle, MarkerInfo, MarkerSpan, TableAlign,
    TableCell, TableData, escape_table_cell_pipes, extract_inline_tags, extract_inline_tags_with,
    inline_display, insert_reveal_markers, parse_inline, parse_inline_multiline,
    parse_inline_multiline_with, parse_inline_with, parse_table, parse_table_with,
    reveal_marker_runs, reveal_run_at,
};
pub use options::ParseOptions;
pub use paste::{
    is_single_fenced_block, looks_like_markdown_document, unwrap_outer_markdown_fence,
};
pub use serialize::{list_item_numbers, serialize as serialize_markdown, serialize_body};
