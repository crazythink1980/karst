//! `karst-clipper`：Joplin Data API 兼容的本地剪藏桥（仅剪藏所需子集）。
//!
//! M6a 实现独立 HTTP 服务（hyper 1.x 手写最小路由，不引入 axum）：
//! - 绑定 `127.0.0.1:41184..=41194` 自动协商端口；`ClipperStatus` 描述运行状态；
//! - token 校验（query `?token=`，常量时间比较，缺失/错误 → 403）；
//! - `/ping`、`/notes`（列表/创建/单篇/更新/删除）、`/folders`、`/tags` 子集；
//! - 确定性 HTML→Markdown 清洗复用 `karst_markdown`（script/style/noscript、隐藏元素、
//!   危险链接过滤）；
//! - 写入通过 [`ClipSink`] trait 注入：M6a 使用内存 `MockSink`，M6b 由 `karst-app` 实现。
//!
//! 依赖边界：只依赖 `karst-core`、纯函数 `karst-markdown` 与 HTTP/日志基础设施；
//! 不依赖 `karst-vault` / `karst-ui` / `karst-editor` / `karst-index` / `karst-shell`。

pub mod mock;
pub mod server;
pub mod sink;

mod images;
pub use mock::MockSink;
pub use server::{
    ClipperConfig, ClipperHandle, ClipperServer, ClipperStatus, DEFAULT_PORT, MAX_BODY_BYTES,
    MAX_PORT, UNFILED_FOLDER_ID,
};
pub use sink::{ClipError, ClipFolder, ClipRecord, ClipSink, ClipSummary};
