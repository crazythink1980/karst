use super::*;

#[test]
fn display_and_source() {
    let e = IndexError::SchemaMismatch {
        found: "0".to_owned(),
        expected: "1".to_owned(),
    };
    assert!(e.to_string().contains("schema 版本不匹配"));
    assert!(std::error::Error::source(&e).is_none());
}
