use super::*;
use karst_core::BlockId;

#[test]
fn display_and_source() {
    let e = EditorError::from(KarstError::BlockNotFound { block: BlockId(7) });
    assert!(e.to_string().contains("编辑器命令失败"));
    assert!(e.to_string().contains("7"));
    assert!(std::error::Error::source(&e).is_some());
}
