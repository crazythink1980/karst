//! `karst-ui`：M2 单栏编辑界面、侧边栏/搜索/冲突处理与 UI 层接口定义。
//!
//! 职责（DESIGN.md §4.2、§4.3）：
//! - [`Backend`] trait（UI 访问应用层的唯一接口；`karst-app` 实现）；
//! - [`UiState`]：启动流程 [`init`]、每帧 [`render`]、关闭前 [`UiState::flush`]、
//!   应用级快捷键（Ctrl/Cmd+S / Z / Shift+Z / Y）、journal 批次转交 `Backend::record_applied`、
//!   笔记列表/标签筛选/搜索、外部修改/删除三态与冲突条、撤销/重做排期、自动保存重试；
//! - 内部持有 `karst-editor-egui::EditorView` 并每帧调用其 `show`。
//!
//! **`WindowHost` re-export**：`WindowHost` trait 定义在 `karst-editor-egui`，但
//! `karst-shell` 需要实现它（`impl karst_ui::WindowHost for WindowHostImpl`）。
//! 按 §4.1 依赖图 `karst-shell` 不直接依赖 `karst-editor-egui`（通过 `karst-ui` 间接），
//! 因此这里 `pub use karst_editor_egui::{STRONG_FONT_FAMILY, WindowHost};`，`karst-shell` 通过
//! `karst_ui::WindowHost` 使用 trait。
//!
//! M2 已实现：侧边栏/虚拟化笔记列表/标签筛选/搜索与请求竞态处理、多笔记切换、
//! 冲突条 A/B（含删除语义）、防抖自动保存与失败重试、删除/修改三态。
//! 未实现（M4+ 或后续）：命令面板、AI 卡片、设置页、空/加载状态、剪贴板、跨块选区、主题切换。
//! 不依赖 `karst-vault` 等业务模块（`SessionState` 类型在 `karst-core`）。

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
