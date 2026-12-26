//! `VaultError`：`karst-vault` 的错误类型（手写，不引 thiserror）。

use std::fmt;
use std::path::PathBuf;

use karst_core::KarstError;

/// Vault 层错误。
#[derive(Debug)]
pub enum VaultError {
    /// 文件系统操作失败（含路径与底层 io 错误）
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// notify watcher 错误（创建/监听失败）
    Notify(notify::Error),
    /// Markdown 解析/序列化失败（由 `karst-editor`/`karst-core` 返回）
    Markdown(KarstError),
    /// JSON 序列化/反序列化失败（journal 写入等）
    Json {
        context: String,
        source: serde_json::Error,
    },
    /// 笔记本名称非法（空、包含路径分隔符/`..`、以 `.` 开头或过长）
    InvalidNotebookName(String),
    /// 同名笔记本已存在
    NotebookExists(String),
    /// 找不到指定笔记本
    NotebookNotFound(String),
    /// 无法确定 Vault 路径（未给 `--vault`、无 `KARST_VAULT`、无 `XDG_DATA_HOME`/`HOME`）
    VaultLocationUnavailable { reason: String },
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "文件操作失败：{}（{source}）", path.display()),
            Self::Notify(e) => write!(f, "文件监听失败：{e}"),
            Self::Markdown(e) => write!(f, "Markdown 解析/序列化失败：{e}"),
            Self::Json { context, source } => write!(f, "JSON 处理失败（{context}）：{source}"),
            Self::InvalidNotebookName(name) => write!(f, "笔记本名称非法：{name}"),
            Self::NotebookExists(name) => write!(f, "笔记本已存在：{name}"),
            Self::NotebookNotFound(name) => write!(f, "找不到笔记本：{name}"),
            Self::VaultLocationUnavailable { reason } => {
                write!(f, "无法确定 Vault 路径：{reason}")
            }
        }
    }
}

impl std::error::Error for VaultError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Notify(e) => Some(e),
            Self::Markdown(e) => Some(e),
            Self::Json { source, .. } => Some(source),
            Self::InvalidNotebookName(_) | Self::NotebookExists(_) | Self::NotebookNotFound(_) => {
                None
            }
            Self::VaultLocationUnavailable { .. } => None,
        }
    }
}

/// 构造带路径的 IO 错误。
pub(crate) fn io_err(path: &std::path::Path, source: std::io::Error) -> VaultError {
    VaultError::Io {
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
