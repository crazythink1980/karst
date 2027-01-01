//! 可见区域懒布局与布局缓存更新。

use std::sync::Arc;
use std::time::{Duration, Instant};

use karst_core::{Block, BlockId, BlockKind, content_hash};
use karst_editor::{BlockLayout, LayoutCache, Style, Viewport};

use crate::measurer::EguiTextMeasurer;
use crate::render::{self, RevealState};
use crate::rendered::{self, RenderPalette};

use super::EditorView;
use super::image;

impl EditorView {
    /// 增量更新可见区域布局（行编辑模式）：只测量视口附近需要更新的块，
    /// 其余块使用估算高度，滚动进入视口时再实际测量。
    ///
    /// 宽度/DPI/主题变化会清空缓存但不会立刻重排全文档；下一帧只重排可见块。
    pub(crate) fn refresh_layout(
        &mut self,
        ctx: &egui::Context,
        viewport: Viewport,
        active: Option<BlockId>,
        palette: RenderPalette,
        reveal: RevealState,
    ) {
        let layout_width = viewport.width;
        let current_reveal = match (reveal.source_block, reveal.inline_reveal) {
            (Some(id), Some((start, end))) => Some((id, start, end)),
            _ => None,
        };
        let selected_code = self.selected_block.filter(|id| {
            self.session.document().blocks.iter().any(|block| {
                block.id == *id && matches!(block.kind, karst_core::BlockKind::CodeBlock { .. })
            })
        });
        let palette_changed = self.render_style_dirty || self.layout_palette != Some(palette);
        let pixels_per_point = ctx.pixels_per_point();
        let environment_changed = self.layout_width != Some(layout_width)
            || self.layout_pixels_per_point != Some(pixels_per_point);
        if environment_changed {
            self.layout_cache.clear();
            self.layout_hashes.clear();
            self.rendered_paints.clear();
            self.source_paints.clear();
            self.code_highlight_pending.clear();
            self.layout_width = Some(layout_width);
            self.layout_pixels_per_point = Some(pixels_per_point);
            self.layout_active = active;
            self.layout_selected_code = selected_code;
            self.layout_reveal = current_reveal;
            self.layout_palette = Some(palette);
            self.render_style_dirty = false;
        }
        if palette_changed {
            // 主题/颜色 token 变化：已缓存的字形颜色失效；只清空，可见块按需重排。
            self.layout_cache.clear();
            self.layout_hashes.clear();
            self.rendered_paints.clear();
            self.source_paints.clear();
            self.code_highlight_pending.clear();
            self.layout_palette = Some(palette);
            self.render_style_dirty = false;
        }
        if self.layout_selected_code != selected_code {
            for id in [self.layout_selected_code, selected_code]
                .into_iter()
                .flatten()
            {
                self.layout_hashes.remove(&id);
                self.rendered_paints.remove(&id);
                self.source_paints.remove(&id);
                self.code_highlight_pending.remove(&id);
            }
            self.layout_selected_code = selected_code;
        }
        if self.layout_active != active {
            // 活跃块切换：旧活跃块改为渲染、新活跃块改为源码，两者都需重排。
            for id in [self.layout_active, active].into_iter().flatten() {
                self.layout_hashes.remove(&id);
                self.rendered_paints.remove(&id);
            }
            self.layout_active = active;
        }
        if self.layout_reveal != current_reveal {
            for id in [
                self.layout_reveal.map(|(id, _, _)| id),
                current_reveal.map(|(id, _, _)| id),
            ]
            .into_iter()
            .flatten()
            {
                self.layout_hashes.remove(&id);
                self.rendered_paints.remove(&id);
            }
            self.layout_reveal = current_reveal;
        }

        self.refresh_document_caches();

        // 大代码块高亮防抖：deadline 到期或光标离开活动代码块后，使该块重新构建高亮缓存。
        let now = Instant::now();
        let active_is_code = active
            .and_then(|id| self.block_by_id(id))
            .is_some_and(|block| matches!(block.kind, BlockKind::CodeBlock { .. }));
        let pending_ids: Vec<BlockId> = self.code_highlight_pending.keys().copied().collect();
        for id in pending_ids {
            let due = self
                .code_highlight_pending
                .get(&id)
                .is_some_and(|(_, deadline)| now >= *deadline);
            let still_editing = active_is_code && Some(id) == active;
            if due || !still_editing {
                self.code_highlight_pending.remove(&id);
                self.layout_hashes.remove(&id);
                self.source_paints.remove(&id);
            }
        }

        let order: Vec<BlockId> = self
            .session
            .document()
            .blocks
            .iter()
            .map(|b| b.id)
            .collect();
        let order_changed = self.layout_cache.ordered_ids() != order.as_slice();
        if order_changed {
            let estimates: Vec<(BlockId, f32)> = self
                .session
                .document()
                .blocks
                .iter()
                .map(|block| {
                    (
                        block.id,
                        Self::estimate_block_height(block, layout_width, &self.style),
                    )
                })
                .collect();
            self.layout_cache
                .set_document_order_with_estimates(&order, &estimates);
            let valid: std::collections::HashSet<BlockId> = order.iter().copied().collect();
            self.layout_hashes.retain(|id, _| valid.contains(id));
            self.rendered_paints.retain(|id, _| valid.contains(id));
            self.source_paints.retain(|id, _| valid.contains(id));
            self.code_highlight_pending
                .retain(|id, _| valid.contains(id));
        }

        let style = self.style.clone();
        let measurer = EguiTextMeasurer::new(ctx.clone());
        let layout_viewport = Viewport {
            height: viewport.height.max(1.0),
            ..viewport
        };
        let cursor_block = self.current_cursor().map(|cursor| cursor.block);
        let ai_marker_block = if self.focused { cursor_block } else { None };
        if self.layout_ai_marker_block != ai_marker_block {
            for id in [self.layout_ai_marker_block, ai_marker_block]
                .into_iter()
                .flatten()
            {
                self.layout_hashes.remove(&id);
                self.rendered_paints.remove(&id);
            }
            self.layout_ai_marker_block = ai_marker_block;
        }
        let source_colors = render::RenderColors::from_style(&self.render_style);
        let mut processed: std::collections::HashSet<BlockId> = std::collections::HashSet::new();
        // 最多两轮：第一轮按估算高度确定可见块，测量后高度变化可能让新块进入视口。
        for _ in 0..4 {
            let mut candidates: Vec<BlockId> =
                self.layout_cache.visible_blocks(&layout_viewport).to_vec();
            if let Some(id) = active
                && !candidates.contains(&id)
            {
                candidates.push(id);
            }
            if let Some(id) = cursor_block
                && !candidates.contains(&id)
            {
                candidates.push(id);
            }
            let mut any_new = false;
            let blocks = &self.session.document().blocks;
            for id in candidates {
                if !processed.insert(id) {
                    continue;
                }
                any_new = true;
                let Some(&idx) = self.block_index.get(&id) else {
                    continue;
                };
                let Some(block) = blocks.get(idx) else {
                    continue;
                };
                let hash = content_hash(block);
                if self.layout_hashes.get(&id).copied() == Some(hash) {
                    continue;
                }
                self.rendered_paints.remove(&id);
                let had_source = self.source_paints.remove(&id).is_some();
                if !matches!(block.kind, BlockKind::CodeBlock { .. }) {
                    self.code_highlight_pending.remove(&id);
                }
                let editing_code =
                    Some(block.id) == active && matches!(block.kind, BlockKind::CodeBlock { .. });
                let width = (layout_width - render::text_offset_x(block)).max(1.0);
                if Some(block.id) == active {
                    self.layout_cache.remove_layout_deferred(id);
                    self.layout_cache
                        .ensure_block_layout(block, width, &style, &measurer);
                    if let Some(layout) = self.layout_cache.block_layout(id).cloned() {
                        cache_source_paint(
                            &mut self.source_paints,
                            &mut self.code_highlight_pending,
                            ctx,
                            block,
                            &layout,
                            &style,
                            source_colors,
                            hash,
                            editing_code,
                            had_source,
                        );
                    }
                } else if self.layout_selected_code == Some(block.id) {
                    // 选中的代码块：在代码上下各加一行围栏（```lang / ```）高度。
                    self.layout_cache.remove_layout_deferred(id);
                    self.layout_cache
                        .ensure_block_layout(block, width, &style, &measurer);
                    if let Some(mut layout) = self.layout_cache.block_layout(id).cloned() {
                        let fence_h = style.line_height;
                        for line in &mut layout.lines {
                            line.y += fence_h;
                        }
                        layout.height += fence_h * 2.0;
                        self.layout_cache.set_block_layout_deferred(id, layout);
                    }
                    self.rendered_paints.remove(&id);
                    if let Some(layout) = self.layout_cache.block_layout(id).cloned() {
                        cache_source_paint(
                            &mut self.source_paints,
                            &mut self.code_highlight_pending,
                            ctx,
                            block,
                            &layout,
                            &style,
                            source_colors,
                            hash,
                            editing_code,
                            had_source,
                        );
                    }
                } else if block.kind.is_image() {
                    // 图片块：按纹理/占位计算布局，绘制阶段自绘纹理或占位卡片。
                    let (url, _) = image::block_image_data(block).unwrap_or_default();
                    let state = image::ensure_image_state(
                        &mut self.image_cache,
                        self.attachment_root.as_deref(),
                        &url,
                        ctx,
                    );
                    let layout = image::image_block_layout(state, width, &style);
                    self.layout_cache
                        .set_block_layout_deferred(block.id, layout);
                    self.rendered_paints.remove(&id);
                } else if let Some((layout, paint)) = rendered::rendered_layout_and_paint(
                    block,
                    width,
                    &style,
                    &palette,
                    ctx,
                    current_reveal
                        .filter(|(id, _, _)| *id == block.id)
                        .map(|(_, start, end)| (start, end)),
                    ai_marker_block == Some(block.id),
                    ai_marker_block == Some(block.id),
                ) {
                    self.layout_cache
                        .set_block_layout_deferred(block.id, layout);
                    self.rendered_paints.insert(block.id, paint);
                } else {
                    // CodeBlock / Divider 或表格解析失败：保持源码布局与绘制。
                    self.layout_cache.remove_layout_deferred(id);
                    self.layout_cache
                        .ensure_block_layout(block, width, &style, &measurer);
                    if let Some(layout) = self.layout_cache.block_layout(id).cloned() {
                        cache_source_paint(
                            &mut self.source_paints,
                            &mut self.code_highlight_pending,
                            ctx,
                            block,
                            &layout,
                            &style,
                            source_colors,
                            hash,
                            editing_code,
                            had_source,
                        );
                    }
                }
                self.layout_hashes.insert(id, hash);
            }
            self.layout_cache.flush_prefix();
            if !any_new {
                break;
            }
        }
        self.prune_offscreen_caches(&layout_viewport, active, cursor_block);
    }

    /// 裁剪视口外块的渲染/行盒缓存：保留块高度（写入估算），保证滚动条稳定。
    fn prune_offscreen_caches(
        &mut self,
        viewport: &Viewport,
        active: Option<BlockId>,
        cursor_block: Option<BlockId>,
    ) {
        let ordered: Vec<BlockId> = self.layout_cache.ordered_ids().to_vec();
        if ordered.is_empty() {
            self.rendered_paints.clear();
            self.source_paints.clear();
            self.code_highlight_pending.clear();
            self.layout_hashes.clear();
            return;
        }
        let visible: Vec<BlockId> = self.layout_cache.visible_blocks(viewport).to_vec();
        let (start, end) = match (visible.first(), visible.last()) {
            (Some(first), Some(last)) => {
                let start = ordered.iter().position(|id| id == first).unwrap_or(0);
                let end = ordered
                    .iter()
                    .position(|id| id == last)
                    .map(|idx| idx + 1)
                    .unwrap_or(0);
                (start, end)
            }
            _ => (0, 0),
        };
        // visible_blocks 已含上下各 1 个缓冲块；再扩 1 个，得到上下各 2 块。
        let keep_start = if end > start {
            start.saturating_sub(1)
        } else {
            0
        };
        let keep_end = if end > start {
            (end + 1).min(ordered.len())
        } else {
            0
        };
        let mut keep: std::collections::HashSet<BlockId> = if end > start {
            ordered[keep_start..keep_end].iter().copied().collect()
        } else {
            std::collections::HashSet::new()
        };
        keep.extend(active);
        keep.extend(cursor_block);
        keep.extend(self.selected_block);
        keep.extend(self.layout_selected_code);
        keep.extend(self.table_cell_edit.as_ref().map(|edit| edit.block));
        keep.extend(self.table_edit_source);

        for id in ordered {
            if keep.contains(&id) {
                continue;
            }
            self.rendered_paints.remove(&id);
            self.source_paints.remove(&id);
            self.code_highlight_pending.remove(&id);
            self.layout_hashes.remove(&id);
            self.layout_cache.release_layout_preserving_height(id);
        }
        self.layout_cache.flush_prefix();
    }
}

#[allow(clippy::too_many_arguments)]
fn cache_source_paint(
    source_paints: &mut std::collections::HashMap<BlockId, Arc<render::SourcePaint>>,
    code_highlight_pending: &mut std::collections::HashMap<BlockId, (u64, Instant)>,
    ctx: &egui::Context,
    block: &Block,
    layout: &BlockLayout,
    style: &Style,
    colors: render::RenderColors,
    block_hash: u64,
    editing_code: bool,
    had_source: bool,
) {
    // 只在“当前光标块的 CodeBlock 且已有旧缓存（说明正在连续编辑）”时按体积防抖；
    // 首次打开/非活动块立即高亮。
    if editing_code && had_source && block.text.len() > 8 * 1024 {
        let delay = if block.text.len() <= 32 * 1024 {
            Duration::from_millis(45)
        } else {
            Duration::from_millis(180)
        };
        let paint = render::build_source_paint(ctx, block, layout, style, colors, false);
        source_paints.insert(block.id, Arc::new(paint));
        code_highlight_pending.insert(block.id, (block_hash, Instant::now() + delay));
        ctx.request_repaint_after(delay);
        return;
    }
    let paint = render::build_source_paint(ctx, block, layout, style, colors, true);
    source_paints.insert(block.id, Arc::new(paint));
    code_highlight_pending.remove(&block.id);
}

impl EditorView {
    /// 视口外块的粗略高度估算（按块类型、字号、换行和字符数），用于懒布局的滚动高度。
    /// 实际进入视口后会以字体测量结果替换。
    pub(crate) fn estimate_block_height(block: &Block, width: f32, style: &Style) -> f32 {
        let width = width.max(1.0);
        let gap = if block.kind.is_list_item() {
            style.list_gap
        } else {
            style.paragraph_gap
        };
        let (font_size, line_height, top_pad, avg_char_ratio) = match &block.kind {
            BlockKind::Heading(level) => {
                let idx = usize::from((*level).clamp(1, 6) - 1);
                let scale = style.heading_scale[idx];
                (
                    style.font_size * scale,
                    style.line_height * scale,
                    style.heading_gap_before.max(0.0),
                    0.62,
                )
            }
            BlockKind::CodeBlock { .. } | BlockKind::MathBlock => {
                (style.code_font_size, style.line_height, 0.0, 0.62)
            }
            BlockKind::Paragraph
            | BlockKind::ListItem { .. }
            | BlockKind::Quote { .. }
            | BlockKind::Table
            | BlockKind::FootnoteDef { .. } => (style.font_size, style.line_height, 0.0, 0.62),
            // 图片高度取决于实际纹理/占位，视口外先按 3 行估算；进入视口后精确测量。
            BlockKind::Image { .. } => return style.line_height * 3.0 + gap,
            BlockKind::Divider => return style.paragraph_gap,
        };
        let avg_char_width = (font_size * avg_char_ratio).max(1.0);
        let chars_per_line = ((width - 1.0) / avg_char_width).floor().max(1.0) as usize;
        let lines = Self::estimate_text_lines(&block.text, chars_per_line);
        top_pad + lines as f32 * line_height + gap
    }

    pub(crate) fn estimate_text_lines(text: &str, chars_per_line: usize) -> usize {
        if text.is_empty() {
            return 1;
        }
        let per_line = chars_per_line.max(1);
        text.split('\n')
            .map(|line| {
                let chars = line.chars().count();
                if chars == 0 {
                    1
                } else {
                    chars.div_ceil(per_line)
                }
            })
            .sum::<usize>()
            .max(1)
    }
}
