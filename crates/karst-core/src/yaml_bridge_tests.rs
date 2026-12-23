use chrono::{DateTime, TimeZone, Utc};
use serde_json::json;

use super::*;
use crate::frontmatter::Frontmatter;
use crate::ids::NoteId;

const SAMPLE_ID: &str = "9f2c7a1b4e8d4f60a3c5b7d9e1f20304";

fn sample() -> Frontmatter {
    let mut extra = serde_json::Map::new();
    extra.insert("aliases".to_owned(), json!(["a", "b"]));
    extra.insert("pinned".to_owned(), json!(true));
    extra.insert("rating".to_owned(), json!(5));
    Frontmatter {
        id: NoteId(SAMPLE_ID.to_owned()),
        title: "示例笔记".to_owned(),
        created: Utc.with_ymd_and_hms(2026, 12, 19, 14, 30, 0).unwrap(),
        updated: Utc.with_ymd_and_hms(2026, 12, 19, 15, 0, 0).unwrap(),
        tags: vec!["rust".to_owned(), "设计".to_owned()],
        source_url: Some("https://example.com/a".to_owned()),
        extra,
    }
}

#[test]
fn yaml_roundtrip_preserves_known_fields() {
    let fm = sample();
    let text = to_string(&fm).expect("序列化应成功");
    let back = from_str(&text).expect("反序列化应成功");
    // DateTime<Utc> 序列化后再反序列化，时间相等
    assert_eq!(back.created, fm.created);
    assert_eq!(back.updated, fm.updated);
    assert_eq!(back.id, fm.id);
    assert_eq!(back.title, fm.title);
    assert_eq!(back.tags, fm.tags);
    assert_eq!(back.source_url, fm.source_url);
}

#[test]
fn unknown_fields_are_preserved_in_extra() {
    let fm = sample();
    let text = to_string(&fm).expect("序列化应成功");
    let back = from_str(&text).expect("反序列化应成功");
    assert_eq!(back.extra, fm.extra);
    assert_eq!(back.extra.get("aliases"), Some(&json!(["a", "b"])));
    assert_eq!(back.extra.get("pinned"), Some(&json!(true)));
    assert_eq!(back.extra.get("rating"), Some(&json!(5)));
}

#[test]
fn parse_yaml_with_unknown_fields_keeps_them_out_of_known_fields() {
    let yaml = "\
id: 9f2c7a1b4e8d4f60a3c5b7d9e1f20304
title: 示例
created: 2026-12-19T14:30:00Z
updated: 2026-12-19T14:30:00Z
tags: [rust, 设计]
source_url: null
aliases: [a]
pinned: true
";
    let fm = from_str(yaml).expect("解析应成功");
    assert_eq!(fm.id.as_str(), SAMPLE_ID);
    assert_eq!(fm.title, "示例");
    assert_eq!(fm.tags, vec!["rust".to_owned(), "设计".to_owned()]);
    assert_eq!(fm.source_url, None);
    assert_eq!(fm.extra.len(), 2);
    assert_eq!(fm.extra.get("aliases"), Some(&json!(["a"])));
    assert_eq!(fm.extra.get("pinned"), Some(&json!(true)));
    // "hash" 这类普通字符串不会被误当已知字段
    assert!(!fm.extra.contains_key("title"));
}

#[test]
fn missing_optional_fields_use_defaults() {
    let yaml = "\
id: 9f2c7a1b4e8d4f60a3c5b7d9e1f20304
title: 只有必填字段
created: 2026-12-19T14:30:00Z
updated: 2026-12-19T14:30:00Z
";
    let fm = from_str(yaml).expect("解析应成功");
    assert_eq!(fm.tags, Vec::<String>::new());
    assert_eq!(fm.source_url, None);
    assert!(fm.extra.is_empty());
}

#[test]
fn time_text_is_rfc3339_roundtrip() {
    // 文本 RFC 3339 → DateTime<Utc>
    let fm = from_str(
        "\
id: 9f2c7a1b4e8d4f60a3c5b7d9e1f20304
title: t
created: 2026-12-19T14:30:00Z
updated: 2026-12-19T14:30:00Z
",
    )
    .expect("解析应成功");
    let expected: DateTime<Utc> = Utc.with_ymd_and_hms(2026, 12, 19, 14, 30, 0).unwrap();
    assert_eq!(fm.updated, expected);

    // 序列化输出再解析，时间相等（chrono 默认 serde 文本为 RFC 3339）
    let text = to_string(&fm).unwrap();
    let back = from_str(&text).unwrap();
    assert_eq!(back.created, expected);
    assert_eq!(back.updated, expected);
}

#[test]
fn invalid_yaml_or_missing_required_field_is_frontmatter_error() {
    // 非 mapping
    assert!(matches!(
        from_str("just a string"),
        Err(KarstError::Frontmatter { .. })
    ));
    // 缺必填字段
    assert!(matches!(
        from_str("title: 无 id\n"),
        Err(KarstError::Frontmatter { .. })
    ));
    // id 格式非法（NoteId 反序列化校验失败）
    let bad = "\
id: NOT-A-VALID-ID
title: x
created: 2026-12-19T14:30:00Z
updated: 2026-12-19T14:30:00Z
";
    assert!(matches!(from_str(bad), Err(KarstError::Frontmatter { .. })));
    // 时间格式非法
    let bad_time = "\
id: 9f2c7a1b4e8d4f60a3c5b7d9e1f20304
title: x
created: not-a-time
updated: 2026-12-19T14:30:00Z
";
    assert!(matches!(
        from_str(bad_time),
        Err(KarstError::Frontmatter { .. })
    ));
}

/// 已知限制锁定（M0 实测行为）：`extra` 的 key 类型是 `String`，YAML 的非字符串
/// 标量 key（这里用整数 `1`）会被字符串化为 `"1"` 后进入 `extra`，原类型信息丢失。
/// 允许此类 YAML，但写回时 key 不再是非字符串（超出类型记为 known limitation）。
#[test]
fn non_string_yaml_key_is_stringified_in_extra_known_limitation() {
    let yaml = "\
id: 9f2c7a1b4e8d4f60a3c5b7d9e1f20304
title: x
created: 2026-12-19T14:30:00Z
updated: 2026-12-19T14:30:00Z
1: foo
";
    let fm = from_str(yaml).expect("M0 行为：非字符串标量 key 被字符串化，不报错");
    assert_eq!(fm.extra.len(), 1);
    assert_eq!(fm.extra.get("1"), Some(&json!("foo")));
    // 写回再读，key 仍是字符串 "1"（原 YAML 的整数 key 不会恢复）
    let text = to_string(&fm).expect("序列化应成功");
    let back = from_str(&text).expect("反序列化应成功");
    assert_eq!(back.extra.get("1"), Some(&json!("foo")));
}

#[test]
fn json_and_yaml_score_same_frontmatter() {
    // Frontmatter 同时支持 JSON（serde_json）与 YAML（yaml_bridge）往返
    let fm = sample();
    let json_text = serde_json::to_string(&fm).expect("JSON 序列化应成功");
    let back: Frontmatter = serde_json::from_str(&json_text).expect("JSON 反序列化应成功");
    assert_eq!(back, fm);
}

#[test]
fn default_frontmatter_locks_placeholder_behavior() {
    let fm = Frontmatter::default();
    assert_eq!(fm.id.as_str(), "00000000000000000000000000000000");
    assert!(NoteId::parse(fm.id.as_str()).is_ok());
    assert_eq!(fm.title, "");
    assert_eq!(fm.created, fm.updated);
    assert!(fm.tags.is_empty());
    assert_eq!(fm.source_url, None);
    assert!(fm.extra.is_empty());

    // Default 也能 YAML 往返
    let text = to_string(&fm).unwrap();
    let back = from_str(&text).unwrap();
    assert_eq!(back, fm);
}

#[test]
fn new_frontmatter_generates_random_valid_id() {
    let fm = Frontmatter::new().expect("系统随机源应可用");
    assert_eq!(fm.id.as_str().len(), NoteId::LEN);
    assert!(NoteId::parse(fm.id.as_str()).is_ok());
    assert_ne!(fm.id.as_str(), "00000000000000000000000000000000");
    assert!(fm.title.is_empty());
    assert!(fm.tags.is_empty());
    assert_eq!(fm.source_url, None);
    assert!(fm.extra.is_empty());
    assert_eq!(fm.created, fm.updated);

    let other = Frontmatter::new().unwrap();
    assert_ne!(fm.id, other.id);
}
