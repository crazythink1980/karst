//! SQLite schema、能力探测与重建（DESIGN.md §11.1）。
//!
//! M2 决策：
//! - `block_ids` 表只负责 `AUTOINCREMENT` 分配全局唯一 BlockId；`content_hash` 列留 NULL；
//! - `notes_fts` 在 FTS5 可用时是虚拟表 `fts5(title, body, tokenize='trigram'|'unicode61')`；
//!   FTS5 不可用时退化为普通表 `notes_fts(note_id, title, body)`，搜索走 LIKE；
//! - schema 版本不匹配时内部 DROP 所有表重建（BlockId 会重新分配，可接受）。

use rusqlite::Connection;

use crate::error::IndexError;

/// 当前 schema 版本
pub const SCHEMA_VERSION: &str = "1";

/// SQLite 能力探测结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// 编译时是否启用 FTS5
    pub fts5: bool,
    /// 是否支持 `tokenize='trigram'`（SQLite ≥ 3.34）
    pub trigram: bool,
}

/// FTS5 虚拟表的 tokenizer（`fts5` 不可用时无意义）。
pub(crate) fn fts_tokenizer(caps: Capabilities) -> &'static str {
    if caps.trigram { "trigram" } else { "unicode61" }
}

/// 探测 SQLite 能力：`PRAGMA compile_options` + 试建 trigram 虚拟表。
pub fn probe_capabilities(conn: &Connection) -> Result<Capabilities, IndexError> {
    let mut fts5 = false;
    let mut stmt = conn.prepare("PRAGMA compile_options")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    for option in rows {
        if option? == "ENABLE_FTS5" {
            fts5 = true;
            break;
        }
    }
    drop(stmt);

    let trigram = if fts5 {
        let create = "CREATE VIRTUAL TABLE karst_trigram_probe USING fts5(x, tokenize='trigram')";
        match conn.execute_batch(create) {
            Ok(()) => {
                let _ = conn.execute_batch("DROP TABLE karst_trigram_probe");
                true
            }
            Err(_) => false,
        }
    } else {
        false
    };

    Ok(Capabilities { fts5, trigram })
}

/// 确保 schema 存在且版本正确；不匹配时内部重建。
pub fn ensure_schema(conn: &mut Connection) -> Result<Capabilities, IndexError> {
    let caps = probe_capabilities(conn)?;
    create_all(conn, caps)?;

    let found: Option<String> = match conn.query_row(
        "SELECT value FROM meta WHERE key = 'schema_version'",
        [],
        |row| row.get(0),
    ) {
        Ok(v) => Some(v),
        Err(rusqlite::Error::QueryReturnedNoRows) => None,
        Err(e) => return Err(IndexError::Sqlite(e)),
    };

    match found {
        None => {
            conn.execute(
                "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)",
                [SCHEMA_VERSION],
            )?;
        }
        Some(v) if v == SCHEMA_VERSION => {}
        Some(_found) => {
            // 版本不匹配：丢弃所有表并重建（BlockId 重新分配，可接受）
            drop_all(conn)?;
            create_all(conn, caps)?;
            conn.execute(
                "INSERT INTO meta (key, value) VALUES ('schema_version', ?1)",
                [SCHEMA_VERSION],
            )?;
        }
    }
    Ok(caps)
}

/// 删除所有索引表（用于 schema 重建/测试）。
pub fn drop_all(conn: &Connection) -> Result<(), IndexError> {
    conn.execute_batch(
        "DROP TABLE IF EXISTS notes_fts;
         DROP TABLE IF EXISTS blocks;
         DROP TABLE IF EXISTS notes;
         DROP TABLE IF EXISTS block_ids;
         DROP TABLE IF EXISTS meta;",
    )?;
    Ok(())
}

/// 建表（幂等）。
pub fn create_all(conn: &Connection, caps: Capabilities) -> Result<(), IndexError> {
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         CREATE TABLE IF NOT EXISTS meta (
           key TEXT PRIMARY KEY,
           value TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS notes (
           note_id TEXT PRIMARY KEY,
           path TEXT NOT NULL UNIQUE,
           title TEXT NOT NULL,
           updated_at TEXT NOT NULL,
           content_hash INTEGER NOT NULL
         );
         CREATE TABLE IF NOT EXISTS blocks (
           block_id INTEGER PRIMARY KEY,
           note_id TEXT NOT NULL REFERENCES notes(note_id) ON DELETE CASCADE,
           ord INTEGER NOT NULL,
           kind TEXT NOT NULL,
           text TEXT NOT NULL,
           content_hash INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS blocks_note_ord ON blocks(note_id, ord);
         CREATE TABLE IF NOT EXISTS block_ids (
           block_id INTEGER PRIMARY KEY AUTOINCREMENT,
           note_id TEXT,
           ord INTEGER,
           content_hash INTEGER
         );",
    )?;

    if caps.fts5 {
        let sql = format!(
            "CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(title, body, tokenize='{}')",
            fts_tokenizer(caps)
        );
        conn.execute_batch(&sql)?;
    } else {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS notes_fts (
               note_id TEXT PRIMARY KEY,
               title TEXT NOT NULL,
               body TEXT NOT NULL
             )",
        )?;
    }
    Ok(())
}

/// 删除全部行（保留表结构）。
pub fn clear_rows(conn: &Connection) -> Result<(), IndexError> {
    conn.execute_batch(
        "DELETE FROM notes_fts;
         DELETE FROM blocks;
         DELETE FROM notes;
         DELETE FROM block_ids;
         DELETE FROM sqlite_sequence WHERE name = 'block_ids';",
    )?;
    Ok(())
}

#[cfg(test)]
#[path = "schema_tests.rs"]
mod tests;
