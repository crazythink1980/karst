//! `karst-index`：SQLite(FTS5) 可重建索引（M2 完成）。
//!
//! 职责（DESIGN.md §4.2 / §11）：schema、能力探测、笔记/块索引、FTS5/LIKE 搜索
//! （trigram 不可用时回退 LIKE）、`block_ids` 高水位与路径查询、启动对账所需元数据。
//!
//! **不是真相源**：`index.db` 可删除重建；BlockId 重分配可接受。
//! **依赖规则**：只依赖 `karst-core` 与 `rusqlite`；不依赖 `karst-vault` / `karst-editor`。
//! 文件 I/O（扫描 `notes/*.md`、`read_note`、`parse_markdown`）由 `karst-app` 编排，
//! 本 crate 只接收 `ParsedNote` 与 `content_hash`。

pub mod db;
pub mod error;
pub mod indexer;
pub mod schema;
pub mod search;

#[cfg(test)]
mod test_support;

pub use db::IndexDb;
pub use error::IndexError;
pub use indexer::{IndexUpdateResult, RebuildReport};
pub use schema::Capabilities;
pub use search::{escape_fts_query, escape_like};

// `SearchHit` 定义在 core（karst-ui::Backend 需要，但 ui 不依赖 index）；这里 re-export 同一类型。
pub use karst_core::SearchHit;
