use super::*;
use crate::test_support::TempDir;
use karst_core::serde_json::json;
use karst_core::{Block, BlockId, BlockKind, Cursor};

fn id() -> NoteId {
    NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap()
}

fn insert_batch(text: &str) -> Vec<Command> {
    vec![Command::InsertText {
        at: Cursor {
            block: BlockId(7),
            offset: 0,
        },
        text: text.to_owned(),
    }]
}

fn vault() -> (TempDir, Vault) {
    let tmp = TempDir::new("journal");
    let vault = Vault::open(tmp.path().join("vault")).unwrap();
    (tmp, vault)
}

#[test]
fn journal_path_and_missing_file() {
    let (_tmp, v) = vault();
    let p = v.journal_path(&id());
    assert_eq!(
        p,
        v.journal_dir().join("9f2c7a1b4e8d4f60a3c5b7d9e1f20304.log")
    );
    assert!(v.journal_read(&id()).unwrap().is_empty());
}

#[test]
fn append_then_read_roundtrip_with_increasing_seq() {
    let (_tmp, v) = vault();
    v.journal_append(&id(), &insert_batch("a")).unwrap();
    v.journal_append(&id(), &insert_batch("b")).unwrap();
    v.journal_append(&id(), &insert_batch("c")).unwrap();

    let entries = v.journal_read(&id()).unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(
        entries.iter().map(|e| e.seq).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(entries[0].cmds, insert_batch("a"));
    assert_eq!(entries[1].cmds, insert_batch("b"));
    assert_eq!(entries[2].cmds, insert_batch("c"));
}

#[test]
fn complex_commands_roundtrip_through_json() {
    let (_tmp, v) = vault();
    let batch = vec![
        Command::InsertBlock {
            after: None,
            block: Block {
                id: BlockId(55),
                kind: BlockKind::CodeBlock {
                    lang: Some("rust".to_owned()),
                },
                text: "a\nb".to_owned(),
            },
        },
        Command::SetMeta {
            key: "aliases".to_owned(),
            value: json!(["a", 1, null]),
        },
        Command::SetBlockKind {
            block: BlockId(55),
            kind: BlockKind::ListItem {
                ordered: true,
                indent: 2,
                number: 1,
                checked: None,
            },
        },
        Command::MoveBlock {
            block: BlockId(55),
            to: 0,
        },
    ];
    v.journal_append(&id(), &batch).unwrap();
    let entries = v.journal_read(&id()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].cmds, batch);
}

#[test]
fn empty_batch_is_noop_and_does_not_create_file() {
    let (_tmp, v) = vault();
    v.journal_append(&id(), &[]).unwrap();
    assert!(!v.journal_path(&id()).exists());
    assert!(v.journal_read(&id()).unwrap().is_empty());
}

#[test]
fn trailing_partial_line_is_dropped_on_read() {
    let (_tmp, v) = vault();
    let path = v.journal_path(&id());
    let line1 = r#"{"seq":1,"cmds":[{"InsertText":{"at":{"block":7,"offset":0},"text":"ok"}}]}"#;
    // 第二行没有换行且 JSON 不完整（模拟写到一半崩溃）
    fs::write(&path, format!("{line1}\n{{\"seq\":2,\"cmds\":[")).unwrap();

    let entries = v.journal_read(&id()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].seq, 1);
    assert_eq!(entries[0].cmds, insert_batch("ok"));
}

#[test]
fn invalid_json_line_stops_reading() {
    let (_tmp, v) = vault();
    let path = v.journal_path(&id());
    let line1 = r#"{"seq":1,"cmds":[{"InsertText":{"at":{"block":7,"offset":0},"text":"one"}}]}"#;
    let line3 = r#"{"seq":3,"cmds":[{"InsertText":{"at":{"block":7,"offset":0},"text":"three"}}]}"#;
    fs::write(&path, format!("{line1}\ngarbage\n{line3}\n")).unwrap();

    let entries = v.journal_read(&id()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].cmds, insert_batch("one"));
}

#[test]
fn append_after_corrupt_tail_rewrites_clean_file() {
    let (_tmp, v) = vault();
    let path = v.journal_path(&id());
    let line1 = r#"{"seq":1,"cmds":[{"InsertText":{"at":{"block":7,"offset":0},"text":"one"}}]}"#;
    fs::write(&path, format!("{line1}\n{{\"seq\":2,\"cmds\":[garbage")).unwrap();

    v.journal_append(&id(), &insert_batch("two")).unwrap();
    let raw = fs::read_to_string(&path).unwrap();
    assert!(raw.ends_with('\n'));
    assert!(!raw.contains("garbage"), "坏行应被清除：{raw}");
    let entries = v.journal_read(&id()).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].seq, 1);
    assert_eq!(entries[1].seq, 2);
    assert_eq!(entries[1].cmds, insert_batch("two"));

    // 之后的正常追加仍然连续
    v.journal_append(&id(), &insert_batch("three")).unwrap();
    let entries = v.journal_read(&id()).unwrap();
    assert_eq!(
        entries.iter().map(|e| e.seq).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
}

#[test]
fn append_creates_missing_journal_directory() {
    let (_tmp, v) = vault();
    fs::remove_dir_all(v.journal_dir()).unwrap();
    v.journal_append(&id(), &insert_batch("x")).unwrap();
    assert_eq!(v.journal_read(&id()).unwrap().len(), 1);
}

#[test]
fn clear_removes_journal_and_is_idempotent() {
    let (_tmp, v) = vault();
    v.journal_append(&id(), &insert_batch("a")).unwrap();
    assert_eq!(v.journal_read(&id()).unwrap().len(), 1);

    v.journal_clear(&id()).unwrap();
    assert!(!v.journal_path(&id()).exists());
    assert!(v.journal_read(&id()).unwrap().is_empty());
    // 再次 clear 不报错
    v.journal_clear(&id()).unwrap();
    // clear 后重新 append：seq 从 1 重新开始
    v.journal_append(&id(), &insert_batch("b")).unwrap();
    let entries = v.journal_read(&id()).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].seq, 1);
}

#[test]
fn journals_of_different_notes_are_isolated() {
    let (_tmp, v) = vault();
    let a = id();
    let b = NoteId::parse("11111111111111111111111111111111").unwrap();
    v.journal_append(&a, &insert_batch("A")).unwrap();
    v.journal_append(&b, &insert_batch("B")).unwrap();
    assert_eq!(v.journal_read(&a).unwrap()[0].cmds, insert_batch("A"));
    assert_eq!(v.journal_read(&b).unwrap()[0].cmds, insert_batch("B"));
}

#[test]
fn journal_append_with_next_roundtrips_hint_and_old_entries_default_none() {
    let (_tmp, v) = vault();
    v.journal_append_with_next(&id(), &insert_batch("a"), Some(42))
        .unwrap();
    v.journal_append(&id(), &insert_batch("b")).unwrap();
    let entries = v.journal_read(&id()).unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].next_block_id, Some(42));
    assert_eq!(entries[1].next_block_id, None);

    let raw = fs::read_to_string(v.journal_path(&id())).unwrap();
    assert!(raw.lines().next().unwrap().contains("\"next_block_id\":42"));
    assert!(!raw.lines().nth(1).unwrap().contains("next_block_id"));
}

#[test]
fn journal_state_write_read_roundtrip_various_hashes() {
    let (_tmp, v) = vault();
    for hash in [0u64, 1, u64::MAX, 12345678901234567890] {
        let state = JournalState {
            saved_md_hash: hash,
            saved_journal_seq: 3,
            saved_journal_hash: Some(hash.wrapping_add(1)),
            block_ids: vec![1, 2, 5],
            next_block_id: Some(6),
        };
        v.journal_state_write(&id(), &state).unwrap();
        assert_eq!(v.journal_state_read(&id()).unwrap(), Some(state));
    }
    // 覆盖写
    let state = JournalState {
        saved_md_hash: 7,
        saved_journal_seq: 0,
        saved_journal_hash: None,
        block_ids: vec![3],
        next_block_id: Some(4),
    };
    v.journal_state_write(&id(), &state).unwrap();
    assert_eq!(v.journal_state_read(&id()).unwrap(), Some(state));
    // 路径在 journal 目录下
    assert_eq!(
        v.journal_state_path(&id()),
        v.journal_dir()
            .join("9f2c7a1b4e8d4f60a3c5b7d9e1f20304.state")
    );
}

#[test]
fn journal_state_missing_or_corrupt_returns_none() {
    let (_tmp, v) = vault();
    assert_eq!(v.journal_state_read(&id()).unwrap(), None);
    let path = v.journal_state_path(&id());
    fs::write(&path, b"{ not json").unwrap();
    assert_eq!(v.journal_state_read(&id()).unwrap(), None);
    fs::write(&path, b"").unwrap();
    assert_eq!(v.journal_state_read(&id()).unwrap(), None);
    // journal 与 state 互不影响
    v.journal_append(&id(), &insert_batch("x")).unwrap();
    assert_eq!(v.journal_read(&id()).unwrap().len(), 1);
    assert!(v.journal_state_read(&id()).is_ok());
}

#[test]
fn legacy_state_without_new_fields_deserializes_with_defaults() {
    let (_tmp, v) = vault();
    let path = v.journal_state_path(&id());
    fs::write(&path, br#"{"saved_md_hash":42}"#).unwrap();
    assert_eq!(
        v.journal_state_read(&id()).unwrap(),
        Some(JournalState {
            saved_md_hash: 42,
            saved_journal_seq: 0,
            saved_journal_hash: None,
            block_ids: Vec::new(),
            next_block_id: None,
        })
    );
}

#[test]
fn journal_fingerprint_tracks_bytes_and_missing_file() {
    let (_tmp, v) = vault();
    assert_eq!(v.journal_fingerprint(&id()).unwrap(), None);
    v.journal_append(&id(), &insert_batch("x")).unwrap();
    let first = v.journal_fingerprint(&id()).unwrap();
    assert_eq!(
        first,
        Some(fnv1a64(&fs::read(v.journal_path(&id())).unwrap()))
    );
    v.journal_append(&id(), &insert_batch("y")).unwrap();
    let second = v.journal_fingerprint(&id()).unwrap();
    assert!(second.is_some());
    assert_ne!(first, second);
    v.journal_clear(&id()).unwrap();
    assert_eq!(v.journal_fingerprint(&id()).unwrap(), None);
}

#[test]
fn journal_state_write_creates_missing_directory() {
    let (_tmp, v) = vault();
    fs::remove_dir_all(v.journal_dir()).unwrap();
    v.journal_state_write(
        &id(),
        &JournalState {
            saved_md_hash: 5,
            saved_journal_seq: 0,
            saved_journal_hash: None,
            block_ids: Vec::new(),
            next_block_id: None,
        },
    )
    .unwrap();
    assert!(v.journal_state_path(&id()).is_file());
}

#[test]
fn journal_seq_continues_after_clear_when_state_records_high_water() {
    let (_tmp, v) = vault();
    v.journal_state_write(
        &id(),
        &JournalState {
            saved_md_hash: 0,
            saved_journal_seq: 7,
            saved_journal_hash: None,
            block_ids: Vec::new(),
            next_block_id: None,
        },
    )
    .unwrap();
    v.journal_append(&id(), &insert_batch("next")).unwrap();
    let entries = v.journal_read(&id()).unwrap();
    assert_eq!(entries[0].seq, 8, "清空 journal 后 seq 必须继续递增");
}
