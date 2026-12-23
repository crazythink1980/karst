use super::*;
use crate::parse_rfc3339_utc;

#[test]
fn note_summary_serde_roundtrip_with_missing_tags() {
    let json = r#"{
            "id":"9f2c7a1b4e8d4f60a3c5b7d9e1f20304",
            "title":"t",
            "path":"/vault/notes/a.md",
            "updated":"2026-12-19T15:00:00Z"
        }"#;
    let s: NoteSummary = serde_json::from_str(json).unwrap();
    assert!(s.tags.is_empty());
    assert_eq!(s.id.as_str(), "9f2c7a1b4e8d4f60a3c5b7d9e1f20304");
    assert_eq!(
        s.updated,
        parse_rfc3339_utc("2026-12-19T15:00:00Z").unwrap()
    );
}

#[test]
fn search_hit_serde_roundtrip() {
    let hit = SearchHit {
        note_id: NoteId::parse("9f2c7a1b4e8d4f60a3c5b7d9e1f20304").unwrap(),
        path: PathBuf::from("/vault/notes/a.md"),
        title: "t".to_owned(),
        snippet: "前 50 字 关键词 后 50 字".to_owned(),
        score: 1.25,
    };
    let text = serde_json::to_string(&hit).unwrap();
    let back: SearchHit = serde_json::from_str(&text).unwrap();
    assert_eq!(back, hit);
}
