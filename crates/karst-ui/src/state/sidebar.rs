use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextFormat};
use egui::{FontId, Galley};

use karst_core::SearchHit;

use crate::backend::Backend;
use crate::design::DesignTokens;
use crate::icons::{Icon, notebook_icon, paint_icon};
use crate::widgets;

use super::format::{derive_document_title, relative_time_label, truncate_to_width};
use super::search_query::{CompletionToken, FilterKind, SearchQuery, trailing_completion_token};
use super::sidebar_model::{SIDEBAR_TAG_ROW_HEIGHT, SidebarModel, SidebarRowKind};
use super::{NOTE_ROW_HEIGHT, SEARCH_DEBOUNCE_MS, UiState};

/// 侧边栏：笔记本树（文件夹 → 笔记）+ 回收站 + 标签。
pub(crate) fn render_sidebar(ui: &mut egui::Ui, backend: &Arc<dyn Backend>, state: &mut UiState) {
    // 每帧开始时按输入版本/过滤/折叠重建（或复用）侧栏派生模型；后续渲染不再 clone/filter 全量列表。
    state.ensure_sidebar_model();
    let mut search_open_path: Option<PathBuf> = None;
    let tokens = state.tokens.clone();
    let bg_sidebar = tokens.colors.bg_sidebar;

    // 顶部标题行：笔记本 + 搜索 / 新建笔记本图标（参考第一张图）。
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("笔记本")
                .size(14.0)
                .family(egui::FontFamily::Name(crate::STRONG_FONT_FAMILY.into()))
                .color(tokens.colors.text_primary),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::icons::icon_button_sized(
                ui,
                &tokens,
                Icon::Plus,
                "新建笔记本",
                bg_sidebar,
                28.0,
            )
            .clicked()
            {
                state.open_new_notebook();
            }
            if crate::icons::icon_button_sized(ui, &tokens, Icon::Search, "搜索", bg_sidebar, 28.0)
                .clicked()
            {
                state.search_open = !state.search_open;
                if state.search_open {
                    ui.memory_mut(|m| m.request_focus(egui::Id::unique("karst_search")));
                } else {
                    state.clear_search();
                    state.reset_search_highlights();
                    state.prepare_find_highlights();
                }
            }
        });
    });
    ui.add_space(4.0);

    if state.search_open {
        // `@`/`#` 自动补全：先消费弹窗导航键，避免 TextEdit 把 Enter/Tab/上下当普通输入。
        let mut completion_apply: Option<(CompletionToken, String)> = None;
        let mut completion_dismiss = false;
        let completion_available = state.search_focused
            && !state.search_completion_dismissed
            && trailing_completion_token(&state.search_query)
                .map(|token| {
                    !state
                        .search_completion_candidates(token.kind, &token.prefix)
                        .is_empty()
                })
                .unwrap_or(false);
        if completion_available && let Some(token) = trailing_completion_token(&state.search_query)
        {
            let candidates = state.search_completion_candidates(token.kind, &token.prefix);
            if !candidates.is_empty() {
                let len = candidates.len();
                state.search_suggestion_selected = state.search_suggestion_selected.min(len - 1);
                let down =
                    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
                let up = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
                let tab = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
                let enter =
                    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                if down {
                    state.search_suggestion_selected = (state.search_suggestion_selected + 1) % len;
                }
                if up {
                    state.search_suggestion_selected = if state.search_suggestion_selected == 0 {
                        len - 1
                    } else {
                        state.search_suggestion_selected - 1
                    };
                }
                if tab || enter {
                    let index = state.search_suggestion_selected.min(len - 1);
                    completion_apply = Some((token, candidates[index].clone()));
                }
                if esc {
                    completion_dismiss = true;
                }
            }
        }
        if completion_dismiss {
            state.search_completion_dismissed = true;
        }
        // 没有补全弹窗时：搜索结果列表的 ↑/↓/Enter/Esc 导航（在 TextEdit 创建前消费）。
        if state.search_focused
            && !completion_available
            && state
                .search_results
                .as_ref()
                .is_some_and(|results| !results.is_empty())
        {
            let down = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
            let up = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
            let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            let esc = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            let len = state.search_results.as_ref().map_or(0, Vec::len);
            if len > 0 {
                if down {
                    state.search_result_selected = (state.search_result_selected + 1).min(len - 1);
                    state.search_result_scroll_to = Some(state.search_result_selected);
                }
                if up {
                    state.search_result_selected = state.search_result_selected.saturating_sub(1);
                    state.search_result_scroll_to = Some(state.search_result_selected);
                }
                if enter {
                    let index = state.search_result_selected.min(len - 1);
                    if let Some(hit) = state.search_results.as_ref().and_then(|r| r.get(index)) {
                        search_open_path = Some(hit.path.clone());
                    }
                }
                if esc {
                    state.search_open = false;
                    state.clear_search();
                    state.reset_search_highlights();
                    state.prepare_find_highlights();
                    state.search_focused = false;
                    state.search_result_selected = 0;
                    state.search_result_scroll_to = None;
                }
            }
        }
        let mut applied_completion = false;
        if let Some((token, name)) = completion_apply {
            state.apply_search_completion(&token, &name);
            applied_completion = true;
            ui.memory_mut(|m| m.request_focus(egui::Id::unique("karst_search")));
        }
        let resp = widgets::text_edit(ui, &tokens, &mut state.search_query, "搜索笔记...");
        if applied_completion {
            ui.ctx()
                .request_repaint_after(Duration::from_millis(SEARCH_DEBOUNCE_MS + 5));
        }
        state.search_focused = resp.has_focus();
        if state.search_focused {
            state.sidebar_focused = false;
        }
        state.search_ime_rect = Some(resp.rect);
        if resp.changed() {
            state.search_deadline =
                Some(Instant::now() + Duration::from_millis(SEARCH_DEBOUNCE_MS));
            state.pending_search_request_id = None;
            state.search_suggestion_selected = 0;
            state.search_completion_dismissed = false;
            state.search_result_selected = 0;
            state.search_result_scroll_to = None;
            if state.search_query.is_empty() {
                state.search_results = None;
                state.reset_search_highlights();
                state.prepare_find_highlights();
            }
            // 保证防抖到期时一定有下一帧（即使光标闪烁未触发重绘）。
            ui.ctx()
                .request_repaint_after(Duration::from_millis(SEARCH_DEBOUNCE_MS + 5));
        }
        ui.add_space(tokens.spacing.sm);
        // 自动补全弹窗（`@笔记本` / `#标签`）
        let completion = if state.search_focused && !state.search_completion_dismissed {
            trailing_completion_token(&state.search_query).map(|token| {
                let candidates = state.search_completion_candidates(token.kind, &token.prefix);
                (token, candidates)
            })
        } else {
            None
        };
        let popup_visible = completion
            .as_ref()
            .is_some_and(|(_, candidates)| !candidates.is_empty());
        if popup_visible && !state.search_completion_visible {
            // 新 Area 首帧需要下一次重绘才会绘制到前景层。
            ui.ctx().request_repaint();
        }
        state.search_completion_visible = popup_visible;
        if let Some((token, candidates)) = completion
            && !candidates.is_empty()
        {
            let selected = state
                .search_suggestion_selected
                .min(candidates.len().saturating_sub(1));
            if let Some(index) = render_search_completion_popup(
                ui,
                &tokens,
                &resp.rect,
                token.kind,
                &candidates,
                selected,
            ) {
                let name = candidates[index].clone();
                state.apply_search_completion(&token, &name);
                ui.memory_mut(|m| m.request_focus(egui::Id::unique("karst_search")));
                ui.ctx()
                    .request_repaint_after(Duration::from_millis(SEARCH_DEBOUNCE_MS + 5));
            }
        }
    } else {
        state.search_focused = false;
        state.search_completion_visible = false;
    }
    if state.search_open {
        render_search_filter_chips(ui, &tokens, state);
    }

    let model = state
        .sidebar_model
        .take()
        .expect("ensure_sidebar_model 应已建立侧栏模型");
    if let Some(results) = state.search_results.take() {
        let to_open = render_search_results(ui, state, &results);
        state.search_results = Some(results);
        if let Some(path) = to_open
            && let Err(e) = state.open_search_result(backend, path)
        {
            state.error_message = Some(format!("切换笔记失败：{e}"));
        }
    } else {
        render_notebook_tree(ui, backend, state, &model);
    }
    render_tags_section(ui, state, &model);
    state.sidebar_model = Some(model);

    if let Some(path) = search_open_path
        && let Err(e) = state.open_search_result(backend, path)
    {
        state.error_message = Some(format!("切换笔记失败：{e}"));
    }
}

/// 搜索框 `@`/`#` 自动补全弹窗：显示候选项并返回点击选中的下标。
fn render_search_completion_popup(
    ui: &mut egui::Ui,
    tokens: &DesignTokens,
    anchor: &egui::Rect,
    kind: FilterKind,
    candidates: &[String],
    selected: usize,
) -> Option<usize> {
    let mut chosen = None;
    let sigil = match kind {
        FilterKind::Notebook => '@',
        FilterKind::Tag => '#',
    };
    let pos = egui::pos2(anchor.left(), anchor.bottom() + 4.0);
    egui::Area::new(egui::Id::unique("karst_search_completion_popup"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(tokens.colors.bg_content)
                .stroke(egui::Stroke::new(1.0, tokens.colors.border))
                .corner_radius(tokens.radius.md)
                .inner_margin(egui::Margin::symmetric(6, 6))
                .show(ui, |ui| {
                    ui.set_min_width((anchor.width() - 12.0).max(180.0));
                    ui.set_max_width((anchor.width() - 12.0).max(180.0));
                    for (idx, name) in candidates.iter().enumerate() {
                        let label = format!("{sigil}{name}");
                        if widgets::list_item(ui, tokens, &label, idx == selected).clicked() {
                            chosen = Some(idx);
                        }
                    }
                });
        });
    chosen
}

/// 笔记本树：根目录旧笔记归入“未分类”，每个文件夹是一个笔记本，下面列出笔记。
///
/// 使用 `SidebarModel` 缓存的分组/扁平行（34px 笔记本行 + 32px 笔记行），
/// 通过 `ScrollArea::show_viewport` 只构造视口内行，避免长列表每帧创建全部控件。
fn render_notebook_tree(
    ui: &mut egui::Ui,
    backend: &Arc<dyn Backend>,
    state: &mut UiState,
    model: &SidebarModel,
) {
    let tokens = state.tokens.clone();

    if model.rows.is_empty() {
        widgets::empty_state(
            ui,
            &tokens,
            Icon::Folder,
            "还没有笔记本",
            "点击右上角 + 新建笔记本",
        );
    }

    let mut to_open: Option<PathBuf> = None;
    let mut to_delete: Option<karst_core::NoteId> = None;
    let mut rename_target: Option<karst_core::NoteId> = None;
    let mut open_properties = false;
    let mut reveal_path: Option<PathBuf> = None;
    let mut create_in: Option<Option<String>> = None;
    let menu_tokens = state.tokens.clone();

    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .max_height(ui.available_height() * 0.62)
        .show_viewport(ui, |ui, viewport| {
            ui.set_height(model.total_height);
            if model.rows.is_empty() {
                return;
            }
            let start = model
                .rows
                .partition_point(|row| row.top + row.height < viewport.min.y);
            let end = model.rows.partition_point(|row| row.top <= viewport.max.y);
            for row in &model.rows[start..end] {
                let rect = egui::Rect::from_min_size(
                    egui::pos2(ui.max_rect().left(), ui.max_rect().top() + row.top),
                    egui::vec2(ui.max_rect().width(), row.height),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |row_ui| {
                    match &row.kind {
                        SidebarRowKind::Notebook {
                            key,
                            display,
                            icon,
                            collapsed,
                        } => {
                            let can_add_note = key.is_some();
                            let (row_resp, plus_resp) = notebook_row(
                                row_ui,
                                &tokens,
                                icon,
                                display,
                                *collapsed,
                                can_add_note,
                            );
                            if plus_resp.is_some_and(|resp| resp.clicked()) {
                                create_in = Some(key.clone());
                            } else if row_resp.clicked() {
                                let collapse_key = key.clone().unwrap_or_default();
                                if !state.collapsed_notebooks.remove(&collapse_key) {
                                    state.collapsed_notebooks.insert(collapse_key);
                                }
                            }
                        }
                        SidebarRowKind::Note { note } => {
                            let is_current = state.current_note_path.as_ref() == Some(&note.path);
                            let is_selected = is_current
                                || (state.sidebar_focused
                                    && state.sidebar_selected.as_ref() == Some(&note.id));
                            let time = relative_time_label(note.updated);
                            let title = if note.title.trim().is_empty() && is_current {
                                derive_document_title(state.editor.document())
                            } else {
                                note.title.clone()
                            };
                            let ctx = row_ui.ctx().clone();
                            let resp =
                                tree_note_row(row_ui, &ctx, &tokens, &title, &time, is_selected);
                            let note_path = note.path.clone();
                            let note_id = note.id.clone();
                            egui::Popup::context_menu(&resp)
                                .frame(widgets::menu_frame(&menu_tokens))
                                .show(|ui| {
                                    ui.set_min_width(210.0);
                                    ui.set_max_width(210.0);
                                    let menu_item = |ui: &mut egui::Ui, label: &str| {
                                        widgets::menu_item(ui, &menu_tokens, label).clicked()
                                    };
                                    if !is_current && menu_item(ui, "打开") {
                                        to_open = Some(note_path.clone());
                                        ui.close();
                                    }
                                    if is_current && menu_item(ui, "属性") {
                                        open_properties = true;
                                        ui.close();
                                    }
                                    if menu_item(ui, "重命名标题") {
                                        rename_target = Some(note_id.clone());
                                        ui.close();
                                    }
                                    if menu_item(ui, "在文件管理器中显示") {
                                        reveal_path = Some(note_path.clone());
                                        ui.close();
                                    }
                                    widgets::menu_separator(ui, &menu_tokens);
                                    if menu_item(ui, "删除") {
                                        to_delete = Some(note_id.clone());
                                        ui.close();
                                    }
                                });
                            if resp.clicked() {
                                state.sidebar_selected = Some(note_id.clone());
                                state.sidebar_focused = true;
                                if !is_current {
                                    to_open = Some(note.path.clone());
                                }
                            }
                        }
                    }
                });
            }
        });

    // 笔记本列表最下面是回收站。
    ui.add_space(4.0);
    let recycle = sidebar_action_row(ui, &tokens, Icon::Trash, "回收站", None, false);
    if recycle.clicked() {
        match backend.open_trash_dir() {
            Ok(()) => state.push_toast("已打开垃圾箱目录", super::ToastLevel::Info),
            Err(e) => state.error_message = Some(format!("打开垃圾箱目录失败：{e}")),
        }
    }

    if let Some(notebook) = create_in {
        if let Err(e) = state.create_note_in_notebook(backend, notebook.as_deref()) {
            state.error_message = Some(format!("新建笔记失败：{e}"));
        }
    }
    if let Some(path) = to_open {
        if let Err(e) = state.switch_note(backend, path) {
            state.error_message = Some(format!("切换笔记失败：{e}"));
        }
    }
    if open_properties {
        state.open_note_properties();
    }
    if let Some(note_id) = rename_target {
        state.open_rename_note(note_id);
    }
    if let Some(note_id) = to_delete {
        state.begin_delete_note(note_id);
    }
    if let Some(path) = reveal_path
        && let Err(e) = backend.reveal_note_in_file_manager(&path)
    {
        state.error_message = Some(format!("在文件管理器中显示失败：{e}"));
    }
}

/// 标签区（参考第二张图）：全部笔记 + 标签列表 + 每个标签的笔记数量。
fn render_tags_section(ui: &mut egui::Ui, state: &mut UiState, model: &SidebarModel) {
    let tokens = state.tokens.clone();
    let total = model.total_notes;

    ui.add_space(8.0);
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, tokens.colors.border_subtle);
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new("标签")
            .size(11.0)
            .color(tokens.colors.text_tertiary),
    );
    ui.add_space(2.0);
    let all_selected = state.tags_filter.is_empty();
    let all = sidebar_action_row(
        ui,
        &tokens,
        Icon::Note,
        "全部笔记",
        Some(&total.to_string()),
        all_selected,
    );
    if all.clicked() {
        state.tags_filter.clear();
    }
    if model.tag_counts.is_empty() {
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new("暂无标签")
                .size(12.0)
                .color(tokens.colors.text_tertiary),
        );
        return;
    }
    // 标签数量不限：固定“全部笔记”行，仅标签列表在剩余高度内独立滚动并虚拟化
    //（滚动条只在溢出时出现，避免撑出侧栏或隐藏标签）。
    let tag_list_height = (ui.available_height() - 2.0).max(40.0);
    egui::ScrollArea::vertical()
        .id_salt("karst_sidebar_tags_scroll")
        .max_height(tag_list_height)
        .auto_shrink([false, true])
        .show_rows(
            ui,
            SIDEBAR_TAG_ROW_HEIGHT,
            model.tag_counts.len(),
            |ui, range| {
                for i in range {
                    let (tag, count) = &model.tag_counts[i];
                    let selected = state.tags_filter.contains(tag);
                    let resp = sidebar_action_row(
                        ui,
                        &tokens,
                        Icon::Tag,
                        tag,
                        Some(&count.to_string()),
                        selected,
                    );
                    if resp.clicked() {
                        if selected {
                            state.tags_filter.retain(|t| t != tag);
                        } else {
                            state.tags_filter.push(tag.clone());
                        }
                    }
                }
            },
        );
}

fn notebook_row(
    ui: &mut egui::Ui,
    tokens: &DesignTokens,
    icon_name: &str,
    name: &str,
    collapsed: bool,
    show_plus: bool,
) -> (egui::Response, Option<egui::Response>) {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 34.0), egui::Sense::click());
    let plus_rect = egui::Rect::from_center_size(
        egui::pos2(rect.right() - 15.0, rect.center().y),
        egui::vec2(24.0, 24.0),
    );
    let plus_resp = show_plus.then(|| {
        ui.interact(
            plus_rect,
            egui::Id::unique(("karst_notebook_add", name)),
            egui::Sense::click(),
        )
    });
    let hovered = response.hovered() || plus_resp.as_ref().is_some_and(|r| r.hovered());
    if response.is_pointer_button_down_on()
        || plus_resp
            .as_ref()
            .is_some_and(|r| r.is_pointer_button_down_on())
    {
        ui.painter()
            .rect_filled(rect, tokens.radius.sm, tokens.colors.bg_selected);
    } else if hovered {
        ui.painter()
            .rect_filled(rect, tokens.radius.sm, tokens.colors.bg_hover);
    }

    let icon = if icon_name == "folder" && !collapsed {
        Icon::FolderOpen
    } else {
        notebook_icon(icon_name)
    };
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 15.0, rect.center().y),
        egui::vec2(16.0, 16.0),
    );
    paint_icon(
        ui.painter(),
        icon_rect,
        icon,
        tokens.colors.text_secondary,
        tokens.colors.bg_content,
    );
    let text_width = (rect.width() - 56.0).max(20.0);
    let name = truncate_to_width(ui.ctx(), name, egui::FontId::proportional(13.0), text_width);
    ui.painter().text(
        egui::pos2(rect.left() + 29.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(13.0),
        tokens.colors.text_primary,
    );
    if show_plus {
        let plus_icon = egui::Rect::from_center_size(plus_rect.center(), egui::vec2(14.0, 14.0));
        paint_icon(
            ui.painter(),
            plus_icon,
            Icon::Plus,
            if hovered {
                tokens.colors.text_primary
            } else {
                tokens.colors.text_tertiary
            },
            tokens.colors.bg_content,
        );
    }
    (
        response.on_hover_cursor(egui::CursorIcon::PointingHand),
        plus_resp.map(|r| r.on_hover_cursor(egui::CursorIcon::PointingHand)),
    )
}

fn tree_note_row(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    tokens: &DesignTokens,
    title: &str,
    time: &str,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 32.0), egui::Sense::click());
    if selected {
        ui.painter()
            .rect_filled(rect, tokens.radius.sm, tokens.colors.bg_selected);
        ui.painter()
            .rect_filled(rect, tokens.radius.sm, tokens.colors.accent_weak);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, tokens.radius.sm, tokens.colors.bg_hover);
    }
    let title = title.trim();
    let title = if title.is_empty() {
        "无标题笔记"
    } else {
        title
    };
    let title_font = if selected {
        egui::FontId::new(
            13.5,
            egui::FontFamily::Name(crate::STRONG_FONT_FAMILY.into()),
        )
    } else {
        egui::FontId::proportional(13.5)
    };
    let title_width = (rect.width() - 30.0 - 74.0).max(20.0);
    let title = truncate_to_width(ctx, title, title_font.clone(), title_width);
    ui.painter().text(
        egui::pos2(rect.left() + 28.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        title,
        title_font,
        tokens.colors.text_primary,
    );
    ui.painter().text(
        egui::pos2(rect.right() - 8.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        time,
        egui::FontId::proportional(11.0),
        tokens.colors.text_tertiary,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn sidebar_action_row(
    ui: &mut egui::Ui,
    tokens: &DesignTokens,
    icon: Icon,
    label: &str,
    trailing: Option<&str>,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 30.0), egui::Sense::click());
    if selected {
        ui.painter()
            .rect_filled(rect, tokens.radius.sm, tokens.colors.bg_selected);
        ui.painter()
            .rect_filled(rect, tokens.radius.sm, tokens.colors.accent_weak);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, tokens.radius.sm, tokens.colors.bg_hover);
    }
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 10.0, rect.center().y),
        egui::vec2(14.0, 14.0),
    );
    paint_icon(
        ui.painter(),
        icon_rect,
        icon,
        tokens.colors.text_secondary,
        tokens.colors.bg_content,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 24.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(12.5),
        if selected {
            tokens.colors.accent
        } else {
            tokens.colors.text_primary
        },
    );
    if let Some(trailing) = trailing {
        ui.painter().text(
            egui::pos2(rect.right() - 8.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            trailing,
            egui::FontId::proportional(11.0),
            tokens.colors.text_tertiary,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 搜索结果列表（M2 不做高亮；点击 → 返回待打开的 path，由调用方切换笔记）。
pub(crate) fn render_search_results(
    ui: &mut egui::Ui,
    state: &mut UiState,
    results: &[SearchHit],
) -> Option<PathBuf> {
    if results.is_empty() {
        let parsed = SearchQuery::parse(&state.search_query);
        if parsed.has_filters() {
            widgets::empty_state(
                ui,
                &state.tokens,
                Icon::Search,
                "没有符合筛选条件的笔记",
                "可调整 @笔记本 或 #标签 后重试",
            );
        } else {
            widgets::empty_state(
                ui,
                &state.tokens,
                Icon::Search,
                "无搜索结果",
                "换个关键词试试",
            );
        }
        return None;
    }
    let mut to_open: Option<PathBuf> = None;
    let selected_index = state
        .search_result_selected
        .min(results.len().saturating_sub(1));
    let terms: Vec<String> = SearchQuery::parse(&state.search_query)
        .keywords
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let scroll_offset = state
        .search_result_scroll_to
        .take()
        .map(|index| index as f32 * (NOTE_ROW_HEIGHT + ui.spacing().item_spacing.y));
    let scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
    let scroll = if let Some(offset) = scroll_offset {
        scroll.vertical_scroll_offset(offset)
    } else {
        scroll
    };
    scroll.show_rows(ui, NOTE_ROW_HEIGHT, results.len(), |ui, range| {
        for i in range {
            let Some(hit) = results.get(i) else { continue };
            let is_current = state.current_note_path.as_ref() == Some(&hit.path);
            let is_selected = is_current || i == selected_index;
            let ctx = ui.ctx().clone();
            let notebook = state
                .note_list
                .iter()
                .find(|note| note.id == hit.note_id)
                .and_then(|note| note.notebook.as_deref());
            let display_title = super::format::note_display_title(notebook, &hit.title);
            let resp = note_row(
                ui,
                &ctx,
                &state.tokens,
                &display_title,
                &hit.snippet,
                is_selected,
                &terms,
            );
            if resp.clicked() && !is_current {
                to_open = Some(hit.path.clone());
            }
        }
    });

    to_open
}

/// 搜索过滤条件 chips（`@笔记本` / `#标签`，点击 × 移除该条件）。
fn render_search_filter_chips(ui: &mut egui::Ui, tokens: &DesignTokens, state: &mut UiState) {
    let parsed = SearchQuery::parse(&state.search_query);
    if !parsed.has_filters() {
        return;
    }
    let mut remove: Option<(FilterKind, String)> = None;
    ui.horizontal_wrapped(|ui| {
        for notebook in &parsed.notebooks {
            if widgets::chip(ui, tokens, &format!("笔记本: {notebook} ×"), true).clicked() {
                remove = Some((FilterKind::Notebook, notebook.clone()));
            }
        }
        for tag in &parsed.tags {
            if widgets::chip(ui, tokens, &format!("标签: {tag} ×"), true).clicked() {
                remove = Some((FilterKind::Tag, tag.clone()));
            }
        }
    });
    if let Some((kind, value)) = remove {
        state.search_query = SearchQuery::remove_filter(&state.search_query, kind, &value);
        state.search_deadline = Some(Instant::now());
        state.pending_search_request_id = None;
        state.search_result_selected = 0;
        state.search_result_scroll_to = None;
        state.search_suggestion_selected = 0;
        state.search_completion_dismissed = false;
        ui.ctx().request_repaint();
    }
}

/// 侧边栏笔记行：两行（标题 + 摘要）、48px 高、selected 使用 accent 弱背景与圆角指示条。
///
/// `highlight_terms` 非空时用 `highlight_bg` 标出标题/摘要中的搜索命中。
pub(crate) fn note_row(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    tokens: &DesignTokens,
    title: &str,
    subtitle: &str,
    selected: bool,
    highlight_terms: &[String],
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, NOTE_ROW_HEIGHT), egui::Sense::click());
    if selected {
        ui.painter()
            .rect_filled(rect, tokens.radius.md, tokens.colors.bg_selected);
        ui.painter()
            .rect_filled(rect, tokens.radius.md, tokens.colors.accent_weak);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, tokens.radius.md, tokens.colors.bg_hover);
    }
    if selected {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(
                egui::pos2(rect.left() + 2.0, rect.top() + 10.0),
                egui::vec2(3.0, (rect.height() - 20.0).max(4.0)),
            ),
            1.5,
            tokens.colors.accent,
        );
    }
    let title = if title.trim().is_empty() {
        "无标题笔记"
    } else {
        title.trim()
    };
    let title_font = if selected {
        egui::FontId::new(
            14.0,
            egui::FontFamily::Name(crate::STRONG_FONT_FAMILY.into()),
        )
    } else {
        egui::FontId::proportional(14.0)
    };
    let text_left = rect.left() + 14.0;
    let text_width = (rect.width() - 24.0).max(20.0);
    let title = truncate_to_width(ctx, title, title_font.clone(), text_width);
    let title_galley = highlighted_text_galley(
        ctx,
        title,
        title_font,
        tokens.colors.text_primary,
        tokens.colors.highlight_bg,
        highlight_terms,
    );
    ui.painter().galley(
        egui::pos2(text_left, rect.top() + 8.0),
        title_galley,
        tokens.colors.text_primary,
    );
    let subtitle = subtitle.split_whitespace().collect::<Vec<_>>().join(" ");
    let subtitle = truncate_to_width(ctx, &subtitle, egui::FontId::proportional(12.0), text_width);
    let subtitle_galley = highlighted_text_galley(
        ctx,
        subtitle,
        egui::FontId::proportional(12.0),
        tokens.colors.text_tertiary,
        tokens.colors.highlight_bg,
        highlight_terms,
    );
    ui.painter().galley(
        egui::pos2(text_left, rect.top() + 27.0),
        subtitle_galley,
        tokens.colors.text_tertiary,
    );
    response
}

fn highlighted_text_galley(
    ctx: &egui::Context,
    text: String,
    font_id: FontId,
    base_color: egui::Color32,
    highlight_bg: egui::Color32,
    terms: &[String],
) -> Arc<Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let ranges = search_highlight_ranges(&text, terms);
    let mut cursor = 0usize;
    for (start, end) in ranges {
        if start > cursor {
            job.append(
                &text[cursor..start],
                0.0,
                TextFormat {
                    font_id: font_id.clone(),
                    color: base_color,
                    ..Default::default()
                },
            );
        }
        job.append(
            &text[start..end],
            0.0,
            TextFormat {
                font_id: font_id.clone(),
                color: base_color,
                background: highlight_bg,
                ..Default::default()
            },
        );
        cursor = end;
    }
    if cursor < text.len() {
        job.append(
            &text[cursor..],
            0.0,
            TextFormat {
                font_id,
                color: base_color,
                ..Default::default()
            },
        );
    }
    ctx.fonts_mut(|fonts| fonts.layout_job(job))
}

pub(crate) fn search_highlight_ranges(text: &str, terms: &[String]) -> Vec<(usize, usize)> {
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    let lower = text.to_lowercase();
    let lowered_ok = lower.len() == text.len();
    for term in terms {
        let term = term.trim();
        if term.is_empty() {
            continue;
        }
        let lower_term = term.to_lowercase();
        if lowered_ok {
            for (start, _) in lower.match_indices(&lower_term) {
                let end = start + lower_term.len();
                if end <= text.len() && text.is_char_boundary(start) && text.is_char_boundary(end) {
                    ranges.push((start, end));
                }
            }
        } else if let Some(start) = text.find(term) {
            ranges.push((start, start + term.len()));
        }
    }
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in ranges {
        if let Some(last) = merged.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
            continue;
        }
        merged.push((start, end));
    }
    merged
}
