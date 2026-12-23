//! 已有索引与磁盘对账。

use std::collections::HashSet;

use karst_core::{NoteId, ParsedNote};
use karst_index::{IndexDb, IndexUpdateResult};
use karst_vault::Vault;

use super::index::index_err;
use crate::backend::restore_blocks_with_index;
use crate::error::AppError;

/// 启动对账报告。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    pub removed: usize,
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
}

/// 已有索引启动时与磁盘对账：删除幽灵、补齐缺失、更新 hash/路径变化的笔记。
///
/// 幽灵检测以 NoteId 为准而不是以 path 为准：文件被重命名后旧 path 会从磁盘消失，
/// 但其 NoteId 仍存在于新路径下，不能被当成幽灵删掉（否则会丢失稳定 BlockId）。
pub fn reconcile_index_with_disk(
    vault: &Vault,
    index: &mut IndexDb,
) -> Result<ReconcileReport, AppError> {
    let disk_notes = vault.list_notes()?;
    let disk_ids: HashSet<NoteId> = disk_notes.iter().map(|note| note.id.clone()).collect();
    let mut report = ReconcileReport::default();

    // 1) 删幽灵：索引里存在、但磁盘上已经不存在同一 NoteId 的笔记。
    let indexed_paths = index.all_note_paths().map_err(index_err)?;
    for path in indexed_paths {
        let Some(note_id) = index.note_id_by_path(&path).map_err(index_err)? else {
            continue;
        };
        if !disk_ids.contains(&note_id) {
            index.remove_note(&note_id).map_err(index_err)?;
            report.removed += 1;
        }
    }

    // 2) 补缺/更新：磁盘上的每篇笔记按 hash 与路径 upsert；路径变化由 upsert 内部迁移。
    for summary in &disk_notes {
        let Ok((frontmatter, raw_blocks, content_hash)) = vault.read_note_with_hash(&summary.path)
        else {
            continue;
        };
        let old_blocks = index.note_old_blocks(&frontmatter.id).map_err(index_err)?;
        let blocks = restore_blocks_with_index(index, &frontmatter.id, &old_blocks, &raw_blocks)
            .map_err(index_err)?;
        let parsed = ParsedNote {
            frontmatter,
            blocks,
        };
        let result = index
            .upsert_from_parsed(&summary.id, &summary.path, &parsed, content_hash)
            .map_err(index_err)?;
        match result {
            IndexUpdateResult::Added => report.added += 1,
            IndexUpdateResult::Updated => report.updated += 1,
            IndexUpdateResult::Unchanged => report.unchanged += 1,
            IndexUpdateResult::Removed => {}
        }
    }

    Ok(report)
}
