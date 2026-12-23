//! `IndexDb`：`rusqlite::Connection` 包装与索引生命周期（DESIGN.md §11）。
//!
//! `IndexDb` 只依赖 `karst-core` 与 `rusqlite`，不做文件 I/O（除了打开/创建 `index.db` 本身）。
//! `Connection` 不是 `Sync`；调用方用 `Arc<std::sync::Mutex<IndexDb>>` 跨线程共享。

use std::path::Path;

use rusqlite::Connection;

use crate::error::IndexError;
use crate::schema::{self, Capabilities};

/// SQLite 索引数据库句柄。
pub struct IndexDb {
    pub(crate) conn: Connection,
    capabilities: Capabilities,
}

impl IndexDb {
    /// 打开（必要时创建）索引数据库；建表与能力探测。
    pub fn open(path: &Path) -> Result<Self, IndexError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|source| IndexError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }

        let mut conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
        let capabilities = schema::ensure_schema(&mut conn)?;
        Ok(Self { conn, capabilities })
    }

    /// 当前 SQLite 能力（FTS5 / trigram）。
    pub fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    /// `notes` 表是否为空（用于启动时判断是否需要全量重建）。
    pub fn is_empty(&self) -> Result<bool, IndexError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM notes", [], |row| row.get(0))?;
        Ok(count == 0)
    }

    /// 删除所有表并重建 schema（BlockId 会重新分配，可接受）。
    pub fn rebuild_schema(&mut self) -> Result<(), IndexError> {
        schema::drop_all(&self.conn)?;
        self.capabilities = schema::ensure_schema(&mut self.conn)?;
        Ok(())
    }

    /// 清空所有索引行（保留表结构）。
    pub fn clear_all(&mut self) -> Result<(), IndexError> {
        schema::clear_rows(&self.conn)
    }
}

#[cfg(test)]
#[path = "db_tests.rs"]
mod tests;
