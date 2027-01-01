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
    state.ensure_find_matches();
    let tokens = state.tokens.clone();
    let query_id = egui::Id::unique("karst_find_query");
    let replace_id = egui::Id::unique("karst_find_replace");
    let mut next = false;
    let mut prev = false;
    let mut query_changed = false;
    let mut case_changed = false;
    let mut replace_current = false;
    let mut replace_all = false;
    let mut close = false;
    let mut focused_in_bar = false;

    // 查找/替换条占用顶部独立面板（位于主顶栏之下），把内容区向下推，
    // 不再以悬浮 Area 覆盖当前匹配或正文（避免结果在视口顶部被遮住）。
    egui::Panel::top("karst_find_bar")
        .show_separator_line(false)
        .frame(
            egui::Frame::NONE
                .fill(tokens.colors.bg_surface)
                .stroke(egui::Stroke::new(1.0, tokens.colors.border_subtle))
                .inner_margin(egui::Margin::symmetric(12, 8)),
        )
        .show(ui, |ui| {
            ui.scope(|ui| {
                let visuals = &mut ui.style_mut().visuals;
                visuals.extreme_bg_color = tokens.colors.bg_input;
                visuals.override_text_color = Some(tokens.colors.text_primary);
                visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, tokens.colors.border);
                visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, tokens.colors.accent);
                visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, tokens.colors.accent);
                let total_width = ui.available_width();
                let content_width = total_width.min(600.0);
                let pad = ((total_width - content_width) * 0.5).max(0.0);
                ui.horizontal(|ui| {
                    ui.add_space(pad);
                    ui.vertical(|ui| {
                        ui.set_width(content_width);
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
                        let match_label = if state.find_query.is_empty() {
                            "0/0".to_owned()
                        } else if state.find_matches.is_empty() {
                            "无结果".to_owned()
                        } else {
                            format!(
                                "{}/{}",
                                state.find_current.min(state.find_matches.len() - 1) + 1,
                                state.find_matches.len()
                            )
                        };
                        let has_matches =
                            !state.find_query.is_empty() && !state.find_matches.is_empty();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("查找").color(tokens.colors.text_secondary));
                            let query_resp = ui.add(
                                egui::TextEdit::singleline(&mut state.find_query)
                                    .id(query_id)
                                    .hint_text("查找当前笔记...")
                                    .desired_width(240.0),
                            );
                            if query_resp.changed() {
                                query_changed = true;
                            }
                            if widgets::chip(ui, &tokens, "Aa", state.find_case_sensitive).clicked()
                            {
                                state.find_case_sensitive = !state.find_case_sensitive;
                                case_changed = true;
                            }
                            ui.label(
                                RichText::new(match_label)
                                    .size(12.0)
                                    .color(tokens.colors.text_tertiary),
                            );
                            if widgets::button(
                                ui,
                                &tokens,
                                "上一处",
                                widgets::ButtonVariant::Secondary,
                            )
                            .clicked()
                            {
                                prev = true;
                            }
                            if widgets::button(
                                ui,
                                &tokens,
                                "下一处",
                                widgets::ButtonVariant::Secondary,
                            )
                            .clicked()
                            {
                                next = true;
                            }
                            if widgets::button(
                                ui,
                                &tokens,
                                "关闭",
                                widgets::ButtonVariant::Secondary,
                            )
                            .clicked()
                            {
                                close = true;
                            }
                        });
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("替换").color(tokens.colors.text_secondary));
                            ui.add(
                                egui::TextEdit::singleline(&mut state.find_replace)
                                    .id(replace_id)
                                    .hint_text("替换为...")
                                    .desired_width(240.0),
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
    state.find_focused = focused_in_bar;
    if close {
        state.close_find();
        ctx.request_repaint();
        return;
    }
    if query_changed || case_changed {
        state.find_last_key = None;
        state.find_current = 0;
        state.ensure_find_matches();
        state.prepare_find_highlights();
        ctx.request_repaint();
    } else if next {
        state.find_next(true);
        state.prepare_find_highlights();
        ctx.request_repaint();
    } else if prev {
        state.find_next(false);
        state.prepare_find_highlights();
        ctx.request_repaint();
    } else if replace_current {
        state.replace_find_current();
        ctx.request_repaint();
    } else if replace_all {
        state.replace_find_all();
        ctx.request_repaint();
    }
}
