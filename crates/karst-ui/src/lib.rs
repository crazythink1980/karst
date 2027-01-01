//! `karst-ui`：单窗口 UI 状态机、设计系统/组件与 `Backend` 接口定义。
//!
//! 职责（DESIGN.md §4.2、§4.3）：
//! - [`Backend`] trait（UI 访问应用层的唯一接口；`karst-app` 实现）；
//! - [`UiState`]：启动流程 [`init`]、每帧 [`render`]、关闭前 [`UiState::flush`]、
//!   笔记列表/标签筛选/搜索、外部修改三态与冲突条、自动保存与失败重试、AI 提案/面板；
//! - 内部持有 `karst-editor-egui::EditorView` 并每帧调用其 `show`。
//! - **`WindowHost` re-export**：trait 定义在 `karst-editor-egui`，`karst-shell` 通过
//!   `karst_ui::WindowHost` 实现，避免 shell 直接依赖 editor-egui。
//!
//! # `state/` 模块划分
//!
//! | 模块 | 职责 |
//! | --- | --- |
//! | `mod.rs` | `UiState` 字段/类型、主题/Toast/冲突/保存状态等核心状态 |
//! | `init.rs` | `init`/`init_async`：加载 session/笔记列表/首篇笔记并构造初始状态 |
//! | `actions.rs` | 后台事件处理、`submit_intent`、保存/切换/删除/重命名、设置与 AI 提案动作 |
//! | `notes.rs` | 笔记列表刷新/新建/删除辅助及标签规范化 |
//! | `notes_ui.rs` | 笔记属性、删除确认、设置等弹窗渲染 |
//! | `sidebar.rs` | 侧边栏：笔记本树、标签区、搜索框/补全弹窗、搜索结果列表 |
//! | `search_query.rs` | `@笔记本`/`#标签` 搜索语法、过滤/补全候选与结果辅助 |
//! | `render.rs` | 每帧根布局、顶栏/主区域、快捷键与事件分发入口 |
//! | `shortcuts.rs` | 应用级快捷键（保存/撤销重做/主题/AI 面板等） |
//! | `palette.rs` | `Ctrl/Cmd+P` 命令面板 |
//! | `ai.rs` / `ai_panel.rs` | AI 提案 diff 卡片、暂存/历史与右侧面板 |
//! | `attachments.rs` / `persistence.rs` / `notebooks.rs` / `format.rs` / `wikilink.rs` | 附件清理、持久化、笔记本、展示格式化、Wikilink 补全 |
//!
//! 侧栏搜索结果使用 `ScrollArea::show_rows` 虚拟化；笔记本树/标签区在 `sidebar.rs` 中按
//! 模型渲染。不依赖 `karst-vault` 等业务模块（`SessionState` 等类型在 `karst-core`）。

pub mod backend;
pub mod design;
pub mod icons;
pub mod state;
pub mod widgets;

pub use backend::{
    AiConfigView, AiControl, AiMode, Annotations, Backend, BackendEvent, ChangeKind,
    ClipperControl, ClipperStatus, Intent, NoteStore, UiError,
};
pub use icons::{Icon, icon_button, paint_icon};
pub use karst_core::NotebookInfo;
pub use karst_editor_egui::{STRONG_FONT_FAMILY, WindowHost};
pub use state::{
    AUTO_SAVE_DEBOUNCE, AUTO_SAVE_RETRY_DELAY, Toast, UiState, WINDOW_ID, init, init_async, render,
};
