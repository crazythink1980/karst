//! 每帧渲染编排与输入事件处理。

use karst_core::{BlockKind, EditorSelectionSnapshot};
use karst_editor::Viewport;

use crate::input::{EditorAction, inline_format_shortcut, translate_event};
use crate::render;
use crate::rendered::RenderPalette;

use super::{EditorView, EditorViewOutput, vertical_cursor};

/// 是否属于会触发编辑的输入事件（用于焦点的“无主时自动接管”判断）。
pub(crate) fn is_editing_event(event: &egui::Event) -> bool {
    match event {
        egui::Event::Text(text) => !text.is_empty(),
        egui::Event::Ime(_) => true,
        egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => {
            modifiers.is_none()
                && matches!(
                    key,
                    egui::Key::Enter
                        | egui::Key::Backspace
                        | egui::Key::Delete
                        | egui::Key::ArrowLeft
                        | egui::Key::ArrowRight
                        | egui::Key::ArrowUp
                        | egui::Key::ArrowDown
                )
        }
        _ => false,
    }
}

impl EditorView {
    /// 渲染一帧并处理输入（键盘/IME 在编辑区有焦点时；鼠标点击定位光标）。
    ///
    /// 处理顺序：
    /// 1. 读焦点状态（`ui.memory` 中本编辑器的焦点）；
    /// 2. 若聚焦：逐条处理 `ui.input` 的事件（每条之后重新读文档/光标，保证同帧多个事件
    ///    组成的块级标记序列也能正确触发）；修饰键组合留给 `karst-ui` 的快捷键层；
    /// 3. 布局（按内容哈希增量更新；宽度/DPI 变化时全量重排）；
    /// 4. `ScrollArea::show_viewport` 内绘制可见块 + 选区 + 光标 + preedit，并把光标位置
    ///    通过 `WindowHost` 告知窗口（IME 候选框跟随）。
    pub fn show(&mut self, ui: &mut egui::Ui) -> EditorViewOutput {
        let ctx = ui.ctx().clone();
        let mut output = EditorViewOutput::default();

        let editor_id = egui::Id::unique("karst_editor");
        let events: Vec<egui::Event> = ui.input(|i| i.events.clone());

        // 焦点：
        // 1) 首次 show 自动聚焦编辑区（M1 单编辑器；启动后无需先点击就能输入）；
        // 2) 若当前没有任何 egui 控件持有焦点（例如按 Esc 使 egui 清除了焦点），
        //    且本帧有编辑类输入事件 → 重新接管焦点（仍有其它控件聚焦时不抢）。
        if self.request_initial_focus && !self.input_suspended {
            self.request_initial_focus = false;
            ui.memory_mut(|m| m.request_focus(editor_id));
        }
        self.focused = ui.memory(|m| m.has_focus(editor_id));
        if !self.input_suspended
            && !self.focused
            && ui.memory(|m| m.focused().is_none())
            && events.iter().any(is_editing_event)
        {
            ui.memory_mut(|m| m.request_focus(editor_id));
            self.focused = ui.memory(|m| m.has_focus(editor_id));
        }

        // 编辑器自己处理方向键/Tab：不要让 egui 的焦点导航把这些键解释为“移动焦点”。
        // 1) 设置 focus lock filter（后续帧持续生效）；
        // 2) 对当前帧已是方向的焦点请求，显式取消方向（filter 可能在本帧输入阶段尚未生效）。
        if self.focused {
            let nav_key = events.iter().any(|event| match event {
                egui::Event::Key {
                    key:
                        egui::Key::ArrowLeft
                        | egui::Key::ArrowRight
                        | egui::Key::ArrowUp
                        | egui::Key::ArrowDown,
                    pressed: true,
                    modifiers,
                    ..
                } => modifiers.is_none(),
                egui::Event::Key {
                    key: egui::Key::Tab,
                    pressed: true,
                    ..
                } => true,
                _ => false,
            });
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    editor_id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: false,
                    },
                );
                if nav_key {
                    m.move_focus(egui::FocusDirection::None);
                }
            });
        }

        if std::env::var_os("KARST_DEBUG_INPUT").is_some() {
            eprintln!(
                "karst-editor-egui: focused={} events={:?}",
                self.focused,
                events
                    .iter()
                    .filter(|e| matches!(
                        e,
                        egui::Event::Text(_) | egui::Event::Key { .. } | egui::Event::Ime(_)
                    ))
                    .collect::<Vec<_>>()
            );
        }

        // 1) 键盘 / IME 输入（仅当编辑器持有焦点且未被模态弹窗挂起）
        if self.focused && !self.input_suspended {
            for event in &events {
                // 整块选中（表格/图片）：不显示光标，不进入普通编辑；支持
                // Esc 取消、Delete 删除、复制/剪切/粘贴、Ctrl/Cmd+Enter 源码。
                if self.selected_block.is_some() {
                    match event {
                        egui::Event::Copy => {
                            let _ = self.copy_selected_block(&ctx);
                        }
                        egui::Event::Cut => {
                            if self.copy_selected_block(&ctx) && self.delete_selected_block() {
                                self.mark_doc_changed(&mut output);
                            }
                        }
                        egui::Event::Paste(text) => {
                            if self.replace_selected_block_with_markdown(text) {
                                self.mark_doc_changed(&mut output);
                            }
                        }
                        egui::Event::Key {
                            key: egui::Key::Escape,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.is_none() => {
                            self.selected_block = None;
                        }
                        egui::Event::Key {
                            key: egui::Key::Delete | egui::Key::Backspace,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.is_none() => {
                            if self.delete_selected_block() {
                                self.mark_doc_changed(&mut output);
                            }
                        }
                        egui::Event::Key {
                            key: egui::Key::Enter,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.command && !modifiers.shift && !modifiers.alt => {
                            if let Some(id) = self.selected_block.take() {
                                if self.is_table_block(id) {
                                    self.enter_table_source_mode(id);
                                } else if self.block_by_id(id).is_some_and(|b| b.kind.is_image()) {
                                    self.image_source = Some(id);
                                } else if self
                                    .block_by_id(id)
                                    .is_some_and(|b| matches!(b.kind, BlockKind::CodeBlock { .. }))
                                {
                                    // 代码块：退出整块选中，光标落到代码末尾进入编辑。
                                    let len = self
                                        .block_by_id(id)
                                        .map(|b| b.text.chars().count())
                                        .unwrap_or(0);
                                    self.session.set_cursor(EditorSelectionSnapshot {
                                        cursor: Some(karst_core::Cursor {
                                            block: id,
                                            offset: len,
                                        }),
                                        selection: None,
                                    });
                                }
                                self.editor_focus_after_block_selection();
                            }
                        }
                        _ => {}
                    }
                    continue;
                }
                // 表格网格状态：
                // - Esc 退出表格源码编辑；
                // - Enter 进入表格源码编辑（本次不插入换行）；
                // - 其他编辑类输入自动进入源码编辑后再按正常流程处理。
                if let egui::Event::Key {
                    key: egui::Key::Escape,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                    && modifiers.is_none()
                    && (self.table_edit_source.is_some() || self.image_source.is_some())
                {
                    self.table_edit_source = None;
                    self.image_source = None;
                    continue;
                }
                // 图片块：点击只选中，获得焦点后 Ctrl/Cmd+Enter 才进入整图源码。
                if let Some(cursor) = self.current_cursor()
                    && self
                        .block_by_id(cursor.block)
                        .is_some_and(|b| b.kind.is_image())
                    && let egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: true,
                        modifiers,
                        ..
                    } = event
                    && modifiers.command
                    && !modifiers.shift
                    && !modifiers.alt
                {
                    self.image_source = Some(cursor.block);
                    continue;
                }
                if self.table_edit_source.is_none()
                    && self.table_cell_edit.is_none()
                    && let Some(cursor) = self.current_cursor()
                    && self.is_table_block(cursor.block)
                {
                    if let egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: true,
                        modifiers,
                        ..
                    } = event
                    {
                        if modifiers.command && !modifiers.shift && !modifiers.alt {
                            // 整表源码逃生通道：Ctrl/Cmd+Enter，光标落在源码末尾。
                            self.enter_table_source_mode(cursor.block);
                            continue;
                        }
                        if modifiers.is_none() {
                            // 网格上 Enter：进入当前光标所在单元格的编辑态。
                            if let Some((row, col)) =
                                self.table_cell_at_offset(cursor.block, cursor.offset)
                            {
                                self.begin_table_cell_edit(cursor.block, row, col);
                            }
                            // 未命中单元格时也保持网格，不自动进入整表源码。
                            continue;
                        }
                    }
                    // 表格网格上除 Ctrl/Cmd+Enter（上方处理）和 Enter（进入
                    // 单元格编辑）外的编辑型输入不再自动切整表源码，也不允许
                    // 静默写入表格源码；保持网格选中语义。
                    let suppress_editing = matches!(
                        event,
                        egui::Event::Text(_)
                            | egui::Event::Ime(_)
                            | egui::Event::Paste(_)
                            | egui::Event::Cut
                    ) || matches!(
                        event,
                        egui::Event::Key {
                            key: egui::Key::Backspace
                                | egui::Key::Delete
                                | egui::Key::Tab,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.is_none()
                    );
                    if suppress_editing {
                        continue;
                    }
                }
                // M3a：Ctrl/Cmd+Shift+Enter 切换当前任务项勾选。
                if let egui::Event::Key {
                    key: egui::Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                    && modifiers.command
                    && modifiers.shift
                    && !modifiers.alt
                {
                    if self.toggle_current_task_checked() {
                        self.mark_doc_changed(&mut output);
                    }
                    continue;
                }
                // M2.5 行内格式快捷键：走 ToggleInlineFormat 命令批次（撤销栈 + journal）。
                if let Some(kind) = inline_format_shortcut(event) {
                    if self.toggle_inline_format(kind) {
                        self.mark_doc_changed(&mut output);
                    }
                    continue;
                }
                // 剪贴板事件由 egui-winit 根据 Ctrl/Cmd+C/X/V 生成。
                match event {
                    egui::Event::Copy => {
                        let _ = self.copy_selection(&ctx);
                        continue;
                    }
                    egui::Event::Cut => {
                        if self.copy_selection(&ctx) && self.delete_selection() {
                            self.mark_doc_changed(&mut output);
                        }
                        continue;
                    }
                    egui::Event::Paste(text) => {
                        if self.paste_text(text) {
                            self.mark_doc_changed(&mut output);
                        }
                        continue;
                    }
                    _ => {}
                }
                // Tab / Shift+Tab：列表项缩进/反缩进（同时把子树一起移动一级）。
                if let egui::Event::Key {
                    key: egui::Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                {
                    let shift_only =
                        modifiers.shift && !modifiers.ctrl && !modifiers.alt && !modifiers.command;
                    if modifiers.is_none() || shift_only {
                        let delta = if shift_only { -1 } else { 1 };
                        if self.indent_list_item(delta) {
                            self.mark_doc_changed(&mut output);
                        }
                        continue;
                    }
                }
                // M5：Home/End、Shift+方向键选区扩展、Ctrl/Cmd+A 全选。
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                {
                    let shift_only =
                        modifiers.shift && !modifiers.command && !modifiers.ctrl && !modifiers.alt;
                    let no_mod = modifiers.is_none();
                    if shift_only || no_mod {
                        match key {
                            egui::Key::Home => {
                                if self.move_cursor_home_end(false, shift_only) {
                                    output.cursor_moved = true;
                                }
                                continue;
                            }
                            egui::Key::End => {
                                if self.move_cursor_home_end(true, shift_only) {
                                    output.cursor_moved = true;
                                }
                                continue;
                            }
                            egui::Key::ArrowLeft if shift_only => {
                                if self.extend_selection_horizontal(true) {
                                    output.cursor_moved = true;
                                }
                                continue;
                            }
                            egui::Key::ArrowRight if shift_only => {
                                if self.extend_selection_horizontal(false) {
                                    output.cursor_moved = true;
                                }
                                continue;
                            }
                            egui::Key::ArrowUp | egui::Key::ArrowDown if shift_only => {
                                let up = matches!(key, egui::Key::ArrowUp);
                                let Some(cursor) = self.current_cursor() else {
                                    continue;
                                };
                                let layout_width = render::layout_width_for(ui.available_width());
                                self.sync_table_edit_mode();
                                let active = self.source_block_id();
                                let palette = RenderPalette::from_render_style(&self.render_style);
                                let reveal = self.reveal_state();
                                self.refresh_layout(
                                    &ctx,
                                    Viewport {
                                        scroll_y: self.scroll_y,
                                        height: ui.available_height().max(1.0),
                                        width: layout_width,
                                    },
                                    active,
                                    palette,
                                    reveal,
                                );
                                if let Some(target) = vertical_cursor(
                                    self.session.document(),
                                    &self.layout_cache,
                                    &cursor,
                                    up,
                                ) && self.extend_selection_to(target)
                                {
                                    output.cursor_moved = true;
                                }
                                continue;
                            }
                            _ => {}
                        }
                    }
                    if modifiers.command
                        && !modifiers.alt
                        && !modifiers.shift
                        && matches!(key, egui::Key::A)
                    {
                        if self.select_all() {
                            output.cursor_moved = true;
                        }
                        continue;
                    }
                }
                // M4/M5：Alt+Left 返回上一次脚注跳转位置。
                if let egui::Event::Key {
                    key: egui::Key::ArrowLeft,
                    pressed: true,
                    modifiers,
                    ..
                } = event
                    && modifiers.alt
                    && !modifiers.command
                    && !modifiers.shift
                {
                    if self.navigate_back() {
                        output.cursor_moved = true;
                    }
                    continue;
                }
                // 带修饰键的按键（Ctrl/Cmd/Alt/Shift 组合）交给 karst-ui 的快捷键层；
                // 其余修饰键组合在编辑器内忽略。
                if let egui::Event::Key { modifiers, .. } = event
                    && !modifiers.is_none()
                {
                    continue;
                }
                // 有选区时，标准编辑操作先替换/删除选区，再处理当前输入。
                if self.has_selection() {
                    match event {
                        egui::Event::Text(_) | egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
                            if self.delete_selection() {
                                self.mark_doc_changed(&mut output);
                            }
                        }
                        egui::Event::Key {
                            key: egui::Key::Enter,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.is_none() => {
                            if self.delete_selection() {
                                self.mark_doc_changed(&mut output);
                            }
                        }
                        egui::Event::Key {
                            key: egui::Key::Backspace | egui::Key::Delete,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.is_none() => {
                            if self.delete_selection() {
                                self.mark_doc_changed(&mut output);
                            }
                            continue;
                        }
                        _ => {}
                    }
                }
                let Some(cursor) = self.current_cursor() else {
                    continue;
                };
                let is_enter = matches!(
                    event,
                    egui::Event::Key {
                        key: egui::Key::Enter,
                        pressed: true,
                        ..
                    }
                );
                // 只有“Paragraph 文本恰为 ---/*** 且光标在块尾 + Enter”才需要为 Divider 自动
                // 补空段落预分配 BlockId；普通 Enter（SplitBlock）不预分配——否则每次 Enter 都
                // 白耗一个 ID，使运行时 BlockId 序列与 journal 回放不一致（见 JournalRecord）。
                let new_block_id = if is_enter && self.enter_needs_new_block_id(&cursor) {
                    Some(self.session.alloc_block_id())
                } else {
                    None
                };
                let actions = translate_event(
                    event,
                    self.session.document(),
                    &cursor,
                    new_block_id,
                    &mut self.ime,
                );
                for action in actions {
                    match action {
                        EditorAction::ApplyBatch(mut cmds) => {
                            let before_kind = self
                                .session
                                .document()
                                .blocks
                                .iter()
                                .find(|b| b.id == cursor.block)
                                .map(|b| b.kind.clone());
                            self.append_trailing_paragraph_to_conversion_batch(&mut cmds);
                            if let Ok(effects) = self.session.apply_batch(cmds)
                                && effects.iter().any(|e| e.content_changed)
                            {
                                self.mark_doc_changed(&mut output);
                                // 手工输入表格转成 Table 且不在文件末尾时，选中整个表格网格。
                                // （位于文件末尾时上面的批次已把光标放到新增空段落。）
                                if let Some(c) = self.current_cursor()
                                    && self.is_table_block(c.block)
                                    && !matches!(before_kind, Some(BlockKind::Table))
                                {
                                    self.selected_block = Some(c.block);
                                    self.table_edit_source = None;
                                }
                            }
                        }
                        EditorAction::SetCursor(c) => {
                            let snapshot = EditorSelectionSnapshot {
                                cursor: Some(c),
                                selection: None,
                            };
                            if self.session.cursor() != &snapshot {
                                self.session.set_cursor(snapshot);
                                output.cursor_moved = true;
                            }
                        }
                        EditorAction::InsertText(text) => {
                            if self.apply_text_at_cursor(&text) {
                                self.mark_doc_changed(&mut output);
                            }
                        }
                        EditorAction::MoveCursorVertical { up } => {
                            // 垂直移动依赖行盒布局：先按当前宽度刷新布局再计算目标光标
                            let layout_width = render::layout_width_for(ui.available_width());
                            self.sync_table_edit_mode();
                            let active = self.source_block_id();
                            let palette = RenderPalette::from_render_style(&self.render_style);
                            let reveal = self.reveal_state();
                            self.refresh_layout(
                                &ctx,
                                Viewport {
                                    scroll_y: self.scroll_y,
                                    height: ui.available_height().max(1.0),
                                    width: layout_width,
                                },
                                active,
                                palette,
                                reveal,
                            );
                            if let Some(target) = vertical_cursor(
                                self.session.document(),
                                &self.layout_cache,
                                &cursor,
                                up,
                            ) {
                                let snapshot = EditorSelectionSnapshot {
                                    cursor: Some(target),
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
        }

        // 2) 滚动区：在 show_viewport 内按真实视口做懒布局与绘制
        let layout_width = render::layout_width_for(ui.available_width());
        self.sync_table_edit_mode();

        // 3) 滚动区：绘制可见块 + 交互
        // 键盘/编辑导致光标移动时，让 ScrollArea 跟随光标，避免在文档底部回车后
        // 新行落在视口外。鼠标点击、纯滚动不触发此逻辑，用户可自由查看其它位置。
        let scroll_to_cursor =
            output.doc_changed || output.cursor_moved || self.pending_scroll_to_cursor;
        self.pending_scroll_to_cursor = false;
        let scroll = egui::ScrollArea::vertical()
            .id_salt("karst_editor_scroll")
            .auto_shrink([false, false])
            .scroll_source(if self.input_suspended {
                egui::scroll_area::ScrollSource::NONE
            } else {
                egui::scroll_area::ScrollSource::default()
            })
            // 光标跟随键盘输入要立即生效，不做滚动动画。
            .animated(false);
        let _ = scroll.show_viewport(ui, |ui, viewport| {
            self.paint_contents(ui, viewport, layout_width, &mut output, scroll_to_cursor);
        });

        output
    }
}
