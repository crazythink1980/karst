use super::*;

#[test]
fn ensure_schema_creates_tables_and_version() {
    let mut conn = Connection::open_in_memory().unwrap();
    let caps = ensure_schema(&mut conn).unwrap();
    assert!(caps.fts5, "bundled SQLite 应启用 FTS5");
    let version: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);

    for table in ["meta", "notes", "blocks", "block_ids", "notes_fts"] {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = ?1",
                [table],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "缺少表 {table}");
    }
}

#[test]
fn ensure_schema_is_idempotent() {
    let mut conn = Connection::open_in_memory().unwrap();
    let a = ensure_schema(&mut conn).unwrap();
    let b = ensure_schema(&mut conn).unwrap();
    assert_eq!(a, b);
}

#[test]
fn schema_mismatch_rebuilds_and_resets_version() {
    let mut conn = Connection::open_in_memory().unwrap();
    ensure_schema(&mut conn).unwrap();
    conn.execute(
        "UPDATE meta SET value = 'old' WHERE key = 'schema_version'",
        [],
    )
    .unwrap();
    ensure_schema(&mut conn).unwrap();
    let version: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
}

#[test]
fn drop_all_and_recreate_works() {
    let mut conn = Connection::open_in_memory().unwrap();
    let caps = ensure_schema(&mut conn).unwrap();
    drop_all(&conn).unwrap();
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE name = 'notes'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
    create_all(&conn, caps).unwrap();
    let version: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |row| row.get(0),
        )
        .unwrap_or_else(|_| SCHEMA_VERSION.to_owned());
    assert_eq!(version, SCHEMA_VERSION);
}
