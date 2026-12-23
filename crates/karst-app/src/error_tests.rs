use super::*;
use karst_vault::VaultError;

#[test]
fn display_and_source() {
    let e = AppError::Args("bad".to_owned());
    assert!(e.to_string().contains("参数错误"));
    assert!(std::error::Error::source(&e).is_none());

    let e = AppError::from(VaultError::VaultLocationUnavailable {
        reason: "no env".to_owned(),
    });
    assert!(e.to_string().contains("Vault 错误"));
    assert!(std::error::Error::source(&e).is_some());

    let e = AppError::from(ShellError::EventLoop("x".to_owned()));
    assert!(e.to_string().contains("shell 错误"));
    assert!(std::error::Error::source(&e).is_some());

    let e = AppError::Index("sqlite fail".to_owned());
    assert!(e.to_string().contains("sqlite fail"));
    let e = AppError::Tokio("rt fail".to_owned());
    assert!(e.to_string().contains("rt fail"));
    let e = AppError::Writer("writer fail".to_owned());
    assert!(e.to_string().contains("writer fail"));
}
