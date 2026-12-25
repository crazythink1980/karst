use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use karst_core::SearchHit;

use crate::backend::Backend;
use crate::design::DesignTokens;
use crate::icons::Icon;
use crate::widgets;

use super::format::{derive_document_title, relative_time_label, truncate_to_width};
use super::{NOTE_ROW_HEIGHT, SEARCH_DEBOUNCE_MS, UiState};

/// 侧边栏：搜索框 → 标签 chips → 笔记列表/搜索结果。
pub(crate) fn render_sidebar(ui: &mut egui::Ui, backend: &Arc<dyn Backend>, state: &mut UiState) {
    let tokens = state.tokens.clone();
    let resp = widgets::text_edit(ui, &tokens, &mut state.search_query, "搜索...");
    state.search_focused = resp.has_focus();
    if state.search_focused {
        state.sidebar_focused = false;
    }
    state.search_ime_rect = Some(resp.rect);
    ui.add_space(tokens.spacing.sm);
    if resp.changed() {
        state.search_deadline = Some(Instant::now() + Duration::from_millis(SEARCH_DEBOUNCE_MS));
        // 查询文本一变，旧请求的结果即失效；新请求会在防抖到期后分配新 id。
        state.pending_search_request_id = None;
        if state.search_query.is_empty() {
            state.search_results = None;
        }
    }
    let all_tags: BTreeSet<String> = state
        .note_list
        .iter()
        .flat_map(|n| n.tags.iter().cloned())
        .collect();
    if !all_tags.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for tag in &all_tags {
                let selected = state.tags_filter.contains(tag);
                let label = format!("#{tag}");
                if widgets::chip(ui, &tokens, &label, selected).clicked() {
                    if selected {
                        state.tags_filter.retain(|t| t != tag);
                    } else {
                        state.tags_filter.push(tag.clone());
                    }
                }
            }
        });
        ui.add_space(tokens.spacing.xs);
    }

    let section = if state.search_results.is_some() {
        "搜索结果"
    } else {
        "笔记"
    };
    ui.add_space(tokens.spacing.xs);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(section)
                .size(11.0)
                .color(tokens.colors.text_tertiary),
        );
        if state.search_results.is_none() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if widgets::button_sized(
                    ui,
                    &tokens,
                    "+ 新建",
                    widgets::ButtonVariant::Ghost,
                    egui::vec2(64.0, 32.0),
                )
                .clicked()
                    && let Err(e) = state.create_note(backend)
                {
                    state.error_message = Some(format!("新建笔记失败：{e}"));
                }
            });
        }
    });
    ui.add_space(tokens.spacing.xs);

    if let Some(results) = state.search_results.clone() {
        render_search_results(ui, backend, state, &results);
    } else {
        render_note_list(ui, backend, state);
    }
}

/// 笔记列表（虚拟化 + 标签筛选；点击行切换笔记）。
pub(crate) fn render_note_list(ui: &mut egui::Ui, backend: &Arc<dyn Backend>, state: &mut UiState) {
    let filtered = state.filter_notes_by_tags();
    let total = filtered.len();
    if total == 0 {
        if state.tags_filter.is_empty() {
            widgets::empty_state(
                ui,
                &state.tokens,
                Icon::Note,
                "还没有笔记",
                "点击下方按钮新建第一篇笔记",
            );
            if widgets::button(
                ui,
                &state.tokens,
                "新建笔记",
                widgets::ButtonVariant::Primary,
            )
            .clicked()
                && let Err(e) = state.create_note(backend)
            {
                state.error_message = Some(format!("新建笔记失败：{e}"));
            }
        } else {
            widgets::empty_state(ui, &state.tokens, Icon::Search, "没有匹配标签的笔记", "");
        }
        return;
    }

    let mut to_open: Option<PathBuf> = None;
    let mut to_delete: Option<karst_core::NoteId> = None;
    let mut rename_target: Option<karst_core::NoteId> = None;
    let mut open_properties = false;
    let mut reveal_path: Option<PathBuf> = None;
    let menu_tokens = state.tokens.clone();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, NOTE_ROW_HEIGHT, total, |ui, range| {
            for i in range {
                let Some(note) = filtered.get(i) else {
                    continue;
                };
                let is_current = state.current_note_path.as_ref() == Some(&note.path);
                let time = relative_time_label(note.updated);
                let title = if note.title.trim().is_empty() && is_current {
                    derive_document_title(state.editor.document())
                } else {
                    note.title.clone()
                };
                let ctx = ui.ctx().clone();
                let resp = note_row(ui, &ctx, &state.tokens, &title, &time, is_current);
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
        });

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

/// 搜索结果列表（M2 不做高亮；点击 → 打开该笔记）。
pub(crate) fn render_search_results(
    ui: &mut egui::Ui,
    backend: &Arc<dyn Backend>,
    state: &mut UiState,
    results: &[SearchHit],
) {
    if results.is_empty() {
        widgets::empty_state(
            ui,
            &state.tokens,
            Icon::Search,
            "无搜索结果",
            "换个关键词试试",
        );
        return;
    }
    let mut to_open: Option<PathBuf> = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show_rows(ui, NOTE_ROW_HEIGHT, results.len(), |ui, range| {
            for i in range {
                let Some(hit) = results.get(i) else { continue };
                let is_current = state.current_note_path.as_ref() == Some(&hit.path);
                let ctx = ui.ctx().clone();
                let resp = note_row(
                    ui,
                    &ctx,
                    &state.tokens,
                    &hit.title,
                    &hit.snippet,
                    is_current,
                );
                if resp.clicked() && !is_current {
                    to_open = Some(hit.path.clone());
                }
            }
        });

    if let Some(path) = to_open {
        if let Err(e) = state.switch_note(backend, path) {
            state.error_message = Some(format!("切换笔记失败：{e}"));
        }
    }
}

/// 侧边栏笔记行：两行（标题 + 时间/摘要）、48px 高、selected 使用 accent 弱背景与圆角指示条。
pub(crate) fn note_row(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    tokens: &DesignTokens,
    title: &str,
    subtitle: &str,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(width, NOTE_ROW_HEIGHT), egui::Sense::click());
    if selected {
        // 暖灰选中底 + accent 弱叠层（避免整块冷蓝）。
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
    ui.painter().text(
        egui::pos2(text_left, rect.top() + 8.0),
        egui::Align2::LEFT_TOP,
        title,
        title_font,
        tokens.colors.text_primary,
    );
    let subtitle = subtitle.split_whitespace().collect::<Vec<_>>().join(" ");
    let subtitle = truncate_to_width(ctx, &subtitle, egui::FontId::proportional(12.0), text_width);
    ui.painter().text(
        egui::pos2(text_left, rect.top() + 27.0),
        egui::Align2::LEFT_TOP,
        subtitle,
        egui::FontId::proportional(12.0),
        tokens.colors.text_tertiary,
    );
    response
}
