//! `karst-editor-egui`：编辑器内核的 egui 渲染与交互后端。
//!
//! 职责（DESIGN.md §4.2 / §9.5）：
//! - [`EditorView`]：封装 [`karst_editor::DocumentSession`]（命令执行/撤销）与视图状态，
//!   对外暴露 [`EditorView::show`] / [`EditorView::apply_batch`] / undo/redo；
//! - [`EguiTextMeasurer`]：用 egui 字体系统实现 `karst_editor::TextMeasurer`；
//! - `input`：egui 事件 → 编辑器动作（含 IME 翻译、格式快捷键、块级输入拦截）；
//! - `view`：视口布局缓存、光标/选区/命中测试、剪贴板、表格单元格编辑与输入事件处理。
//!
//! # 渲染架构：`render/` vs `rendered/`
//!
//! | 模块 | 输入/职责 | 典型内容 |
//! | --- | --- | --- |
//! | `render/` | **源码/当前活动块**与通用绘制基础：源码块、列表 marker、Callout 背景、光标/选区/preedit、任务 checkbox、代码高亮词法 | `paint_block`、`paint_selected_code_block`、`paint_selection`、`RevealState`、`code_highlight` |
//! | `rendered/` | **非源码态的富文本块**：行内 Markdown 布局/点击映射、表格网格、行内代码背景、渲染态命中与绘制 | `inline_layout_and_paint`、`table_layout_and_paint`、`rendered_layout_and_paint`、`RenderedPaint` |
//!
//! 每帧的路径选择（`view/layout.rs::refresh_layout` → `view/paint.rs`）：
//! 1. `EditorView::source_block_id()`：仅活动块且为源码渲染块/表格源码/图片源码/选中代码块时返回 `Some`；
//! 2. 源码路径：调用 `render::paint_block` / `render::paint_selected_code_block`，布局由
//!    `karst_editor::LayoutCache` 提供（`ensure_block_layout`）；
//! 3. 渲染路径：`rendered::rendered_layout_and_paint` 生成 `RenderedPaint::Inline/Table`
//!    并缓存在 `EditorView::rendered_paints`；图片块走 `view/image.rs` 纹理/占位路径；
//! 4. `EditorView::reveal_state()` 计算光标所在块的行内揭示状态（灰色 Markdown 标记），
//!    `reveal_state` 变化时只失效受影响块，`view/layout.rs` 负责离屏缓存裁剪。
//!
//! 渲染块（Inline/Table）与源码块（`render/`）各自有独立的缓存与失效条件；新增块类型时先在
//! `karst-core::BlockKind` 增加能力/路由，再在 `rendered/dispatch.rs` 或 `render/` 接入对应路径。
//!
//! 依赖规则：只依赖 `egui` + `karst-editor` + `karst-core`（以及 `karst-markdown` 的解析纯函数）。
//! 不依赖 winit/vault/ui；窗口能力通过 [`WindowHost`] 由 `karst-shell` 注入。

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
