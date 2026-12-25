use std::sync::Arc;
use std::time::Instant;

use egui::Context;

use crate::backend::{Backend, Intent};
use crate::design::{self, Theme};
use crate::icons::{Icon, paint_icon};
use crate::widgets;

use super::format::truncate_to_width;
use super::persistence::{record_journal_batches, save_current_note};
use super::shortcuts::handle_shortcuts;
use super::sidebar::render_sidebar;
use super::{Toast, ToastLevel, UiState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConflictAction {
    ReloadDisk,
    KeepLocal,
}

/// 渲染一帧：快捷键 → 搜索防抖 → 后台事件 → 侧边栏 + 中央面板 → journal → 浮层。
pub fn render(ctx: &Context, backend: &Arc<dyn Backend>, state: &mut UiState) {
    state.refresh_wikilink_suggestions();
    handle_shortcuts(ctx, backend, state);

    // 搜索防抖（帧检查，不额外定时器）
    if let Some(deadline) = state.search_deadline
        && Instant::now() >= deadline
    {
        state.search_deadline = None;
        if state.search_query.is_empty() {
            state.search_results = None;
            state.pending_search_request_id = None;
        } else {
            let request_id = state.next_search_request_id;
            state.next_search_request_id = state.next_search_request_id.wrapping_add(1);
            state.pending_search_request_id = Some(request_id);
            let intent = Intent::Search {
                query: state.search_query.clone(),
                request_id,
            };
            state.submitted.push(intent.clone());
            backend.submit(intent);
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
    state.handle_html_paste(ctx);
    state.handle_clipboard_image_paste(ctx, backend);
    state.handle_dropped_files(ctx, backend);

    let mut conflict_action: Option<ConflictAction> = None;
    let mut topbar_save = false;
    let mut topbar_new_note = false;
    let mut topbar_properties = false;
    let mut topbar_rename = false;
    let mut topbar_delete = false;
    let mut topbar_settings = false;
    let mut wikilink_target: Option<String> = None;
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
                    let available = (ui.available_width() - 88.0).max(60.0);
                    let title = truncate_to_width(
                        ui.ctx(),
                        &title,
                        egui::FontId::proportional(13.5),
                        available,
                    );
                    ui.label(egui::RichText::new(title).color(state.tokens.colors.text_secondary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
                        egui::Popup::menu(&more).show(|ui| {
                            if ui.button("新建笔记").clicked() {
                                topbar_new_note = true;
                                ui.close();
                            }
                            if ui.button("笔记属性").clicked() {
                                topbar_properties = true;
                                ui.close();
                            }
                            if ui.button("重命名标题").clicked() {
                                topbar_rename = true;
                                ui.close();
                            }
                            if ui.button("删除当前笔记").clicked() {
                                topbar_delete = true;
                                ui.close();
                            }
                            if ui.button("设置").clicked() {
                                topbar_settings = true;
                                ui.close();
                            }
                            ui.separator();
                            if ui.button("切换主题").clicked() {
                                state.toggle_theme(ui.ctx());
                                ui.close();
                            }
                            if ui.button("保存").clicked() {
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

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(state.tokens.colors.bg_content))
            .show(ui, |ui| {
                if state.pending_open.is_some() && state.current_note_id.is_none() {
                    // 初始笔记仍在后台加载：显示 loading，避免占位编辑器接收输入后丢失。
                    let time = ui.input(|input| input.time) as f32;
                    ui.vertical_centered(|ui| {
                        ui.add_space(48.0);
                        widgets::loading_three_dots(ui, &state.tokens, time);
                    });
                    return;
                }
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
            });

        // Toast（右下角，3 秒淡出）
        if let Some(toast) = state.toast.clone()
            && widgets::toast(ui, &state.tokens, &toast, now)
        {
            state.toast = None;
        }
    });

    if let Some(target) = wikilink_target
        && let Err(e) = state.open_wikilink(backend, &target)
    {
        state.error_message = Some(e.to_string());
    }
    if topbar_new_note {
        if let Err(e) = state.create_note(backend) {
            state.error_message = Some(format!("新建笔记失败：{e}"));
        }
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
        state.settings_open = true;
    }

    super::notes_ui::render_note_properties(ctx, state);
    super::notes_ui::render_rename_note(ctx, backend, state);
    super::notes_ui::render_delete_confirm(ctx, backend, state);
    super::notes_ui::render_settings(ctx, backend, state);
    super::attachments::render_orphan_cleanup(ctx, backend, state);
    super::palette::render_palette(ctx, backend, state);
    super::wikilink::render_wikilink_popup(ctx, state);

    // IME 允许状态必须覆盖所有文本输入控件：编辑器或搜索框任一持有焦点。
    let ime_allowed = state.editor.has_text_input_focus()
        || state.search_focused
        || state.palette_open
        || state.properties_open
        || state.settings_open;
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
                state.toast = Some(Toast {
                    message: "已保存".to_owned(),
                    level: ToastLevel::Info,
                    created_at: Instant::now(),
                });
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
}
