//! `karst-app`：二进制入口与应用编排（M2 完成）。
//!
//! 职责（DESIGN.md §4.2）：
//! - [`run`]：解析 `--vault` → `karst_vault::resolve_vault_path` → `Vault::open` →
//!   打开索引 → 启动重建/对账 → [`startup::replay_journals`] → 构造 [`App`]
//!   （实现 `karst_ui::Backend`）→ `karst_shell::run`；
//! - [`App`]：tokio runtime、SQLite 索引、`VaultWatcher` 消费、`open_note`（索引恢复 BlockId）、
//!   `first_or_create_note_path`、`load_session`/`save_session`、`record_applied`（journal 追加）、
//!   `save_note_now`（当前路径 + `.state` + 清 journal + 更新索引）、`submit`/`poll_events`；
//! - 无子命令（`karst show` 已取消，DESIGN §6.5）；M6a 起 `--log-level`/`RUST_LOG` 初始化
//!   `tracing`（关键路径 clipper 启用，其余 `eprintln!` 保留兜底）。
//!
//! 依赖：`karst-core`、`karst-editor`、`karst-vault`、`karst-index`、`karst-ui`、`karst-shell`、`tokio`；
//! 不依赖 `egui`/`winit`/`eframe`；不依赖 `clipper`/`ai`/`sync`（M3+）。
//! `main.rs` 只调用 [`run`]，把错误打印到 stderr 并以退出码 1 结束。

mod ai_provider;
pub mod app;
pub mod args;
mod backend;
mod clip_sink;
pub mod error;
mod events;
mod gate;
pub mod logging;
pub mod startup;
mod writer;

#[cfg(test)]
mod test_support;

use std::sync::Arc;

pub use app::App;
pub use error::AppError;

/// 应用入口逻辑（`main.rs` 调用）。
pub fn run() -> Result<(), AppError> {
    // 1. 解析 --vault / --log-level（手写；无子命令），并尽早初始化结构化日志
    let raw_args: Vec<String> = std::env::args().collect();
    let cli_vault = args::parse_vault_arg(raw_args.clone())?;
    let log_level = args::parse_log_level_arg(raw_args)?;
    logging::init(log_level.as_deref());
    // 2. 定位 Vault（--vault > KARST_VAULT > XDG_DATA_HOME > HOME > 报错）
    let vault_path = karst_vault::resolve_vault_path(cli_vault.as_deref())?;
    // 3. 打开（必要时创建目录结构）
    let vault = karst_vault::Vault::open(vault_path)?;
    // 4. 打开索引（`.karst/index.db`；schema 不匹配时 IndexDb::open 内部 DROP 重建）
    let index = karst_index::IndexDb::open(&vault.karst_dir().join("index.db"))
        .map_err(|e| AppError::Index(e.to_string()))?;
    // 5. 组装应用层并启动 shell；索引重建/对账与 journal 回放在 App 内后台执行，
    //    窗口先显示，读取路径在启动 gate 上等待完成。
    let app = Arc::new(App::new(vault, index)?);
    karst_shell::run(app)?;
    Ok(())
}
