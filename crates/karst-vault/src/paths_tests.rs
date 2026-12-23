use super::*;
use std::collections::HashMap;

fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + use<> {
    let map: HashMap<String, OsString> = pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), OsString::from(*v)))
        .collect();
    move |key: &str| map.get(key).cloned()
}

#[test]
fn cli_vault_wins_over_everything() {
    let env = env_of(&[
        ("KARST_VAULT", "/env/vault"),
        ("XDG_DATA_HOME", "/xdg"),
        ("HOME", "/home/u"),
    ]);
    let p = resolve_vault_path_with(Some(Path::new("/cli/vault")), env).unwrap();
    assert_eq!(p, PathBuf::from("/cli/vault"));
}

#[test]
fn karst_vault_env_used_when_no_cli() {
    let env = env_of(&[
        ("KARST_VAULT", "/env/vault"),
        ("XDG_DATA_HOME", "/xdg"),
        ("HOME", "/home/u"),
    ]);
    let p = resolve_vault_path_with(None, env).unwrap();
    assert_eq!(p, PathBuf::from("/env/vault"));
}

#[test]
fn empty_env_values_are_treated_as_unset() {
    let env = env_of(&[
        ("KARST_VAULT", ""),
        ("XDG_DATA_HOME", ""),
        ("HOME", "/home/u"),
    ]);
    let p = resolve_vault_path_with(None, env).unwrap();
    assert_eq!(p, PathBuf::from("/home/u/.local/share/karst/vault"));
    // 空 CLI 路径也视为未提供
    let env = env_of(&[("HOME", "/home/u")]);
    let p = resolve_vault_path_with(Some(Path::new("")), env).unwrap();
    assert_eq!(p, PathBuf::from("/home/u/.local/share/karst/vault"));
}

#[test]
fn xdg_data_home_used_before_home() {
    let env = env_of(&[("XDG_DATA_HOME", "/xdg"), ("HOME", "/home/u")]);
    let p = resolve_vault_path_with(None, env).unwrap();
    assert_eq!(p, PathBuf::from("/xdg/karst/vault"));
}

#[test]
fn home_fallback_when_no_xdg() {
    let env = env_of(&[("HOME", "/home/u")]);
    let p = resolve_vault_path_with(None, env).unwrap();
    assert_eq!(p, PathBuf::from("/home/u/.local/share/karst/vault"));
}

#[test]
fn no_location_available_is_error() {
    let env = env_of(&[]);
    let err = resolve_vault_path_with(None, env).unwrap_err();
    assert!(matches!(err, VaultError::VaultLocationUnavailable { .. }));
    assert!(err.to_string().contains("--vault"));
}
