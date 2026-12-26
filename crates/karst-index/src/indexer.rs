//! 索引更新与 BlockId 旁路表（DESIGN.md §11.2、§11.5，M2 决策见 §2.4）。
//!
//! `karst-index` 不做文件 I/O：`upsert_from_parsed` / `rebuild_from_parsed` 接收已解析的
//! `ParsedNote` 与 `content_hash`，由 `karst-app` 编排 `vault.read_note` + `parse_markdown`。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use tracing::debug;

use karst_core::{Block, BlockId, NoteId, ParsedNote, format_rfc3339, serde_json};
use rusqlite::{OptionalExtension, Transaction};

use crate::db::IndexDb;
use crate::error::IndexError;

/// 单篇笔记索引更新结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexUpdateResult {
    Added,
    Updated,
    Unchanged,
    Removed,
}

/// 全量重建报告。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RebuildReport {
    pub total: usize,
    pub indexed: usize,
    pub skipped: usize,
}

impl IndexDb {
    /// 插入或更新一篇笔记的索引（事务）。
    ///
    /// `content_hash` 由调用方对 `.md` 字节计算（`karst_core::fnv1a64`），与文件一致。
    pub fn upsert_from_parsed(
        &mut self,
        note_id: &NoteId,
        path: &Path,
        parsed: &ParsedNote,
        content_hash: u64,
    ) -> Result<IndexUpdateResult, IndexError> {
        let caps = self.capabilities();
        let tx = self.conn.transaction()?;
        let result = upsert_inner(&tx, note_id, path, parsed, content_hash, caps)?;
        tx.commit()?;
        debug!(note_id = %note_id, result = ?result, "karst-index: note upserted");
        Ok(result)
    }

    /// 删除一篇笔记的索引（不存在视为成功）。
    pub fn remove_note(&mut self, note_id: &NoteId) -> Result<(), IndexError> {
        let caps = self.capabilities();
        let tx = self.conn.transaction()?;
        remove_inner(&tx, note_id, caps)?;
        tx.commit()?;
        debug!(note_id = %note_id, "karst-index: note removed");
        Ok(())
    }

    /// 批量全量重建：清空表后逐篇 upsert。
    pub fn rebuild_from_parsed(
        &mut self,
        items: Vec<(NoteId, PathBuf, ParsedNote, u64)>,
    ) -> Result<RebuildReport, IndexError> {
        let caps = self.capabilities();
        let tx = self.conn.transaction()?;
        crate::schema::clear_rows(&tx)?;
        let mut report = RebuildReport {
            total: items.len(),
            ..RebuildReport::default()
        };
        for (id, path, parsed, hash) in &items {
            match upsert_inner(&tx, id, path, parsed, *hash, caps) {
                Ok(_) => report.indexed += 1,
                Err(_) => report.skipped += 1,
            }
        }
        tx.commit()?;
        Ok(report)
    }

    /// 读取该笔记的旧块（带真实 BlockId、kind、text、ord 排序），用于 `match_block_ids`。
    pub fn note_old_blocks(&self, note_id: &NoteId) -> Result<Vec<Block>, IndexError> {
        let mut stmt = self.conn.prepare(
            "SELECT block_id, kind, text FROM blocks WHERE note_id = ?1 ORDER BY ord ASC",
        )?;
        let rows = stmt.query_map([note_id.as_str()], |row| {
            let id: i64 = row.get(0)?;
            let kind_json: String = row.get(1)?;
            let text: String = row.get(2)?;
            Ok((id, kind_json, text))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, kind_json, text) = row?;
            let kind = serde_json::from_str(&kind_json).map_err(|source| IndexError::Json {
                context: "反序列化 BlockKind".to_owned(),
                source,
            })?;
            out.push(Block {
                id: BlockId(id as u64),
                kind,
                text,
            });
        }
        Ok(out)
    }

    /// 按 note_id 列出 `(BlockId, content_hash)`（DESIGN.md §2.2 的 API）。
    pub fn note_block_ids(&self, note_id: &NoteId) -> Result<Vec<(BlockId, u64)>, IndexError> {
        let mut stmt = self.conn.prepare(
            "SELECT block_id, content_hash FROM blocks WHERE note_id = ?1 ORDER BY ord ASC",
        )?;
        let rows = stmt.query_map([note_id.as_str()], |row| {
            let id: i64 = row.get(0)?;
            let hash: i64 = row.get(1)?;
            Ok((BlockId(id as u64), hash as u64))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// 分配一个全局唯一 BlockId：只往 `block_ids` 插入 note_id，`content_hash` 留 NULL。
    pub fn alloc_block_id(&mut self, note_id: &NoteId) -> Result<BlockId, IndexError> {
        self.conn.execute(
            "INSERT INTO block_ids (note_id) VALUES (?1)",
            [note_id.as_str()],
        )?;
        Ok(BlockId(self.conn.last_insert_rowid() as u64))
    }

    /// 批量分配 `count` 个全局唯一 BlockId（单事务，减少逐条 INSERT 的开销）。
    pub fn alloc_block_ids(
        &mut self,
        note_id: &NoteId,
        count: usize,
    ) -> Result<Vec<BlockId>, IndexError> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let tx = self.conn.transaction()?;
        let mut ids = Vec::with_capacity(count);
        {
            let mut stmt = tx.prepare("INSERT INTO block_ids (note_id) VALUES (?1)")?;
            for _ in 0..count {
                stmt.execute([note_id.as_str()])?;
                ids.push(BlockId(tx.last_insert_rowid() as u64));
            }
        }
        tx.commit()?;
        Ok(ids)
    }

    /// 下一个可用 BlockId：取 `blocks` 与 `block_ids` 两个表的最大值 + 1。
    ///
    /// 不能只看 `block_ids`：运行期由编辑器分配器产生的新块在保存时才进入索引，
    /// 重建/历史库也可能存在只在 `blocks` 表中的 ID。取两者最大值保证高水位不倒退。
    pub fn next_block_id(&self) -> Result<u64, IndexError> {
        let max: i64 = self.conn.query_row(
            "SELECT MAX(
                 COALESCE((SELECT MAX(block_id) FROM blocks), 0),
                 COALESCE((SELECT MAX(block_id) FROM block_ids), 0)
             )",
            [],
            |row| row.get(0),
        )?;
        Ok(max as u64 + 1)
    }

    /// 按路径查 note_id（删除事件/对账时使用，不依赖文件名等于 NoteId）。
    pub fn note_id_by_path(&self, path: &Path) -> Result<Option<NoteId>, IndexError> {
        let path_str = path.to_string_lossy().into_owned();
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT note_id FROM notes WHERE path = ?1",
                [path_str],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(raw) => Ok(Some(decode_note_id(&raw)?)),
            None => Ok(None),
        }
    }

    /// 列出索引中的全部笔记路径（启动对账的幽灵检测用）。
    pub fn all_note_paths(&self) -> Result<Vec<PathBuf>, IndexError> {
        let mut stmt = self
            .conn
            .prepare("SELECT path FROM notes ORDER BY path ASC")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(PathBuf::from(row?));
        }
        Ok(out)
    }
}

fn decode_note_id(raw: &str) -> Result<NoteId, IndexError> {
    NoteId::parse(raw).map_err(|_| {
        IndexError::Sqlite(rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other("index 中的 note_id 非法")),
        ))
    })
}

fn upsert_inner(
    tx: &Transaction<'_>,
    note_id: &NoteId,
    path: &Path,
    parsed: &ParsedNote,
    content_hash: u64,
    caps: crate::schema::Capabilities,
) -> Result<IndexUpdateResult, IndexError> {
    let path_str = path.to_string_lossy().into_owned();
    let existing: Option<(i64, i64, String)> = tx
        .query_row(
            "SELECT rowid, content_hash, path FROM notes WHERE note_id = ?1",
            [note_id.as_str()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;

    let existing_blocks: Vec<(i64, i64, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT block_id, ord, content_hash FROM blocks WHERE note_id = ?1 ORDER BY ord ASC",
        )?;
        let rows = stmt.query_map([note_id.as_str()], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        out
    };

    if let Some((_, hash, old_path)) = &existing
        && *hash == content_hash as i64
        && *old_path == path_str
        && !existing_blocks.is_empty()
    {
        return Ok(IndexUpdateResult::Unchanged);
    }

    let body = parsed
        .blocks
        .iter()
        .map(|b| b.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");

    if let Some((rowid, _, _)) = existing {
        tx.execute(
            "UPDATE notes SET path = ?2, title = ?3, updated_at = ?4, content_hash = ?5
             WHERE note_id = ?1",
            rusqlite::params![
                note_id.as_str(),
                path_str,
                parsed.frontmatter.title,
                format_rfc3339(&parsed.frontmatter.updated),
                content_hash as i64,
            ],
        )?;
        if caps.fts5 {
            tx.execute("DELETE FROM notes_fts WHERE rowid = ?1", [rowid])?;
            tx.execute(
                "INSERT INTO notes_fts (rowid, title, body) VALUES (?1, ?2, ?3)",
                rusqlite::params![rowid, parsed.frontmatter.title, body],
            )?;
        } else {
            tx.execute(
                "DELETE FROM notes_fts WHERE note_id = ?1",
                [note_id.as_str()],
            )?;
            tx.execute(
                "INSERT INTO notes_fts (note_id, title, body) VALUES (?1, ?2, ?3)",
                rusqlite::params![note_id.as_str(), parsed.frontmatter.title, body],
            )?;
        }
    } else {
        tx.execute(
            "INSERT INTO notes (note_id, path, title, updated_at, content_hash)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![
                note_id.as_str(),
                path_str,
                parsed.frontmatter.title,
                format_rfc3339(&parsed.frontmatter.updated),
                content_hash as i64,
            ],
        )?;
        let rowid = tx.last_insert_rowid();
        if caps.fts5 {
            tx.execute(
                "INSERT INTO notes_fts (rowid, title, body) VALUES (?1, ?2, ?3)",
                rusqlite::params![rowid, parsed.frontmatter.title, body],
            )?;
        } else {
            tx.execute(
                "INSERT INTO notes_fts (note_id, title, body) VALUES (?1, ?2, ?3)",
                rusqlite::params![note_id.as_str(), parsed.frontmatter.title, body],
            )?;
        }
    }

    let old_map: HashMap<i64, (i64, i64)> = existing_blocks
        .iter()
        .map(|(id, ord, hash)| (*id, (*ord, *hash)))
        .collect();
    let mut seen = HashSet::with_capacity(parsed.blocks.len());
    {
        let mut block_stmt = tx.prepare(
            "INSERT INTO blocks (block_id, note_id, ord, kind, text, content_hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(block_id) DO UPDATE SET
                note_id = excluded.note_id,
                ord = excluded.ord,
                kind = excluded.kind,
                text = excluded.text,
                content_hash = excluded.content_hash",
        )?;
        // 维护不变量：blocks 中的每个 BlockId 都在 block_ids 中。运行期 SplitBlock
        // 等只存在于内存分配器的 ID，在保存/回放写入索引时必须补登记。
        let mut id_stmt = tx.prepare(
            "INSERT OR IGNORE INTO block_ids (block_id, note_id, ord, content_hash)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (ord, block) in parsed.blocks.iter().enumerate() {
            if block.id.0 == 0 {
                return Err(IndexError::InvalidBlockId {
                    note_id: note_id.as_str().to_owned(),
                    ord,
                });
            }
            let block_id = block.id.0 as i64;
            seen.insert(block_id);
            let block_hash = karst_core::content_hash(block) as i64;
            if old_map.get(&block_id) == Some(&(ord as i64, block_hash)) {
                continue;
            }
            let kind_json =
                serde_json::to_string(&block.kind).map_err(|source| IndexError::Json {
                    context: "序列化 BlockKind".to_owned(),
                    source,
                })?;
            block_stmt.execute(rusqlite::params![
                block_id,
                note_id.as_str(),
                ord as i64,
                kind_json,
                block.text,
                block_hash,
            ])?;
            id_stmt.execute(rusqlite::params![
                block_id,
                note_id.as_str(),
                ord as i64,
                block_hash,
            ])?;
        }
    }

    // 只删除不再存在的块，避免整篇删除/重插。
    let mut delete_stmt = tx.prepare("DELETE FROM blocks WHERE block_id = ?1")?;
    for (block_id, _, _) in &existing_blocks {
        if !seen.contains(block_id) {
            delete_stmt.execute([block_id])?;
        }
    }

    Ok(if existing.is_some() {
        IndexUpdateResult::Updated
    } else {
        IndexUpdateResult::Added
    })
}

fn remove_inner(
    tx: &Transaction<'_>,
    note_id: &NoteId,
    caps: crate::schema::Capabilities,
) -> Result<(), IndexError> {
    let rowid: Option<i64> = tx
        .query_row(
            "SELECT rowid FROM notes WHERE note_id = ?1",
            [note_id.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    if caps.fts5 {
        if let Some(rowid) = rowid {
            tx.execute("DELETE FROM notes_fts WHERE rowid = ?1", [rowid])?;
        }
    } else {
        tx.execute(
            "DELETE FROM notes_fts WHERE note_id = ?1",
            [note_id.as_str()],
        )?;
    }
    tx.execute("DELETE FROM blocks WHERE note_id = ?1", [note_id.as_str()])?;
    tx.execute("DELETE FROM notes WHERE note_id = ?1", [note_id.as_str()])?;
    Ok(())
}

#[cfg(test)]
#[path = "indexer_tests.rs"]
mod tests;
