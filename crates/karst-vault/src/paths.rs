//! Vault 路径定位（不引 `dirs`/`directories`，手写 XDG 规则）。
//!
//! 优先级（D-M1-3 已确认）：
//! 1. `--vault <path>`（由 `karst-app` 解析后传入）；
//! 2. 环境变量 `KARST_VAULT`（非空时）；
//! 3. `$XDG_DATA_HOME/karst/vault`（`XDG_DATA_HOME` 非空时）；
//! 4. `$HOME/.local/share/karst/vault`；
//! 5. 都没有 → `VaultError::VaultLocationUnavailable`。
//!
//! 以 `*_with` 形式接收环境变量读取闭包，便于单测（不修改进程环境）。

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::error::VaultError;

/// 解析 Vault 根路径（读取真实进程环境）。
pub fn resolve_vault_path(cli_vault: Option<&Path>) -> Result<PathBuf, VaultError> {
    resolve_vault_path_with(cli_vault, |key| std::env::var_os(key))
}

/// 与 [`resolve_vault_path`] 相同的逻辑，但环境变量通过 `env` 闭包读取（测试用）。
pub fn resolve_vault_path_with(
    cli_vault: Option<&Path>,
    env: impl Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, VaultError> {
    // 1) 命令行参数优先（即使与其它来源同时存在也以它为准）
    if let Some(p) = cli_vault
        && !p.as_os_str().is_empty()
    {
        return Ok(p.to_path_buf());
    }

    // 2) KARST_VAULT（空串视为未设置）
    if let Some(v) = env("KARST_VAULT")
        && !v.is_empty()
    {
        return Ok(PathBuf::from(v));
    }

    // 3) $XDG_DATA_HOME/karst/vault
    if let Some(xdg) = env("XDG_DATA_HOME")
        && !xdg.is_empty()
    {
        return Ok(PathBuf::from(xdg).join("karst").join("vault"));
    }

    // 4) $HOME/.local/share/karst/vault
    if let Some(home) = env("HOME")
        && !home.is_empty()
    {
        return Ok(PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("karst")
            .join("vault"));
    }

    // 5) 都无法确定
    Err(VaultError::VaultLocationUnavailable {
        reason: "未提供 --vault，且环境变量 KARST_VAULT、XDG_DATA_HOME、HOME 均不可用；\
                 请用 `--vault <path>` 或设置 KARST_VAULT 指定 Vault 位置"
            .to_owned(),
    })
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
