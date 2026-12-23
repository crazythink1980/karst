//! journal 回放与 `.state`/索引收尾。

use std::fs;

use karst_core::{Block, BlockId, Document, ParsedNote, fnv1a64, match_block_ids};
use karst_editor::{BlockIdAllocator, DocHandler};
use karst_index::IndexDb;
use karst_vault::{JournalState, Vault};

use super::index::{index_err, update_index_from_md, valid_block_ids};
use crate::error::AppError;

/// 回放所有非空 journal。单篇失败只告警并继续其它笔记；Vault IO 错误上抛。
///
/// 注意：调用前应已执行 [`rebuild_index_if_empty`]，使索引中的旧块 ID 可用。
/// 回放成功后按「写 md → 写 .state（含 journal 指纹与 block_ids）→ 清 journal」更新，
/// 并刷新索引。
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
