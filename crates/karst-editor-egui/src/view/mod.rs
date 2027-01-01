//! `EditorView`：编辑器内核的 egui 视图。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use egui::{Pos2, Vec2};
use karst_core::{
    Block, BlockId, BlockKind, Command, CommandEffect, Cursor, Document, EditorSelectionSnapshot,
    fnv1a64, strip_ai_marker, visible_char_len,
};
use karst_editor::{
    BlockIdAllocator, DocumentSession, ImeState, LayoutCache, MemoryLayoutCache, Style,
};
use karst_markdown::list_item_numbers;

use crate::error::EditorError;
use crate::render::RenderStyle;
use crate::render::RevealState;
use crate::render::SourcePaint;
use crate::rendered::{RenderPalette, RenderedPaint};

mod code_edit;
mod cursor;
mod edit;
mod hit_test;
mod image;
mod layout;
mod paint;
mod selection;
mod show;
mod table_edit;

#[cfg(test)]
mod tests;

pub(crate) use cursor::vertical_cursor;

/// 窗口宿主抽象（`karst-shell` 实现；`karst-editor-egui` 不依赖 winit）。
///
/// 原 `ImeHost`；M1 起扩展了 `window_size`（供 `karst-ui::UiState::flush` 构造
/// `SessionState.window`），因此改名为 `WindowHost`。
pub trait WindowHost: Send + Sync {
    /// 是否允许 IME（编辑器或搜索框等文本输入持有焦点时为 `true`）。
    fn set_ime_allowed(&self, allowed: bool);
    /// 设置 IME 候选框锚点：`pos`/`size` 为 **逻辑像素**，相对窗口客户区左上角。
    fn set_ime_cursor_area(&self, pos: Pos2, size: Vec2);
    /// 窗口内容区尺寸：**逻辑像素**（物理像素 ÷ `scale_factor`）。
    fn window_size(&self) -> (f32, f32);
    /// 用系统默认程序打开外部 URL（平台能力；UI 侧已做 scheme 白名单校验）。
    fn open_url(&self, url: &str) -> Result<(), String>;
}

/// `EditorView::show` 的返回值。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditorViewOutput {
    /// 本帧是否发生了文档变更（`content_changed == true` 的命令被应用）——用于触发保存/重绘
    pub doc_changed: bool,
    /// 本帧是否移动了光标（方向键/鼠标点击）
    pub cursor_moved: bool,
}

/// 编辑器视图：`DocHandler` + 布局缓存 + IME 状态 + 窗口宿主。
pub struct EditorView {
    session: DocumentSession,
    layout_cache: MemoryLayoutCache,
    style: Style,
    render_style: RenderStyle,
    ime: ImeState,
    window_host: Option<Arc<dyn WindowHost>>,
    focused: bool,
    /// 首次 `show` 时自动把 egui 焦点交给编辑区（单编辑器应用；M1 修复“启动后直接打字没反应”）
    request_initial_focus: bool,
    scroll_y: f32,
    /// 鼠标拖选的起点（同一块内）；松开后清空，选区保留在 `DocHandler`。
    pointer_anchor: Option<Cursor>,
    /// 本次鼠标按下已经触发过“激活块/退出表格源码编辑”。
    ///
    /// 激活后布局会从渲染态切到源码态（高度可能变化），按住鼠标的后续帧不能
    /// 再用旧指针坐标重新命中新布局，否则会在两种状态间反复切换。松开后清空。
    pointer_gesture_consumed: bool,
    /// 布局缓存的环境键与逐块内容指纹；避免每帧重排全部块（长文/大段粘贴后滚动不卡顿）。
    layout_width: Option<f32>,
    layout_pixels_per_point: Option<f32>,
    layout_hashes: HashMap<BlockId, u64>,
    /// 上一次布局时作为“显示源码”的块（代码块/表格源码编辑/分隔线）。
    layout_active: Option<BlockId>,
    /// 上一次布局时正在揭示的行内 run（块 ID + 源码范围）。
    layout_reveal: Option<(BlockId, usize, usize)>,
    /// 上一次布局时高亮显示 AI 标记的光标块（切换时使该块渲染缓存失效）。
    layout_ai_marker_block: Option<BlockId>,
    /// 上一次布局使用的渲染调色板（主题切换时使渲染缓存失效）。
    layout_palette: Option<RenderPalette>,
    /// `set_render_style` 发现颜色变化时置位，下一次布局必须清空全部渲染缓存。
    render_style_dirty: bool,
    /// 非当前块的渲染结果（行内样式 galley / 表格网格），按块 ID 缓存。
    rendered_paints: HashMap<BlockId, RenderedPaint>,
    /// 源码/活动块的缓存绘制数据（CodeBlock 高亮/数学/表格源码/图片源码等），按块 ID 缓存。
    source_paints: HashMap<BlockId, Arc<SourcePaint>>,
    /// 正在编辑的大代码块高亮防抖 deadline：`block_id -> (content_hash, deadline)`。
    code_highlight_pending: HashMap<BlockId, (u64, Instant)>,
    /// `RevealState` 缓存：`(block_id, visible_text_hash, cursor_offset, state)`。
    cached_reveal: Option<(BlockId, u64, usize, RevealState)>,
    /// 当前文档版本下已计算的 `(block_id, revision, visible_text_hash)`，避免缓存命中时重复哈希长文本。
    reveal_hash_cache: Option<(BlockId, u64, u64)>,
    #[cfg(test)]
    pub(crate) reveal_compute_count: usize,
    /// 已为哪个文档版本建立 `block_index` 与列表编号缓存。
    cached_revision: u64,
    /// `BlockId -> document.blocks` 下标，避免每帧线性查找块。
    block_index: HashMap<BlockId, usize>,
    /// 当前文档版本的列表 marker（有序编号/无序圆点），按需计算一次。
    cached_list_markers: HashMap<BlockId, String>,
    /// vault 根目录（解析 Markdown 中 `attachments/...` 等相对图片路径）。
    attachment_root: Option<PathBuf>,
    /// 图片 URL → 解码纹理/失败状态缓存。
    image_cache: image::ImageCache,
    /// 点击非当前块中的 Wikilink 时暂存的跳转目标（由 karst-ui 取走并切换笔记）。
    wikilink_request: Option<String>,
    /// Ctrl/Cmd+Click 标准链接时暂存的 URL（由 karst-ui 取走并打开）。
    link_request: Option<String>,
    /// Ctrl/Cmd+Click 行内标签时暂存的标签名（由 karst-ui 取走并切换筛选）。
    tag_request: Option<String>,
    /// 查找匹配高亮范围（块, 起始字符, 结束字符；由 karst-ui 每帧设置）。
    find_highlights: Vec<(BlockId, usize, usize)>,
    /// 当前查找匹配（绘制为更醒目的强调背景）。
    find_current: Option<(BlockId, usize, usize)>,
    /// 上一次绘制时的光标屏幕矩形（供命令面板/Wikilink 补全弹窗定位）。
    last_caret_rect: Option<egui::Rect>,
    /// 脚注跳转后的返回栈（Alt+Left 返回来源位置）。
    navigation_back: Vec<Cursor>,
    /// 下一次绘制后滚动到光标（脚注跳转等程序性光标移动用）。
    pending_scroll_to_cursor: bool,
    /// 程序性滚动时把目标对齐到视口顶部（大纲点击跳转用；默认仅保证可见）。
    pending_scroll_align_top: bool,
    /// 行内块鼠标按下时捕获的链接/标签目标（避免揭示标记改变布局后松手命中偏移）。
    pending_click_wikilink: Option<String>,
    pending_click_footnote: Option<String>,
    pending_click_link: Option<String>,
    pending_click_tag: Option<String>,
    /// 正在以源码方式编辑的表格块。
    ///
    /// 表格默认渲染为网格；只有用户点击表格、按 Enter 或开始输入时才进入源码编辑，
    /// 这样打开/粘贴表格时不会因为光标恰好落在表格里而一直显示源码。
    table_edit_source: Option<BlockId>,
    /// 正在网格内编辑的表格单元格（M5 收尾）。
    pub(crate) table_cell_edit: Option<table_edit::TableCellEdit>,
    /// 提交当前单元格后，下一帧刷新布局再进入的目标单元格（Enter/Tab 移动）。
    pending_table_cell_move: Option<(BlockId, usize, usize)>,
    /// 图片块整块源码编辑态（点击图片只选中；Ctrl/Cmd+Enter 进入源码）。
    image_source: Option<BlockId>,
    /// 整块选中态（表格/图片/代码块）：单点选中整块、不显示光标，支持 Delete/复制/粘贴。
    selected_block: Option<BlockId>,
    /// 模态弹窗打开时挂起编辑器输入（键盘/指针/IME 不进入正文）。
    input_suspended: bool,
    /// 选中的代码块顶部围栏语言编辑缓冲。
    code_lang_edit: Option<code_edit::CodeLangEdit>,
    /// 上一次为选中代码块绘制围栏而重排的块（用于选中切换时失效布局缓存）。
    layout_selected_code: Option<BlockId>,
}

/// 可整块选中的非文本块类型（表格、图片、代码块）。
pub(crate) fn is_selectable_block(kind: &BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Table | BlockKind::Image { .. } | BlockKind::CodeBlock { .. }
    )
}

impl EditorView {
    /// 创建视图；若 `DocHandler` 尚无光标，则把光标放到首块开头（offset 0）。
    pub fn new(document: Document, block_ids: BlockIdAllocator, style: Style) -> Self {
        let mut session = DocumentSession::new(document, block_ids);
        if session.cursor().cursor.is_none()
            && let Some(first) = session.document().blocks.first()
        {
            session.set_cursor(EditorSelectionSnapshot {
                cursor: Some(Cursor {
                    block: first.id,
                    offset: 0,
                }),
                selection: None,
            });
        }
        Self {
            session,
            layout_cache: MemoryLayoutCache::new(),
            style,
            render_style: RenderStyle::default(),
            ime: ImeState::new(),
            window_host: None,
            focused: false,
            request_initial_focus: true,
            scroll_y: 0.0,
            pointer_anchor: None,
            pointer_gesture_consumed: false,
            layout_width: None,
            layout_pixels_per_point: None,
            layout_hashes: HashMap::new(),
            layout_active: None,
            layout_reveal: None,
            layout_ai_marker_block: None,
            layout_palette: None,
            render_style_dirty: false,
            rendered_paints: HashMap::new(),
            source_paints: HashMap::new(),
            code_highlight_pending: HashMap::new(),
            cached_reveal: None,
            reveal_hash_cache: None,
            #[cfg(test)]
            reveal_compute_count: 0,
            cached_revision: 0,
            block_index: HashMap::new(),
            cached_list_markers: HashMap::new(),
            attachment_root: None,
            image_cache: image::ImageCache::new(),
            wikilink_request: None,
            link_request: None,
            tag_request: None,
            find_highlights: Vec::new(),
            find_current: None,
            last_caret_rect: None,
            navigation_back: Vec::new(),
            pending_scroll_to_cursor: false,
            pending_scroll_align_top: false,
            pending_click_wikilink: None,
            pending_click_footnote: None,
            pending_click_link: None,
            pending_click_tag: None,
            table_edit_source: None,
            table_cell_edit: None,
            pending_table_cell_move: None,
            image_source: None,
            selected_block: None,
            input_suspended: false,
            code_lang_edit: None,
            layout_selected_code: None,
        }
    }

    /// 注入窗口宿主（IME 光标位置/允许状态、窗口尺寸）。
    pub fn set_window_host(&mut self, host: Arc<dyn WindowHost>) {
        self.window_host = Some(host);
    }

    /// 注入 vault 根目录：用于解析 Markdown 图片的相对路径（如 `attachments/<hash>.png`）。
    pub fn set_attachment_root(&mut self, root: Option<PathBuf>) {
        if self.attachment_root == root {
            return;
        }
        self.attachment_root = root;
        self.image_cache.clear();
        self.layout_hashes.clear();
        self.rendered_paints.clear();
        self.source_paints.clear();
        self.code_highlight_pending.clear();
    }

    /// 注入由 `karst-ui` 设计 token 派生的渲染颜色（M2.5）。
    pub fn set_render_style(&mut self, style: RenderStyle) {
        if self.render_style != style {
            self.render_style = style;
            self.render_style_dirty = true;
            // 直接丢弃颜色烘焙在 galley 中的所有缓存，避免只更新部分块。
            self.layout_cache.clear();
            self.layout_hashes.clear();
            self.rendered_paints.clear();
            self.source_paints.clear();
            self.code_highlight_pending.clear();
            self.layout_active = None;
            self.layout_reveal = None;
            self.layout_ai_marker_block = None;
            self.layout_palette = None;
        }
    }

    /// 丢弃所有已缓存的渲染 galley（egui 字体 atlas 被清空后，旧 UV 会失效）。
    pub fn invalidate_rendered_galleys(&mut self) {
        self.layout_hashes.clear();
        self.rendered_paints.clear();
        self.source_paints.clear();
        self.code_highlight_pending.clear();
    }

    /// 移入最近文档缓存前释放可重建的可视化缓存（布局高度、文档与撤销栈保留）。
    pub fn set_find_highlights(
        &mut self,
        highlights: Vec<(BlockId, usize, usize)>,
        current: Option<(BlockId, usize, usize)>,
    ) {
        self.find_highlights = highlights;
        self.find_current = current;
    }

    /// 设置光标/选区并请求下一帧滚动到光标（查找跳转/大纲跳转用）。
    pub fn set_cursor_and_scroll(&mut self, snapshot: EditorSelectionSnapshot) {
        self.set_cursor(snapshot);
        self.pending_scroll_to_cursor = true;
        self.pending_scroll_align_top = false;
    }

    /// 滚动到指定块并把光标移到块首（标题对齐到视口顶部）；块不存在返回 `false`。
    pub fn scroll_to_block(&mut self, block: BlockId) -> bool {
        if self.block_by_id(block).is_none() {
            return false;
        }
        self.set_cursor_and_scroll(EditorSelectionSnapshot {
            cursor: Some(karst_core::Cursor { block, offset: 0 }),
            selection: None,
        });
        self.pending_scroll_align_top = true;
        true
    }

    pub fn clear_visual_caches(&mut self) {
        self.find_highlights.clear();
        self.find_current = None;
        self.layout_cache.clear();
        self.layout_hashes.clear();
        self.rendered_paints.clear();
        self.source_paints.clear();
        self.code_highlight_pending.clear();
        self.cached_reveal = None;
        self.reveal_hash_cache = None;
        self.image_cache.clear();
        self.layout_width = None;
        self.layout_pixels_per_point = None;
        self.layout_active = None;
        self.layout_selected_code = None;
        self.layout_reveal = None;
        self.layout_ai_marker_block = None;
        self.layout_palette = None;
        self.render_style_dirty = false;
    }

    /// 是否有正在防抖的大代码块高亮已到 deadline（用于驱动下一帧刷新布局/绘制）。
    pub(crate) fn has_due_code_highlight(&self, now: Instant) -> bool {
        self.code_highlight_pending
            .values()
            .any(|(_, deadline)| now >= *deadline)
    }

    pub(crate) fn mark_doc_changed(&mut self, output: &mut EditorViewOutput) {
        output.doc_changed = true;
    }

    /// 按文档版本重建 `BlockId -> 下标` 与列表 marker 缓存（每个版本只做一次）。
    pub(crate) fn refresh_document_caches(&mut self) {
        let revision = self.session.revision();
        if self.cached_revision == revision {
            return;
        }
        self.cached_revision = revision;
        let blocks = &self.session.document().blocks;
        let numbers = list_item_numbers(blocks);
        let mut index = HashMap::with_capacity(blocks.len());
        let mut markers = HashMap::new();
        for (i, (block, number)) in blocks.iter().zip(numbers).enumerate() {
            index.insert(block.id, i);
            match &block.kind {
                BlockKind::ListItem {
                    checked: Some(_), ..
                } => {}
                BlockKind::ListItem { ordered: true, .. } => {
                    markers.insert(block.id, format!("{}.", number.unwrap_or(1)));
                }
                BlockKind::ListItem { ordered: false, .. } => {
                    markers.insert(block.id, "•".to_owned());
                }
                _ => {}
            }
        }
        self.block_index = index;
        self.cached_list_markers = markers;
    }

    pub(crate) fn block_by_id(&self, id: BlockId) -> Option<&Block> {
        if let Some(&idx) = self.block_index.get(&id)
            && let Some(block) = self.session.document().blocks.get(idx)
            && block.id == id
        {
            return Some(block);
        }
        // 输入事件应用后缓存可能尚未刷新（同一帧后续事件），回退线性查找保证正确性。
        self.session
            .document()
            .blocks
            .iter()
            .find(|block| block.id == id)
    }

    /// 下一帧请求编辑区键盘焦点（M2.5：主题按钮等不打断写作）。
    pub fn request_focus(&mut self) {
        self.request_initial_focus = true;
    }

    fn editor_focus_after_block_selection(&mut self) {
        self.request_focus();
    }

    /// 取走本帧点击 Wikilink 产生的跳转目标（`karst-ui` 负责按标题切换笔记）。
    pub fn take_wikilink_request(&mut self) -> Option<String> {
        self.wikilink_request.take()
    }

    /// 取走 Ctrl/Cmd+Click 标准链接请求。
    pub fn take_link_request(&mut self) -> Option<String> {
        self.link_request.take()
    }

    /// 取走 Ctrl/Cmd+Click 行内标签请求（不含 `#`）。
    pub fn take_tag_request(&mut self) -> Option<String> {
        self.tag_request.take()
    }

    /// 上一次绘制时的光标屏幕矩形（用于弹窗定位）。
    pub fn caret_screen_rect(&self) -> Option<egui::Rect> {
        self.last_caret_rect
    }

    /// 跳转到匹配 label 的脚注定义块；返回是否找到（来源位置压入返回栈）。
    pub(crate) fn jump_to_footnote(&mut self, label: &str) -> bool {
        let Some(target) = self.session.document().blocks.iter().find_map(|block| {
            matches!(&block.kind, BlockKind::FootnoteDef { label: l } if l == label)
                .then_some(block.id)
        }) else {
            return false;
        };
        let origin = self.current_cursor();
        if let Some(origin) = origin {
            self.navigation_back.push(origin);
        }
        let snapshot = EditorSelectionSnapshot {
            cursor: Some(Cursor {
                block: target,
                offset: 0,
            }),
            selection: None,
        };
        if self.session.cursor() == &snapshot {
            return true;
        }
        self.session.set_cursor(snapshot);
        self.pending_scroll_to_cursor = true;
        true
    }

    /// 返回上一个跳转位置（Alt+Left）；返回是否发生移动。
    pub(crate) fn navigate_back(&mut self) -> bool {
        let Some(origin) = self.navigation_back.pop() else {
            return false;
        };
        let snapshot = EditorSelectionSnapshot {
            cursor: Some(origin),
            selection: None,
        };
        if self.session.cursor() == &snapshot {
            return false;
        }
        self.session.set_cursor(snapshot);
        self.pending_scroll_to_cursor = true;
        true
    }

    pub fn render_style(&self) -> &RenderStyle {
        &self.render_style
    }

    pub fn document(&self) -> &Document {
        self.session.document()
    }

    /// 文档内容版本：每次内容变更递增，供上层缓存派生数据（如标题）。
    pub fn document_revision(&self) -> u64 {
        self.session.revision()
    }

    /// 当前光标/选区快照（`DocHandler` 维护）。
    pub fn cursor(&self) -> &EditorSelectionSnapshot {
        self.session.cursor()
    }

    /// 直接设置光标/选区（不产生命令；`karst-ui` 在恢复 session 时用）。
    ///
    /// 会做安全化（M1 起）：`cursor.block` 在文档中不存在（如 session 里的旧 BlockId）
    /// → 回退到首块 offset 0 并清空选区；`offset` 超过块字符数 → 截断到块尾。
    pub fn set_cursor(&mut self, snapshot: EditorSelectionSnapshot) {
        let clamp = |document: &Document, cursor: Cursor| -> Cursor {
            match document.blocks.iter().find(|b| b.id == cursor.block) {
                Some(block) => Cursor {
                    block: cursor.block,
                    offset: cursor.offset.min(visible_char_len(&block.text)),
                },
                None => cursor,
            }
        };
        let sanitized = {
            let document = self.session.document();
            let selection = snapshot
                .selection
                .as_ref()
                .map(|selection| karst_core::Selection {
                    anchor: clamp(document, selection.anchor),
                    focus: clamp(document, selection.focus),
                });
            match snapshot.cursor {
                Some(cursor) => match document.blocks.iter().find(|b| b.id == cursor.block) {
                    Some(block) => EditorSelectionSnapshot {
                        cursor: Some(Cursor {
                            block: cursor.block,
                            offset: cursor.offset.min(visible_char_len(&block.text)),
                        }),
                        selection,
                    },
                    None => EditorSelectionSnapshot {
                        cursor: document.blocks.first().map(|b| Cursor {
                            block: b.id,
                            offset: 0,
                        }),
                        selection: None,
                    },
                },
                None => EditorSelectionSnapshot {
                    cursor: snapshot.cursor,
                    selection,
                },
            }
        };
        self.session.set_cursor(sanitized);
    }

    /// 在当前文档的克隆上试算命令批次（不改变文档、撤销栈、journal 或光标）。
    ///
    /// AI 提案确认层用：非法/过期批次必须整体失败且零改动。
    pub fn validate_batch(&self, cmds: &[Command]) -> Result<Vec<CommandEffect>, EditorError> {
        self.session
            .validate_batch(cmds.to_vec())
            .map_err(EditorError::from)
    }

    /// 应用一个原子命令批次（委托 `DocHandler::apply_batch`）。
    ///
    /// 成功且有变化时把该批次记入待写 journal 队列（`take_journal_records`）。
    pub fn apply_batch(&mut self, cmds: Vec<Command>) -> Result<Vec<CommandEffect>, EditorError> {
        self.session.apply_batch(cmds).map_err(EditorError::from)
    }

    /// 应用 AI 提案批次（同一个原子撤销记录内为受影响块追加 AI 标记）。
    pub fn apply_ai_batch(
        &mut self,
        cmds: Vec<Command>,
    ) -> Result<Vec<CommandEffect>, EditorError> {
        self.session.apply_ai_batch(cmds).map_err(EditorError::from)
    }

    /// 撤销一层（`Ok(None)` 表示没有可撤销记录）。
    ///
    /// 成功时把实际应用的 inverse 批次记入待写 journal 队列（`take_journal_batches`）。
    pub fn undo(&mut self) -> Result<Option<Vec<CommandEffect>>, EditorError> {
        self.session.undo().map_err(EditorError::from)
    }

    /// 重做一层（`Ok(None)` 表示没有可重做记录）。
    ///
    /// 成功时把实际应用的 forward 批次记入待写 journal 队列（`take_journal_batches`）。
    pub fn redo(&mut self) -> Result<Option<Vec<CommandEffect>>, EditorError> {
        self.session.redo().map_err(EditorError::from)
    }

    /// 取走自上次调用以来成功应用且有变化的 journal 记录（命令批次 + 分配器下一值）。
    ///
    /// 覆盖：`show` 内用户输入产生的批次（含多行 commit 拆出的每个批次）、`apply_batch`
    /// 以及 `undo`/`redo` 实际应用的批次。调用方（`karst-ui`）应把每项交给
    /// `Backend::record_applied(note_id, &record.cmds, Some(record.next_block_id))`。
    pub fn take_journal_records(&mut self) -> Vec<karst_editor::JournalRecord> {
        self.session.take_journal_records()
    }

    /// 兼容便捷版：只取命令批次（丢弃分配器提示；测试/不需要回放对齐的调用方用）。
    pub fn take_journal_batches(&mut self) -> Vec<Vec<Command>> {
        self.session.take_journal_batches()
    }

    pub fn can_undo(&self) -> bool {
        self.session.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        self.session.can_redo()
    }

    /// 当前 IME 状态（只读；`karst-ui`/测试可查询 preedit）。
    pub fn ime(&self) -> &ImeState {
        &self.ime
    }

    /// 当前滚动偏移（上一次 `show` 时的 `viewport.min.y`）。
    /// 当前滚动视口顶部附近的块（大纲 scroll-spy 使用，不依赖光标）。
    pub fn top_visible_block(&self) -> Option<BlockId> {
        self.layout_cache
            .block_at_y(self.scroll_y + 1.0)
            .map(|(block_id, _)| block_id)
    }

    pub fn scroll_y(&self) -> f32 {
        self.scroll_y
    }

    /// 是否持有焦点（上一次 `show` 后更新）。
    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// 模态弹窗打开时挂起编辑器输入（仍绘制背景内容，但不接收键盘/指针）。
    pub fn set_input_suspended(&mut self, suspended: bool) {
        self.input_suspended = suspended;
    }

    /// 当前编辑器输入（键盘/指针 hover/滚轮）是否被菜单或模态弹窗挂起。
    pub fn is_input_suspended(&self) -> bool {
        self.input_suspended
    }

    /// 编辑器内是否有文本输入焦点（正文编辑器或表格单元格编辑器）。
    pub fn has_text_input_focus(&self) -> bool {
        self.focused || self.table_cell_edit.is_some()
    }
    /// 有效的当前光标：`DocHandler` 的光标若在文档中不存在则回退到首块开头。
    pub(crate) fn current_cursor(&self) -> Option<Cursor> {
        let document = self.session.document();
        if let Some(c) = self.session.cursor().cursor
            && let Some(block) = self.block_by_id(c.block)
        {
            // 文档变换（例如 "### " 标记删除）后 handler 光标可能暂时停留在旧 offset；
            // 必须夹到当前块可见长度（AI 标记之前）内，否则后续输入会因 offset 越界被静默拒绝。
            let len = visible_char_len(&block.text);
            return Some(Cursor {
                block: c.block,
                offset: c.offset.min(len),
            });
        }
        document.blocks.first().map(|b| Cursor {
            block: b.id,
            offset: 0,
        })
    }

    pub(crate) fn has_selection(&self) -> bool {
        self.session.cursor().selection.is_some()
    }

    pub(crate) fn is_table_block(&self, id: BlockId) -> bool {
        self.block_by_id(id)
            .is_some_and(|block| block.kind.is_table())
    }

    /// 当前处于“显示源码”行编辑状态的块。
    ///
    /// - 普通块：编辑器聚焦时是光标所在块；
    /// - 表格：默认渲染为网格，只有进入源码编辑（点击表格、按 Enter 或开始输入）
    ///   后才显示源码；
    /// - 编辑器未聚焦：没有源码块（全部按渲染样式显示）。
    pub(crate) fn source_block_id(&self) -> Option<BlockId> {
        if !self.focused {
            return None;
        }
        let cursor = self.current_cursor()?;
        // 单元格编辑期间永远不要显示整表/整图源码（防御历史状态残留）。
        if self.table_cell_edit.is_some() {
            return None;
        }
        let selection_active = self.session.cursor().selection.is_some();
        let block = self.block_by_id(cursor.block)?;
        if self.is_table_block(cursor.block) {
            // 拖选经过表格时不进入源码编辑，避免布局切换导致选区焦点来回跳动。
            if selection_active {
                return None;
            }
            return (self.table_edit_source == Some(cursor.block)).then_some(cursor.block);
        }
        if block.kind.is_image() {
            // 图片默认按渲染块显示；点击只选中，Ctrl/Cmd+Enter 才切源码。
            if selection_active {
                return None;
            }
            return (self.image_source == Some(cursor.block)).then_some(cursor.block);
        }
        if self.selected_block == Some(cursor.block)
            && matches!(block.kind, BlockKind::CodeBlock { .. })
        {
            // 代码块整块选中时显示带围栏的选中态，不进入源码光标编辑。
            return None;
        }
        match &block.kind {
            // 代码块/分隔线保留源码模式；行内块一律渲染 + 灰色揭示（M2.5 Bear 规则）。
            kind if kind.is_source_render() => Some(cursor.block),
            _ => None,
        }
    }

    /// 当前帧的行内揭示状态（M2.5）。
    ///
    /// 缓存 key = `(block_id, 可见文本 hash, cursor_offset)`（失焦时不读缓存也不写入）；
    /// 光标在块内不动、文本不变时每帧复用，避免重复 `parse_inline`。
    fn revealed_text_hash(&mut self, block_id: BlockId, revision: u64) -> Option<u64> {
        if let Some((cached_id, cached_revision, hash)) = self.reveal_hash_cache
            && cached_id == block_id
            && cached_revision == revision
        {
            return Some(hash);
        }
        let hash = {
            let block = self.block_by_id(block_id)?;
            fnv1a64(strip_ai_marker(&block.text).as_bytes())
        };
        self.reveal_hash_cache = Some((block_id, revision, hash));
        Some(hash)
    }

    /// 当前光标所在块的行内揭示状态（带缓存；bench/诊断也可直接调用）。
    pub fn reveal_state(&mut self) -> RevealState {
        if !self.focused {
            return RevealState::default();
        }
        let Some(cursor) = self.current_cursor() else {
            return RevealState::default();
        };
        let block_id = cursor.block;
        let Some(is_source_block) = self.block_by_id(block_id).map(|block| {
            matches!(
                block.kind,
                BlockKind::CodeBlock { .. }
                    | BlockKind::Divider
                    | BlockKind::Table
                    | BlockKind::Image { .. }
            )
        }) else {
            return RevealState::default();
        };
        if is_source_block {
            return RevealState {
                source_block: Some(block_id),
                ..RevealState::default()
            };
        }
        let revision = self.document_revision();
        let text_hash = self
            .revealed_text_hash(block_id, revision)
            .unwrap_or_else(|| {
                self.block_by_id(block_id)
                    .map(|block| fnv1a64(strip_ai_marker(&block.text).as_bytes()))
                    .unwrap_or(0)
            });
        if let Some((cached_id, cached_hash, cached_offset, cached)) = &self.cached_reveal
            && *cached_id == block_id
            && *cached_hash == text_hash
            && *cached_offset == cursor.offset
        {
            return cached.clone();
        }
        let Some(block) = self.block_by_id(block_id) else {
            return RevealState::default();
        };
        let state = RevealState::compute(block, cursor.offset);
        #[cfg(test)]
        {
            self.reveal_compute_count += 1;
        }
        self.cached_reveal = Some((block_id, text_hash, cursor.offset, state.clone()));
        state
    }

    /// 光标离开表格或表格不再是表格时，退出表格源码编辑状态。
    pub(crate) fn sync_table_edit_mode(&mut self) {
        self.sync_table_cell_edit();
        if let Some(id) = self.image_source
            && (self.current_cursor().map(|c| c.block) != Some(id)
                || !self.block_by_id(id).is_some_and(|b| b.kind.is_image()))
        {
            self.image_source = None;
        }
        if let Some(id) = self.selected_block
            && !self
                .block_by_id(id)
                .is_some_and(|b| is_selectable_block(&b.kind))
        {
            self.selected_block = None;
        }
        if self.session.cursor().selection.is_some() {
            self.table_edit_source = None;
            return;
        }
        if let Some(id) = self.table_edit_source {
            let cursor_block = self.current_cursor().map(|c| c.block);
            if cursor_block != Some(id) || !self.is_table_block(id) {
                self.table_edit_source = None;
            }
        }
    }
}
