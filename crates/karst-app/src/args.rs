//! 手写命令行解析（仅支持 `--vault <path>` / `--vault=<path>` 与
//! `--log-level <level>` / `--log-level=<level>`；不引 clap）。
//!
//! 其余参数一律忽略（M1 无子命令——`karst show` 已取消，见 DESIGN.md §6.5）。

use std::path::PathBuf;

use crate::error::AppError;

/// 从 `std::env::args()` 风格的迭代器里解析 `--vault`。返回 `Ok(None)` 表示未指定。
///
/// - 支持 `--vault <path>`（空格分隔）与 `--vault=<path>`（等号形式）；
/// - 缺少路径值或值为空 → `AppError::Args`；
/// - 第一个元素视为程序名跳过；多次出现时以最后一次为准；其它参数忽略。
pub fn parse_vault_arg<I: IntoIterator<Item = String>>(
    args: I,
) -> Result<Option<PathBuf>, AppError> {
    let mut iter = args.into_iter();
    let _program = iter.next();
    let mut vault: Option<PathBuf> = None;

    while let Some(arg) = iter.next() {
        if arg == "--vault" {
            match iter.next() {
                Some(value) if !value.is_empty() => vault = Some(PathBuf::from(value)),
                _ => {
                    return Err(AppError::Args(
                        "--vault 缺少路径参数（用法：karst --vault <path>）".to_owned(),
                    ));
                }
            }
        } else if let Some(rest) = arg.strip_prefix("--vault=") {
            if rest.is_empty() {
                return Err(AppError::Args(
                    "--vault= 缺少路径（用法：karst --vault=<path>）".to_owned(),
                ));
            }
            vault = Some(PathBuf::from(rest));
        }
        // 其它参数忽略（M1 无子命令）
    }
    Ok(vault)
}

/// 解析 `--log-level`（`--log-level <level>` 或 `--log-level=<level>`）。
///
/// 未指定返回 `None`；缺少值或空值返回 `AppError::Args`；多次出现以最后一次为准。
pub fn parse_log_level_arg<I: IntoIterator<Item = String>>(
    args: I,
) -> Result<Option<String>, AppError> {
    let mut iter = args.into_iter();
    let _program = iter.next();
    let mut level: Option<String> = None;
    while let Some(arg) = iter.next() {
        if arg == "--log-level" {
            match iter.next() {
                Some(value) if !value.trim().is_empty() => level = Some(value),
                _ => {
                    return Err(AppError::Args(
                        "--log-level 缺少级别参数（用法：karst --log-level <level>）".to_owned(),
                    ));
                }
            }
        } else if let Some(rest) = arg.strip_prefix("--log-level=") {
            if rest.trim().is_empty() {
                return Err(AppError::Args(
                    "--log-level= 缺少级别（用法：karst --log-level=<level>）".to_owned(),
                ));
            }
            level = Some(rest.to_owned());
        }
    }
    Ok(level)
}

#[cfg(test)]
#[path = "args_tests.rs"]
mod tests;
