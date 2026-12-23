use super::*;
use crate::test_support::TempDir;
use karst_core::{BlockKind, Frontmatter};

fn fm(id: &str, title: &str) -> Frontmatter {
    Frontmatter {
        id: NoteId::parse(id).unwrap(),
        title: title.to_owned(),
        created: karst_core::parse_rfc3339_utc("2026-12-19T14:00:00Z").unwrap(),
        updated: karst_core::parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap(),
        tags: Vec::new(),
        source_url: None,
        extra: Default::default(),
    }
}

fn parsed(id: &str, title: &str, blocks: Vec<Block>) -> ParsedNote {
    ParsedNote {
        frontmatter: fm(id, title),
        blocks,
    }
}

fn block(id: u64, kind: BlockKind, text: &str) -> Block {
    Block {
        id: BlockId(id),
        kind,
        text: text.to_owned(),
    }
}

fn db() -> (TempDir, IndexDb) {
    let tmp = TempDir::new("indexer");
    let db = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    (tmp, db)
}

#[test]
fn upsert_added_unchanged_updated_removed() {
    let (_tmp, mut db) = db();
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let path = PathBuf::from("/vault/notes/a.md");
    let p1 = parsed(
        id.as_str(),
        "t",
        vec![block(1, BlockKind::Paragraph, "hello")],
    );

    assert_eq!(
        db.upsert_from_parsed(&id, &path, &p1, 100).unwrap(),
        IndexUpdateResult::Added
    );
    assert_eq!(
        db.upsert_from_parsed(&id, &path, &p1, 100).unwrap(),
        IndexUpdateResult::Unchanged
    );
    let p2 = parsed(
        id.as_str(),
        "t2",
        vec![block(1, BlockKind::Paragraph, "hello world")],
    );
    assert_eq!(
        db.upsert_from_parsed(&id, &path, &p2, 200).unwrap(),
        IndexUpdateResult::Updated
    );
    db.remove_note(&id).unwrap();
    assert!(db.is_empty().unwrap());
    assert_eq!(
        db.upsert_from_parsed(&id, &path, &p1, 100).unwrap(),
        IndexUpdateResult::Added
    );
}

#[test]
fn diff_upsert_updates_changed_blocks_and_removes_deleted_ones() {
    let (_tmp, mut db) = db();
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let path = PathBuf::from("/vault/notes/a.md");
    let p1 = parsed(
        id.as_str(),
        "t",
        vec![
            block(1, BlockKind::Paragraph, "one"),
            block(2, BlockKind::Paragraph, "two"),
            block(3, BlockKind::Paragraph, "three"),
        ],
    );
    db.upsert_from_parsed(&id, &path, &p1, 100).unwrap();

    let p2 = parsed(
        id.as_str(),
        "t",
        vec![
            block(1, BlockKind::Paragraph, "one"),
            block(2, BlockKind::Paragraph, "two updated"),
            block(4, BlockKind::Paragraph, "four"),
        ],
    );
    db.upsert_from_parsed(&id, &path, &p2, 200).unwrap();

    let blocks = db.note_old_blocks(&id).unwrap();
    assert_eq!(
        blocks.iter().map(|b| b.id.0).collect::<Vec<_>>(),
        vec![1, 2, 4]
    );
    assert_eq!(blocks[1].text, "two updated");
    assert_eq!(blocks[2].text, "four");

    let hits = db.search("two updated", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert!(db.search("three", 10).unwrap().is_empty());
    assert_eq!(db.search("four", 10).unwrap().len(), 1);
}

#[test]
fn old_blocks_roundtrip_with_kind_and_real_ids() {
    let (_tmp, mut db) = db();
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let path = PathBuf::from("/vault/notes/a.md");
    let p = parsed(
        id.as_str(),
        "t",
        vec![
            block(10, BlockKind::Heading(2), "标题"),
            block(
                11,
                BlockKind::ListItem {
                    ordered: false,
                    indent: 1,
                    number: 0,
                    checked: None,
                },
                "列表",
            ),
            block(12, BlockKind::Divider, ""),
        ],
    );
    db.upsert_from_parsed(&id, &path, &p, 1).unwrap();

    let old = db.note_old_blocks(&id).unwrap();
    assert_eq!(old.len(), 3);
    assert_eq!(old[0].id, BlockId(10));
    assert_eq!(old[0].kind, BlockKind::Heading(2));
    assert_eq!(
        old[1].kind,
        BlockKind::ListItem {
            ordered: false,
            indent: 1,
            number: 0,
            checked: None,
        }
    );
    assert_eq!(old[2].kind, BlockKind::Divider);

    let ids = db.note_block_ids(&id).unwrap();
    assert_eq!(
        ids.iter().map(|(id, _)| id.0).collect::<Vec<_>>(),
        vec![10, 11, 12]
    );
}

#[test]
fn alloc_block_id_is_global_and_next_reflects_max() {
    let (_tmp, mut db) = db();
    let a = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let b = NoteId::parse("11111111111111111111111111111111").unwrap();
    assert_eq!(db.next_block_id().unwrap(), 1);
    assert_eq!(db.alloc_block_id(&a).unwrap(), BlockId(1));
    assert_eq!(db.alloc_block_id(&b).unwrap(), BlockId(2));
    assert_eq!(db.next_block_id().unwrap(), 3);
}

#[test]
fn rebuild_from_parsed_clears_old_rows() {
    let (_tmp, mut db) = db();
    let old_id = NoteId::parse("11111111111111111111111111111111").unwrap();
    let path = PathBuf::from("/vault/notes/old.md");
    db.upsert_from_parsed(
        &old_id,
        &path,
        &parsed(
            old_id.as_str(),
            "old",
            vec![block(1, BlockKind::Paragraph, "old")],
        ),
        1,
    )
    .unwrap();

    let new_id = NoteId::parse("22222222222222222222222222222222").unwrap();
    let report = db
        .rebuild_from_parsed(vec![(
            new_id.clone(),
            PathBuf::from("/vault/notes/new.md"),
            parsed(
                new_id.as_str(),
                "new",
                vec![block(2, BlockKind::Paragraph, "new")],
            ),
            2,
        )])
        .unwrap();
    assert_eq!(report.total, 1);
    assert_eq!(report.indexed, 1);
    assert_eq!(report.skipped, 0);
    assert!(db.note_old_blocks(&old_id).unwrap().is_empty());
    assert_eq!(db.note_old_blocks(&new_id).unwrap().len(), 1);
}

#[test]
fn rebuild_registers_every_block_id_and_high_water() {
    let (_tmp, mut db) = db();
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let path = PathBuf::from("/vault/notes/a.md");
    let parsed = parsed(
        id.as_str(),
        "t",
        vec![
            block(10, BlockKind::Paragraph, "a"),
            block(11, BlockKind::Paragraph, "b"),
        ],
    );
    let report = db
        .rebuild_from_parsed(vec![(id.clone(), path, parsed, 1)])
        .unwrap();
    assert_eq!(report.indexed, 1);
    assert_eq!(
        db.note_block_ids(&id)
            .unwrap()
            .iter()
            .map(|(id, _)| id.0)
            .collect::<Vec<_>>(),
        vec![10, 11]
    );
    assert_eq!(
        db.next_block_id().unwrap(),
        12,
        "next_block_id 必须看到重建后的 blocks 高水位"
    );
    assert_eq!(db.alloc_block_id(&id).unwrap(), BlockId(12));
}

#[test]
fn upsert_registers_runtime_allocated_ids_in_block_ids() {
    let (_tmp, mut db) = db();
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let path = PathBuf::from("/vault/notes/a.md");
    assert_eq!(db.alloc_block_id(&id).unwrap(), BlockId(1));
    let parsed = parsed(
        id.as_str(),
        "t",
        vec![
            block(1, BlockKind::Paragraph, "a"),
            block(2, BlockKind::Paragraph, "b"),
        ],
    );
    db.upsert_from_parsed(&id, &path, &parsed, 1).unwrap();
    assert_eq!(
        db.next_block_id().unwrap(),
        3,
        "运行期 SplitBlock 产生的 ID2 必须通过 upsert 登记，避免下次分配复用"
    );
    assert_eq!(db.alloc_block_id(&id).unwrap(), BlockId(3));
}

#[test]
fn zero_block_id_is_rejected_instead_of_polluting_index() {
    let (_tmp, mut db) = db();
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let path = PathBuf::from("/vault/notes/a.md");
    let parsed = parsed(
        id.as_str(),
        "t",
        vec![block(0, BlockKind::Paragraph, "bad")],
    );
    let err = db.upsert_from_parsed(&id, &path, &parsed, 1).unwrap_err();
    assert!(err.to_string().contains("BlockId(0)"));
    assert!(db.is_empty().unwrap());
}

#[test]
fn note_id_lookup_and_path_listing() {
    let (_tmp, mut db) = db();
    let id_a = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let id_b = NoteId::parse("11111111111111111111111111111111").unwrap();
    let path_a = PathBuf::from("/vault/notes/a.md");
    let path_b = PathBuf::from("/vault/notes/b.md");
    db.upsert_from_parsed(
        &id_a,
        &path_a,
        &parsed(
            id_a.as_str(),
            "a",
            vec![block(1, BlockKind::Paragraph, "a")],
        ),
        1,
    )
    .unwrap();
    db.upsert_from_parsed(
        &id_b,
        &path_b,
        &parsed(
            id_b.as_str(),
            "b",
            vec![block(2, BlockKind::Paragraph, "b")],
        ),
        2,
    )
    .unwrap();

    assert_eq!(db.note_id_by_path(&path_a).unwrap(), Some(id_a.clone()));
    assert_eq!(db.note_id_by_path(&path_b).unwrap(), Some(id_b.clone()));
    assert_eq!(
        db.note_id_by_path(Path::new("/vault/notes/missing.md"))
            .unwrap(),
        None
    );
    assert_eq!(db.all_note_paths().unwrap(), vec![path_a, path_b]);
}

#[test]
fn upsert_path_change_moves_rows_and_fts_without_residue() {
    let (_tmp, mut db) = db();
    let id = NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap();
    let old_path = PathBuf::from("/vault/notes/old-name.md");
    let new_path = PathBuf::from("/vault/notes/new-name.md");
    let p = parsed(
        id.as_str(),
        "renamed-alpha",
        vec![block(1, BlockKind::Paragraph, "searchable body")],
    );
    db.upsert_from_parsed(&id, &old_path, &p, 1).unwrap();
    let result = db.upsert_from_parsed(&id, &new_path, &p, 1).unwrap();
    assert_eq!(result, IndexUpdateResult::Updated);
    assert_eq!(db.note_id_by_path(&old_path).unwrap(), None);
    assert_eq!(db.note_id_by_path(&new_path).unwrap(), Some(id.clone()));
    assert_eq!(db.all_note_paths().unwrap(), vec![new_path.clone()]);
    let hits = db.search("renamed-alpha", 10).unwrap();
    assert_eq!(hits.len(), 1, "旧 FTS 行不应残留");
    assert_eq!(hits[0].path, new_path);
}
