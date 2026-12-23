use super::*;

#[test]
fn display_and_source_for_vault_errors() {
    let e = VaultError::VaultLocationUnavailable {
        reason: "no env".to_owned(),
    };
    assert!(e.to_string().contains("无法确定 Vault 路径"));
    assert!(std::error::Error::source(&e).is_none());

    let e = VaultError::Io {
        path: PathBuf::from("/tmp/x"),
        source: std::io::Error::new(std::io::ErrorKind::NotFound, "missing"),
    };
    let s = e.to_string();
    assert!(s.contains("/tmp/x") && s.contains("missing"), "{s}");
    assert!(std::error::Error::source(&e).is_some());

    let e = VaultError::Markdown(KarstError::InvalidNoteId {
        value: "bad".to_owned(),
    });
    assert!(e.to_string().contains("Markdown 解析/序列化失败"));
    assert!(std::error::Error::source(&e).is_some());
}
