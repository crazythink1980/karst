//! FTS5 / LIKE 全文搜索（DESIGN.md §11.3、§11.4，M2 只做 FTS5）。

use std::collections::HashMap;

use karst_core::{NoteId, SearchHit};
use rusqlite::types::Value;

use crate::db::IndexDb;
use crate::error::IndexError;
use crate::schema::Capabilities;

/// 短查询（<3 字符）、FTS5 不可用、或 FTS5 可用但没有 trigram 时都走 LIKE。
pub(crate) fn should_use_like(caps: Capabilities, query: &str) -> bool {
    !caps.fts5 || !caps.trigram || query.chars().count() < 3
}

/// 双引号包裹 FTS5 查询，内部 `"` 转义为 `""`，避免 `*`/`-` 等被当作 FTS5 语法。
pub fn escape_fts_query(query: &str) -> String {
    format!("\"{}\"", query.replace('"', "\"\""))
}

/// LIKE 转义：先转义 `\`，再转义 `%`、`_`。
pub fn escape_like(query: &str) -> String {
    query
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

impl IndexDb {
    /// 搜索笔记：FTS5 优先；短查询（<3 chars）或 FTS5 不可用时走 LIKE。
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>, IndexError> {
        self.search_with_filter(query, limit, None)
    }

    /// 搜索笔记，可选按 note_id 白名单先过滤再取前 `limit` 条（用于 `@笔记本` / `#标签` 过滤）。
    pub fn search_with_filter(
        &self,
        query: &str,
        limit: usize,
        allowed_note_ids: Option<&[NoteId]>,
    ) -> Result<Vec<SearchHit>, IndexError> {
        if query.trim().is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let allowed: Option<Vec<String>> = match allowed_note_ids {
            Some(ids) => {
                if ids.is_empty() {
                    return Ok(Vec::new());
                }
                Some(ids.iter().map(|id| id.as_str().to_owned()).collect())
            }
            None => None,
        };

        let use_like = should_use_like(self.capabilities(), query);
        let rows: Vec<(String, String, String, f32)> = if use_like {
            let pattern = format!("%{}%", escape_like(query));
            let mut values: Vec<Value> = vec![Value::Text(pattern)];
            let mut sql = String::from(
                "SELECT note_id, path, title, 0.0 AS score
                   FROM notes
                  WHERE (title LIKE ?1 ESCAPE '\\'
                         OR note_id IN (
                              SELECT note_id FROM blocks WHERE text LIKE ?1 ESCAPE '\\'
                         ))",
            );
            if let Some(ids) = &allowed {
                sql.push_str(&format!(
                    " AND note_id IN ({})",
                    id_placeholders(ids.len(), 2)
                ));
                values.extend(ids.iter().cloned().map(Value::Text));
            }
            let limit_index = values.len() + 1;
            sql.push_str(&format!(" LIMIT ?{limit_index}"));
            values.push(Value::Integer(limit as i64));
            let mut stmt = self.conn.prepare(&sql)?;
            let mapped = stmt.query_map(rusqlite::params_from_iter(values.iter()), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, f64>(3)? as f32,
                ))
            })?;
            let mut out = Vec::new();
            for row in mapped {
                out.push(row?);
            }
            out
        } else {
            let fts_query = escape_fts_query(query);
            let mut values: Vec<Value> = vec![Value::Text(fts_query)];
            let mut sql = String::from(
                "SELECT notes.rowid, bm25(notes_fts) AS score, notes.note_id, notes.path, notes.title
                   FROM notes_fts
                   JOIN notes ON notes.rowid = notes_fts.rowid
                  WHERE notes_fts MATCH ?1",
            );
            if let Some(ids) = &allowed {
                sql.push_str(&format!(
                    " AND notes.note_id IN ({})",
                    id_placeholders(ids.len(), 2)
                ));
                values.extend(ids.iter().cloned().map(Value::Text));
            }
            let limit_index = values.len() + 1;
            sql.push_str(&format!(" ORDER BY score ASC LIMIT ?{limit_index}"));
            values.push(Value::Integer(limit as i64));
            let mut stmt = self.conn.prepare(&sql)?;
            let mapped = stmt.query_map(rusqlite::params_from_iter(values.iter()), |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, f64>(1)? as f32,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                ))
            })?;
            let mut out = Vec::new();
            for row in mapped {
                let (_rowid, score, note_id, path, title) = row?;
                out.push((note_id, path, title, score));
            }
            out
        };

        // 一次性取回所有命中笔记的 blocks 拼接正文，避免每个命中一次查询（N+1）。
        let note_ids: Vec<&str> = rows.iter().map(|(note_id, ..)| note_id.as_str()).collect();
        let bodies = self.note_bodies(&note_ids)?;
        let mut hits = Vec::with_capacity(rows.len());
        for (note_id, path, title, score) in rows {
            let note_id = NoteId::parse(&note_id).map_err(|_| {
                IndexError::Sqlite(rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(std::io::Error::other("index 中的 note_id 非法")),
                ))
            })?;
            let snippet = bodies
                .get(note_id.as_str())
                .map(|body| snippet_from_body(body, query))
                .unwrap_or_default();
            hits.push(SearchHit {
                note_id,
                path: std::path::PathBuf::from(path),
                title,
                snippet,
                score,
            });
        }
        Ok(hits)
    }

    /// 批量读取命中笔记的 blocks 并按 ord 拼接正文（单条 SQL）。
    fn note_bodies(&self, note_ids: &[&str]) -> Result<HashMap<String, String>, IndexError> {
        if note_ids.is_empty() {
            return Ok(HashMap::new());
        }
        let placeholders = vec!["?"; note_ids.len()].join(",");
        let sql = format!(
            "SELECT note_id, text FROM blocks WHERE note_id IN ({placeholders}) ORDER BY note_id ASC, ord ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(note_ids.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut bodies: HashMap<String, String> = HashMap::new();
        for row in rows {
            let (note_id, text) = row?;
            let body = bodies.entry(note_id).or_default();
            if !body.is_empty() {
                body.push(' ');
            }
            body.push_str(&text);
        }
        Ok(bodies)
    }
}

fn id_placeholders(count: usize, first_index: usize) -> String {
    (0..count)
        .map(|i| format!("?{}", first_index + i))
        .collect::<Vec<_>>()
        .join(",")
}

/// 从拼接正文中按字符截取命中片段（前后各约 50 字符）。
fn snippet_from_body(body: &str, query: &str) -> String {
    let chars: Vec<char> = body.chars().collect();
    let q: Vec<char> = query.chars().collect();
    let pos = if q.is_empty() || q.len() > chars.len() {
        None
    } else {
        chars.windows(q.len()).position(|w| w == q.as_slice())
    }
    .unwrap_or(0);
    let start = pos.saturating_sub(50);
    let end = (pos + q.len() + 50).min(chars.len());
    chars[start..end].iter().collect()
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
