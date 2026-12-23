//! `karst-editor-egui`：编辑器内核的 egui 渲染后端（M2 已实现）。
//!
//! 职责（DESIGN.md §4.2 / §9.5）：
//! - [`EditorView`]：封装 `DocHandler`（命令执行 + 撤销栈）与光标状态，对外暴露
//!   `apply_batch` / `undo` / `redo` / `show`；
//! - [`EguiTextMeasurer`]：用 egui 字体系统实现 `karst_editor::TextMeasurer`；
//! - [`hit_test`] / [`hit_test_galley`]：屏幕坐标 → `Cursor`（后者用 galley 精确字形位置）；
//! - `input`：egui 事件 → 编辑器动作（含 IME 翻译，已验证 egui-winit 的 byte→char 换算）；
//! - `render`：块样式、光标、选区、IME preedit 绘制（不画 Markdown 块级前缀）；
//! - `rendered`：行编辑模式下非当前块的行内 Markdown 与表格网格渲染（含点击映射回源码）。
//!
//! 依赖规则：只依赖 `egui` + `karst-editor` + `karst-core`。不依赖 winit：
//! 需要窗口能力（IME 光标位置、窗口尺寸）时通过 [`WindowHost`] trait 由 `karst-shell` 注入。
//! 不依赖 `karst-vault`/`karst-ui`。
//!
//! M2 已实现：方向键焦点锁定（不触发 egui 焦点导航）、galley 级精确点击命中与光标绘制、
//! 上下方向键垂直移动、同块鼠标拖选与复制/剪切/粘贴、多行 Markdown 粘贴解析为块并单批次写入、
//! 列表项目符号/编号渲染、按内容哈希失效的块级布局缓存、编辑时自动滚动跟随光标，
//! 以及行编辑模式（光标所在块显示源码，其余块渲染行内 Markdown 与表格网格）。
//! 仍未实现（按计划推后）：编辑区内的所见即所得行内编辑/表格单元格编辑、跨块选区及跨块剪贴板、
//! Home/End/Shift+方向键选区、`ImeEvent::DeleteSurrounding`、blink 光标。

/// 半粗体字体族名（由 `karst-shell` 注册，供标题、粗体、主按钮与选中导航使用）。
pub const STRONG_FONT_FAMILY: &str = "karst-strong";

pub mod error;
pub mod hit_test;
pub mod input;
pub mod measurer;
pub mod render;
pub mod rendered;
pub mod view;

pub use error::EditorError;
pub use hit_test::hit_test;
pub use input::{
    EditorAction, move_cursor_left, move_cursor_right, translate_event, translate_events,
};
pub use karst_editor::JournalRecord;
pub use measurer::EguiTextMeasurer;
pub use render::RenderStyle;
pub use view::{EditorView, EditorViewOutput, WindowHost};
