//! `EditorError`：`karst-editor-egui` 的错误类型（手写，不引 thiserror）。

use std::fmt;

use karst_core::KarstError;

/// 编辑器视图层错误（M1：仅包装命令执行错误）。
#[derive(Debug)]
pub enum EditorError {
    /// 命令处理器返回的错误（`DocHandler::apply_batch` / `undo` / `redo`）
    Command(KarstError),
}

impl fmt::Display for EditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Command(e) => write!(f, "编辑器命令失败：{e}"),
        }
    }
}

impl std::error::Error for EditorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Command(e) => Some(e),
        }
    }
}

impl From<KarstError> for EditorError {
    fn from(e: KarstError) -> Self {
        Self::Command(e)
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
