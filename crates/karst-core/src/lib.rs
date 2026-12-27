//! `karst-core`：Karst 的纯数据类型与接口定义。
//!
//! 职责（DESIGN.md §4.2）：`Document`、`Block`、`BlockKind`、`NoteId`、`BlockId`、
//! `Cursor`、`Selection`、`Command`、`CommandEffect`、`CommandHandler` trait、
//! `AppliedRecord` 等纯数据类型；`KarstError`；`Frontmatter`；内容哈希。
//!
//! 不读写文件、不依赖任何 GUI 框架或异步运行时。
//! M0 Step 2 已实现：类型、trait 定义、`fnv1a64` 与内容哈希、BlockId 内容匹配算法
//! （§7.5）、`Frontmatter` + `yaml_bridge`、`NoteId` 生成/解析、`KarstError`。

// 重新导出 serde_json：下游（如 karst-editor）通过 `karst_core::serde_json` 访问
// `Command::SetMeta` 的 `Value` 类型，无需各自声明 serde_json 依赖（DESIGN.md §4.1 依赖边）。
pub use serde_json;

pub mod ai;
pub mod block;
pub mod command;
pub mod cursor;
pub mod document;
pub mod error;
pub mod frontmatter;
pub mod handler;
pub mod hash;
pub mod ids;
pub mod matching;
pub mod note;
pub mod search;
pub mod session;
pub mod yaml_bridge;

pub use ai::{
    AI_MARKER, AiProposal, AiSource, DiffHunk, DiffOp, ProposalId, append_ai_marker,
    document_content_hash, has_ai_marker, kind_supports_ai_marker, remove_ai_markers_commands,
    strip_ai_marker, visible_char_len,
};
pub use block::{Block, BlockKind, CalloutKind, content_hash, kind_tag};
pub use command::{Command, CommandEffect, InlineKind};
pub use cursor::{Cursor, EditorSelectionSnapshot, Selection};
pub use document::Document;
pub use error::KarstError;
pub use frontmatter::{
    Frontmatter, datetime_from_unix_millis, format_rfc3339, now_utc, parse_rfc3339_utc,
    unix_millis_from_datetime,
};
pub use handler::{AppliedRecord, CommandHandler};
pub use hash::fnv1a64;
pub use ids::{BlockId, NoteId};
pub use matching::{match_block_ids, match_block_ids_with_batch_alloc};
pub use note::{NoteSummary, NotebookInfo, ParsedNote};
pub use search::SearchHit;
pub use session::{SessionState, WindowSession};
