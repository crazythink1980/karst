use super::*;
use std::fs;

use crate::test_support::TempDir;
use karst_core::{
    Block, BlockId, BlockKind, Command, Cursor, Frontmatter, NoteId, ParsedNote, fnv1a64,
};
use karst_vault::{JournalState, Vault};

fn note_id(hex: &str) -> NoteId {
    NoteId::parse(hex).unwrap()
}

fn meta(id: &str, title: &str) -> Frontmatter {
    Frontmatter {
        id: note_id(id),
        title: title.to_owned(),
        created: karst_core::parse_rfc3339_utc("2026-12-19T14:00:00Z").unwrap(),
        updated: karst_core::parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap(),
        tags: Vec::new(),
        source_url: None,
        extra: Default::default(),
    }
}

fn para(id: u64, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind: BlockKind::Paragraph,
        text: text.to_owned(),
    }
}

fn insert(block: u64, offset: usize, text: &str) -> Command {
    Command::InsertText {
        at: Cursor {
            block: BlockId(block),
            offset,
        },
        text: text.to_owned(),
    }
}

fn setup() -> (TempDir, Vault, IndexDb) {
    let tmp = TempDir::new("startup");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    let index = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    (tmp, vault, index)
}

fn texts(vault: &Vault, path: &std::path::Path) -> Vec<String> {
    let (_, blocks) = vault.read_note(path).unwrap();
    blocks.into_iter().map(|b| b.text).collect()
}

#[test]
fn no_journals_is_noop() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    vault.write_note(&path, &fm, &[para(1, "ab")]).unwrap();
    replay_journals(&vault, &mut index).unwrap();
    assert_eq!(texts(&vault, &path), vec!["ab".to_owned()]);
}

#[test]
fn single_journal_entry_is_applied_and_cleared() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    vault.write_note(&path, &fm, &[para(1, "ab")]).unwrap();
    vault.journal_append(&fm.id, &[insert(1, 2, "c")]).unwrap();

    replay_journals(&vault, &mut index).unwrap();
    assert_eq!(texts(&vault, &path), vec!["abc".to_owned()]);
    assert!(vault.journal_read(&fm.id).unwrap().is_empty());
    assert!(!vault.journal_path(&fm.id).exists());
}

#[test]
fn multiple_journal_entries_applied_in_order() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    vault.write_note(&path, &fm, &[para(1, "ab")]).unwrap();
    vault
        .journal_append(
            &fm.id,
            &[
                insert(1, 2, "c"),
                insert(1, 3, "d"), // 同一批次内顺序应用：先 "abc" 再 "abcd"
            ],
        )
        .unwrap();
    vault.journal_append(&fm.id, &[insert(1, 4, "e")]).unwrap();

    replay_journals(&vault, &mut index).unwrap();
    assert_eq!(texts(&vault, &path), vec!["abcde".to_owned()]);
    assert!(vault.journal_read(&fm.id).unwrap().is_empty());
}

#[test]
fn replay_failure_keeps_journal_and_continues_other_notes() {
    let (_tmp, vault, mut index) = setup();
    let bad = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "bad");
    let good = meta("11111111111111111111111111111111", "good");
    let bad_path = vault.note_path(&bad.id);
    let good_path = vault.note_path(&good.id);
    vault.write_note(&bad_path, &bad, &[para(1, "x")]).unwrap();
    vault
        .write_note(&good_path, &good, &[para(1, "y")])
        .unwrap();

    // 坏批次：引用不存在的块 999 → apply_batch Err
    vault
        .journal_append(&bad.id, &[insert(999, 0, "boom")])
        .unwrap();
    vault
        .journal_append(&good.id, &[insert(1, 1, "z")])
        .unwrap();

    replay_journals(&vault, &mut index).unwrap();

    // 坏笔记：not written、journal 保留
    assert_eq!(texts(&vault, &bad_path), vec!["x".to_owned()]);
    assert_eq!(vault.journal_read(&bad.id).unwrap().len(), 1);
    // 好笔记：照常回放并清空
    assert_eq!(texts(&vault, &good_path), vec!["yz".to_owned()]);
    assert!(vault.journal_read(&good.id).unwrap().is_empty());
}

#[test]
fn replay_split_block_journal_assigns_reproducible_ids() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    // 初始 1 块：id=1，文本 "ab"；分配器在加载后指向 2
    vault.write_note(&path, &fm, &[para(1, "ab")]).unwrap();
    // journal：[SplitBlock at (1,1), InsertText at (2,0) "X"]
    // 回放时 SplitBlock 申请 id=2，后续命令对 block 2 的引用应有效
    vault
        .journal_append(
            &fm.id,
            &[
                Command::SplitBlock {
                    at: Cursor {
                        block: BlockId(1),
                        offset: 1,
                    },
                },
                insert(2, 0, "X"),
            ],
        )
        .unwrap();

    replay_journals(&vault, &mut index).unwrap();
    assert_eq!(texts(&vault, &path), vec!["a".to_owned(), "Xb".to_owned()]);
    assert!(vault.journal_read(&fm.id).unwrap().is_empty());
}

#[test]
fn corrupt_trailing_journal_line_is_dropped_and_valid_prefix_replayed() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    vault.write_note(&path, &fm, &[para(1, "a")]).unwrap();
    vault.journal_append(&fm.id, &[insert(1, 1, "b")]).unwrap();
    // 往 journal 末尾追加半行损坏数据（无换行）
    let jp = vault.journal_path(&fm.id);
    let mut raw = std::fs::read_to_string(&jp).unwrap();
    raw.push_str("{\"seq\":99,\"cmds\":[");
    std::fs::write(&jp, raw).unwrap();

    replay_journals(&vault, &mut index).unwrap();
    assert_eq!(texts(&vault, &path), vec!["ab".to_owned()]);
    assert!(vault.journal_read(&fm.id).unwrap().is_empty());
}

#[test]
fn replay_uses_recorded_allocator_hint_so_undo_then_split_ids_match() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    // 已保存的 md：单块 "ab"（回放/加载后 block id = 1，分配器从 2 开始）
    vault.write_note(&path, &fm, &[para(1, "ab")]).unwrap();

    // 运行时序列（每行带应用后的分配器下一值）：
    // 1) SplitBlock at (1,1)：分配 id=2 → next=3
    // 2) undo（DeleteBlock id=2）：分配器回退到 2 → next=2
    // 3) 再 SplitBlock at (1,1)：重新分配 id=2 → next=3
    // 4) InsertText at (2,0) "X"：引用重新分配到的 id=2（没有 hint 时这一步会找不到块）
    vault
        .journal_append_with_next(
            &fm.id,
            &[Command::SplitBlock {
                at: Cursor {
                    block: BlockId(1),
                    offset: 1,
                },
            }],
            Some(3),
        )
        .unwrap();
    vault
        .journal_append_with_next(
            &fm.id,
            &[
                insert(1, 1, "b"), // undo 批次 = inverse：先把 "b" 插回块 1…
                Command::DeleteBlock { block: BlockId(2) }, // …再删掉分出的块 2
            ],
            Some(2),
        )
        .unwrap();
    vault
        .journal_append_with_next(
            &fm.id,
            &[Command::SplitBlock {
                at: Cursor {
                    block: BlockId(1),
                    offset: 1,
                },
            }],
            Some(3),
        )
        .unwrap();
    vault
        .journal_append_with_next(&fm.id, &[insert(2, 0, "X")], Some(3))
        .unwrap();

    replay_journals(&vault, &mut index).unwrap();
    assert_eq!(texts(&vault, &path), vec!["a".to_owned(), "Xb".to_owned()]);
    assert!(vault.journal_read(&fm.id).unwrap().is_empty());
}

#[test]
fn state_matching_md_and_journal_clears_journal_without_replay() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    // 模拟「保存已写入 md，但清 journal 前崩溃」：md 已包含 DUP，journal 里仍有 DUP。
    vault
        .write_note(&path, &fm, &[para(1, "savedDUP")])
        .unwrap();
    vault
        .journal_append_with_next(&fm.id, &[insert(1, 5, "DUP")], Some(2))
        .unwrap();
    let md_hash = fnv1a64(&fs::read(&path).unwrap());
    let journal_hash = vault.journal_fingerprint(&fm.id).unwrap();
    vault
        .journal_state_write(
            &fm.id,
            &JournalState {
                saved_md_hash: md_hash,
                saved_journal_seq: 1,
                saved_journal_hash: journal_hash,
                block_ids: vec![1],
                next_block_id: Some(2),
            },
        )
        .unwrap();

    replay_journals(&vault, &mut index).unwrap();

    assert_eq!(texts(&vault, &path), vec!["savedDUP".to_owned()]);
    assert!(vault.journal_read(&fm.id).unwrap().is_empty());
}

#[test]
fn unsaved_edits_after_save_are_replayed_even_though_state_md_hash_matches() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    // 上次保存的 md = "saved"；随后正常编辑产生 journal，但 md/state 仍是上次保存。
    vault.write_note(&path, &fm, &[para(1, "saved")]).unwrap();
    let md_hash = fnv1a64(&fs::read(&path).unwrap());
    vault
        .journal_state_write(
            &fm.id,
            &JournalState {
                saved_md_hash: md_hash,
                saved_journal_seq: 0,
                saved_journal_hash: None,
                block_ids: vec![1],
                next_block_id: Some(2),
            },
        )
        .unwrap();
    vault
        .journal_append_with_next(&fm.id, &[insert(1, 5, "DUP")], Some(2))
        .unwrap();
    let journal_hash = vault.journal_fingerprint(&fm.id).unwrap();

    replay_journals(&vault, &mut index).unwrap();

    assert_eq!(texts(&vault, &path), vec!["savedDUP".to_owned()]);
    assert!(vault.journal_read(&fm.id).unwrap().is_empty());
    let state = vault.journal_state_read(&fm.id).unwrap().unwrap();
    assert_eq!(state.saved_md_hash, fnv1a64(&fs::read(&path).unwrap()));
    assert_eq!(state.saved_journal_hash, journal_hash);
    assert_eq!(state.block_ids, vec![1]);
}

#[test]
fn identical_journal_command_after_save_is_replayed_not_skipped() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    // 上一次保存已包含一次在 offset0 插入 "x"（md 为 "xx"）。
    vault.write_note(&path, &fm, &[para(1, "xx")]).unwrap();
    let md_hash = fnv1a64(&fs::read(&path).unwrap());
    vault
        .journal_append_with_next(&fm.id, &[insert(1, 0, "x")], Some(2))
        .unwrap();
    let old_journal_hash = vault.journal_fingerprint(&fm.id).unwrap();
    vault
        .journal_state_write(
            &fm.id,
            &JournalState {
                saved_md_hash: md_hash,
                saved_journal_seq: 1,
                saved_journal_hash: old_journal_hash,
                block_ids: vec![1],
                next_block_id: Some(2),
            },
        )
        .unwrap();
    vault.journal_clear(&fm.id).unwrap();

    // 新编辑输入完全相同的命令；seq 必须递增，不能仅按 journal 内容指纹判为已落盘。
    vault
        .journal_append_with_next(&fm.id, &[insert(1, 0, "x")], Some(2))
        .unwrap();
    assert_eq!(vault.journal_read(&fm.id).unwrap()[0].seq, 2);

    replay_journals(&vault, &mut index).unwrap();

    assert_eq!(texts(&vault, &path), vec!["xxx".to_owned()]);
    assert!(vault.journal_read(&fm.id).unwrap().is_empty());
}

#[test]
fn replay_uses_index_block_ids_when_runtime_id_is_not_one() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    vault.write_note(&path, &fm, &[para(1, "base")]).unwrap();
    let parsed = ParsedNote {
        frontmatter: fm.clone(),
        blocks: vec![para(7, "base")],
    };
    index
        .upsert_from_parsed(&fm.id, &path, &parsed, 100)
        .unwrap();
    assert_eq!(index.next_block_id().unwrap(), 8);
    vault
        .journal_append_with_next(&fm.id, &[insert(7, 4, "X")], Some(8))
        .unwrap();

    replay_journals(&vault, &mut index).unwrap();

    assert_eq!(texts(&vault, &path), vec!["baseX".to_owned()]);
    assert!(vault.journal_read(&fm.id).unwrap().is_empty());
    let indexed = index.note_old_blocks(&fm.id).unwrap();
    assert_eq!(indexed[0].id, BlockId(7));
    assert_eq!(indexed[0].text, "baseX");
    assert!(index.next_block_id().unwrap() > 7);
}

#[test]
fn rebuild_and_replay_restore_ids_from_state_after_index_deleted() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    vault.write_note(&path, &fm, &[para(1, "base")]).unwrap();
    let md_hash = fnv1a64(&fs::read(&path).unwrap());
    vault
        .journal_state_write(
            &fm.id,
            &JournalState {
                saved_md_hash: md_hash,
                saved_journal_seq: 0,
                saved_journal_hash: None,
                block_ids: vec![5],
                next_block_id: Some(6),
            },
        )
        .unwrap();
    vault
        .journal_append_with_next(&fm.id, &[insert(5, 4, "X")], Some(7))
        .unwrap();

    // 模拟索引被删除后启动：索引为空，只能依赖 .state.block_ids。
    rebuild_index_if_empty(&vault, &mut index).unwrap();
    let rebuilt = index.note_old_blocks(&fm.id).unwrap();
    assert_eq!(rebuilt[0].id, BlockId(5));
    assert!(index.next_block_id().unwrap() > 5);

    replay_journals(&vault, &mut index).unwrap();
    assert_eq!(texts(&vault, &path), vec!["baseX".to_owned()]);
    assert!(vault.journal_read(&fm.id).unwrap().is_empty());
}

#[test]
fn missing_index_and_state_keeps_journal_when_ids_cannot_be_restored() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    vault.write_note(&path, &fm, &[para(1, "base")]).unwrap();
    vault
        .journal_append_with_next(&fm.id, &[insert(5, 0, "X")], Some(6))
        .unwrap();

    // 没有索引旧块，也没有 .state 映射：只能重新分配 ID1，回放旧 ID5 必须失败并保留 journal。
    rebuild_index_if_empty(&vault, &mut index).unwrap();
    replay_journals(&vault, &mut index).unwrap();

    assert_eq!(texts(&vault, &path), vec!["base".to_owned()]);
    assert_eq!(vault.journal_read(&fm.id).unwrap().len(), 1);
}

#[test]
fn deleted_index_with_state_replays_split_using_recorded_high_water() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    vault.write_note(&path, &fm, &[para(1, "ab")]).unwrap();
    let md_hash = fnv1a64(&fs::read(&path).unwrap());
    vault
        .journal_state_write(
            &fm.id,
            &JournalState {
                saved_md_hash: md_hash,
                saved_journal_seq: 0,
                saved_journal_hash: None,
                block_ids: vec![5],
                next_block_id: Some(6),
            },
        )
        .unwrap();
    vault
        .journal_append_with_next(
            &fm.id,
            &[Command::SplitBlock {
                at: Cursor {
                    block: BlockId(5),
                    offset: 1,
                },
            }],
            Some(7),
        )
        .unwrap();
    vault
        .journal_append_with_next(&fm.id, &[insert(6, 0, "X")], Some(7))
        .unwrap();

    rebuild_index_if_empty(&vault, &mut index).unwrap();
    replay_journals(&vault, &mut index).unwrap();

    assert_eq!(texts(&vault, &path), vec!["a".to_owned(), "Xb".to_owned()]);
    assert!(vault.journal_read(&fm.id).unwrap().is_empty());
}

#[test]
fn reconcile_adds_updates_removes_and_reports_counts() {
    let (_tmp, vault, mut index) = setup();
    let a = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "a");
    let b = meta("11111111111111111111111111111111", "b");
    let path_a = vault.note_path(&a.id);
    let path_b = vault.note_path(&b.id);
    vault.write_note(&path_a, &a, &[para(1, "a1")]).unwrap();
    vault.write_note(&path_b, &b, &[para(1, "b1")]).unwrap();

    let report = reconcile_index_with_disk(&vault, &mut index).unwrap();
    assert_eq!(report.added, 2);
    assert_eq!(
        (report.updated, report.removed, report.unchanged),
        (0, 0, 0)
    );

    let report = reconcile_index_with_disk(&vault, &mut index).unwrap();
    assert_eq!(report.unchanged, 2);
    assert_eq!((report.added, report.updated, report.removed), (0, 0, 0));

    vault.write_note(&path_a, &a, &[para(1, "a2")]).unwrap();
    let report = reconcile_index_with_disk(&vault, &mut index).unwrap();
    assert_eq!((report.updated, report.unchanged), (1, 1));

    fs::remove_file(&path_b).unwrap();
    let report = reconcile_index_with_disk(&vault, &mut index).unwrap();
    assert_eq!((report.removed, report.unchanged), (1, 1));
    assert_eq!(index.note_id_by_path(&path_b).unwrap(), None);

    fs::remove_file(&path_a).unwrap();
    let report = reconcile_index_with_disk(&vault, &mut index).unwrap();
    assert_eq!(report.removed, 1);
    assert!(index.is_empty().unwrap());
}

#[test]
fn reconcile_treats_renamed_path_as_move_not_ghost() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let old_path = vault.notes_dir().join("old-name.md");
    let new_path = vault.notes_dir().join("new-name.md");
    vault
        .write_note(&old_path, &fm, &[para(1, "base")])
        .unwrap();
    reconcile_index_with_disk(&vault, &mut index).unwrap();
    let ids_before: Vec<u64> = index
        .note_old_blocks(&fm.id)
        .unwrap()
        .iter()
        .map(|block| block.id.0)
        .collect();

    fs::rename(&old_path, &new_path).unwrap();
    let report = reconcile_index_with_disk(&vault, &mut index).unwrap();
    assert_eq!((report.removed, report.updated), (0, 1));
    assert_eq!(index.note_id_by_path(&old_path).unwrap(), None);
    assert_eq!(
        index.note_id_by_path(&new_path).unwrap(),
        Some(fm.id.clone())
    );
    assert_eq!(index.all_note_paths().unwrap(), vec![new_path]);
    let ids_after: Vec<u64> = index
        .note_old_blocks(&fm.id)
        .unwrap()
        .iter()
        .map(|block| block.id.0)
        .collect();
    assert_eq!(
        ids_before, ids_after,
        "重命名不应被当成幽灵删除而丢失稳定 BlockId"
    );
}

#[test]
fn prepare_index_rebuilds_empty_and_reconciles_nonempty() {
    let (_tmp, vault, mut index) = setup();
    let fm = meta("9f2c7a1b4e8d4f60a3c5b7d9e1f20304", "t");
    let path = vault.note_path(&fm.id);
    vault.write_note(&path, &fm, &[para(1, "base")]).unwrap();
    let md_hash = fnv1a64(&fs::read(&path).unwrap());
    vault
        .journal_state_write(
            &fm.id,
            &JournalState {
                saved_md_hash: md_hash,
                saved_journal_seq: 0,
                saved_journal_hash: None,
                block_ids: vec![5],
                next_block_id: Some(6),
            },
        )
        .unwrap();

    prepare_index(&vault, &mut index).unwrap();
    assert_eq!(index.note_old_blocks(&fm.id).unwrap()[0].id, BlockId(5));

    fs::remove_file(&path).unwrap();
    prepare_index(&vault, &mut index).unwrap();
    assert!(index.is_empty().unwrap(), "非空索引启动应对账移除幽灵");
}
