//! 可见块绘制、选区/光标/preedit 与交互。

use karst_core::{BlockId, BlockKind, Cursor, EditorSelectionSnapshot, Selection};
use karst_editor::{LayoutCache, Viewport};

use crate::measurer::layout_galley;
use crate::render::{self, font_and_line_height};
use crate::rendered::{self, RenderPalette, RenderedPaint};

use super::{EditorView, EditorViewOutput};

impl EditorView {
    /// 绘制块内文字范围高亮：优先使用实际绘制用的 galley 字形位置（CJK/混排不切半字）；
    /// 无 galley（如表格/尚未缓存源码）时退回行盒比例估算。
    #[allow(clippy::too_many_arguments)]
    fn paint_text_range(
        &self,
        painter: &egui::Painter,
        content_rect: egui::Rect,
        text_left: f32,
        block: &karst_core::Block,
        top: f32,
        lo: usize,
        hi: usize,
        fill: egui::Color32,
    ) {
        if lo >= hi {
            return;
        }
        let x_off = text_left + render::text_offset_x(block);
        if let Some(rendered::RenderedPaint::Inline {
            galley: Some(galley),
            source_map,
            top_pad,
            ..
        }) = self.rendered_paints.get(&block.id)
        {
            let origin = egui::pos2(x_off, content_rect.top() + top + *top_pad);
            render::paint_galley_char_range(
                painter,
                galley,
                origin,
                Some(source_map),
                lo,
                hi,
                fill,
            );
            return;
        }
        if let Some(galley) = self
            .source_paints
            .get(&block.id)
            .and_then(|paint| paint.galley.as_ref())
        {
            let top_pad = if block.kind.is_heading() {
                self.style.heading_gap_before.max(0.0)
            } else {
                0.0
            };
            let origin = egui::pos2(x_off, content_rect.top() + top + top_pad);
            render::paint_galley_char_range(painter, galley, origin, None, lo, hi, fill);
            return;
        }
        let Some(layout) = self.layout_cache.block_layout(block.id) else {
            return;
        };
        for line in &layout.lines {
            let s = lo.max(line.char_start);
            let e = hi.min(line.char_end);
            if s >= e {
                continue;
            }
            let chars = line.char_end.saturating_sub(line.char_start);
            let x_for = |offset: usize| -> f32 {
                if chars == 0 || line.width <= 0.0 {
                    0.0
                } else {
                    line.width
                        * (offset.saturating_sub(line.char_start).min(chars) as f32 / chars as f32)
                }
            };
            let rect = egui::Rect::from_min_max(
                egui::pos2(x_off + x_for(s), content_rect.top() + top + line.y),
                egui::pos2(
                    x_off + x_for(e),
                    content_rect.top() + top + line.y + line.height,
                ),
            );
            painter.rect_filled(rect, 0.0, fill);
        }
    }

    fn render_colors(&self) -> render::RenderColors {
        render::RenderColors::from_style(&self.render_style)
    }

    /// 在 `ScrollArea` 闭包内绘制内容并处理点击定位。
    pub(crate) fn paint_contents(
        &mut self,
        ui: &mut egui::Ui,
        viewport: egui::Rect,
        layout_width: f32,
        output: &mut EditorViewOutput,
        scroll_to_cursor: bool,
    ) {
        let scroll_y = viewport.min.y;
        self.scroll_y = scroll_y;
        // 后台图片解码完成时在主线程上传纹理，并让所有图片块重新按新尺寸布局。
        let image_poll_changed = self.image_cache.poll_results(ui.ctx());
        if image_poll_changed {
            let image_ids: Vec<BlockId> = self
                .session
                .document()
                .blocks
                .iter()
                .filter(|block| block.kind.is_image())
                .map(|block| block.id)
                .collect();
            for id in image_ids {
                self.layout_hashes.remove(&id);
                self.rendered_paints.remove(&id);
            }
        }
        let selected_before = self.selected_block;
        let palette = RenderPalette::from_render_style(&self.render_style);
        self.sync_table_edit_mode();
        let active_before = self.source_block_id();
        let reveal_before = self.reveal_state();
        // 先按当前视口懒布局可见块，命中测试与内容高度都基于最新布局。
        let layout_viewport = Viewport {
            scroll_y,
            height: viewport.height(),
            width: layout_width,
        };
        self.refresh_layout(
            ui.ctx(),
            layout_viewport,
            active_before,
            palette,
            reveal_before.clone(),
        );
        if self.table_cell_edit.is_none()
            && self.table_edit_source.is_none()
            && let Some((block, row, col)) = self.pending_table_cell_move.take()
        {
            self.begin_table_cell_edit(block, row, col);
        }
        let total_height = self.layout_cache.total_height();

        let (content_rect, _) = ui.allocate_exact_size(
            egui::vec2(viewport.width().max(1.0), total_height.max(1.0)),
            egui::Sense::hover(),
        );

        let text_left =
            render::column_left(content_rect.left(), content_rect.width(), layout_width);

        // 交互/焦点：整个内容矩形是一个可点击的编辑器区域
        let editor_id = egui::Id::unique("karst_editor");
        let cell_edit_active = self.table_cell_edit.is_some();
        // 单元格编辑期间整块区域只做 hover，不注册 click/drag：
        // 否则整块 interact 会在按住/松开时抢走单元格 TextEdit 的焦点。
        let response = ui.interact(
            content_rect,
            editor_id,
            if cell_edit_active || self.input_suspended {
                egui::Sense::hover()
            } else {
                egui::Sense::click_and_drag()
            },
        );
        let primary_down = ui.input(|i| i.pointer.primary_down());
        let pointer_consumed_by_cell = cell_edit_active;
        if cell_edit_active && !self.input_suspended {
            let clicked = ui.input(|i| i.pointer.any_click());
            let pointer = ui.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()));
            if clicked
                && let Some(pointer) = pointer
                && let Some(cell_rect) = self.table_cell_edit_rect(content_rect, text_left)
                && !cell_rect.contains(pointer)
            {
                // 点击活动单元格外：优先把编辑态切到同一表格的另一单元格；
                // 点击表格外才提交并退出。绝不能落回“整表源码”分支。
                let active_block = self.table_cell_edit.as_ref().map(|edit| edit.block);
                let target = active_block.and_then(|block_id| {
                    let top = self.layout_cache.block_top(block_id)?;
                    let block = self.block_by_id(block_id)?;
                    let paint = self.rendered_paints.get(&block_id)?;
                    let block_pos = egui::pos2(text_left, content_rect.top() + top);
                    rendered::table_cell_at(block, paint, pointer, block_pos)
                        .map(|(row, col)| (block_id, row, col))
                });
                if let Some((block, row, col)) = target {
                    self.commit_table_cell_edit_inner(output, false);
                    self.pending_table_cell_move = Some((block, row, col));
                } else {
                    self.commit_table_cell_edit_inner(output, true);
                }
            }
        }
        if !pointer_consumed_by_cell
            && !self.input_suspended
            && (response.clicked() || response.is_pointer_button_down_on())
        {
            ui.memory_mut(|m| m.request_focus(editor_id));
            if let Some(pointer) = response.interact_pointer_pos() {
                if let Some(block_id) = self.task_checkbox_at(pointer, content_rect, text_left) {
                    // 点击 checkbox：切换任务项勾选状态（走命令/撤销/journal），不激活块。
                    if response.clicked()
                        && let Some(block) = self.block_by_id(block_id)
                        && let BlockKind::ListItem {
                            checked: Some(checked),
                            ..
                        } = &block.kind
                    {
                        let new_checked = !*checked;
                        if self.apply_and_report(vec![karst_core::Command::SetListItemChecked {
                            block: block_id,
                            checked: new_checked,
                        }]) {
                            self.mark_doc_changed(output);
                        }
                    }
                    self.pointer_anchor = None;
                    self.pointer_gesture_consumed = true;
                } else if !self.pointer_gesture_consumed {
                    let text_rect = Self::visible_text_rect(content_rect, viewport, layout_width);
                    let content_y = (pointer.y - text_rect.top()) + scroll_y;
                    let clicked_below_content = content_y > total_height;
                    let clicked_is_table = self
                        .layout_cache
                        .block_at_y(content_y)
                        .is_some_and(|(id, _)| self.is_table_block(id));
                    if clicked_below_content && self.table_edit_source.is_some() {
                        // 点击表格源码下方空白：退出表格源码编辑，恢复网格渲染。
                        self.table_edit_source = None;
                        self.pointer_anchor = None;
                        self.pointer_gesture_consumed = true;
                    } else if let Some((c, clicked_is_active)) = self.hit_test_pointer(
                        pointer,
                        text_rect,
                        content_rect,
                        scroll_y,
                        active_before,
                        ui.ctx(),
                    ) {
                        let inline_text = self
                            .block_by_id(c.block)
                            .is_some_and(|block| block.kind.is_text_container());
                        let block_element = self
                            .block_by_id(c.block)
                            .is_some_and(|block| super::is_selectable_block(&block.kind));
                        // 表格/图片的单击优先级最高：无论之前是否处于源码态，都退出源码
                        // 并选中整个块（双击才进入表格单元格编辑 / 图片保持选中）。
                        if block_element && response.clicked() && !response.double_clicked() {
                            self.pointer_anchor = None;
                            self.pointer_gesture_consumed = true;
                            self.pending_click_wikilink = None;
                            self.pending_click_footnote = None;
                            self.pending_click_link = None;
                            self.pending_click_tag = None;
                            self.pending_click_link = None;
                            self.pending_click_tag = None;
                            self.table_edit_source = None;
                            self.image_source = None;
                            self.table_cell_edit = None;
                            self.selected_block = Some(c.block);
                            let snapshot = EditorSelectionSnapshot {
                                cursor: Some(c),
                                selection: None,
                            };
                            if self.session.cursor() != &snapshot {
                                self.session.set_cursor(snapshot);
                            }
                            output.cursor_moved = true;
                        } else if response.double_clicked() && inline_text {
                            // 双击选词（行内文本块）。
                            if let Some(block) = self.block_by_id(c.block) {
                                let (lo, hi) = super::hit_test::word_range_at(
                                    karst_core::strip_ai_marker(&block.text),
                                    c.offset,
                                );
                                if lo < hi {
                                    let anchor = Cursor {
                                        block: c.block,
                                        offset: lo,
                                    };
                                    let focus = Cursor {
                                        block: c.block,
                                        offset: hi,
                                    };
                                    let snapshot = EditorSelectionSnapshot {
                                        cursor: Some(focus),
                                        selection: Some(Selection { anchor, focus }),
                                    };
                                    if self.session.cursor() != &snapshot {
                                        self.session.set_cursor(snapshot);
                                        output.cursor_moved = true;
                                    }
                                }
                            }
                            self.pointer_anchor = None;
                            self.pointer_gesture_consumed = true;
                            self.pending_click_wikilink = None;
                            self.pending_click_footnote = None;
                            self.pending_click_link = None;
                            self.pending_click_tag = None;
                            self.pending_click_link = None;
                            self.pending_click_tag = None;
                        } else if response.double_clicked() && !inline_text {
                            // 表格/图片整块选中后双击：表格进入单元格编辑；图片保持选中
                            //（图片源码由 Ctrl/Cmd+Enter 进入）。
                            self.pointer_anchor = None;
                            self.pointer_gesture_consumed = true;
                            if clicked_is_table
                                && self.table_edit_source.is_none()
                                && let Some(top) = self.layout_cache.block_top(c.block)
                                && let Some(block) = self.block_by_id(c.block)
                                && let Some(paint) = self.rendered_paints.get(&c.block)
                            {
                                let block_pos =
                                    egui::pos2(text_rect.left(), content_rect.top() + top);
                                if let Some((row, col)) =
                                    rendered::table_cell_at(block, paint, pointer, block_pos)
                                {
                                    let _ = self.begin_table_cell_edit(c.block, row, col);
                                    output.cursor_moved = true;
                                }
                            } else if self.block_by_id(c.block).is_some_and(|block| {
                                matches!(block.kind, BlockKind::CodeBlock { .. })
                            }) {
                                // 代码块双击：退出整块选中，进入代码内容编辑（光标跟随点击位置）。
                                self.selected_block = None;
                                let snapshot = EditorSelectionSnapshot {
                                    cursor: Some(c),
                                    selection: None,
                                };
                                if self.session.cursor() != &snapshot {
                                    self.session.set_cursor(snapshot);
                                }
                                output.cursor_moved = true;
                            }
                        } else if response.dragged()
                            && let Some(anchor) = self.pointer_anchor
                        {
                            self.selected_block = None;
                            self.pending_click_wikilink = None;
                            self.pending_click_footnote = None;
                            self.pending_click_link = None;
                            self.pending_click_tag = None;
                            self.pending_click_link = None;
                            self.pending_click_tag = None;
                            // 跨块拖选：允许焦点块与 anchor 不同（渲染态命中已映射回源码偏移）。
                            // 经过图片/表格/代码块等非行内文本块时，按拖动方向吸附到块首/块尾，
                            // 不改变块自身的渲染/编辑模式，避免高度变化导致来回切换激活。
                            let mut focus = c;
                            if let Some(block) = self.block_by_id(c.block)
                                && !block.kind.is_text_container()
                            {
                                let blocks = &self.session.document().blocks;
                                let anchor_idx = blocks
                                    .iter()
                                    .position(|b| b.id == anchor.block)
                                    .unwrap_or(0);
                                let target_idx = blocks
                                    .iter()
                                    .position(|b| b.id == c.block)
                                    .unwrap_or(anchor_idx);
                                if target_idx != anchor_idx {
                                    focus = Cursor {
                                        block: c.block,
                                        offset: if target_idx > anchor_idx {
                                            block.text.chars().count()
                                        } else {
                                            0
                                        },
                                    };
                                }
                            }
                            let selection = if anchor == focus {
                                None
                            } else {
                                Some(Selection { anchor, focus })
                            };
                            let snapshot = EditorSelectionSnapshot {
                                cursor: Some(focus),
                                selection,
                            };
                            if self.session.cursor() != &snapshot {
                                self.session.set_cursor(snapshot);
                                output.cursor_moved = true;
                            }
                        } else if inline_text {
                            self.selected_block = None;
                            // 行内渲染块（Paragraph/Heading/ListItem/Quote/FootnoteDef）：
                            // 按下即记录选区 anchor，拖动由上面的分支扩展；不切换源码模式。
                            if response.clicked() {
                                let command = ui.input(|i| i.modifiers.command);
                                // 快速点击时 press/release 可能落在同一帧，按下帧的 pending 尚未写入；
                                // 此时用当前命中偏移兜底解析目标（同样适用于布局切换后的 release）。
                                let footnote = self.pending_click_footnote.take().or_else(|| {
                                    self.block_by_id(c.block).and_then(|block| {
                                        super::hit_test::footnote_label_at(block, c.offset)
                                    })
                                });
                                let wikilink = self.pending_click_wikilink.take().or_else(|| {
                                    self.block_by_id(c.block).and_then(|block| {
                                        super::hit_test::wikilink_target_at(block, c.offset)
                                    })
                                });
                                let link = self.pending_click_link.take().or_else(|| {
                                    self.block_by_id(c.block).and_then(|block| {
                                        super::hit_test::link_target_at(block, c.offset)
                                    })
                                });
                                let tag = self.pending_click_tag.take().or_else(|| {
                                    self.block_by_id(c.block)
                                        .and_then(|block| super::hit_test::tag_at(block, c.offset))
                                });
                                self.pointer_anchor = None;
                                if command && let Some(target) = link {
                                    self.link_request = Some(target);
                                } else if command && let Some(tag) = tag {
                                    self.tag_request = Some(tag);
                                } else if let Some(label) = footnote
                                    && self.jump_to_footnote(&label)
                                {
                                    output.cursor_moved = true;
                                } else if let Some(target) = wikilink {
                                    self.wikilink_request = Some(target);
                                } else {
                                    let snapshot = EditorSelectionSnapshot {
                                        cursor: Some(c),
                                        selection: None,
                                    };
                                    if self.session.cursor() != &snapshot {
                                        self.session.set_cursor(snapshot);
                                        output.cursor_moved = true;
                                    }
                                }
                            } else if self.pointer_anchor.is_none() {
                                self.pointer_anchor = Some(c);
                                self.pending_click_footnote =
                                    self.block_by_id(c.block).and_then(|block| {
                                        super::hit_test::footnote_label_at(block, c.offset)
                                    });
                                self.pending_click_wikilink =
                                    self.block_by_id(c.block).and_then(|block| {
                                        super::hit_test::wikilink_target_at(block, c.offset)
                                    });
                                self.pending_click_link =
                                    self.block_by_id(c.block).and_then(|block| {
                                        super::hit_test::link_target_at(block, c.offset)
                                    });
                                self.pending_click_tag = self
                                    .block_by_id(c.block)
                                    .and_then(|block| super::hit_test::tag_at(block, c.offset));
                                let snapshot = EditorSelectionSnapshot {
                                    cursor: Some(c),
                                    selection: None,
                                };
                                if self.session.cursor() != &snapshot {
                                    self.session.set_cursor(snapshot);
                                    output.cursor_moved = true;
                                }
                            }
                        } else if !clicked_is_active {
                            // 点击源码块/表格：表格优先进入单元格内联编辑；其它源码块
                            // 仍激活为整块源码（下次布局切换），不做拖选。
                            self.pointer_anchor = None;
                            self.pending_click_wikilink = None;
                            self.pending_click_footnote = None;
                            self.pending_click_link = None;
                            self.pending_click_tag = None;
                            self.pending_click_link = None;
                            self.pending_click_tag = None;
                            let selectable = self
                                .block_by_id(c.block)
                                .is_some_and(|block| super::is_selectable_block(&block.kind));
                            // 整块选中不改变布局，不锁手势；否则双击的第二次
                            // release 会被 pointer_gesture_consumed 拦住。
                            if !selectable {
                                self.pointer_gesture_consumed = true;
                            }
                            if selectable {
                                // 表格/图片：单击选中整个块（不进入源码/单元格编辑）。
                                self.table_edit_source = None;
                                self.image_source = None;
                                self.table_cell_edit = None;
                                self.selected_block = Some(c.block);
                            } else {
                                self.selected_block = None;
                                self.table_edit_source = None;
                                self.image_source = None;
                            }
                            let snapshot = EditorSelectionSnapshot {
                                cursor: Some(c),
                                selection: None,
                            };
                            if self.session.cursor() != &snapshot {
                                self.session.set_cursor(snapshot);
                            }
                            output.cursor_moved = true;
                        } else if self.pointer_anchor.is_none() || response.clicked() {
                            self.selected_block = None;
                            if !self.is_table_block(c.block) {
                                self.table_edit_source = None;
                            }
                            self.pointer_anchor = Some(c);
                            let snapshot = EditorSelectionSnapshot {
                                cursor: Some(c),
                                selection: None,
                            };
                            if self.session.cursor() != &snapshot {
                                self.session.set_cursor(snapshot);
                                output.cursor_moved = true;
                            }
                        } else if self.session.cursor().selection.is_none() {
                            let snapshot = EditorSelectionSnapshot {
                                cursor: Some(c),
                                selection: None,
                            };
                            if self.session.cursor() != &snapshot {
                                self.session.set_cursor(snapshot);
                                output.cursor_moved = true;
                            }
                        }
                    }
                }
            }
        }
        if !primary_down {
            self.pointer_anchor = None;
            self.pointer_gesture_consumed = false;
            self.pending_click_wikilink = None;
            self.pending_click_footnote = None;
            self.pending_click_link = None;
            self.pending_click_tag = None;
        }
        self.focused = ui.memory(|m| m.has_focus(editor_id));
        if !self.focused {
            self.table_edit_source = None;
        }
        self.sync_table_edit_mode();
        self.sync_code_lang_edit(output);

        // 焦点或光标块变化后只需重排受影响的块（仅点击/聚焦变化时发生）。
        let active = self.source_block_id();
        let reveal = self.reveal_state();
        if active != active_before
            || reveal != reveal_before
            || output.doc_changed
            || self.selected_block != selected_before
            || self.has_due_code_highlight(std::time::Instant::now())
            || image_poll_changed
        {
            self.refresh_layout(ui.ctx(), layout_viewport, active, palette, reveal);
        }
        self.refresh_document_caches();

        // 可见块（克隆 ID，结束对 layout_cache 的借用）
        let visible: Vec<BlockId> = self
            .layout_cache
            .visible_blocks(&Viewport {
                scroll_y,
                height: viewport.height(),
                width: layout_width,
            })
            .to_vec();

        let cursor_block = self.current_cursor().map(|c| c.block);
        let blocks = &self.session.document().blocks;

        for id in visible {
            let Some(&idx) = self.block_index.get(&id) else {
                continue;
            };
            let Some(block) = blocks.get(idx) else {
                continue;
            };
            let (Some(top), Some(layout)) = (
                self.layout_cache.block_top(id),
                self.layout_cache.block_layout(id),
            ) else {
                continue;
            };
            let pos = egui::pos2(text_left, content_rect.top() + top);
            let marker = self.cached_list_markers.get(&id).map(String::as_str);
            let source_galley = self
                .source_paints
                .get(&id)
                .and_then(|paint| paint.galley.as_ref());
            if self.selected_block == Some(id) && matches!(block.kind, BlockKind::CodeBlock { .. })
            {
                render::paint_selected_code_block(
                    ui.painter(),
                    block,
                    layout,
                    pos,
                    &self.style,
                    self.render_colors(),
                    source_galley,
                );
            } else if Some(id) == active {
                render::paint_block(
                    ui.painter(),
                    block,
                    layout,
                    pos,
                    &self.style,
                    render::RenderColors {
                        text: self.render_style.text_primary,
                        text_secondary: self.render_style.text_secondary,
                        code_bg: self.render_style.code_bg,
                        quote: self.render_style.accent,
                        divider: self.render_style.border_subtle,
                        code_radius: self.render_style.radius_md,
                        accent: self.render_style.accent,
                        accent_weak: self.render_style.accent_weak,
                        warning: self.render_style.warning,
                        warning_bg: self.render_style.warning_bg,
                        error: self.render_style.error,
                        error_weak: self.render_style.error_weak,
                        border: self.render_style.border,
                        bg_content: self.render_style.bg_content,
                    },
                    marker,
                    source_galley,
                );
            } else if block.kind.is_image() {
                super::image::paint_image_block(
                    ui.painter(),
                    block,
                    layout,
                    pos,
                    &self.image_cache,
                    &self.style,
                    &palette,
                    self.focused
                        && active.is_none()
                        && (Some(id) == cursor_block || self.selected_block == Some(id)),
                );
            } else if let Some(paint) = self.rendered_paints.get(&id) {
                rendered::paint_rendered_block(
                    ui.painter(),
                    block,
                    paint,
                    pos,
                    &rendered::PaintParams {
                        style: &self.style,
                        palette,
                        list_marker: marker,
                        selected: self.focused
                            && active.is_none()
                            && (Some(id) == cursor_block || self.selected_block == Some(id)),
                        hover_enabled: !self.input_suspended,
                    },
                );
            } else {
                render::paint_block(
                    ui.painter(),
                    block,
                    layout,
                    pos,
                    &self.style,
                    render::RenderColors {
                        text: self.render_style.text_primary,
                        text_secondary: self.render_style.text_secondary,
                        code_bg: self.render_style.code_bg,
                        quote: self.render_style.accent,
                        divider: self.render_style.border_subtle,
                        code_radius: self.render_style.radius_md,
                        accent: self.render_style.accent,
                        accent_weak: self.render_style.accent_weak,
                        warning: self.render_style.warning,
                        warning_bg: self.render_style.warning_bg,
                        error: self.render_style.error,
                        error_weak: self.render_style.error_weak,
                        border: self.render_style.border,
                        bg_content: self.render_style.bg_content,
                    },
                    marker,
                    source_galley,
                );
            }
        }

        // 选中代码块的语言围栏编辑器（块绘制之后）。
        self.paint_code_lang_editor(ui, content_rect, text_left, output);

        // 表格单元格内联编辑器覆盖在网格之上（在块绘制之后、选区/光标之前）。
        self.paint_table_cell_editor(ui, content_rect, text_left, output);

        // 悬停提示：标准链接/自动链接显示目标 URL，行内标签与 Wikilink 显示可执行动作。
        if response.hovered() && !self.input_suspended && !cell_edit_active {
            if let Some(pointer) = response.hover_pos() {
                let text_rect = Self::visible_text_rect(content_rect, viewport, layout_width);
                let active_now = self.source_block_id();
                if let Some((c, _)) = self.hit_test_pointer(
                    pointer,
                    text_rect,
                    content_rect,
                    scroll_y,
                    active_now,
                    ui.ctx(),
                ) && let Some(block) = self.block_by_id(c.block)
                {
                    let tooltip = super::hit_test::link_target_at(block, c.offset)
                        .map(|url| format!("Ctrl/Cmd+Click 打开链接：{url}"))
                        .or_else(|| {
                            super::hit_test::tag_at(block, c.offset)
                                .map(|tag| format!("Ctrl/Cmd+Click 筛选标签：#{tag}"))
                        })
                        .or_else(|| {
                            super::hit_test::wikilink_target_at(block, c.offset)
                                .map(|target| format!("打开笔记：{target}"))
                        });
                    if let Some(text) = tooltip {
                        response.show_tooltip_text(text);
                    }
                }
            }
        }

        let snapshot = self.session.cursor().clone();

        // 查找命中高亮（其它匹配弱背景，当前匹配强调背景；选区/光标绘制在其上）。
        if !self.find_highlights.is_empty() {
            for &(block_id, start, end) in &self.find_highlights {
                let Some(block) = self.block_by_id(block_id) else {
                    continue;
                };
                if !(block.kind.is_text_container()
                    || matches!(
                        block.kind,
                        karst_core::BlockKind::CodeBlock { .. } | karst_core::BlockKind::MathBlock
                    ))
                {
                    continue;
                }
                let is_current = self.find_current == Some((block_id, start, end))
                    || self.find_current.is_none();
                let fill = if is_current {
                    // 叠加在文字之上，必须保留透明通道，避免当前匹配的底色遮住文字。
                    let highlight = self.render_style.highlight_bg;
                    egui::Color32::from_rgba_unmultiplied(
                        highlight.r(),
                        highlight.g(),
                        highlight.b(),
                        140,
                    )
                } else {
                    self.render_style.accent_weak
                };
                let Some(top) = self.layout_cache.block_top(block_id) else {
                    continue;
                };
                self.paint_text_range(
                    ui.painter(),
                    content_rect,
                    text_left,
                    block,
                    top,
                    start,
                    end,
                    fill,
                );
            }
        }

        // 选区（先画，光标压在上面；M1 仅同块内）
        if let Some(selection) = &snapshot.selection
            && self.focused
        {
            let text_range_painter = |painter: &egui::Painter,
                                      block: &karst_core::Block,
                                      top: f32,
                                      lo: usize,
                                      hi: usize,
                                      fill: egui::Color32| {
                self.paint_text_range(painter, content_rect, text_left, block, top, lo, hi, fill);
            };
            render::paint_selection(
                ui.painter(),
                content_rect,
                text_left,
                selection,
                self.session.document(),
                &self.layout_cache,
                &self.style,
                self.render_style.accent_weak,
                self.render_style.accent,
                self.render_style.radius_md,
                Some(&text_range_painter),
            );
        }

        // 光标 + IME preedit + 候选框锚点
        let caret_rect = if self.focused && self.selected_block.is_none() {
            self.caret_rect(&snapshot, content_rect, text_left, ui.ctx())
        } else {
            None
        };
        self.last_caret_rect = caret_rect;
        // 程序性跳转（查找上下处/大纲点击/脚注返回）即使焦点在查找框等控件，
        // 也必须滚动编辑器到目标光标；光标绘制仍只在编辑器聚焦时进行。
        if scroll_to_cursor {
            let align = if self.pending_scroll_align_top {
                Some(egui::Align::TOP)
            } else {
                None
            };
            if let Some(target) = self.caret_rect(&snapshot, content_rect, text_left, ui.ctx()) {
                // 键盘输入/回车后立即跟随；大纲点击跳转对齐顶部，其余仅保证可见。
                ui.scroll_to_rect_animation(target, align, egui::style::ScrollAnimation::none());
            }
            self.pending_scroll_align_top = false;
        }
        if let Some(caret) = caret_rect {
            let accent = self.render_style.accent;
            ui.painter().line_segment(
                [caret.left_top(), caret.left_bottom()],
                egui::Stroke::new(1.5, accent),
            );
            if let Some(host) = &self.window_host {
                host.set_ime_cursor_area(caret.left_top(), caret.size());
            }
            if self.ime.is_composing() && !self.ime.preedit().is_empty() {
                render::paint_preedit(
                    ui.painter(),
                    ui.ctx(),
                    egui::pos2(caret.left() + 2.0, caret.top()),
                    self.ime.preedit(),
                    &self.style,
                    self.render_style.accent,
                );
            }
        }
    }
    /// 若 `pointer` 落在任务项 checkbox 的点击热区内，返回该块 ID。
    pub(crate) fn task_checkbox_at(
        &self,
        pointer: egui::Pos2,
        content_rect: egui::Rect,
        text_left: f32,
    ) -> Option<BlockId> {
        // content_rect.top() 已包含滚动偏移（屏幕坐标），布局 block_top 是内容坐标，
        // 因此这里不能再加 scroll_y，否则滚动后命中会落到别的块上。
        let content_y = pointer.y - content_rect.top();
        let (id, top) = self.layout_cache.block_at_y(content_y)?;
        let block = self.block_by_id(id)?;
        let BlockKind::ListItem {
            indent,
            checked: Some(_),
            ..
        } = &block.kind
        else {
            return None;
        };
        let block_pos = egui::pos2(text_left, content_rect.top() + top);
        let hit = render::task_checkbox_hit_rect(block_pos, *indent, self.style.line_height);
        hit.contains(pointer).then_some(id)
    }

    /// 光标矩形（屏幕坐标；宽度 1px、高度为当前行高）。
    /// 光标所在块已不存在、或布局缺失时返回 `None`。
    pub(crate) fn caret_rect(
        &self,
        snapshot: &EditorSelectionSnapshot,
        content_rect: egui::Rect,
        text_left: f32,
        ctx: &egui::Context,
    ) -> Option<egui::Rect> {
        // 优先用快照光标；若其块已不存在（如撤销到另一状态）回退到 current_cursor 的有效光标
        let cursor = match snapshot.cursor {
            Some(c) if self.block_by_id(c.block).is_some() => c,
            _ => self.current_cursor()?,
        };
        let block = self.block_by_id(cursor.block)?;
        let top = self.layout_cache.block_top(block.id)?;

        // 行内块/表格网格使用渲染布局：通过 source_map 把源码偏移映射到显示字符位置。
        if let Some(paint) = self.rendered_paints.get(&block.id) {
            match paint {
                RenderedPaint::Table(_) => return None,
                RenderedPaint::Inline {
                    galley,
                    source_map,
                    text_len,
                    top_pad,
                    ..
                } => {
                    let offset = cursor.offset.min(*text_len);
                    let line_height = self.style.line_height;
                    let (display_index, caret) = match galley {
                        Some(galley) => {
                            let idx = source_map
                                .iter()
                                .position(|&source| source >= offset)
                                .unwrap_or(source_map.len().saturating_sub(1));
                            let caret = galley.pos_from_cursor(egui::text::CCursor {
                                index: egui::text::CharIndex(idx),
                                prefer_next_row: false,
                            });
                            (idx, caret)
                        }
                        None => (
                            0,
                            egui::Rect::from_min_size(
                                egui::pos2(0.0, 0.0),
                                egui::vec2(0.0, line_height),
                            ),
                        ),
                    };
                    let _ = display_index;
                    let x_off = text_left + render::text_offset_x(block);
                    let height = if caret.height() > 0.0 {
                        caret.height()
                    } else {
                        line_height
                    };
                    return Some(egui::Rect::from_min_size(
                        egui::pos2(
                            x_off + caret.left(),
                            content_rect.top() + top + *top_pad + caret.top(),
                        ),
                        egui::vec2(1.0, height),
                    ));
                }
            }
        }

        // Divider 没有行盒：光标画在块顶（高度用一个行高）
        if matches!(block.kind, BlockKind::Divider) {
            let screen_y = content_rect.top() + top;
            return Some(egui::Rect::from_min_size(
                egui::pos2(text_left, screen_y),
                egui::vec2(1.0, self.style.line_height),
            ));
        }

        let layout = self.layout_cache.block_layout(block.id)?;
        let x_off = text_left + render::text_offset_x(block);
        let (font_id, line_height) = font_and_line_height(block, &self.style);
        let offset = cursor.offset.min(karst_core::visible_char_len(&block.text));
        let caret = if block.text.is_empty() {
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(0.0, line_height))
        } else {
            let galley = layout_galley(
                ctx,
                &block.text,
                font_id,
                line_height,
                layout.width.max(1.0),
                egui::Color32::from_gray(30),
            );
            galley.pos_from_cursor(egui::text::CCursor {
                index: egui::text::CharIndex(offset),
                prefer_next_row: false,
            })
        };
        let height = if caret.height() > 0.0 {
            caret.height()
        } else {
            line_height
        };
        Some(egui::Rect::from_min_size(
            egui::pos2(x_off + caret.left(), content_rect.top() + top + caret.top()),
            egui::vec2(1.0, height),
        ))
    }
}
