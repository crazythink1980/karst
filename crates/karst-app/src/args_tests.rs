use super::*;

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn parses_space_form() {
    assert_eq!(
        parse_vault_arg(args(&["karst", "--vault", "/tmp/v"])).unwrap(),
        Some(PathBuf::from("/tmp/v"))
    );
}

#[test]
fn parses_equals_form() {
    assert_eq!(
        parse_vault_arg(args(&["karst", "--vault=/tmp/v"])).unwrap(),
        Some(PathBuf::from("/tmp/v"))
    );
}

#[test]
fn absent_returns_none() {
    assert_eq!(parse_vault_arg(args(&["karst"])).unwrap(), None);
}

#[test]
fn missing_value_is_error() {
    assert!(matches!(
        parse_vault_arg(args(&["karst", "--vault"])),
        Err(AppError::Args(_))
    ));
    assert!(matches!(
        parse_vault_arg(args(&["karst", "--vault="])),
        Err(AppError::Args(_))
    ));
    // 后面紧跟另一个选项不当成路径值？M1 简化：借用下一参数为空串才报错
    assert!(matches!(
        parse_vault_arg(args(&["karst", "--vault", ""])),
        Err(AppError::Args(_))
    ));
}

#[test]
fn other_args_ignored_and_last_vault_wins() {
    let parsed = parse_vault_arg(args(&[
        "karst",
        "--foo",
        "bar",
        "--vault",
        "/a",
        "trailing",
        "--vault=/b",
    ]))
    .unwrap();
    assert_eq!(parsed, Some(PathBuf::from("/b")));
}

#[test]
fn parses_log_level_space_and_equals_forms() {
    assert_eq!(
        parse_log_level_arg(args(&["karst", "--log-level", "debug"])).unwrap(),
        Some("debug".to_owned())
    );
    assert_eq!(
        parse_log_level_arg(args(&["karst", "--log-level=warn"])).unwrap(),
        Some("warn".to_owned())
    );
    assert_eq!(parse_log_level_arg(args(&["karst"])).unwrap(), None);
    assert_eq!(
        parse_log_level_arg(args(&["karst", "--log-level", "info", "--log-level=debug"])).unwrap(),
        Some("debug".to_owned())
    );
}

#[test]
fn missing_or_empty_log_level_is_error() {
    assert!(matches!(
        parse_log_level_arg(args(&["karst", "--log-level"])),
        Err(AppError::Args(_))
    ));
    assert!(matches!(
        parse_log_level_arg(args(&["karst", "--log-level="])),
        Err(AppError::Args(_))
    ));
    assert!(matches!(
        parse_log_level_arg(args(&["karst", "--log-level", "  "])),
        Err(AppError::Args(_))
    ));
}
