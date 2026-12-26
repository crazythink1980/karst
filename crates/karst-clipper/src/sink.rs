//! 剪藏适配层类型与写入抽象（`ClipSink`）。
//!
//! `karst-clipper` 只负责 Joplin HTTP 协议、鉴权与确定性清洗；真正的笔记持久化由
//! `karst-app` 在 M6b 实现 `ClipSink` 并注入。`ClipRecord` / `ClipSummary` 是
//! Joplin 适配层的数据形状（时间为 Unix 毫秒）。

use std::fmt;

use karst_core::{Block, Frontmatter, NoteId};

/// 剪藏文件夹（笔记本）项（`GET /folders`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipFolder {
    pub id: String,
    pub title: String,
    pub parent_id: Option<String>,
}

/// `GET /notes` 列表项。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipSummary {
    pub id: NoteId,
    pub title: String,
    /// Joplin 文件夹 id；首版 folders 不支持，恒为 `None`（响应输出空串）。
    pub parent_id: Option<String>,
    pub updated_time: i64,
    pub source_url: Option<String>,
}

/// 单篇剪藏笔记（`GET /notes/:id` 与 PUT 差异计算使用）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipRecord {
    pub id: NoteId,
    pub title: String,
    /// Markdown 正文。
    pub body: String,
    pub source_url: Option<String>,
    pub tags: Vec<String>,
    pub created_time: i64,
    pub updated_time: i64,
    pub user_created_time: i64,
    pub user_updated_time: i64,
    pub parent_id: Option<String>,
}

/// 剪藏桥错误；按类型映射 HTTP 状态码。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipError {
    /// 请求参数不合法（400）。
    InvalidInput(String),
    /// 笔记不存在（404）。
    NotFound,
    /// 笔记被外部修改/冲突（409）。
    Conflict(String),
    /// 存储/写入失败（500）。
    Storage(String),
    /// 剪藏服务未启用（503）。
    Disabled(String),
    /// 端口协商失败（503）。
    PortUnavailable(String),
}

impl ClipError {
    pub fn status_code(&self) -> u16 {
        match self {
            Self::InvalidInput(_) => 400,
            Self::NotFound => 404,
            Self::Conflict(_) => 409,
            Self::Storage(_) => 500,
            Self::Disabled(_) | Self::PortUnavailable(_) => 503,
        }
    }
}

impl fmt::Display for ClipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(message) => write!(f, "非法剪藏请求：{message}"),
            Self::NotFound => f.write_str("笔记不存在"),
            Self::Conflict(message) => write!(f, "剪藏冲突：{message}"),
            Self::Storage(message) => write!(f, "剪藏存储失败：{message}"),
            Self::Disabled(message) => write!(f, "剪藏服务未启用：{message}"),
            Self::PortUnavailable(message) => write!(f, "剪藏端口不可用：{message}"),
        }
    }
}

impl std::error::Error for ClipError {}

/// 剪藏桥写入/查询抽象：由 `karst-clipper` 定义，`karst-app` 实现。
///
/// 所有方法同步（与 `karst-ui::Backend` 一致）；HTTP handler 直接调用或可用
/// `tokio::task::spawn_blocking` 包装。
pub trait ClipSink: Send + Sync {
    /// 列出可用剪藏文件夹（Karst 笔记本）；首版为扁平列表（parent_id 恒为 None）。
    fn list_folders(&self) -> Result<Vec<ClipFolder>, ClipError>;

    /// 保存剪藏下载的图片到本地附件，返回 Markdown 可用的相对路径（如 `attachments/<hash>.png`）。
    fn store_image(&self, bytes: &[u8], ext: &str) -> Result<String, ClipError>;

    /// 按 `updated_time` 降序列出笔记；`limit=Some(n)` 最多返回 n 项。
    fn list_clips(&self, limit: Option<usize>) -> Result<Vec<ClipSummary>, ClipError>;

    /// 读取单篇笔记；不存在返回 `Ok(None)`。
    fn load_clip(&self, note_id: &NoteId) -> Result<Option<ClipRecord>, ClipError>;

    /// 一次原子写入新剪藏笔记（frontmatter + blocks + 索引由实现方保证）。
    fn create_clip(
        &self,
        notebook: Option<&str>,
        frontmatter: Frontmatter,
        blocks: Vec<Block>,
    ) -> Result<NoteId, ClipError>;

    /// 用目标 frontmatter + blocks 替换笔记内容（PUT 更新）。
    ///
    /// sink 内部负责 BlockId 复用、元数据比较与无变化 no-op、journal/冲突检查；
    /// 存在未落盘编辑等冲突时返回 `ClipError::Conflict`。
    fn update_clip(
        &self,
        note_id: &NoteId,
        frontmatter: Frontmatter,
        blocks: Vec<Block>,
    ) -> Result<(), ClipError>;

    /// 删除剪藏笔记（M6b 走 `.karst/trash/`；MockSink 直接移除）。
    fn delete_clip(&self, note_id: &NoteId) -> Result<(), ClipError>;

    /// 快速存在性检查（`load_clip(...).is_some()` 的等价快捷路径）。
    fn note_exists(&self, note_id: &NoteId) -> Result<bool, ClipError>;

    /// 剪藏创建成功后的异步钩子（M6 为 no-op / 事件入队，M7 触发 AI 排版建议）。
    fn notify_clip_imported(&self, note_id: &NoteId);
}
