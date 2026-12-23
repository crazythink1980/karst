//! `karst-clipper`：Joplin Data API 兼容的本地剪藏桥（仅剪藏所需子集）。
//!
//! 职责（DESIGN.md §4.2）：axum 本地 HTTP 服务（`127.0.0.1:41184–41194` 自动协商）、
//! token 校验、实现 `/ping`、`/notes`、`/folders`、`/tags` 子集，把请求翻译为
//! `Command` 批次（不直接写 `.md`）。
//!
//! 只允许依赖 `karst-core`。当前状态：M0 空壳（仅 crate 文档注释，无实现）。
