//! 布局缓存与视口裁剪（DESIGN.md §9.1，M0 即最终形态的接口）。
//!
//! - [`LayoutCache`]：内核定义的布局缓存接口；不依赖 egui。
//! - [`MemoryLayoutCache`]：M0 的默认实现（按 `BlockId` 缓存块布局 +
//!   前缀和二分求可见块区间）。
//!
//! M0 简化（有意为之）：缓存以 `BlockId` 为键，**不自动检测文本/宽度/样式变化**；
//! 调用方在块文本、块类型、可用宽度或 `Style` 改变后必须调用
//! [`LayoutCache::invalidate`]。M1 再考虑把内容哈希并入缓存键。
//!
//! `layout_block` 对未出现过的块 ID **追加**到文档顺序末尾（`ordered_ids`）；
//! 需要显式设置/调整顺序（如插入、删除、移动块后）时调用
//! [`MemoryLayoutCache::set_document_order`]。未测量（或已失效但未重排）的块
//! 高度按 `0.0` 计入前缀和。

use std::collections::HashMap;

use karst_core::{Block, BlockId, BlockKind};

use crate::measure::{Style, TextMeasurer, TextStyle};

/// 行盒：一次换行结果中一行的位置与宽度（相对块顶）。
#[derive(Clone, Debug, PartialEq)]
pub struct LineBox {
    /// 原文本中的起始 char 偏移（含）
    pub char_start: usize,
    /// 原文本中的结束 char 偏移（不含）
    pub char_end: usize,
    /// 相对块顶的纵向偏移
    pub y: f32,
    /// 行高
    pub height: f32,
    /// 行宽
    pub width: f32,
}

/// 块布局结果。
#[derive(Clone, Debug, PartialEq)]
pub struct BlockLayout {
    /// 块总高（文本行高之和 + `Style::paragraph_gap`；`Divider` 为 `paragraph_gap`）
    pub height: f32,
    /// 行盒（`Divider` 为空）
    pub lines: Vec<LineBox>,
    /// 布局时使用的可用宽度
    pub width: f32,
}

impl BlockLayout {
    /// 空布局回退值（`layout_block` 内部不会真的走到，仅用于避免 panic 的回退）。
    pub const EMPTY: Self = Self {
        height: 0.0,
        lines: Vec::new(),
        width: 0.0,
    };
}

/// 视口：滚动偏移 + 可见高度 + 可用宽度。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub scroll_y: f32,
    pub height: f32,
    pub width: f32,
}

/// 布局缓存接口（M0 即最终形态；egui 侧只提供 `TextMeasurer` 实现）。
pub trait LayoutCache {
    /// 返回块的布局（命中缓存直接返回；未命中则用 `measurer` 计算并缓存）。
    ///
    /// 调用方在块内容/宽度/样式变化后负责调用 `invalidate`。
    fn layout_block(
        &mut self,
        block: &Block,
        width: f32,
        style: &Style,
        measurer: &dyn TextMeasurer,
    ) -> &BlockLayout;

    /// 使某块的布局失效（下次 `layout_block` 重新计算）。
    fn invalidate(&mut self, block: BlockId);

    /// 视口内可见块（含上下各 1 个缓冲块），返回文档顺序的连续切片。
    fn visible_blocks(&self, viewport: &Viewport) -> &[BlockId];

    /// 所有已布局块的总高度（未测量块按 0 计）。
    fn total_height(&self) -> f32;

    /// 清空全部缓存与顺序。
    fn clear(&mut self);
}

/// M0 默认布局缓存：按 `BlockId` 缓存布局 + 有序 ID + 前缀和。
#[derive(Clone, Debug)]
pub struct MemoryLayoutCache {
    layouts: HashMap<BlockId, BlockLayout>,
    ordered_ids: Vec<BlockId>,
    /// `BlockId -> ordered_ids` 下标；结构变化时 O(n) 重建，查询 O(1)。
    index_by_id: HashMap<BlockId, usize>,
    /// 未测量块的估算高度（视口懒布局用）；已测量块以 `layouts` 为准。
    estimates: HashMap<BlockId, f32>,
    /// `prefix[i]` = 前 i 个块的高度和（长度 = `ordered_ids.len() + 1`）
    prefix: Vec<f32>,
    /// 批量更新期间延迟重算前缀和，避免逐块 O(n) 导致 O(n²)。
    prefix_dirty: bool,
    /// `layout_block` 命中失败时的只读回退值（正常情况下不会走到）
    fallback: BlockLayout,
}

impl Default for MemoryLayoutCache {
    fn default() -> Self {
        Self {
            layouts: HashMap::new(),
            ordered_ids: Vec::new(),
            index_by_id: HashMap::new(),
            estimates: HashMap::new(),
            prefix: Vec::new(),
            prefix_dirty: false,
            fallback: BlockLayout::EMPTY,
        }
    }
}

impl MemoryLayoutCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置文档块顺序（文档结构变化后由调用方调用）。
    ///
    /// - 顺序未变化时直接返回，避免每帧 O(n²) 重建；
    /// - 保留仍在新顺序中的块的布局缓存，丢弃不在新顺序中的块布局与估算；
    /// - 未测量的块高度按 `0.0` 计入前缀和，直到 `layout_block` 被调用。
    pub fn set_document_order(&mut self, ids: &[BlockId]) {
        if self.ordered_ids == ids {
            return;
        }
        self.replace_order(ids, None);
    }

    /// 设置文档顺序并为未测量块写入估算高度（视口懒布局用）。
    ///
    /// `estimates` 只需包含需要估算的块；已测量块仍以真实布局高度为准。
    /// 顺序或估算变化时 O(n) 重建索引与前缀和，不做逐块 O(n) 更新。
    pub fn set_document_order_with_estimates(
        &mut self,
        ids: &[BlockId],
        estimates: &[(BlockId, f32)],
    ) {
        self.replace_order(ids, Some(estimates));
    }

    fn replace_order(&mut self, ids: &[BlockId], estimates: Option<&[(BlockId, f32)]>) {
        self.ordered_ids.clear();
        self.ordered_ids.extend_from_slice(ids);
        self.index_by_id.clear();
        self.index_by_id.reserve(ids.len());
        for (idx, id) in ids.iter().enumerate() {
            self.index_by_id.insert(*id, idx);
        }
        self.layouts
            .retain(|id, _| self.index_by_id.contains_key(id));
        if let Some(estimates) = estimates {
            self.estimates.clear();
            for (id, height) in estimates {
                if self.index_by_id.contains_key(id) {
                    self.estimates.insert(*id, height.max(0.0));
                }
            }
        } else {
            self.estimates
                .retain(|id, _| self.index_by_id.contains_key(id));
        }
        self.recompute_prefix();
    }

    fn recompute_prefix(&mut self) {
        let mut prefix = Vec::with_capacity(self.ordered_ids.len() + 1);
        let mut acc = 0.0_f32;
        prefix.push(acc);
        for id in &self.ordered_ids {
            acc += self.height_of(*id);
            prefix.push(acc);
        }
        self.prefix = prefix;
        self.prefix_dirty = false;
    }

    fn height_of(&self, id: BlockId) -> f32 {
        self.layouts
            .get(&id)
            .map(|l| l.height)
            .or_else(|| self.estimates.get(&id).copied())
            .unwrap_or(0.0)
    }

    fn ensure_in_order(&mut self, id: BlockId) {
        if !self.index_by_id.contains_key(&id) {
            let idx = self.ordered_ids.len();
            self.ordered_ids.push(id);
            self.index_by_id.insert(id, idx);
        }
    }

    /// 文档顺序（`ordered_ids` 只读切片；`visible_blocks` 返回的也是它的子切片）。
    pub fn ordered_ids(&self) -> &[BlockId] {
        &self.ordered_ids
    }

    /// 某个已布局块的布局（未布局返回 `None`）。
    pub fn block_layout(&self, id: BlockId) -> Option<&BlockLayout> {
        self.layouts.get(&id)
    }

    /// 直接写入/覆盖一个块的布局（供 egui 侧写入渲染后的行内/表格布局）。
    ///
    /// 块 ID 不在文档顺序中时追加到末尾；覆盖后重算前缀和。
    pub fn set_block_layout(&mut self, id: BlockId, layout: BlockLayout) {
        self.set_block_layout_deferred(id, layout);
        self.recompute_prefix();
    }

    /// 批量写入布局：所有块插入后只重算一次前缀和。
    pub fn set_block_layouts<I>(&mut self, layouts: I)
    where
        I: IntoIterator<Item = (BlockId, BlockLayout)>,
    {
        for (id, layout) in layouts {
            self.set_block_layout_deferred(id, layout);
        }
        self.recompute_prefix();
    }

    /// 延迟前缀和重算的单块布局写入；调用方在批量结束后必须调用 [`Self::flush_prefix`]。
    pub fn set_block_layout_deferred(&mut self, id: BlockId, layout: BlockLayout) {
        self.ensure_in_order(id);
        self.layouts.insert(id, layout);
        self.estimates.remove(&id);
        self.prefix_dirty = true;
    }

    /// 释放块的行盒细节但保留其高度：用于离屏裁剪，保证滚动条总高稳定。
    pub fn release_layout_preserving_height(&mut self, id: BlockId) -> bool {
        if let Some(layout) = self.layouts.remove(&id) {
            self.estimates.insert(id, layout.height.max(0.0));
            self.prefix_dirty = true;
            true
        } else {
            false
        }
    }

    /// 延迟前缀和重算的单块布局移除（重新测量前调用）。
    pub fn remove_layout_deferred(&mut self, id: BlockId) {
        if self.layouts.remove(&id).is_some() {
            self.prefix_dirty = true;
        }
    }

    /// 批量失效：移除多个块的布局后只重算一次前缀和。
    pub fn invalidate_many<I>(&mut self, ids: I)
    where
        I: IntoIterator<Item = BlockId>,
    {
        let mut changed = false;
        for id in ids {
            changed |= self.layouts.remove(&id).is_some();
        }
        if changed {
            self.recompute_prefix();
        }
    }

    /// 延迟前缀和重算的单块布局计算；调用方在批量结束后必须调用 [`Self::flush_prefix`]。
    pub fn ensure_block_layout(
        &mut self,
        block: &Block,
        width: f32,
        style: &Style,
        measurer: &dyn TextMeasurer,
    ) {
        if self.layouts.contains_key(&block.id) {
            return;
        }
        let layout = compute_block_layout(block, width, style, measurer);
        self.set_block_layout_deferred(block.id, layout);
    }

    /// 若批量更新过布局，重算一次前缀和。
    pub fn flush_prefix(&mut self) {
        if self.prefix_dirty {
            self.recompute_prefix();
        }
    }

    /// 某个块在文档中的顶部 y 坐标（未在 `ordered_ids` 中返回 `None`）。
    pub fn block_top(&self, id: BlockId) -> Option<f32> {
        let idx = *self.index_by_id.get(&id)?;
        self.prefix.get(idx).copied()
    }

    /// 找到覆盖内容坐标 `y` 的块：返回 `(块 ID, 该块顶部 y)`。
    /// `y < 0` 取首块；`y >= total_height` 取末块；空缓存返回 `None`。
    /// 未测量块高度按估算值或 0 计，零高块可能被跳过。
    pub fn block_at_y(&self, y: f32) -> Option<(BlockId, f32)> {
        let n = self.ordered_ids.len();
        if n == 0 {
            return None;
        }
        let y = y.max(0.0);
        // 第一个 prefix[j] > y 的 j；对应块索引为 j-1
        let j = self.prefix.partition_point(|&h| h <= y);
        let idx = j.saturating_sub(1).min(n - 1);
        let id = self.ordered_ids.get(idx).copied()?;
        let top = self.prefix.get(idx).copied().unwrap_or(0.0);
        Some((id, top))
    }
}

impl LayoutCache for MemoryLayoutCache {
    fn layout_block(
        &mut self,
        block: &Block,
        width: f32,
        style: &Style,
        measurer: &dyn TextMeasurer,
    ) -> &BlockLayout {
        let mut inserted = false;
        if let std::collections::hash_map::Entry::Vacant(vacant) = self.layouts.entry(block.id) {
            vacant.insert(compute_block_layout(block, width, style, measurer));
            inserted = true;
        }
        if inserted {
            self.ensure_in_order(block.id);
            self.estimates.remove(&block.id);
            self.recompute_prefix();
        }
        // 刚刚插入或已存在：必定命中；回退值仅用于避免 panic 路径
        self.layouts.get(&block.id).unwrap_or(&self.fallback)
    }

    fn invalidate(&mut self, block: BlockId) {
        if self.layouts.remove(&block).is_some() {
            self.recompute_prefix();
        }
    }

    fn visible_blocks(&self, viewport: &Viewport) -> &[BlockId] {
        let n = self.ordered_ids.len();
        if n == 0 {
            return &[];
        }
        let top = viewport.scroll_y;
        let bottom = viewport.scroll_y + viewport.height.max(0.0);

        // 第一个 bottom 严格大于 top 的块：prefix[j] > top 的最小 j，块索引为 j-1
        let first_after_top = self.prefix.partition_point(|&h| h <= top);
        let mut start = first_after_top.saturating_sub(1).min(n);

        // 最后一个 top 严格小于 bottom 的块之后一位：prefix[i] < bottom 的计数
        let below_bottom = self.prefix.partition_point(|&h| h < bottom);
        let mut end = below_bottom.min(n);

        // 上下各扩展 1 个缓冲块
        start = start.saturating_sub(1);
        end = (end + 1).min(n);

        if start >= end {
            &[]
        } else {
            &self.ordered_ids[start..end]
        }
    }

    fn total_height(&self) -> f32 {
        self.prefix.last().copied().unwrap_or(0.0)
    }

    fn clear(&mut self) {
        self.layouts.clear();
        self.ordered_ids.clear();
        self.index_by_id.clear();
        self.estimates.clear();
        self.prefix.clear();
        self.prefix_dirty = false;
    }
}

/// 按块类型决定文本样式并测量，生成 `BlockLayout`。
fn compute_block_layout(
    block: &Block,
    width: f32,
    style: &Style,
    measurer: &dyn TextMeasurer,
) -> BlockLayout {
    let top_pad = if block.kind.is_heading() {
        style.heading_gap_before.max(0.0)
    } else {
        0.0
    };
    let (font_size, line_height, monospace) = match &block.kind {
        BlockKind::Heading(level) => {
            let idx = usize::from((*level).clamp(1, 6) - 1);
            let scale = style.heading_scale[idx];
            (style.font_size * scale, style.line_height * scale, false)
        }
        BlockKind::CodeBlock { .. } | BlockKind::MathBlock => {
            (style.code_font_size, style.line_height, true)
        }
        BlockKind::Paragraph
        | BlockKind::ListItem { .. }
        | BlockKind::Quote { .. }
        | BlockKind::Table
        | BlockKind::Image { .. }
        | BlockKind::FootnoteDef { .. } => (style.font_size, style.line_height, false),
        // 分隔线没有文本行，只占一个块间距
        BlockKind::Divider => {
            return BlockLayout {
                height: style.paragraph_gap,
                lines: Vec::new(),
                width,
            };
        }
    };

    let text_style = TextStyle {
        font_size,
        line_height,
        monospace,
    };
    let measured = measurer.measure(&block.text, &text_style, width);

    let lines: Vec<LineBox> = measured
        .lines
        .iter()
        .enumerate()
        .map(|(i, l)| LineBox {
            char_start: l.char_start,
            char_end: l.char_end,
            y: top_pad + i as f32 * line_height,
            height: line_height,
            width: l.width,
        })
        .collect();
    let gap = if block.kind.is_list_item() {
        style.list_gap
    } else {
        style.paragraph_gap
    };
    let height = top_pad + lines.len() as f32 * line_height + gap;
    BlockLayout {
        height,
        lines,
        width,
    }
}

#[cfg(test)]
#[path = "layout_tests.rs"]
mod tests;
