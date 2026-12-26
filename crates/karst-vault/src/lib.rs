//! `karst-vault`：Vault 文件系统读写（真相源落盘层）。
//!
//! 职责（DESIGN.md §4.2）：`.md` 读写（复用 `karst-markdown` 的解析/序列化）、
//! 原子写入（`atomic`）、`journal` 追加/读取/清空与缓冲写入（`BufferedJournal`）、
//! `session` 读写、Vault 路径定位（`paths`）。
//!
//! 不解析块结构之外的内容；不发起命令（命令流由 `karst-editor::DocHandler` 负责）。
//!
//! 依赖说明（DESIGN.md §4.1）：本 crate 只依赖 `karst-core` 与纯函数库 `karst-markdown`
//! （`parse_markdown` / `serialize_markdown` 等），**不依赖** `karst-editor` 的
//! `DocHandler`、`UndoStack`、`BlockIdAllocator`、`MemoryLayoutCache` 等状态机/运行时类型。
//!
//! M2 已实现：`.state` 提交标记与 BlockId 映射（md 哈希、journal 单调 seq/指纹、
//! `block_ids`、`next_block_id`）、`VaultWatcher`（notify 监听、多 hash 自身写入登记、
//! 消费任务二次判定、不依赖 tokio）、`write_note` 返回内容哈希。
//! 仍不做 slug（文件名直接用 NoteId）。

pub mod atomic;
pub mod config;
pub mod error;
pub mod journal;
pub mod notify;
pub mod paths;
pub mod session;
pub mod vault;

#[cfg(test)]
mod test_support;

pub use atomic::{atomic_write, atomic_write_private};
pub use config::{AiSettings, AppConfig, ClipperSettings};
pub use error::VaultError;
pub use journal::{BufferedJournal, JournalEntry, JournalState};
pub use notify::{FileEvent, VaultWatcher};
pub use paths::{resolve_vault_path, resolve_vault_path_with};
pub use session::{SessionState, WindowSession};
pub use vault::{NoteSummary, Vault};
