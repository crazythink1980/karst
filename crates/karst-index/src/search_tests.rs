use super::*;
use crate::test_support::TempDir;
use crate::test_support::upsert_test_note;

#[test]
fn escape_fts_query_wraps_and_escapes_quotes() {
    assert_eq!(escape_fts_query("foo*bar"), "\"foo*bar\"");
    assert_eq!(escape_fts_query("a\"b"), "\"a\"\"b\"");
}

#[test]
fn escape_like_escapes_wildcards() {
    assert_eq!(escape_like("a%b_c\\d"), "a\\%b\\_c\\\\d");
}

#[test]
fn fts_search_finds_english_and_respects_limit() {
    let tmp = TempDir::new("search-en");
    let mut db = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    upsert_test_note(&mut db, 1, "alpha", "hello world foo");
    upsert_test_note(&mut db, 2, "beta", "hello another world");
    upsert_test_note(&mut db, 3, "gamma", "unrelated");

    let hits = db.search("hello", 10).unwrap();
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().all(|h| h.snippet.contains("hello")));
    let limited = db.search("hello", 1).unwrap();
    assert_eq!(limited.len(), 1);
}

#[test]
fn short_query_uses_like_fallback() {
    let tmp = TempDir::new("search-short");
    let mut db = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    upsert_test_note(&mut db, 1, "alpha", "ab");
    upsert_test_note(&mut db, 2, "beta", "cd");
    let hits = db.search("ab", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].snippet.contains("ab"));
}

#[test]
fn special_fts_chars_are_literal() {
    let tmp = TempDir::new("search-special");
    let mut db = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    upsert_test_note(&mut db, 1, "alpha", "foo*bar literal");
    upsert_test_note(&mut db, 2, "beta", "foobar without star");
    let hits = db.search("foo*bar", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "alpha");
}

#[test]
fn chinese_trigram_search_and_snippet() {
    let tmp = TempDir::new("search-zh");
    let mut db = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    upsert_test_note(&mut db, 1, "一", "你好世界，这是中文笔记");
    upsert_test_note(&mut db, 2, "二", "无关内容");

    let hits = db.search("你好世界", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "一");
    assert!(hits[0].snippet.contains("你好世界"));

    // 2 字符查询走 LIKE 回退
    let hits = db.search("中文", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].snippet.contains("中文"));
}

#[test]
fn empty_query_returns_empty() {
    let tmp = TempDir::new("search-empty");
    let db = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    assert!(db.search("", 10).unwrap().is_empty());
    assert!(db.search("  ", 10).unwrap().is_empty());
    assert!(db.search("hello", 0).unwrap().is_empty());
}

#[test]
fn snippet_truncates_by_char_not_byte() {
    let tmp = TempDir::new("search-snippet");
    let mut db = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    let long = format!("{}关键词{}", "前".repeat(80), "后".repeat(80));
    upsert_test_note(&mut db, 1, "t", &long);
    let hits = db.search("关键词", 10).unwrap();
    assert_eq!(hits.len(), 1);
    let snippet = &hits[0].snippet;
    assert!(snippet.chars().count() <= 103, "snippet 应按 char 截断");
    assert!(snippet.contains("关键词"));
}

#[test]
fn capability_gate_falls_back_to_like_without_trigram() {
    let full = Capabilities {
        fts5: true,
        trigram: true,
    };
    let no_trigram = Capabilities {
        fts5: true,
        trigram: false,
    };
    let no_fts = Capabilities {
        fts5: false,
        trigram: false,
    };
    assert!(!should_use_like(full, "你好世界"));
    assert!(should_use_like(full, "你好"));
    assert!(should_use_like(no_trigram, "你好世界"));
    assert!(should_use_like(no_fts, "hello"));
}

#[test]
fn search_with_filter_restricts_before_limit_for_fts_and_like() {
    let tmp = TempDir::new("search-filter");
    let mut db = IndexDb::open(&tmp.path().join("index.db")).unwrap();
    upsert_test_note(&mut db, 1, "alpha", "hello world");
    upsert_test_note(&mut db, 2, "beta", "hello filtered");
    upsert_test_note(&mut db, 3, "gamma", "hello third");
    let id = |n: u64| NoteId::parse(&format!("{n:032x}")).unwrap();
    let allowed = [id(2)];

    let hits = db.search_with_filter("hello", 1, Some(&allowed)).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].note_id, id(2), "应先按白名单过滤再取 limit");

    assert!(
        db.search_with_filter("hello", 10, Some(&[]))
            .unwrap()
            .is_empty()
    );
    // LIKE 分支（短查询）也支持白名单
    let hits = db
        .search_with_filter("he", 10, Some(&[id(1), id(3)]))
        .unwrap();
    let ids: Vec<_> = hits.iter().map(|h| h.note_id.clone()).collect();
    assert!(ids.contains(&id(1)) && ids.contains(&id(3)) && !ids.contains(&id(2)));
    assert_eq!(db.search("hello", 10).unwrap().len(), 3);
}
