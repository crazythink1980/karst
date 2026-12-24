//! `karst-editor`：与 UI 框架无关的编辑器内核。
//!
//! 职责（DESIGN.md §4.2）：编辑会话（[`DocumentSession`]）、命令处理器实现（[`DocHandler`]）、撤销/重做栈（[`UndoStack`]）、
//! [`LayoutCache`] trait + 默认内存实现、视口裁剪、IME 状态机（[`ImeState`]）、
//! 块级输入拦截（[`translate_input`]）、Markdown 块级解析/序列化。
//!
//! 只依赖 `karst-core` 与 `karst-markdown`；不依赖 egui，不直接落盘。
//!
//! M2 已实现：以上全部模块、Markdown 解析/序列化、`parse_fragment` 片段解析
//! （供 Markdown 粘贴成块使用）、列表项内嵌套结构折叠，以及行内 Markdown/表格解析
//! （由 `karst-markdown` 提供，供编辑视图的“当前行源码、其余行渲染”使用）。
//! 命中测试、`EditorView`、剪贴板/选区与 egui 适配在 `karst-editor-egui`；
//! 编辑区内所见即所得的行内编辑/表格单元格编辑尚未实现。

pub(crate) mod block_policy;
pub mod doc_handler;
pub mod ids;
pub mod ime;
pub mod input;
pub mod layout;
pub mod measure;
pub mod session;
pub mod undo;

pub use doc_handler::{DocHandler, check_invariants};
pub use ids::BlockIdAllocator;
pub use ime::{ImeEvent, ImeState};
pub use input::{EditorInput, InputContext, translate_input};
pub use karst_markdown::{
    EMPTY_PARAGRAPH_MARKER, InlineRun, ParsedNote, TableAlign, TableCell, TableData,
    inline_display, list_item_numbers, parse_fragment, parse_inline, parse_markdown, parse_table,
    serialize_body, serialize_markdown,
};
pub use layout::{BlockLayout, LayoutCache, LineBox, MemoryLayoutCache, Viewport};
pub use measure::{FixedWidthMeasurer, MeasuredLine, MeasuredText, Style, TextMeasurer, TextStyle};
pub use session::{DocumentSession, JournalRecord};
pub use undo::{DEFAULT_UNDO_DEPTH, UndoStack};

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
