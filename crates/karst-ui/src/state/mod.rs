//! `karst-ui`：单栏编辑界面、侧边栏、搜索、自动保存、冲突处理与界面状态。

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use karst_core::{
    AiProposal, AiSource, EditorSelectionSnapshot, NoteId, NoteSummary, NotebookInfo, ProposalId,
    SearchHit,
};
use karst_editor_egui::EditorView;
use karst_editor_egui::WindowHost;

use crate::backend::{AiConfigView, Intent};
use crate::design::{DesignTokens, Theme};

mod actions;
mod ai;
mod ai_panel;
mod attachments;
mod find;
mod format;
mod init;
mod notebooks;
mod notes;
mod notes_ui;
mod outline;
mod palette;
mod persistence;
mod render;
mod search_query;
mod shortcuts;
mod sidebar;
mod sidebar_model;
mod wikilink;

#[cfg(test)]
mod tests;

pub use init::{init, init_async};
pub use render::render;

/// MVP 单窗口固定 window-id（多窗口见 DESIGN.md §6.2 之后里程碑）。
pub const WINDOW_ID: &str = "main";

/// 搜索防抖时长（毫秒）
pub const SEARCH_DEBOUNCE_MS: u64 = 300;
/// 自动保存防抖时长
pub const AUTO_SAVE_DEBOUNCE: Duration = Duration::from_millis(800);
/// 自动保存失败后的重试退避
pub const AUTO_SAVE_RETRY_DELAY: Duration = Duration::from_secs(5);
/// 笔记列表行高
const NOTE_ROW_HEIGHT: f32 = 48.0;
/// 最近文档 EditorView 缓存容量（含文档与撤销栈；移入缓存时释放可视化缓存）
const NOTE_CACHE_CAPACITY: usize = 2;

/// 右侧面板当前标签页。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RightPanelTab {
    #[default]
    Ai,
    Outline,
}

/// 设置弹窗左侧导航分区。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum SettingsSection {
    #[default]
    Appearance,
    General,
    Features,
}

/// 当前唯一允许显示的模态弹窗（M5.5b：模态互斥）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModalKind {
    Settings,
    Help,
    NewNotebook,
    Properties,
    DeleteNote,
    Rename,
    OrphanCleanup,
    Palette,
    AiProposal,
}

/// 提示（M1 默认静默保存；保留给后续提示使用）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub message: String,
    pub level: ToastLevel,
    pub created_at: Instant,
}

/// Toast 级别（M2.5）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Warn,
    Error,
}

/// 顶栏保存状态（M5.5b；无 Idle 状态，无当前笔记时不显示）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveState {
    Saved,
    Unsaved,
    Saving,
    Error(String),
    Conflict,
}

/// 外部修改未解决时的冲突状态。存在冲突时禁止自动保存、Ctrl+S、切换笔记与关闭 flush。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictState {
    pub note_id: NoteId,
    pub disk_path: PathBuf,
    pub reason: String,
    /// true 表示冲突来自外部删除；A 将关闭当前笔记而不是重载文件。
    pub is_deleted: bool,
}

/// M2 界面状态（M1 字段 + 侧边栏/搜索/自动保存）。
pub struct UiState {
    pub editor: EditorView,
    /// 当前主题（M2.5）
    pub theme: Theme,
    /// 当前主题派生的设计 token
    pub tokens: DesignTokens,
    /// Vault 根目录（解析 Markdown 图片相对路径；M3b）
    vault_root: Option<PathBuf>,
    /// 本帧已应用到 egui 的主题（用于切换检测）
    applied_theme: Option<Theme>,
    pub current_note_path: Option<PathBuf>,
    pub current_note_id: Option<NoteId>,
    pub error_message: Option<String>,
    /// 右下角 Toast 队列（按顺序显示，当前一条过期后出队）。
    pub toasts: VecDeque<Toast>,
    /// 顶栏保存状态（M5.5b）。
    pub save_state: SaveState,
    /// 当前笔记与磁盘版本的未解决冲突
    pub conflict: Option<ConflictState>,
    window_host: Arc<dyn WindowHost>,
    dirty: bool,
    /// 笔记列表（`init` 时 `list_notes`；`NoteList` 事件刷新）
    pub note_list: Vec<NoteSummary>,
    /// 笔记列表版本：任何 `note_list` 内容变化都必须递增（用于 SidebarModel 缓存失效）。
    pub(crate) note_list_revision: u64,
    /// 笔记本列表（`notes/` 下的文件夹，含图标）
    pub notebook_list: Vec<NotebookInfo>,
    /// 笔记本列表版本（SidebarModel 缓存失效）。
    pub(crate) notebook_list_revision: u64,
    /// 侧栏派生数据缓存（见 `sidebar_model.rs`）。
    pub(crate) sidebar_model: Option<sidebar_model::SidebarModel>,
    sidebar_model_key: Option<sidebar_model::SidebarModelKey>,
    #[cfg(test)]
    pub(crate) sidebar_model_build_count: usize,
    /// 侧栏折叠的笔记本（key 为笔记本名；空串表示根目录“未分类”）
    pub collapsed_notebooks: BTreeSet<String>,
    /// 侧栏搜索框是否展开（第一张图风格：搜索图标切换）
    pub search_open: bool,
    /// 新建笔记本弹窗状态
    pub(crate) new_notebook_open: bool,
    pub(crate) new_notebook_name: String,
    pub(crate) new_notebook_icon: String,
    pub(crate) new_notebook_needs_focus: bool,
    pub(crate) new_notebook_error: Option<String>,
    /// 侧边栏宽度（session 恢复初始值；每帧从 `SidePanel` 实际宽度更新）
    pub sidebar_width: f32,
    /// 搜索框内容
    pub search_query: String,
    /// 搜索结果；`None` 表示显示笔记列表
    pub search_results: Option<Vec<SearchHit>>,
    /// 侧栏搜索结果打开笔记后的关键词高亮（与查找浮层互不共享状态）。
    pub(crate) search_highlight_query: Option<String>,
    pub(crate) search_highlight_key: Option<(String, u64)>,
    pub(crate) search_highlight_matches: Vec<find::FindMatch>,
    /// 等待目标笔记安装后应用的关键词高亮（`(目标路径, 关键词)`）。
    pub(crate) pending_search_highlight: Option<(PathBuf, String)>,
    /// 搜索结果键盘导航当前选中项（0-based，列表非空时生效）。
    pub(crate) search_result_selected: usize,
    /// 本帧需要把搜索结果列表滚动到选中项（键盘上下移动后设置一次）。
    pub(crate) search_result_scroll_to: Option<usize>,
    /// 当前笔记内查找替换（第二批 A）。
    pub(crate) find_open: bool,
    pub(crate) find_query: String,
    pub(crate) find_replace: String,
    pub(crate) find_case_sensitive: bool,
    /// 是否展开替换行（Ctrl/Cmd+F 默认隐藏；搜索图标或 Ctrl/Cmd+H 切换）。
    pub(crate) find_replace_visible: bool,
    pub(crate) find_matches: Vec<find::FindMatch>,
    pub(crate) find_current: usize,
    pub(crate) find_last_key: Option<(String, bool, u64)>,
    pub(crate) find_original_cursor: Option<EditorSelectionSnapshot>,
    pub(crate) find_needs_focus: Option<find::FindFocus>,
    pub(crate) find_focused: bool,
    /// 下一个搜索请求 id（单调递增）
    pub next_search_request_id: u64,
    /// 当前等待中的搜索请求 id；过期结果直接丢弃
    pub pending_search_request_id: Option<u64>,
    /// 搜索防抖 deadline（帧检查）
    pub search_deadline: Option<Instant>,
    /// 搜索框本帧是否持有焦点（IME 允许状态需要，见 render 末尾）
    pub search_focused: bool,
    /// 搜索 `@`/`#` 自动补全当前选中项。
    pub(crate) search_suggestion_selected: usize,
    /// 用户按 Esc 关闭本次补全弹窗；查询再次变化时重置。
    pub(crate) search_completion_dismissed: bool,
    /// 上一帧补全弹窗是否可见（用于首次出现时请求一次重绘）。
    pub(crate) search_completion_visible: bool,
    /// 顶栏主题按钮矩形（测试定位用）
    theme_button_rect: Option<egui::Rect>,
    /// 搜索框矩形（逻辑像素，供 IME 候选窗定位）
    search_ime_rect: Option<egui::Rect>,
    /// 标签筛选（运行期状态，不持久化）
    pub tags_filter: Vec<String>,
    /// 最后一次文档变更时刻（供 shell 的自动保存定时器读；`auto_save` 成功后清）
    pub last_doc_changed: Option<Instant>,
    /// 自动保存失败后的重试 deadline
    pub auto_save_retry_at: Option<Instant>,
    /// 最近一次后台 `submit` 记录（测试观察用）
    pub(crate) submitted: Vec<Intent>,
    /// 当前文档派生标题缓存（文档 revision + 标题）；避免每帧解析首个块。
    derived_title_cache: Option<(u64, String)>,
    /// 最近文档缓存（LRU，保留 EditorView 撤销栈/滚动位置与未保存标记）。
    note_cache: Vec<(PathBuf, EditorView, bool)>,
    /// 等待后台打开结果的请求。
    pending_open: Option<PendingOpen>,
    /// 后台打开请求 id（单调递增）。
    next_open_request_id: u64,
    /// 异步初始化时待笔记加载完成后恢复的光标/选区。
    pending_restore_cursor: Option<EditorSelectionSnapshot>,
    /// 命令面板（M5）：是否打开、查询与选中项。
    pub(crate) palette_open: bool,
    pub(crate) palette_query: String,
    pub(crate) palette_selected: usize,
    palette_needs_focus: bool,
    /// 待确认删除的孤儿附件（相对 vault 路径）；`None` 表示无弹窗。
    pub(crate) orphan_attachments: Option<Vec<PathBuf>>,
    /// Wikilink 补全候选（M5）。
    pub(crate) wikilink_suggestions: Vec<String>,
    pub(crate) wikilink_selected: usize,
    pub(crate) wikilink_popup_open: bool,
    /// M5.5a：待确认删除的笔记。
    pub(crate) confirm_delete_note: Option<NoteId>,
    /// M5.5a：当前笔记属性弹窗（title/tags/source_url）。
    pub(crate) properties_open: bool,
    pub(crate) properties_needs_focus: bool,
    pub(crate) properties_title: String,
    pub(crate) properties_tags: Vec<String>,
    pub(crate) properties_tag_input: String,
    pub(crate) properties_source_url: String,
    /// M5.5a：重命名标题弹窗（当前笔记走 SetMeta，非当前走 Backend）。
    pub(crate) rename_note_id: Option<NoteId>,
    pub(crate) rename_title: String,
    pub(crate) rename_needs_focus: bool,
    /// M5.5a：侧栏键盘焦点与选中笔记。
    pub sidebar_focused: bool,
    pub sidebar_selected: Option<NoteId>,
    /// M5.5：设置弹窗（M5.5b 范围，已提前落地，冻结不扩展）。
    pub(crate) settings_open: bool,
    pub(crate) settings_section: SettingsSection,
    /// 剪藏设置页：起始端口输入、token（仅在设置页打开/操作后读取）与重新生成确认状态。
    pub(crate) clipper_port_input: String,
    pub(crate) clipper_token: String,
    pub(crate) clipper_token_loaded: bool,
    pub(crate) clipper_regenerate_confirm: bool,
    /// 快捷键与帮助独立弹窗。
    pub(crate) help_open: bool,
    /// M7a：当前待确认的 AI 提案（diff 卡片模态；接受/拒绝/关闭都会清除）。
    pub(crate) ai_proposal: Option<PendingAiProposal>,
    /// M7a：已发出、等待后台返回的 AI 请求基线版本（note_id, revision）。
    pub(crate) ai_request: Option<(NoteId, u64)>,
    /// M7b：非当前笔记的待查看 AI 提案（剪藏自动生成后打开该笔记时展示）。
    pub(crate) pending_ai_proposals: HashMap<NoteId, PendingAiProposal>,
    /// M7b：设置页 AI 配置缓存（打开设置/保存后加载）。
    pub(crate) ai_config: AiConfigView,
    pub(crate) ai_config_loaded: bool,
    /// M7c：右侧 AI 面板是否展开（默认折叠；开合状态写 session）。
    pub(crate) right_panel_open: bool,
    /// 右侧面板当前标签页（AI 提案 / 大纲）。
    pub(crate) right_panel_tab: RightPanelTab,
    /// M7c：AI 提案历史（全局最多 20 条；只保留摘要/来源/结果状态）。
    pub(crate) ai_proposal_history: VecDeque<AiProposalHistoryEntry>,
    /// 正在后台生成 AI 建议的笔记集合（用于持续“AI 生成中…”UI 指示）。
    pub(crate) ai_inflight: std::collections::HashSet<NoteId>,
    /// 上一帧是否已有模态打开（用于打开瞬间清除背景焦点）。
    pub(crate) modal_was_open: bool,
}

/// M7c：AI 提案历史结局状态（待确认中的提案不进入历史，只存在于 pending / active）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AiProposalStatus {
    Accepted,
    Rejected,
    Expired,
    Invalid,
}

impl AiProposalStatus {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Accepted => "已接受",
            Self::Rejected => "已拒绝",
            Self::Expired => "已过期",
            Self::Invalid => "无效",
        }
    }
}

/// M7c：AI 提案历史记录（只读展示；重启后清空）。
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AiProposalHistoryEntry {
    pub note_id: NoteId,
    pub proposal_id: ProposalId,
    pub summary: String,
    pub source: AiSource,
    pub status: AiProposalStatus,
}

/// M7c：全局提案历史容量上限（超出丢弃最旧记录）。
pub(crate) const AI_PROPOSAL_HISTORY_CAPACITY: usize = 20;

/// M7a：待确认 AI 提案及其基线文档版本（用于检测提案过期）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingAiProposal {
    pub note_id: NoteId,
    pub proposal: AiProposal,
    pub base_revision: u64,
}

impl UiState {
    /// 当前是否打开任意模态弹窗（用于遮罩、快捷键门控与 IME）。
    pub fn has_modal(&self) -> bool {
        self.active_modal().is_some()
    }

    /// 当前活跃弹窗；若历史状态意外同时存在多个，按危险确认优先返回一个。
    pub(crate) fn active_modal(&self) -> Option<ModalKind> {
        if self.confirm_delete_note.is_some() {
            Some(ModalKind::DeleteNote)
        } else if self.orphan_attachments.is_some() {
            Some(ModalKind::OrphanCleanup)
        } else if self.palette_open {
            Some(ModalKind::Palette)
        } else if self.ai_proposal.is_some() {
            Some(ModalKind::AiProposal)
        } else if self.properties_open {
            Some(ModalKind::Properties)
        } else if self.rename_note_id.is_some() {
            Some(ModalKind::Rename)
        } else if self.new_notebook_open {
            Some(ModalKind::NewNotebook)
        } else if self.settings_open {
            Some(ModalKind::Settings)
        } else if self.help_open {
            Some(ModalKind::Help)
        } else {
            None
        }
    }

    /// 关闭所有弹窗与弹出菜单（打开新弹窗前调用，保证模态互斥）。
    pub(crate) fn close_all_modals(&mut self) {
        self.settings_open = false;
        self.help_open = false;
        self.new_notebook_open = false;
        self.new_notebook_error = None;
        self.properties_open = false;
        self.confirm_delete_note = None;
        self.rename_note_id = None;
        self.orphan_attachments = None;
        self.palette_open = false;
        self.ai_proposal = None;
        self.wikilink_popup_open = false;
        self.wikilink_suggestions.clear();
    }

    /// 打开设置弹窗（先关闭其它弹窗）。
    pub(crate) fn open_settings(&mut self) {
        self.close_all_modals();
        self.settings_open = true;
        self.settings_section = SettingsSection::default();
        self.clipper_port_input.clear();
        self.clipper_token_loaded = false;
        self.clipper_regenerate_confirm = false;
        self.ai_config_loaded = false;
    }

    /// 打开快捷键与帮助独立弹窗（先关闭其它弹窗）。
    pub(crate) fn open_help(&mut self) {
        self.close_all_modals();
        self.help_open = true;
    }

    /// 打开新建笔记本弹窗（先关闭其它弹窗）。
    pub(crate) fn open_new_notebook(&mut self) {
        self.close_all_modals();
        self.new_notebook_open = true;
        self.new_notebook_name.clear();
        self.new_notebook_icon = "folder".to_owned();
        self.new_notebook_needs_focus = true;
        self.new_notebook_error = None;
    }

    /// 打开命令面板（先关闭其它弹窗）。
    pub(crate) fn open_palette(&mut self) {
        self.close_all_modals();
        self.palette_open = true;
        self.palette_query.clear();
        self.palette_selected = 0;
        self.palette_needs_focus = true;
    }

    /// 追加一条 Toast（最多保留 5 条，按顺序显示）。
    pub fn push_toast(&mut self, message: impl Into<String>, level: ToastLevel) {
        self.toasts.push_back(Toast {
            message: message.into(),
            level,
            created_at: Instant::now(),
        });
        while self.toasts.len() > 5 {
            self.toasts.pop_front();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingOpen {
    request_id: u64,
    path: PathBuf,
}
