use super::*;

const SAMPLE: &str = "9f2c7a1b4e8d4f60a3c5b7d9e1f20304";

#[test]
fn generate_produces_valid_lowercase_hex() {
    let a = NoteId::generate().expect("系统随机源应可用");
    let b = NoteId::generate().expect("系统随机源应可用");
    assert_eq!(a.as_str().len(), NoteId::LEN);
    assert!(
        a.as_str()
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    );
    assert!(NoteId::parse(a.as_str()).is_ok());
    // 两次生成几乎不可能相同（128 位随机）
    assert_ne!(a, b);
}

#[test]
fn parse_accepts_valid_and_rejects_invalid() {
    assert_eq!(NoteId::parse(SAMPLE).unwrap(), NoteId(SAMPLE.to_owned()));
    assert_eq!(SAMPLE.parse::<NoteId>().unwrap(), NoteId(SAMPLE.to_owned()));

    // 大写被拒绝（要求小写 hex）
    let upper = SAMPLE.to_uppercase();
    assert!(matches!(
        NoteId::parse(&upper),
        Err(KarstError::InvalidNoteId { .. })
    ));
    // 长度不对
    assert!(NoteId::parse("abc").is_err());
    assert!(NoteId::parse(&format!("{SAMPLE}0")).is_err());
    // 非 hex 字符
    assert!(NoteId::parse("zz2c7a1b4e8d4f60a3c5b7d9e1f20304").is_err());
    // 空串
    assert!(NoteId::parse("").is_err());
}

#[test]
fn display_and_serde_roundtrip() {
    let id = NoteId(SAMPLE.to_owned());
    assert_eq!(id.to_string(), SAMPLE);

    let json = serde_json::to_string(&id).unwrap();
    assert_eq!(json, format!("\"{SAMPLE}\""));
    let back: NoteId = serde_json::from_str(&json).unwrap();
    assert_eq!(back, id);

    // 反序列化走格式校验
    let bad: Result<NoteId, _> = serde_json::from_str("\"NOT-A-NOTE-ID\"");
    assert!(bad.is_err());
}

#[test]
fn block_id_display_and_serde() {
    let b = BlockId(42);
    assert_eq!(b.to_string(), "42");
    assert_eq!(serde_json::to_string(&b).unwrap(), "42");
    let back: BlockId = serde_json::from_str("42").unwrap();
    assert_eq!(back, BlockId(42));
}
