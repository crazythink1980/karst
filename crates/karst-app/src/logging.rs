//! M6a 结构化日志初始化：`RUST_LOG` 优先，`--log-level` 可覆盖；输出到 stderr。
//!
//! 仅 clipper 等关键路径使用 tracing；未接入的 `eprintln!` 保留为兜底。

use tracing_subscriber::EnvFilter;

/// 初始化全局 tracing subscriber（重复调用安全：已初始化时忽略）。
///
/// - `level` 为 `--log-level` 参数；显式传入时覆盖 `RUST_LOG`；
/// - 否则读取 `RUST_LOG`，未设置/解析失败时默认 `info`；
/// - 过滤器语法遵循 `tracing_subscriber::EnvFilter`。
pub fn init(level: Option<&str>) {
    let filter = match level.map(str::trim).filter(|value| !value.is_empty()) {
        Some(level) => EnvFilter::new(resolve_filter(Some(level), None)),
        None => EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| EnvFilter::new(resolve_filter(None, None))),
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}

/// 解析过滤器来源（供单测与文档说明）：显式 level 优先，其次 `RUST_LOG`，最后 `info`。
pub(crate) fn resolve_filter(level: Option<&str>, rust_log: Option<&str>) -> String {
    if let Some(level) = level.map(str::trim).filter(|value| !value.is_empty()) {
        return level.to_owned();
    }
    rust_log
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("info")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_level_overrides_rust_log_and_defaults_to_info() {
        assert_eq!(resolve_filter(Some("debug"), Some("warn")), "debug");
        assert_eq!(resolve_filter(Some("  "), Some("warn")), "warn");
        assert_eq!(
            resolve_filter(None, Some("karst_clipper=debug")),
            "karst_clipper=debug"
        );
        assert_eq!(resolve_filter(None, None), "info");
        assert_eq!(resolve_filter(None, Some("  ")), "info");
    }
}
