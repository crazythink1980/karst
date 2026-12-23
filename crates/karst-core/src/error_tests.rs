use super::*;

#[test]
fn display_and_error_trait() {
    let e = KarstError::BlockNotFound { block: BlockId(7) };
    assert_eq!(e.to_string(), "块不存在：7");
    // 能作为标准错误使用（含 source 为空）
    let dyn_err: &dyn std::error::Error = &e;
    assert!(dyn_err.source().is_none());

    let e = KarstError::InvalidNoteId {
        value: "XYZ".to_owned(),
    };
    assert!(e.to_string().contains("XYZ"));
}
