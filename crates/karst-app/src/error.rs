//! `AppError`：`karst-app` 的顶层错误（手写，不引 thiserror）。

use std::fmt;

use karst_shell::ShellError;
use karst_vault::VaultError;

/// 应用入口错误（参数、Vault、索引、tokio、shell 启动）。
#[derive(Debug)]
pub enum AppError {
    /// 命令行参数错误（如 `--vault` 缺少路径）
    Args(String),
    /// Vault 定位/打开/读写/journal 错误
    Vault(VaultError),
    /// SQLite 索引层错误
    Index(String),
    /// tokio runtime 创建错误
    Tokio(String),
    /// shell 启动或事件循环错误
    Shell(ShellError),
    /// 后台写入线程启动/通信错误
    Writer(String),
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Args(msg) => write!(f, "参数错误：{msg}"),
            Self::Vault(e) => write!(f, "Vault 错误：{e}"),
            Self::Index(msg) => write!(f, "索引错误：{msg}"),
            Self::Tokio(msg) => write!(f, "tokio 错误：{msg}"),
            Self::Shell(e) => write!(f, "shell 错误：{e}"),
            Self::Writer(msg) => write!(f, "写入线程错误：{msg}"),
        }
    }
}

impl std::error::Error for AppError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Args(_) => None,
            Self::Vault(e) => Some(e),
            Self::Index(_) | Self::Tokio(_) | Self::Writer(_) => None,
            Self::Shell(e) => Some(e),
        }
    }
}

impl From<VaultError> for AppError {
    fn from(e: VaultError) -> Self {
        Self::Vault(e)
    }
}

impl From<ShellError> for AppError {
    fn from(e: ShellError) -> Self {
        Self::Shell(e)
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
