use super::*;
use crate::test_support::TempDir;

#[test]
fn open_creates_index_file_and_schema() {
    let tmp = TempDir::new("index-open");
    let path = tmp.path().join("nested").join("index.db");
    let db = IndexDb::open(&path).unwrap();
    assert!(path.is_file());
    assert!(db.is_empty().unwrap());
    let caps = db.capabilities();
    assert!(caps.fts5, "bundled SQLite 应启用 FTS5");
}

#[test]
fn clear_all_and_rebuild_schema_are_idempotent() {
    let tmp = TempDir::new("index-rebuild");
    let path = tmp.path().join("index.db");
    let mut db = IndexDb::open(&path).unwrap();
    db.clear_all().unwrap();
    assert!(db.is_empty().unwrap());
    db.rebuild_schema().unwrap();
    assert!(db.is_empty().unwrap());
}
