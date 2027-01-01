//! `Backend`：UI 层与应用层之间的唯一接口（DESIGN.md §4.3，M2 版）。
//!
//! `karst-ui` 不依赖 `karst-vault`/`karst-index`/...：所有文件/DB/会话操作都经此 trait，
//! 由 `karst-app` 实现。`SessionState`/`NoteSummary`/`SearchHit` 定义在 `karst-core`
//! （M1/M2 从 vault/index 移入），因此这里不需要 `karst-vault`/`karst-index` 依赖。
//!
//! M1 调整（已确认）：没有 `flush_all_sync`；关闭前保存由 [`crate::UiState::flush`] 完成
//! （保存当前笔记 → 写 session）。
//! M2：新增 `list_notes`（同步，`init` 里调一次）；`Intent`/`BackendEvent` 加变体；
//! `search` 走 `submit(Intent::Search)` 异步（SQLite 查询不阻塞 UI 帧）。

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use karst_core::{
    AiProposal, Block, Command, Document, Frontmatter, NoteId, NoteSummary, NotebookInfo,
    SearchHit, SessionState,
};
use karst_editor::BlockIdAllocator;

/// UI 层错误（字符串包装；应用层把 `VaultError`/其它错误转成它）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiError(pub String);

impl UiError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for UiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UiError {}

/// UI 层发往后台的任务意图（M2）。
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    /// 全文搜索（`karst-ui` 侧 300ms 防抖后发送；`request_id` 用于丢弃过期结果）
    ///
    /// `allowed_note_ids`：`@笔记本` / `#标签` 过滤得到的笔记白名单（`None` 表示不过滤）；
    /// 索引层需先按白名单过滤再取前 50 条，避免先 limit 后过滤造成结果缺失。
    Search {
        query: String,
        request_id: u64,
        allowed_note_ids: Option<Vec<NoteId>>,
    },
    /// 后台打开一篇笔记（`request_id` 用于丢弃过期结果；结果经 `NoteLoaded` 回传）
    OpenNote { path: PathBuf, request_id: u64 },
    /// 无 session 时的首次打开：后台选最新笔记，没有则创建空笔记（结果经 `NoteLoaded` 回传）
    OpenInitialNote { request_id: u64 },
    /// 重扫 `notes/` 刷新笔记列表（结果经 `BackendEvent::NoteList` 回传）
    RefreshNoteList,
    /// 为指定笔记生成 AI 排版建议（M7c：手动请求携带编辑器快照；auto 表示剪藏自动触发，
    /// 由后台读取磁盘快照）
    RequestAiProposal {
        note_id: NoteId,
        auto: bool,
        snapshot: Option<Document>,
    },
}

/// 外部文件事件类别（修改包含创建/变更；删除单独区分）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Modified,
    Removed,
}

/// 后台任务回传给 UI 的事件（M2；`SearchHit.score` 是 f32，故只有 PartialEq）。
#[derive(Clone, Debug, PartialEq)]
pub enum BackendEvent {
    /// 笔记列表刷新完成
    NoteList(Vec<NoteSummary>),
    /// 全文搜索结果（带请求 id；错误经 `result` 回传，不再静默变成空列表）
    SearchResults {
        request_id: u64,
        result: Result<Vec<SearchHit>, String>,
    },
    /// 索引进度（全量重建中）
    IndexProgress { done: usize, total: usize },
    /// 索引就绪（全量重建完成）
    IndexReady,
    /// 笔记被外部修改（notify 事件；UI 按 §10.5 三态矩阵处理）
    NoteChangedExternally {
        note_id: NoteId,
        path: PathBuf,
        kind: ChangeKind,
    },
    /// 冲突提示（当前笔记有脏编辑且被外部修改）
    Conflict { note: NoteId, reason: String },
    /// 后台打开笔记完成（失败时保留当前视图，由 UI 显示错误）
    NoteLoaded {
        request_id: u64,
        path: PathBuf,
        result: Result<(Document, BlockIdAllocator), UiError>,
    },
    /// 后台保存成功（异步保存路径；用于顶栏 SaveStatus 从“保存中”回到“已保存”）
    Saved { note_id: NoteId, path: PathBuf },
    /// 后台保存失败（异步保存路径；`note_id` 用于判断是否仍是当前笔记）
    SaveFailed {
        note_id: NoteId,
        path: PathBuf,
        error: String,
    },
    /// 剪藏新建成功（M6b；UI 显示 Toast 并刷新列表；M7 可在此接入 AI 建议）
    ClipImported { note_id: NoteId },
    /// AI 提案生成完成（M7a：UI 校验后在 diff 卡片中展示，等待用户接受/拒绝）
    AiProposalReady {
        note_id: NoteId,
        proposal: AiProposal,
    },
    /// AI 建议不可用/无建议/生成失败（M7a：Toast 提示，不改变文档）
    AiProposalUnavailable { note_id: NoteId, reason: String },
    /// 一次 AI 请求已结束（无论成功/失败/静默跳过；M7c 用于清除持续“生成中”指示）
    AiRequestFinished { note_id: NoteId },
}

/// 后台任务完成后用于唤醒 UI 重绘的回调（`Shell::run` 注入）。
///
/// `Shell` 用 `EventLoopProxy::send_event(ShellEvent::Wake)` 实现；
/// `karst-app` 的后台任务（搜索/notify 消费）完成后调用它唤醒事件循环。
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// 笔记存储能力（M5.5a）：新建/删除/重命名/打开垃圾箱。
pub trait NoteStore: Send + Sync {
    /// 新建一篇空笔记，返回 `(NoteId, 路径)`；默认实现返回不支持错误。
    fn create_new_note(&self) -> Result<(NoteId, PathBuf), UiError> {
        Err(UiError::new("当前后端不支持新建笔记"))
    }

    /// 在指定笔记本（`None` 为当前/默认笔记本）内新建空笔记。
    fn create_new_note_in_notebook(
        &self,
        notebook: Option<&str>,
    ) -> Result<(NoteId, PathBuf), UiError> {
        if notebook.is_some() {
            return Err(UiError::new("当前后端不支持指定笔记本"));
        }
        self.create_new_note()
    }

    /// 列出 `notes/` 下的笔记本（文件夹）。
    fn list_notebooks(&self) -> Result<Vec<NotebookInfo>, UiError> {
        Ok(Vec::new())
    }

    /// 创建笔记本文件夹并指定图标。
    fn create_notebook(&self, _name: &str, _icon: &str) -> Result<NotebookInfo, UiError> {
        Err(UiError::new("当前后端不支持新建笔记本"))
    }

    /// 删除笔记（移入 `.karst/trash/`，不永久删除，不删附件）。
    fn delete_note(&self, _note_id: &NoteId) -> Result<(), UiError> {
        Err(UiError::new("当前后端不支持删除笔记"))
    }

    /// 只修改笔记 frontmatter 标题，不移动文件。
    fn rename_note_title(&self, _note_id: &NoteId, _new_title: &str) -> Result<(), UiError> {
        Err(UiError::new("当前后端不支持重命名笔记标题"))
    }

    /// 打开 `.karst/trash/` 目录（恢复入口提示）。
    fn open_trash_dir(&self) -> Result<(), UiError> {
        Err(UiError::new("当前后端不支持打开垃圾箱目录"))
    }

    /// 在文件管理器中显示笔记文件（打开所在目录）。
    fn reveal_note_in_file_manager(&self, _path: &Path) -> Result<(), UiError> {
        Err(UiError::new("当前后端不支持在文件管理器中显示笔记"))
    }

    /// 用系统默认程序打开外部 URL（`http/https/mailto`；UI 侧已做 scheme 校验）。
    fn open_url(&self, _url: &str) -> Result<(), UiError> {
        Err(UiError::new("当前后端不支持打开链接"))
    }
}

/// 笔记元数据注解能力（M5.5a）：当前打开笔记由编辑器 `SetMeta` 批次处理，
/// 这些方法用于非当前笔记/后续剪藏与 AI 的持久化更新。
pub trait Annotations: Send + Sync {
    fn set_tags(&self, _note_id: &NoteId, _tags: Vec<String>) -> Result<(), UiError> {
        Err(UiError::new("当前后端不支持设置标签"))
    }

    fn set_property(
        &self,
        _note_id: &NoteId,
        _key: &str,
        _value: karst_core::serde_json::Value,
    ) -> Result<(), UiError> {
        Err(UiError::new("当前后端不支持设置笔记属性"))
    }
}

/// 剪藏服务状态（UI 面向；`karst-app` 从 `karst-clipper` 转换）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClipperStatus {
    pub running: bool,
    pub port: Option<u16>,
    /// 启动失败/停用原因；正常停止为 `None`。
    pub reason: Option<String>,
}

impl ClipperStatus {
    pub fn stopped() -> Self {
        Self::default()
    }

    pub fn disabled(reason: impl Into<String>) -> Self {
        Self {
            running: false,
            port: None,
            reason: Some(reason.into()),
        }
    }
}

/// 剪藏服务生命周期控制（M6b；`Backend` 的 supertrait）。
///
/// 非剪藏后端（如 bench/mock 的通用实现）可使用默认实现；`karst-app::App` 实现真实控制。
pub trait ClipperControl: Send + Sync {
    fn start_clipper(&self) -> Result<ClipperStatus, UiError> {
        Err(UiError::new("当前后端不支持剪藏服务"))
    }

    fn stop_clipper(&self) -> Result<ClipperStatus, UiError> {
        Err(UiError::new("当前后端不支持剪藏服务"))
    }

    fn clipper_status(&self) -> ClipperStatus {
        ClipperStatus::default()
    }

    /// 读取当前完整 token（设置页显示前 8 位/复制时调用；不随状态查询高频调用）。
    fn clipper_token(&self) -> Result<String, UiError> {
        Err(UiError::new("当前后端不支持剪藏服务"))
    }

    fn regenerate_clipper_token(&self) -> Result<String, UiError> {
        Err(UiError::new("当前后端不支持剪藏服务"))
    }

    fn set_clipper_port(&self, _port: Option<u16>) -> Result<ClipperStatus, UiError> {
        Err(UiError::new("当前后端不支持剪藏服务"))
    }
}

/// AI 提供方（M7b 设置页；`mock` 仅配置文件/测试使用，不在 UI 暴露）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AiMode {
    #[default]
    Off,
    Ollama,
    Remote,
}

/// UI 面向的 AI 配置（M7b；由 `karst-app` 映射到 `config.json` 的 `ai`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiConfigView {
    pub mode: AiMode,
    pub ollama_host: String,
    pub ollama_model: String,
    pub remote_base_url: String,
    pub remote_model: String,
    pub remote_api_key: String,
    pub auto_on_clip: bool,
}

impl Default for AiConfigView {
    fn default() -> Self {
        Self {
            mode: AiMode::Off,
            ollama_host: "http://127.0.0.1:11434".to_owned(),
            ollama_model: String::new(),
            remote_base_url: String::new(),
            remote_model: String::new(),
            remote_api_key: String::new(),
            auto_on_clip: true,
        }
    }
}

/// AI 配置读写（M7b；`Backend` 的 supertrait；非 AI 后端使用默认不支持实现）。
pub trait AiControl: Send + Sync {
    fn ai_config(&self) -> Result<AiConfigView, UiError> {
        Err(UiError::new("当前后端不支持 AI 配置"))
    }

    fn set_ai_config(&self, _config: &AiConfigView) -> Result<(), UiError> {
        Err(UiError::new("当前后端不支持 AI 配置"))
    }
}

/// 应用层后端（`karst-app::App` 实现）。
pub trait Backend: Send + Sync + NoteStore + Annotations + ClipperControl + AiControl {
    /// 按路径同步打开一篇笔记：返回文档与初始 `BlockIdAllocator`
    /// （实现以空 old 调 `match_block_ids` 生成全部 BlockId）。
    fn open_note(&self, path: &Path) -> Result<(Document, BlockIdAllocator), UiError>;

    /// 没有可用 session 目标时选一篇要打开的笔记：返回 `notes/` 中 `updated` 最新的一篇；
    /// 若一篇都没有则新建空笔记（`Frontmatter::new()` + 空 `Paragraph`）写入并返回其路径。
    fn first_or_create_note_path(&self) -> Result<PathBuf, UiError>;

    /// 同步列出笔记摘要（M2：`init` 里调一次；列表不大可接受）。
    fn list_notes(&self) -> Result<Vec<NoteSummary>, UiError>;

    /// 同步读取 session（窗口生命周期路径必须同步完成）。
    fn load_session(&self, window_id: &str) -> Result<Option<SessionState>, UiError>;
    /// 同步写 session（原子写）。
    fn save_session(&self, window_id: &str, state: &SessionState) -> Result<(), UiError>;

    /// 主线程同步追加 journal 一行（以批次为单位，见 DESIGN.md §10.3）；
    /// 在命令批次 apply 成功后立即调用（M1 由 `EditorView` 调用方负责——见 `UiState`）。
    ///
    /// `next_block_id`：应用该批次后 `BlockId` 分配器的下一个值（`None` 表示不记录）；
    /// 回放时用它对齐分配器，避免 `SplitBlock`/撤销回退导致的 BlockId 序列漂移。
    fn record_applied(
        &self,
        note_id: &NoteId,
        batch: &[Command],
        next_block_id: Option<u64>,
    ) -> Result<(), UiError>;

    /// 立即写盘当前笔记（原子写 `.md` → 清对应 journal）。
    fn save_note_now(
        &self,
        note_id: &NoteId,
        path: &Path,
        fm: &Frontmatter,
        blocks: &[Block],
    ) -> Result<(), UiError>;

    /// 异步保存：默认退化为同步实现（便于测试/替代后端）；应用层投递后台写线程后立即返回。
    fn save_note_now_async(
        &self,
        note_id: &NoteId,
        path: &Path,
        fm: &Frontmatter,
        blocks: &[Block],
    ) -> Result<(), UiError> {
        self.save_note_now(note_id, path, fm, blocks)
    }

    /// 强制保存并覆盖磁盘（冲突处理「保留本地修改」路径用，跳过外部修改检测）。
    fn save_note_now_force(
        &self,
        note_id: &NoteId,
        path: &Path,
        fm: &Frontmatter,
        blocks: &[Block],
    ) -> Result<(), UiError> {
        self.save_note_now(note_id, path, fm, blocks)
    }

    /// 等待所有已投递的后台写入完成并同步 journal；关闭/显式保存路径使用。
    fn flush_pending(&self) -> Result<(), UiError> {
        Ok(())
    }

    /// 丢弃该笔记尚未写入 `.md` 的 journal（外部修改冲突选择「以磁盘版本重载」时使用）。
    /// 不修改磁盘上的 `.md`。
    fn discard_unsaved(&self, note_id: &NoteId) -> Result<(), UiError>;

    /// 非阻塞投递后台任务（M2：搜索/刷新列表经 tokio 任务执行）。
    fn submit(&self, intent: Intent);

    /// 注入 Waker（`Shell::run` 在事件循环创建后调用；后台任务完成后调 Waker 唤醒重绘）。
    fn set_waker(&self, waker: Waker);

    /// 主线程每帧调用，非阻塞取回后台结果。
    fn poll_events(&self) -> Vec<BackendEvent>;

    /// Vault 根目录（用于解析 Markdown 中 `attachments/...` 等相对图片路径）。
    ///
    /// 不支持附件的后端返回 `None`；编辑器会把相对路径图片降级为占位。
    fn vault_root(&self) -> Option<PathBuf> {
        None
    }

    /// 把附件字节写入 vault 的 `attachments/`（内容寻址/去重），返回相对 vault 的路径。
    ///
    /// 默认实现返回不支持错误，避免测试/替代后端必须实现附件存储。
    fn store_attachment(&self, _bytes: &[u8], _ext: &str) -> Result<PathBuf, UiError> {
        Err(UiError::new("当前后端不支持附件存储"))
    }

    /// 列出未被任何已保存笔记引用的附件（相对 vault 路径）；默认无附件。
    fn list_orphan_attachments(&self) -> Result<Vec<PathBuf>, UiError> {
        Ok(Vec::new())
    }

    /// 删除指定附件（仅接受 `attachments/<file>` 相对路径）；返回实际删除数量。
    fn delete_attachments(&self, _paths: &[PathBuf]) -> Result<usize, UiError> {
        Err(UiError::new("当前后端不支持附件清理"))
    }
}
