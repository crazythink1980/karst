use std::sync::Arc;
use std::time::Instant;

use egui::Context;

use crate::backend::{Backend, Intent};
use crate::design::{self, Theme};
use crate::icons::{Icon, paint_icon};
use crate::widgets;

use super::format::truncate_to_width;
use super::persistence::{record_journal_batches, save_current_note};
use super::search_query::SearchQuery;
use super::shortcuts::handle_shortcuts;
use super::sidebar::render_sidebar;
use super::{ModalKind, SaveState, ToastLevel, UiState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConflictAction {
    ReloadDisk,
    KeepLocal,
}

/// 渲染一帧：快捷键 → 搜索防抖 → 后台事件 → 侧边栏 + 中央面板 → journal → 浮层。
pub fn render(ctx: &Context, backend: &Arc<dyn Backend>, state: &mut UiState) {
    if state.has_modal() {
        // 模态打开时先关闭顶栏/右键等弹出层，避免与弹窗叠加。
        egui::Popup::close_all(ctx);
    }
    state.refresh_wikilink_suggestions();
    handle_shortcuts(ctx, backend, state);
    // 查找替换：在编辑器绘制前准备匹配与高亮，保证本帧即可看到高亮/滚动。
    state.prepare_find_highlights();
    let modal_open = state.has_modal();
    let popup_open = egui::Popup::is_any_open(ctx);
    if modal_open {
        egui::Popup::close_all(ctx);
        if !state.modal_was_open {
            // 模态打开瞬间清除背景控件（搜索框/编辑器等）的键盘焦点。
            ctx.memory_mut(|m| m.stop_text_input());
        }
    }
    // 弹出菜单（顶栏下拉/右键菜单）或模态打开时，编辑器整体挂起：不处理指针 hover、
    // 点击、单元格编辑与滚轮，避免菜单上的鼠标移动穿透到正文。
    state.editor.set_input_suspended(modal_open || popup_open);

    // 搜索防抖（帧检查，不额外定时器）
    if let Some(deadline) = state.search_deadline
        && Instant::now() >= deadline
    {
        state.search_deadline = None;
        let parsed = SearchQuery::parse(&state.search_query);
        if parsed.is_empty() {
            state.search_results = None;
            state.pending_search_request_id = None;
        } else if parsed.keywords.is_empty() {
            // 只有 @笔记本 / #标签：直接按笔记元数据过滤，不请求全文索引。
            state.pending_search_request_id = None;
            state.search_results = Some(state.filtered_search_hits(&parsed));
        } else {
            let allowed = state.allowed_note_ids(&parsed);
            if allowed.as_ref().is_some_and(|ids| ids.is_empty()) {
                state.pending_search_request_id = None;
                state.search_results = Some(Vec::new());
            } else {
                let request_id = state.next_search_request_id;
                state.next_search_request_id = state.next_search_request_id.wrapping_add(1);
                state.pending_search_request_id = Some(request_id);
                let intent = Intent::Search {
                    query: parsed.keywords.clone(),
                    request_id,
                    allowed_note_ids: allowed,
                };
                state.submitted.push(intent.clone());
                backend.submit(intent);
            }
        }
    }

    // 后台事件
    let events = backend.poll_events();
    if !events.is_empty() {
        state.handle_backend_events(backend, events);
    }

    let desired_theme = state.theme;
    if state.applied_theme != Some(desired_theme) {
        desired_theme.apply(ctx);
        state.applied_theme = Some(desired_theme);
        state.tokens = desired_theme.tokens();
        state
            .editor
            .set_render_style(design::render_style(&state.tokens));
    }

    // egui 在字体 atlas 超过阈值或 TextOptions 变化时会清空自己的 galley 缓存。
    // 我们的 rendered_paints 保存的 galley 持有旧 atlas UV，必须同步失效。
    if ctx.fonts(|fonts| fonts.num_galleys_in_cache()) == 0 {
        state.editor.invalidate_rendered_galleys();
    }

    state.sync_current_note_title();
    if !modal_open {
        state.handle_html_paste(ctx);
        state.handle_clipboard_image_paste(ctx, backend);
        state.handle_dropped_files(ctx, backend);
    }

    let mut conflict_action: Option<ConflictAction> = None;
    let mut topbar_save = false;
    let mut topbar_new_note = false;
    let mut topbar_new_notebook = false;
    let mut topbar_properties = false;
    let mut topbar_rename = false;
    let mut topbar_delete = false;
    let mut topbar_settings = false;
    let mut topbar_help = false;
    let mut topbar_remove_ai_markers = false;
    let mut empty_new_note = false;
    let mut wikilink_target: Option<String> = None;
    let mut link_target: Option<String> = None;
    let mut tag_target: Option<String> = None;
    let now = Instant::now();
    ctx.root_ui(|ui| {
        // 先铺满主题画布背景：面板分隔线/子像素缝隙不再透出窗口透明黑底。
        let root_rect = ui.max_rect();
        ui.painter()
            .rect_filled(root_rect, 0.0, state.tokens.colors.bg_content);
        // 顶部菜单栏：应用名 + 当前笔记标题；右侧图标按钮（主题切换）。
        let topbar_bg = state.tokens.colors.bg_topbar;
        egui::Panel::top("karst_topbar")
            .exact_size(44.0)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(topbar_bg)
                    .inner_margin(egui::Margin::symmetric(16, 0)),
            )
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(
                        egui::RichText::new("Karst")
                            .size(15.0)
                            .family(egui::FontFamily::Name(crate::STRONG_FONT_FAMILY.into()))
                            .color(state.tokens.colors.text_primary),
                    );
                    ui.label(egui::RichText::new("·").color(state.tokens.colors.text_tertiary));
                    let title = state.current_note_title();
                    let reserve = if state.current_note_id.is_some() {
                        220.0
                    } else {
                        88.0
                    };
                    let available = (ui.available_width() - reserve).max(60.0);
                    let title = truncate_to_width(
                        ui.ctx(),
                        &title,
                        egui::FontId::proportional(13.5),
                        available,
                    );
                    ui.label(egui::RichText::new(title).color(state.tokens.colors.text_secondary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if state.current_note_id.is_some() {
                            let (label, color, icon, detail) = match &state.save_state {
                                SaveState::Saved => (
                                    "已保存",
                                    state.tokens.colors.text_secondary,
                                    Icon::Check,
                                    None,
                                ),
                                SaveState::Unsaved => (
                                    "未保存",
                                    state.tokens.colors.warning,
                                    Icon::Info,
                                    Some("文档有未保存的修改".to_owned()),
                                ),
                                SaveState::Saving => (
                                    "保存中",
                                    state.tokens.colors.text_secondary,
                                    Icon::Info,
                                    None,
                                ),
                                SaveState::Error(error) => (
                                    "保存失败",
                                    state.tokens.colors.error,
                                    Icon::Warning,
                                    Some(error.clone()),
                                ),
                                SaveState::Conflict => (
                                    "冲突",
                                    state.tokens.colors.warning,
                                    Icon::Warning,
                                    Some("存在未解决的外部修改冲突".to_owned()),
                                ),
                            };
                            let (icon_rect, _) = ui
                                .allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                            paint_icon(ui.painter(), icon_rect, icon, color, topbar_bg);
                            let resp = ui.label(egui::RichText::new(label).size(12.0).color(color));
                            if let Some(detail) = detail {
                                resp.on_hover_text(detail);
                            }
                            ui.add_space(12.0);
                        }
                        if !state.ai_inflight.is_empty() {
                            let time = ui.input(|input| input.time) as f32;
                            widgets::loading_three_dots(ui, &state.tokens, time);
                            let text = if state.ai_inflight.len() > 1 {
                                format!("AI 生成中（{}）", state.ai_inflight.len())
                            } else {
                                "AI 生成中…".to_owned()
                            };
                            ui.label(
                                egui::RichText::new(text)
                                    .size(12.0)
                                    .color(state.tokens.colors.text_secondary),
                            );
                            ui.add_space(12.0);
                        }
                        if crate::icons::icon_button(
                            ui,
                            &state.tokens,
                            Icon::Star,
                            "AI 提案面板 (Ctrl/Cmd+Shift+\\)",
                            topbar_bg,
                        )
                        .clicked()
                        {
                            state.right_panel_open = !state.right_panel_open;
                        }
                        let icon = if state.theme == Theme::Dark {
                            Icon::Sun
                        } else {
                            Icon::Moon
                        };
                        let resp = crate::icons::icon_button(
                            ui,
                            &state.tokens,
                            icon,
                            "切换主题 (Ctrl/Cmd+Shift+T)",
                            topbar_bg,
                        );
                        state.theme_button_rect = Some(resp.rect);
                        if resp.clicked() {
                            state.toggle_theme(ui.ctx());
                        }
                        let more = crate::icons::icon_button(
                            ui,
                            &state.tokens,
                            Icon::More,
                            "更多",
                            topbar_bg,
                        );
                        egui::Popup::menu(&more)
                            .id(egui::Id::unique("karst_topbar_more_menu"))
                            .frame(widgets::menu_frame(&state.tokens))
                            .show(|ui| {
                                ui.set_min_width(210.0);
                                ui.set_max_width(210.0);
                                if widgets::menu_item(ui, &state.tokens, "新建笔记").clicked() {
                                    topbar_new_note = true;
                                    ui.close();
                                }
                                if widgets::menu_item(ui, &state.tokens, "新建笔记本").clicked()
                                {
                                    topbar_new_notebook = true;
                                    ui.close();
                                }
                                if widgets::menu_item(ui, &state.tokens, "笔记属性").clicked() {
                                    topbar_properties = true;
                                    ui.close();
                                }
                                if widgets::menu_item(ui, &state.tokens, "重命名标题").clicked()
                                {
                                    topbar_rename = true;
                                    ui.close();
                                }
                                if widgets::menu_item(ui, &state.tokens, "删除当前笔记").clicked()
                                {
                                    topbar_delete = true;
                                    ui.close();
                                }
                                if widgets::menu_item(ui, &state.tokens, "移除当前笔记的 AI 标记")
                                    .clicked()
                                {
                                    topbar_remove_ai_markers = true;
                                    ui.close();
                                }
                                widgets::menu_separator(ui, &state.tokens);
                                if widgets::menu_item(ui, &state.tokens, "设置").clicked() {
                                    topbar_settings = true;
                                    ui.close();
                                }
                                if widgets::menu_item(ui, &state.tokens, "帮助与快捷键").clicked()
                                {
                                    topbar_help = true;
                                    ui.close();
                                }
                                widgets::menu_separator(ui, &state.tokens);
                                if widgets::menu_item(ui, &state.tokens, "切换主题").clicked() {
                                    state.toggle_theme(ui.ctx());
                                    ui.close();
                                }
                                let panel_label = if state.right_panel_open {
                                    "收起 AI 提案面板"
                                } else {
                                    "打开 AI 提案面板"
                                };
                                if widgets::menu_item(ui, &state.tokens, panel_label).clicked() {
                                    state.right_panel_open = !state.right_panel_open;
                                    ui.close();
                                }
                                if widgets::menu_item(ui, &state.tokens, "保存").clicked() {
                                    topbar_save = true;
                                    ui.close();
                                }
                            });
                    });
                });
                let rect = ui.max_rect();
                ui.painter().line_segment(
                    [rect.left_bottom(), rect.right_bottom()],
                    egui::Stroke::new(1.0, state.tokens.colors.border_subtle),
                );
            });

        // 持久错误置顶 banner（临时提示走右下角 Toast）。
        if let Some(error) = state.error_message.clone() {
            let mut dismiss = false;
            egui::Panel::top("karst_error_banner")
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(state.tokens.colors.error_weak)
                        .stroke(egui::Stroke::new(1.0, state.tokens.colors.error))
                        .inner_margin(egui::Margin::symmetric(12, 6)),
                )
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        paint_icon(
                            ui.painter(),
                            icon_rect,
                            Icon::Warning,
                            state.tokens.colors.error,
                            state.tokens.colors.error_weak,
                        );
                        ui.label(
                            egui::RichText::new(error).color(state.tokens.colors.text_primary),
                        );
                        if widgets::button(ui, &state.tokens, "关闭", widgets::ButtonVariant::Ghost)
                            .clicked()
                        {
                            dismiss = true;
                        }
                    });
                });
            if dismiss {
                state.error_message = None;
            }
        }

        // 冲突条位于上方；存在冲突时阻止一切写盘路径。
        if let Some(conflict) = state.conflict.clone() {
            egui::Panel::top("karst_conflict")
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(state.tokens.colors.bg_content)
                        .inner_margin(egui::Margin::symmetric(12, 6)),
                )
                .show(ui, |ui| {
                    widgets::conflict_bar(ui, &state.tokens, &conflict, |choice| {
                        conflict_action = Some(match choice {
                            widgets::ConflictChoice::ReloadDisk => ConflictAction::ReloadDisk,
                            widgets::ConflictChoice::KeepLocal => ConflictAction::KeepLocal,
                        });
                    });
                });
        }

        // 首次显示：用 session 恢复的宽度播种 egui PanelState
        let panel_id = ui.scope_id().with_salt(egui::IdSalt::new("karst_sidebar"));
        ui.data_mut(|d| {
            if d.get_persisted::<egui::PanelState>(panel_id).is_none()
                && state.sidebar_width >= 150.0
            {
                d.insert_persisted(
                    panel_id,
                    egui::PanelState {
                        outer_rect: egui::Rect::from_min_size(
                            ui.cursor().min,
                            egui::vec2(state.sidebar_width, 0.0),
                        ),
                    },
                );
            }
        });

        let sidebar_tokens = state.tokens.clone();
        let sidebar_width = state.sidebar_width;
        let panel_resp = widgets::sidebar(ui, &sidebar_tokens, sidebar_width, |ui| {
            render_sidebar(ui, backend, state);
        });
        // 每帧从实际宽度读回（用户拖动后写 session 用）
        let width = panel_resp.response.rect.width();
        if (150.0..=400.0).contains(&width) {
            state.sidebar_width = width;
        }

        if state.right_panel_open {
            super::ai_panel::render_ai_panel(ui, backend, state);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(state.tokens.colors.bg_content))
            .show(ui, |ui| {
                if state.pending_open.is_some() && state.current_note_id.is_none() {
                    // 初始笔记仍在后台加载：显示 loading，避免占位编辑器接收输入后丢失。
                    let time = ui.input(|input| input.time) as f32;
                    ui.vertical_centered(|ui| {
                        ui.add_space(48.0);
                        widgets::loading_three_dots(ui, &state.tokens, time);
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new("正在打开笔记…")
                                .color(state.tokens.colors.text_tertiary),
                        );
                    });
                    return;
                }
                if state.current_note_id.is_none() {
                    widgets::empty_state(
                        ui,
                        &state.tokens,
                        Icon::Note,
                        "还没有打开的笔记",
                        "新建一篇笔记，开始写作",
                    );
                    if widgets::button(
                        ui,
                        &state.tokens,
                        "新建笔记",
                        widgets::ButtonVariant::Primary,
                    )
                    .clicked()
                    {
                        empty_new_note = true;
                    }
                    return;
                }
                // 查找/替换：紧凑卡片位于编辑区上方（仅占正文区宽度，不遮挡正文/不横跨侧栏）。
                super::find::render_find_bar(ui, state);
                // 顶栏/侧栏菜单是在 CentralPanel 之前绘制的：此处再检查一次，
                // 保证菜单打开的同一帧里编辑器也不会响应鼠标 hover/滚轮。
                state
                    .editor
                    .set_input_suspended(state.has_modal() || egui::Popup::is_any_open(ui.ctx()));
                let out = state.editor.show(ui);
                if out.doc_changed || out.cursor_moved {
                    state.sidebar_focused = false;
                }
                if out.doc_changed {
                    state.mark_content_changed();
                }
                if let Some(target) = state.editor.take_wikilink_request() {
                    wikilink_target = Some(target);
                }
                if let Some(target) = state.editor.take_link_request() {
                    link_target = Some(target);
                }
                if let Some(tag) = state.editor.take_tag_request() {
                    tag_target = Some(tag);
                }
            });

        // Toast（右下角，队列顺序显示，3 秒淡出）
        if let Some(toast) = state.toasts.front().cloned()
            && widgets::toast(ui, &state.tokens, &toast, now)
        {
            state.toasts.pop_front();
        }
    });

    // 弹出菜单（顶栏下拉/右键菜单）打开时给主窗口加遮罩；菜单位于 Order::Foreground，
    // 遮罩位于 Order::Middle，因此不会盖住菜单。点击遮罩仅关闭菜单，不触发主界面点击。
    if !state.has_modal()
        && egui::Popup::is_any_open(ctx)
        && widgets::menu_backdrop(ctx, &state.tokens)
    {
        egui::Popup::close_all(ctx);
    }

    if let Some(target) = wikilink_target
        && let Err(e) = state.open_wikilink(backend, &target)
    {
        state.error_message = Some(e.to_string());
    }
    if let Some(target) = link_target {
        state.open_link_request(backend, &target);
    }
    if let Some(tag) = tag_target {
        state.toggle_tag_filter(&tag);
    }
    if topbar_new_note || empty_new_note {
        if let Err(e) = state.create_note(backend) {
            state.error_message = Some(format!("新建笔记失败：{e}"));
        }
    }
    if topbar_remove_ai_markers && let Err(e) = state.remove_ai_markers() {
        state.error_message = Some(e.to_string());
    }
    if topbar_new_notebook {
        state.open_new_notebook();
    }
    if topbar_properties {
        state.open_note_properties();
    }
    if topbar_rename && let Some(id) = state.current_note_id.clone() {
        state.open_rename_note(id);
    }
    if topbar_delete && let Some(id) = state.current_note_id.clone() {
        state.begin_delete_note(id);
    }
    if topbar_settings {
        state.open_settings();
    }
    if topbar_help {
        state.open_help();
    }

    if state.has_modal() {
        egui::Popup::close_all(ctx);
        if !modal_open {
            // 本帧内由顶栏菜单/快捷键新打开的模态：先清背景焦点，再交给弹窗内容。
            ctx.memory_mut(|m| m.stop_text_input());
        }
    }
    match state.active_modal() {
        Some(ModalKind::Properties) => super::notes_ui::render_note_properties(ctx, state),
        Some(ModalKind::Rename) => super::notes_ui::render_rename_note(ctx, backend, state),
        Some(ModalKind::DeleteNote) => super::notes_ui::render_delete_confirm(ctx, backend, state),
        Some(ModalKind::Settings) => super::notes_ui::render_settings(ctx, backend, state),
        Some(ModalKind::Help) => super::notes_ui::render_help(ctx, state),
        Some(ModalKind::NewNotebook) => super::notes_ui::render_new_notebook(ctx, backend, state),
        Some(ModalKind::OrphanCleanup) => {
            super::attachments::render_orphan_cleanup(ctx, backend, state)
        }
        Some(ModalKind::Palette) => super::palette::render_palette(ctx, backend, state),
        Some(ModalKind::AiProposal) => super::ai::render_ai_proposal(ctx, state),
        None => {}
    }
    super::wikilink::render_wikilink_popup(ctx, state);

    // IME 允许状态必须覆盖所有文本输入控件：编辑器或搜索框任一持有焦点。
    let ime_allowed = state.editor.has_text_input_focus()
        || state.search_focused
        || state.find_focused
        || state.has_modal();
    state.window_host.set_ime_allowed(ime_allowed);
    if state.search_focused
        && let Some(rect) = state.search_ime_rect
    {
        state
            .window_host
            .set_ime_cursor_area(rect.left_top(), rect.size());
    }

    if topbar_save {
        match save_current_note(backend, state) {
            Ok(()) => {
                state.dirty = false;
                state.last_doc_changed = None;
                state.push_toast("已保存", ToastLevel::Info);
            }
            Err(e) => state.error_message = Some(format!("保存失败：{e}")),
        }
    }

    record_journal_batches(backend, state);
    if let Some(action) = conflict_action {
        let result = match action {
            ConflictAction::ReloadDisk => state.resolve_conflict_reload(backend),
            ConflictAction::KeepLocal => state.resolve_conflict_keep_local(backend),
        };
        if let Err(e) = result {
            state.error_message = Some(format!("处理冲突失败：{e}"));
        }
    }
    let modal_now = state.has_modal();
    if modal_now && !state.modal_was_open {
        // 新打开的 egui::Modal/Area 需要下一帧才能进入图层顺序并绘制。
        ctx.request_repaint();
    }
    state.modal_was_open = modal_now;
}
