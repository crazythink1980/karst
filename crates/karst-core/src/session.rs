//! 会话恢复状态（`SessionState` / `WindowSession`）：纯数据类型（DESIGN.md §6.2、§10.2）。
//!
//! M1 起从 `karst-vault` 移到 `karst-core`：`karst-ui::Backend` trait 的
//! `load_session`/`save_session` 需要该类型，而 `karst-ui` 不应依赖 `karst-vault`；
//! `karst-vault` 通过 `pub use` 继续暴露 `karst_vault::{SessionState, WindowSession}`（同一类型）。
//!
//! M1 简化：`active_note_path` 直接存路径（不用 BlockId 反查）；无 `view_mode`（M2 加）；
//! 结构体带 `#[serde(default)]`，缺字段用默认值。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::cursor::{Cursor, Selection};
use crate::ids::NoteId;

/// 窗口尺寸（逻辑像素）。默认 1000×700（M1 默认窗口大小）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowSession {
    pub width: f32,
    pub height: f32,
}

impl Default for WindowSession {
    fn default() -> Self {
        Self {
            width: 1000.0,
            height: 700.0,
        }
    }
}

/// 单个窗口的会话恢复状态。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionState {
    pub window: WindowSession,
    pub active_note: Option<NoteId>,
    /// M1 简化：直接存笔记路径（不依赖 BlockId 反查）
    pub active_note_path: Option<PathBuf>,
    pub cursor: Option<Cursor>,
    pub selection: Option<Selection>,
    pub sidebar_width: f32,
    pub right_panel_open: bool,
    pub sidebar_scroll: f32,
    pub editor_scroll: f32,
    /// 主题（M2.5）：`"light"` / `"dark"`。
    pub theme: String,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            window: WindowSession::default(),
            active_note: None,
            active_note_path: None,
            cursor: None,
            selection: None,
            sidebar_width: 0.0,
            right_panel_open: false,
            sidebar_scroll: 0.0,
            editor_scroll: 0.0,
            theme: "light".to_owned(),
        }
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
