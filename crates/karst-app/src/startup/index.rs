//! 空索引全量重建与单篇索引刷新。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use karst_core::{Block, BlockId, Frontmatter, NoteId, ParsedNote, match_block_ids};
use karst_editor::BlockIdAllocator;
use karst_index::IndexDb;
use karst_vault::{JournalState, Vault};

use crate::error::AppError;

pub(super) fn index_err(e: impl std::fmt::Display) -> AppError {
    AppError::Index(e.to_string())
}

/// 判断 `.state.block_ids` 是否可以按位置恢复：非空值、无重复。
pub(super) fn valid_block_ids(ids: &[u64]) -> bool {
    if ids.contains(&0) {
        return false;
    }
    let unique: HashSet<u64> = ids.iter().copied().collect();
    unique.len() == ids.len()
}

/// 用当前 md 刷新单篇笔记的索引；优先按 `.state.block_ids` / 索引旧块恢复 ID。
pub(super) fn update_index_from_md(
    vault: &Vault,
    index: &mut IndexDb,
    note_id: &NoteId,
    path: &Path,
    md_hash: u64,
    state: Option<&JournalState>,
) -> Result<(), AppError> {
    let (frontmatter, raw_blocks) = vault.read_note(path)?;
    let old_blocks = index.note_old_blocks(note_id).map_err(index_err)?;
    let mut start = index.next_block_id().map_err(index_err)?;
    if let Some(state) = state {
        start = start
            .max(
                state
                    .block_ids
                    .iter()
                    .copied()
                    .max()
                    .unwrap_or(0)
                    .saturating_add(1),
            )
            .max(state.next_block_id.unwrap_or(1));
    }
    if let Some(max_old) = old_blocks.iter().map(|block| block.id.0).max() {
        start = start.max(max_old.saturating_add(1));
    }
    let state_mapping_valid = state.is_some_and(|state| {
        state.saved_md_hash == md_hash
            && state.block_ids.len() == raw_blocks.len()
            && valid_block_ids(&state.block_ids)
    });
    let mut alloc = BlockIdAllocator::new(start);
    let blocks = if state_mapping_valid {
        let ids = &state.expect("state_mapping_valid 保证存在").block_ids;
        raw_blocks
            .iter()
            .zip(ids)
            .map(|(block, id)| Block {
                id: BlockId(*id),
                kind: block.kind.clone(),
                text: block.text.clone(),
            })
            .collect()
    } else if !old_blocks.is_empty() {
        match_block_ids(&old_blocks, &raw_blocks, &mut || alloc.alloc())
    } else {
        match_block_ids(&[], &raw_blocks, &mut || alloc.alloc())
    };
    let parsed = ParsedNote {
        frontmatter,
        blocks,
    };
    index
        .upsert_from_parsed(note_id, path, &parsed, md_hash)
        .map_err(index_err)?;
    Ok(())
}

struct RebuildCandidate {
    frontmatter: Frontmatter,
    path: PathBuf,
    raw_blocks: Vec<Block>,
    content_hash: u64,
    restored_ids: Option<Vec<u64>>,
}

/// 索引为空时从 `notes/*.md` 全量重建。
///
/// 若 `.state` 的 `saved_md_hash` 与当前 md 一致且块数相同，则按 md 顺序恢复
/// `.state.block_ids`；否则分配新的 ID（索引可丢弃重建，但有待回放 journal 时
/// ID 映射丢失会让回放失败并保留 journal，由 [`replay_journals`] 明确告警）。
pub fn rebuild_index_if_empty(vault: &Vault, index: &mut IndexDb) -> Result<(), AppError> {
    if !index.is_empty().map_err(index_err)? {
        return Ok(());
    }
    let notes = vault.list_notes()?;
    let mut candidates = Vec::new();
    let mut max_state_id = 0u64;
    let mut max_state_next = 0u64;

    for summary in &notes {
        let Ok((frontmatter, raw_blocks, content_hash)) = vault.read_note_with_hash(&summary.path)
        else {
            eprintln!(
                "karst-app: 读取笔记失败，跳过索引重建（{}）",
                summary.path.display()
            );
            continue;
        };
        let state = vault.journal_state_read(&frontmatter.id).ok().flatten();
        let mut restored_ids = None;
        if let Some(state) = &state {
            max_state_id = max_state_id.max(state.block_ids.iter().copied().max().unwrap_or(0));
            if let Some(next) = state.next_block_id {
                max_state_next = max_state_next.max(next);
            }
            if state.saved_md_hash == content_hash
                && state.block_ids.len() == raw_blocks.len()
                && valid_block_ids(&state.block_ids)
            {
                restored_ids = Some(state.block_ids.clone());
            }
        }
        candidates.push(RebuildCandidate {
            frontmatter,
            path: summary.path.clone(),
            raw_blocks,
            content_hash,
            restored_ids,
        });
    }

    let mut next = index.next_block_id().map_err(index_err)?;
    next = next
        .max(max_state_id.saturating_add(1))
        .max(max_state_next.max(1));
    let mut used = HashSet::new();
    let mut items = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let mut ids = Vec::with_capacity(candidate.raw_blocks.len());
        if let Some(restored) = candidate.restored_ids
            && restored.len() == candidate.raw_blocks.len()
            && restored.iter().all(|id| !used.contains(id))
        {
            for id in restored {
                used.insert(id);
                ids.push(id);
            }
        } else {
            for _ in 0..candidate.raw_blocks.len() {
                while used.contains(&next) {
                    next = next.saturating_add(1);
                }
                used.insert(next);
                ids.push(next);
                next = next.saturating_add(1);
            }
        }
        let blocks = candidate
            .raw_blocks
            .into_iter()
            .zip(ids)
            .map(|(block, id)| Block {
                id: BlockId(id),
                kind: block.kind,
                text: block.text,
            })
            .collect();
        let note_id = candidate.frontmatter.id.clone();
        items.push((
            note_id,
            candidate.path,
            ParsedNote {
                frontmatter: candidate.frontmatter,
                blocks,
            },
            candidate.content_hash,
        ));
    }

    let report = index.rebuild_from_parsed(items).map_err(index_err)?;
    eprintln!(
        "karst-app: 索引重建完成，{}/{} 条笔记",
        report.indexed, report.total
    );
    Ok(())
}
