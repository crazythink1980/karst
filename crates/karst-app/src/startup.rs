//! 启动时索引重建与 journal 回放（M2，DESIGN.md §10.3 / §11.2）。
//!
//! 顺序约定：先打开索引；若索引为空则用 `.state.block_ids` 恢复能信任的 ID 后重建；
//! 再回放 journal（优先使用索引旧块 ID），回放成功后更新 `.state` 与索引。
//!
//! 回放失败的笔记保留 journal、本次跳过并告警（不静默写错位数据）；同一坏 journal 会在
//! 下次启动再次尝试并同样失败，直到用户手动处理。回放产生的 BlockId 与 session 中旧
//! BlockId 可能不同，session 光标因此可能失效（`EditorView::set_cursor` 会回退首块）。

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use karst_core::{
    Block, BlockId, Document, Frontmatter, NoteId, ParsedNote, fnv1a64, match_block_ids,
};
use karst_editor::{BlockIdAllocator, DocHandler};
use karst_index::{IndexDb, IndexUpdateResult};
use karst_vault::{JournalState, Vault};

use crate::error::AppError;

fn index_err(e: impl std::fmt::Display) -> AppError {
    AppError::Index(e.to_string())
}

/// 判断 `.state.block_ids` 是否可以按位置恢复：非空值、无重复。
fn valid_block_ids(ids: &[u64]) -> bool {
    if ids.contains(&0) {
        return false;
    }
    let unique: HashSet<u64> = ids.iter().copied().collect();
    unique.len() == ids.len()
}

/// 启动对账报告。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    pub removed: usize,
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
}

/// 用当前 md 刷新单篇笔记的索引；优先按 `.state.block_ids` / 索引旧块恢复 ID。
fn update_index_from_md(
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
        let blocks =
            crate::app::restore_blocks_with_index(index, &frontmatter.id, &old_blocks, &raw_blocks)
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

/// 按索引现状选择全量重建或增量对账（空索引重建，非空索引对账）。
pub fn prepare_index(vault: &Vault, index: &mut IndexDb) -> Result<(), AppError> {
    if index.is_empty().map_err(index_err)? {
        rebuild_index_if_empty(vault, index)
    } else {
        let report = reconcile_index_with_disk(vault, index)?;
        eprintln!(
            "karst-app: 索引对账完成，新增 {}、更新 {}、未变 {}、移除 {}",
            report.added, report.updated, report.unchanged, report.removed
        );
        Ok(())
    }
}

/// 回放所有非空 journal。单篇失败只告警并继续其它笔记；Vault IO 错误上抛。
///
/// 注意：调用前应已执行 [`rebuild_index_if_empty`]，使索引中的旧块 ID 可用。
/// 回放成功后按「写 md → 写 .state（含 journal 指纹与 block_ids）→ 清 journal」更新，
/// 并刷新索引。
pub fn replay_journals(vault: &Vault, index: &mut IndexDb) -> Result<(), AppError> {
    // 没有 journal 文件时直接返回，避免无意义的全库列表扫描。
    let has_journals = fs::read_dir(vault.journal_dir())
        .map(|rd| {
            rd.filter_map(|entry| entry.ok())
                .any(|entry| entry.path().extension().and_then(|ext| ext.to_str()) == Some("log"))
        })
        .unwrap_or(false);
    if !has_journals {
        return Ok(());
    }
    let notes = vault.list_notes()?;
    for summary in &notes {
        let entries = vault.journal_read(&summary.id)?;
        if entries.is_empty() {
            continue;
        }
        let md_bytes = match fs::read(&summary.path) {
            Ok(bytes) => bytes,
            Err(e) => {
                eprintln!(
                    "karst-app: 读取笔记失败，跳过 journal 回放（{}）：{e}",
                    summary.path.display()
                );
                continue;
            }
        };
        let md_hash = fnv1a64(&md_bytes);
        let journal_hash = vault.journal_fingerprint(&summary.id)?;
        let state = vault.journal_state_read(&summary.id).ok().flatten();
        let last_journal_seq = entries.iter().map(|entry| entry.seq).max().unwrap_or(0);

        // 只有 md 一致、seq 已被 .state 覆盖且 journal 内容指纹也一致，才说明
        // journal 已纳入 md（保存后、清 journal 前崩溃）。seq 单调递增，避免
        // 「同样的 journal 内容在新的编辑中再次出现」被误判为已落盘。
        if journal_hash.is_some()
            && state.as_ref().is_some_and(|state| {
                state.saved_md_hash == md_hash
                    && state.saved_journal_seq >= last_journal_seq
                    && state.saved_journal_hash == journal_hash
            })
        {
            vault.journal_clear(&summary.id)?;
            if let Err(e) = update_index_from_md(
                vault,
                index,
                &summary.id,
                &summary.path,
                md_hash,
                state.as_ref(),
            ) {
                eprintln!(
                    "karst-app: 清空已落盘 journal 后刷新索引失败（note {}）：{e}",
                    summary.id.as_str()
                );
            }
            eprintln!(
                "karst-app: journal 已落盘（.state 校验一致），清空 journal（note {}）",
                summary.id.as_str()
            );
            continue;
        }

        let (meta, raw_blocks) = match vault.read_note(&summary.path) {
            Ok(x) => x,
            Err(e) => {
                eprintln!(
                    "karst-app: 读取笔记失败，跳过 journal 回放（{}）：{e}",
                    summary.path.display()
                );
                continue;
            }
        };

        let old_blocks = index.note_old_blocks(&summary.id).map_err(index_err)?;
        let mut start = index.next_block_id().map_err(index_err)?;
        if let Some(state) = &state {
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
        let state_mapping_valid = state.as_ref().is_some_and(|state| {
            state.saved_md_hash == md_hash
                && state.block_ids.len() == raw_blocks.len()
                && valid_block_ids(&state.block_ids)
        });
        let mut alloc = BlockIdAllocator::new(start);
        let blocks = if !old_blocks.is_empty() {
            // 索引有旧块：按内容匹配恢复 ID，与运行时一致。
            match_block_ids(&old_blocks, &raw_blocks, &mut || alloc.alloc())
        } else if state_mapping_valid {
            // 索引被删/为空：md 哈希与 .state 一致时，.state.block_ids 就是 md 顺序映射。
            let ids = &state
                .as_ref()
                .expect("state_mapping_valid 保证存在")
                .block_ids;
            raw_blocks
                .iter()
                .zip(ids)
                .map(|(block, id)| Block {
                    id: BlockId(*id),
                    kind: block.kind.clone(),
                    text: block.text.clone(),
                })
                .collect()
        } else {
            if !old_blocks.is_empty() {
                unreachable!("old_blocks 非空已走上面的分支");
            }
            eprintln!(
                "karst-app: 无法从索引或 .state 恢复 BlockId 映射（note {}），按新 ID 回放；若命令引用旧 ID 将失败并保留 journal",
                summary.id.as_str()
            );
            match_block_ids(&[], &raw_blocks, &mut || alloc.alloc())
        };
        let doc = Document { meta, blocks };
        let mut handler = DocHandler::new(doc, alloc);

        let mut failed = false;
        for entry in &entries {
            if let Err(e) = handler.apply_batch(entry.cmds.clone()) {
                eprintln!(
                    "karst-app: journal 回放失败（note {}，seq {}）：{e}；保留 journal",
                    summary.id.as_str(),
                    entry.seq
                );
                failed = true;
                break;
            }
            // 对齐 BlockId 分配器：使后续 SplitBlock 得到与运行时相同的 ID
            // （旧 journal 无该字段时不调整，按回放自身顺序分配）
            if let Some(next) = entry.next_block_id {
                handler.sync_block_id_allocator(next);
            }
        }
        if failed {
            // 保留 journal，不写盘；本次跳过这一篇
            continue;
        }
        let document = handler.document();
        let next_block_id = handler.next_block_id();
        let document = document.clone();
        let journal_hash = vault.journal_fingerprint(&summary.id)?;
        let hash = vault.write_note(&summary.path, &document.meta, &document.blocks)?;
        let new_state = JournalState {
            saved_md_hash: hash,
            saved_journal_seq: last_journal_seq,
            saved_journal_hash: journal_hash,
            block_ids: document.blocks.iter().map(|block| block.id.0).collect(),
            next_block_id: Some(next_block_id),
        };
        vault.journal_state_write(&summary.id, &new_state)?;
        vault.journal_clear(&summary.id)?;
        let parsed = ParsedNote {
            frontmatter: document.meta.clone(),
            blocks: document.blocks.clone(),
        };
        if let Err(e) = index.upsert_from_parsed(&summary.id, &summary.path, &parsed, hash) {
            eprintln!(
                "karst-app: journal 已回放但索引更新失败（note {}）：{e}",
                summary.id.as_str()
            );
        }
        eprintln!(
            "karst-app: 已回放 {} 条 journal（note {}）",
            entries.len(),
            summary.id.as_str()
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "startup_tests.rs"]
mod tests;
