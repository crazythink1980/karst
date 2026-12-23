//! `KarstError`：`karst-core` 的统一错误类型（手写，不依赖 thiserror）。

use std::fmt;

use crate::ids::BlockId;

/// Karst 核心错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KarstError {
    /// 命令的前置条件不满足（如目标块类型不允许该操作，或 SetMeta 修改受保护字段）。
    InvalidCommand { reason: String },
    /// 光标偏移越界（offset 超过块文本的字符数）。
    CursorOutOfBounds {
        block: BlockId,
        offset: usize,
        len: usize,
    },
    /// 命令引用的块不存在。
    BlockNotFound { block: BlockId },
    /// 文档不变量被破坏（编程错误）。
    InvariantViolation { reason: String },
    /// frontmatter 的 YAML 解析或序列化失败。
    Frontmatter { reason: String },
    /// NoteId 格式非法（必须是 32 位小写 hex）。
    InvalidNoteId { value: String },
    /// 系统随机数源不可用（NoteId 生成失败）。
    RandomSource { reason: String },
}

impl fmt::Display for KarstError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidCommand { reason } => write!(f, "命令前置条件不满足：{reason}"),
            Self::CursorOutOfBounds { block, offset, len } => write!(
                f,
                "光标越界：块 {block} 的文本长度为 {len} 字符，offset={offset}"
            ),
            Self::BlockNotFound { block } => write!(f, "块不存在：{block}"),
            Self::InvariantViolation { reason } => write!(f, "文档不变量被破坏：{reason}"),
            Self::Frontmatter { reason } => write!(f, "frontmatter 解析/序列化失败：{reason}"),
            Self::InvalidNoteId { value } => {
                write!(f, "NoteId 非法（需要 32 位小写十六进制）：{value:?}")
            }
            Self::RandomSource { reason } => write!(f, "系统随机数源不可用：{reason}"),
        }
    }
}

impl std::error::Error for KarstError {}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
