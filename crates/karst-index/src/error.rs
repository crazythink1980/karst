//! `IndexError`：`karst-index` 的错误类型（手写，不引 thiserror）。

use std::fmt;
use std::path::PathBuf;

use karst_core::serde_json;

/// SQLite 索引层错误。
#[derive(Debug)]
pub enum IndexError {
    /// 文件系统错误（打开索引目录等）
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// SQLite 操作错误
    Sqlite(rusqlite::Error),
    /// `BlockKind` 序列化/反序列化错误
    Json {
        context: String,
        source: serde_json::Error,
    },
    /// 传入索引的块没有有效 BlockId（0 是解析阶段占位，不能落索引）。
    InvalidBlockId { note_id: String, ord: usize },
    /// schema 版本不匹配（当前简化为自动重建，保留变体供后续使用）
    SchemaMismatch { found: String, expected: String },
}

impl fmt::Display for IndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => {
                write!(f, "索引文件操作失败（{}）：{source}", path.display())
            }
            Self::Sqlite(e) => write!(f, "SQLite 索引错误：{e}"),
            Self::Json { context, source } => write!(f, "索引序列化错误（{context}）：{source}"),
            Self::InvalidBlockId { note_id, ord } => {
                write!(f, "索引收到无效 BlockId(0)（note {note_id}，ord {ord}）")
            }
            Self::SchemaMismatch { found, expected } => {
                write!(
                    f,
                    "索引 schema 版本不匹配：found={found}, expected={expected}"
                )
            }
        }
    }
}

impl std::error::Error for IndexError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Sqlite(e) => Some(e),
            Self::Json { source, .. } => Some(source),
            Self::InvalidBlockId { .. } => None,
            Self::SchemaMismatch { .. } => None,
        }
    }
}

impl From<rusqlite::Error> for IndexError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
