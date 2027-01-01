//! 当前笔记内查找替换（Ctrl/Cmd+F / Ctrl/Cmd+H）。
//!
//! 查找按 `Document.blocks` 逐块扫描可见正文（不含 AI 标记）；匹配不跨块。
//! 替换通过 `EditorView::apply_batch` 组合 `DeleteRange` + `InsertText`，全部替换为
//! 一个命令批次（一次撤销全部恢复），并沿用统一 journal/自动保存路径。

use std::path::PathBuf;
use std::sync::Arc;

use egui::{Key, Modifiers, RichText};
use karst_core::{BlockId, Command, Cursor, EditorSelectionSnapshot, strip_ai_marker};

use crate::backend::{Backend, UiError};
use crate::icons::{Icon, icon_button_sized};
use crate::widgets;

use super::search_query::SearchQuery;
use super::{ToastLevel, UiState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FindFocus {
    Query,
    Replace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FindMatch {
    pub block: BlockId,
    pub start: usize,
    pub end: usize,
}

pub(crate) fn find_matches_in_document(
    document: &karst_core::Document,
    query: &str,
    case_sensitive: bool,
) -> Vec<FindMatch> {
    if query.is_empty() {
        return Vec::new();
    }
    let lower_query = query.to_lowercase();
    let mut matches = Vec::new();
    for block in &document.blocks {
        let visible = strip_ai_marker(&block.text);
        let lower = visible.to_lowercase();
        let use_lower =
            !case_sensitive && lower.len() == visible.len() && lower_query.len() == query.len();
        let haystack = if use_lower { lower.as_str() } else { visible };
        let needle = if use_lower {
            lower_query.as_str()
        } else {
            query
        };
        for (byte_start, _) in haystack.match_indices(needle) {
            let byte_end = byte_start + needle.len();
            if !haystack.is_char_boundary(byte_start) || !haystack.is_char_boundary(byte_end) {
                continue;
            }
            let start = haystack[..byte_start].chars().count();
            let end = haystack[..byte_end].chars().count();
            if end > start {
                matches.push(FindMatch {
                    block: block.id,
                    start,
                    end,
                });
            }
        }
    }
    matches
}

impl UiState {
    pub(crate) fn open_find(&mut self, focus_replace: bool) {
        if !self.find_open {
            self.find_original_cursor = Some(self.editor.cursor().clone());
            self.find_open = true;
            self.find_last_key = None;
        }
        self.find_replace_visible = focus_replace;
        self.find_needs_focus = Some(if focus_replace {
            FindFocus::Replace
        } else {
            FindFocus::Query
        });
    }

    pub(crate) fn close_find(&mut self) {
        if !self.find_open {
            return;
        }
        let original = self.find_original_cursor.take();
        self.find_open = false;
        self.find_query.clear();
        self.find_replace.clear();
        self.find_case_sensitive = false;
        self.find_replace_visible = false;
        self.find_matches.clear();
        self.find_current = 0;
        self.find_last_key = None;
        self.find_needs_focus = None;
        self.find_focused = false;
        self.editor.set_find_highlights(Vec::new(), None);
        if let Some(snapshot) = original {
            self.editor.set_cursor(snapshot);
            self.editor.request_focus();
        }
    }

    pub(crate) fn ensure_find_matches(&mut self) {
        if !self.find_open {
            return;
        }
        let revision = self.editor.document_revision();
        let key = (self.find_query.clone(), self.find_case_sensitive, revision);
        if self.find_last_key.as_ref() == Some(&key) {
            return;
        }
        let query_changed = self.find_last_key.as_ref().is_none_or(|(query, case, _)| {
            query != &self.find_query || *case != self.find_case_sensitive
        });
        self.find_matches = find_matches_in_document(
            self.editor.document(),
            &self.find_query,
            self.find_case_sensitive,
        );
        if query_changed {
            self.find_current = 0;
        } else {
            self.find_current = self
                .find_current
                .min(self.find_matches.len().saturating_sub(1));
        }
        self.find_last_key = Some(key);
        if query_changed && !self.find_matches.is_empty() {
            self.jump_to_current_find();
        }
    }

    pub(crate) fn jump_to_current_find(&mut self) {
        let Some(found) = self.find_matches.get(self.find_current).copied() else {
            return;
        };
        self.editor.set_cursor_and_scroll(EditorSelectionSnapshot {
            cursor: Some(Cursor {
                block: found.block,
                offset: found.start,
            }),
            selection: None,
        });
    }

    pub(crate) fn toggle_find_replace_mode(&mut self) {
        self.find_replace_visible = !self.find_replace_visible;
        self.find_needs_focus = Some(if self.find_replace_visible {
            FindFocus::Replace
        } else {
            FindFocus::Query
        });
    }

    /// 回车提交：首次按当前输入计算匹配并跳到首处；已计算则按 Enter 前进/后退。
    pub(crate) fn find_submit(&mut self, forward: bool) {
        if self.find_query.trim().is_empty() {
            self.find_last_key = None;
            self.find_matches.clear();
            self.find_current = 0;
            self.prepare_find_highlights();
            return;
        }
        let revision = self.editor.document_revision();
        let key = (self.find_query.clone(), self.find_case_sensitive, revision);
        if self.find_last_key.as_ref() == Some(&key) {
            self.find_next(forward);
            return;
        }
        self.find_last_key = Some(key);
        self.find_matches = find_matches_in_document(
            self.editor.document(),
            &self.find_query,
            self.find_case_sensitive,
        );
        self.find_current = if forward {
            0
        } else {
            self.find_matches.len().saturating_sub(1)
        };
        if !self.find_matches.is_empty() {
            self.jump_to_current_find();
        }
        self.prepare_find_highlights();
    }

    pub(crate) fn find_next(&mut self, forward: bool) {
        self.ensure_find_matches();
        if self.find_matches.is_empty() {
            return;
        }
        let len = self.find_matches.len();
        self.find_current = if forward {
            (self.find_current + 1) % len
        } else {
            (self.find_current + len - 1) % len
        };
        self.jump_to_current_find();
    }

    pub(crate) fn prepare_find_highlights(&mut self) {
        if !self.find_open {
            self.ensure_search_highlights();
            let highlights: Vec<(BlockId, usize, usize)> = self
                .search_highlight_matches
                .iter()
                .map(|found| (found.block, found.start, found.end))
                .collect();
            self.editor.set_find_highlights(highlights, None);
            return;
        }
        if self.find_last_key.is_none() {
            // 查找只在回车提交后计算；输入中不自动跳到匹配/高亮，避免打断输入。
            self.editor.set_find_highlights(Vec::new(), None);
            return;
        }
        self.ensure_find_matches();
        let highlights: Vec<(BlockId, usize, usize)> = self
            .find_matches
            .iter()
            .map(|found| (found.block, found.start, found.end))
            .collect();
        let current = self
            .find_matches
            .get(self.find_current)
            .map(|found| (found.block, found.start, found.end));
        self.editor.set_find_highlights(highlights, current);
    }

    pub(crate) fn replace_find_current(&mut self) {
        self.ensure_find_matches();
        let Some(found) = self.find_matches.get(self.find_current).copied() else {
            return;
        };
        let replacement = self.find_replace.clone();
        let mut commands = vec![Command::DeleteRange {
            start: Cursor {
                block: found.block,
                offset: found.start,
            },
            end: Cursor {
                block: found.block,
                offset: found.end,
            },
        }];
        if !replacement.is_empty() {
            commands.push(Command::InsertText {
                at: Cursor {
                    block: found.block,
                    offset: found.start,
                },
                text: replacement.clone(),
            });
        }
        match self.editor.apply_batch(commands) {
            Ok(effects) if effects.iter().any(|effect| effect.content_changed) => {
                self.mark_content_changed();
                let index = self.find_current;
                self.find_last_key = None;
                self.ensure_find_matches();
                if !self.find_matches.is_empty() {
                    self.find_current = index.min(self.find_matches.len() - 1);
                    self.jump_to_current_find();
                }
                self.prepare_find_highlights();
            }
            Ok(_) => {}
            Err(e) => self.error_message = Some(format!("替换失败：{e}")),
        }
    }

    pub(crate) fn replace_find_all(&mut self) {
        self.ensure_find_matches();
        if self.find_matches.is_empty() {
            return;
        }
        let matches = self.find_matches.clone();
        let replacement = self.find_replace.clone();
        let mut commands = Vec::with_capacity(matches.len() * 2);
        // 逆序替换：同一块内先改后面的匹配，避免前面的字符偏移失效。
        for found in matches.iter().rev() {
            commands.push(Command::DeleteRange {
                start: Cursor {
                    block: found.block,
                    offset: found.start,
                },
                end: Cursor {
                    block: found.block,
                    offset: found.end,
                },
            });
            if !replacement.is_empty() {
                commands.push(Command::InsertText {
                    at: Cursor {
                        block: found.block,
                        offset: found.start,
                    },
                    text: replacement.clone(),
                });
            }
        }
        let count = matches.len();
        match self.editor.apply_batch(commands) {
            Ok(effects) if effects.iter().any(|effect| effect.content_changed) => {
                self.mark_content_changed();
                self.find_last_key = None;
                self.ensure_find_matches();
                self.prepare_find_highlights();
                self.push_toast(format!("已替换 {count} 处"), ToastLevel::Info);
            }
            Ok(_) => {}
            Err(e) => self.error_message = Some(format!("全部替换失败：{e}")),
        }
    }

    pub(crate) fn reset_search_highlights(&mut self) {
        self.search_highlight_query = None;
        self.search_highlight_key = None;
        self.search_highlight_matches.clear();
    }

    fn apply_search_highlight(&mut self, query: &str) {
        let revision = self.editor.document_revision();
        let matches = find_matches_in_document(self.editor.document(), query, false);
        self.search_highlight_query = Some(query.to_owned());
        self.search_highlight_key = Some((query.to_owned(), revision));
        self.search_highlight_matches = matches;
        if let Some(first) = self.search_highlight_matches.first().copied() {
            self.editor.set_cursor_and_scroll(EditorSelectionSnapshot {
                cursor: Some(Cursor {
                    block: first.block,
                    offset: first.start,
                }),
                selection: None,
            });
        }
        self.prepare_find_highlights();
    }

    /// 目标笔记安装完成后应用侧栏搜索结果关键词高亮（路径不匹配则丢弃）。
    pub(crate) fn apply_pending_search_highlight(&mut self) {
        let Some((path, query)) = self.pending_search_highlight.take() else {
            return;
        };
        if self.current_note_path.as_ref() != Some(&path) {
            return;
        }
        self.apply_search_highlight(&query);
    }

    fn ensure_search_highlights(&mut self) {
        let Some(query) = self.search_highlight_query.clone() else {
            self.search_highlight_matches.clear();
            return;
        };
        let revision = self.editor.document_revision();
        if self.search_highlight_key.as_ref() == Some(&(query.clone(), revision)) {
            return;
        }
        self.search_highlight_matches =
            find_matches_in_document(self.editor.document(), &query, false);
        self.search_highlight_key = Some((query, revision));
    }

    /// 侧栏搜索结果打开笔记：携带搜索关键词高亮并在加载完成后跳到首处匹配。
    pub(crate) fn open_search_result(
        &mut self,
        backend: &Arc<dyn Backend>,
        path: PathBuf,
    ) -> Result<(), UiError> {
        let keywords = SearchQuery::parse(&self.search_query).keywords;
        let query = keywords.trim().to_owned();
        if query.is_empty() {
            self.pending_search_highlight = None;
            self.reset_search_highlights();
            self.prepare_find_highlights();
        } else {
            self.pending_search_highlight = Some((path.clone(), query));
        }
        let result = self.switch_note(backend, path.clone());
        if result.is_ok()
            && self.current_note_path.as_ref() == Some(&path)
            && self
                .pending_search_highlight
                .as_ref()
                .is_some_and(|(pending_path, _)| pending_path == &path)
        {
            self.apply_pending_search_highlight();
        }
        result
    }
}

pub(crate) fn render_find_bar(ui: &mut egui::Ui, state: &mut UiState) {
    if !state.find_open {
        state.find_focused = false;
        return;
    }
    let ctx = ui.ctx().clone();
    let tokens = state.tokens.clone();
    let query_id = egui::Id::unique("karst_find_query");
    let replace_id = egui::Id::unique("karst_find_replace");
    let mut next = false;
    let mut prev = false;
    let mut query_changed = false;
    let mut case_changed = false;
    let mut replace_current = false;
    let mut replace_all = false;
    let mut toggle_replace = false;
    let mut close = false;
    let mut focused_in_bar = false;

    ui.add_space(8.0);
    let total_width = ui.available_width();
    let card_width = (total_width - 24.0).clamp(280.0, 560.0);
    let pad = ((total_width - card_width) * 0.5).max(0.0);

    ui.horizontal(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_width(card_width);
            ui.scope(|ui| {
                let visuals = &mut ui.style_mut().visuals;
                visuals.extreme_bg_color = tokens.colors.bg_input;
                visuals.override_text_color = Some(tokens.colors.text_primary);
                visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, tokens.colors.border);
                visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, tokens.colors.accent);
                visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, tokens.colors.accent);
                egui::Frame::NONE
                    .fill(tokens.colors.bg_surface)
                    .stroke(egui::Stroke::new(1.0, tokens.colors.border))
                    .corner_radius(tokens.radius.md)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        let searched = state.find_last_key.is_some();
                        let match_label = if state.find_query.trim().is_empty() {
                            String::new()
                        } else if !searched {
                            "回车搜索".to_owned()
                        } else if state.find_matches.is_empty() {
                            "无结果".to_owned()
                        } else {
                            format!(
                                "{}/{}",
                                state.find_current.min(state.find_matches.len() - 1) + 1,
                                state.find_matches.len()
                            )
                        };
                        let show_nav = searched && state.find_matches.len() > 1;
                        let has_matches = searched && !state.find_matches.is_empty();
                        let focus_in_bar = ui.memory(|memory| {
                            memory.has_focus(query_id) || memory.has_focus(replace_id)
                        });
                        if focus_in_bar {
                            let shift_enter = ui.input_mut(|i| {
                                i.consume_key(
                                    Modifiers {
                                        shift: true,
                                        ..Default::default()
                                    },
                                    Key::Enter,
                                )
                            });
                            let enter =
                                ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
                            if shift_enter {
                                prev = true;
                            } else if enter {
                                next = true;
                            }
                        }
                        let spacing = ui.spacing().item_spacing.x;
                        let inner_width = card_width - 16.0;
                        let row1_reserved = 24.0
                            + 24.0
                            + 34.0
                            + 44.0
                            + if show_nav { 48.0 } else { 0.0 }
                            + 24.0
                            + spacing * 7.0;
                        let query_input_width = (inner_width - row1_reserved).clamp(110.0, 280.0);
                        ui.horizontal(|ui| {
                            let toggle_tip = if state.find_replace_visible {
                                "隐藏替换"
                            } else {
                                "显示替换"
                            };
                            if icon_button_sized(
                                ui,
                                &tokens,
                                Icon::Search,
                                toggle_tip,
                                tokens.colors.bg_surface,
                                24.0,
                            )
                            .clicked()
                            {
                                toggle_replace = true;
                            }
                            let query_resp = ui.add(
                                egui::TextEdit::singleline(&mut state.find_query)
                                    .id(query_id)
                                    .hint_text("搜索...")
                                    .desired_width(query_input_width),
                            );
                            if query_resp.changed() {
                                query_changed = true;
                            }
                            if widgets::chip(ui, &tokens, "Aa", state.find_case_sensitive).clicked()
                            {
                                state.find_case_sensitive = !state.find_case_sensitive;
                                case_changed = true;
                            }
                            if !match_label.is_empty() {
                                ui.label(
                                    RichText::new(match_label)
                                        .size(11.5)
                                        .color(tokens.colors.text_tertiary),
                                );
                            }
                            if show_nav {
                                if icon_button_sized(
                                    ui,
                                    &tokens,
                                    Icon::ChevronDown,
                                    "下一处",
                                    tokens.colors.bg_surface,
                                    24.0,
                                )
                                .clicked()
                                {
                                    next = true;
                                }
                                if icon_button_sized(
                                    ui,
                                    &tokens,
                                    Icon::ChevronUp,
                                    "上一处",
                                    tokens.colors.bg_surface,
                                    24.0,
                                )
                                .clicked()
                                {
                                    prev = true;
                                }
                            }
                            if icon_button_sized(
                                ui,
                                &tokens,
                                Icon::Close,
                                "关闭查找 (Esc)",
                                tokens.colors.bg_surface,
                                24.0,
                            )
                            .clicked()
                            {
                                close = true;
                            }
                        });
                        if state.find_replace_visible {
                            ui.add_space(4.0);
                            let replace_input_width =
                                (inner_width - 24.0 - 140.0 - spacing * 4.0).clamp(110.0, 280.0);
                            ui.horizontal(|ui| {
                                ui.add_space(24.0 + spacing);
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.find_replace)
                                        .id(replace_id)
                                        .hint_text("替换为...")
                                        .desired_width(replace_input_width),
                                );
                                ui.add_enabled_ui(has_matches, |ui| {
                                    if widgets::button(
                                        ui,
                                        &tokens,
                                        "替换",
                                        widgets::ButtonVariant::Primary,
                                    )
                                    .clicked()
                                    {
                                        replace_current = true;
                                    }
                                    if widgets::button(
                                        ui,
                                        &tokens,
                                        "全部替换",
                                        widgets::ButtonVariant::Secondary,
                                    )
                                    .clicked()
                                    {
                                        replace_all = true;
                                    }
                                });
                            });
                        }
                        focused_in_bar = ui.memory(|memory| {
                            memory.has_focus(query_id) || memory.has_focus(replace_id)
                        });
                        if let Some(target) = state.find_needs_focus.take() {
                            let target_id = match target {
                                FindFocus::Query => query_id,
                                FindFocus::Replace => replace_id,
                            };
                            ui.memory_mut(|memory| memory.request_focus(target_id));
                            ui.ctx().request_repaint();
                            focused_in_bar = true;
                        }
                    });
            });
        });
    });
    ui.add_space(6.0);

    state.find_focused = focused_in_bar;
    if close {
        state.close_find();
        ctx.request_repaint();
        return;
    }
    if toggle_replace {
        state.toggle_find_replace_mode();
        ctx.request_repaint();
        return;
    }
    if query_changed {
        state.find_last_key = None;
        state.find_matches.clear();
        state.find_current = 0;
        state.prepare_find_highlights();
        ctx.request_repaint();
    } else if case_changed {
        state.find_last_key = None;
        state.find_matches.clear();
        state.find_current = 0;
        if !state.find_query.trim().is_empty() {
            state.find_submit(true);
        }
        state.prepare_find_highlights();
        ctx.request_repaint();
    } else if next {
        state.find_submit(true);
        ctx.request_repaint();
    } else if prev {
        state.find_submit(false);
        ctx.request_repaint();
    } else if replace_current {
        state.replace_find_current();
        ctx.request_repaint();
    } else if replace_all {
        state.replace_find_all();
        ctx.request_repaint();
    }
}
