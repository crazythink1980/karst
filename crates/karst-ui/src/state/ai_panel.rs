//! M7c：右侧 AI 面板（可折叠，默认折叠；当前仅“AI 提案”标签页）。
//!
//! 只展示**当前笔记**的提案：待确认（活动 diff 卡片 / 暂存提案）与历史记录
//! （已接受/已拒绝/已过期/无效）；提供手动“请求 AI 建议”和过期提案“重新生成”。

use std::sync::Arc;

use egui::RichText;

use karst_core::{AiProposal, document_content_hash};

use crate::backend::Backend;
use crate::icons::{Icon, icon_button_sized};
use crate::widgets;

use super::ai::source_label;
use super::{RightPanelTab, UiState};

pub(crate) fn render_ai_panel(ui: &mut egui::Ui, backend: &Arc<dyn Backend>, state: &mut UiState) {
    let tokens = state.tokens.clone();
    let current_note_id = state.current_note_id.clone();
    let mut collapse = false;
    let mut request_new = false;
    let mut regenerate = false;
    let mut open_pending = false;

    egui::Panel::right("karst_ai_panel")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(300.0)
        .frame(
            egui::Frame::NONE
                .fill(tokens.colors.bg_sidebar)
                .stroke(egui::Stroke::new(1.0, tokens.colors.border_subtle))
                .inner_margin(egui::Margin::symmetric(12, 12)),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if widgets::chip(
                    ui,
                    &tokens,
                    "AI 提案",
                    state.right_panel_tab == RightPanelTab::Ai,
                )
                .clicked()
                {
                    state.right_panel_tab = RightPanelTab::Ai;
                }
                if widgets::chip(
                    ui,
                    &tokens,
                    "大纲",
                    state.right_panel_tab == RightPanelTab::Outline,
                )
                .clicked()
                {
                    state.right_panel_tab = RightPanelTab::Outline;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button_sized(
                        ui,
                        &tokens,
                        Icon::Close,
                        "收起右侧面板 (Ctrl/Cmd+Shift+\\)",
                        tokens.colors.bg_sidebar,
                        28.0,
                    )
                    .clicked()
                    {
                        collapse = true;
                    }
                });
            });
            ui.add_space(8.0);
            if state.right_panel_tab == RightPanelTab::Outline {
                super::outline::render_outline_panel(ui, state);
                return;
            }
            let busy = current_note_id
                .as_ref()
                .is_some_and(|id| state.ai_inflight.contains(id));
            let label = if busy {
                "正在生成…"
            } else {
                "请求 AI 建议"
            };
            if widgets::button(ui, &tokens, label, widgets::ButtonVariant::Primary).clicked()
                && !busy
            {
                request_new = true;
            }
            if !state.ai_inflight.is_empty() {
                let time = ui.input(|input| input.time) as f32;
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    widgets::loading_three_dots(ui, &tokens, time);
                    let text = if busy {
                        "正在为当前笔记生成 AI 建议…".to_owned()
                    } else {
                        format!("正在为其他 {} 篇笔记生成 AI 建议…", state.ai_inflight.len())
                    };
                    ui.label(
                        RichText::new(text)
                            .size(12.0)
                            .color(tokens.colors.text_secondary),
                    );
                });
            }
            ui.add_space(10.0);
            let Some(note_id) = current_note_id.clone() else {
                ui.label(
                    RichText::new("打开一篇笔记后可查看它的 AI 提案。")
                        .size(12.0)
                        .color(tokens.colors.text_tertiary),
                );
                return;
            };

            let mut shown_any = false;
            if let Some(pending) = state.ai_proposal.clone()
                && pending.note_id == note_id
            {
                shown_any = true;
                let stale = state.ai_proposal_is_stale(&pending);
                proposal_card(
                    ui,
                    &tokens,
                    &pending.proposal,
                    if stale { "已过期" } else { "待确认" },
                    stale,
                );
                if stale
                    && widgets::button(ui, &tokens, "重新生成", widgets::ButtonVariant::Secondary)
                        .clicked()
                {
                    regenerate = true;
                }
            }
            if let Some(pending) = state.pending_ai_proposals.get(&note_id).cloned() {
                shown_any = true;
                let stale = document_content_hash(state.editor.document())
                    != pending.proposal.base_content_hash;
                proposal_card(
                    ui,
                    &tokens,
                    &pending.proposal,
                    if stale { "已过期" } else { "待确认" },
                    stale,
                );
                ui.horizontal(|ui| {
                    if widgets::button(ui, &tokens, "查看", widgets::ButtonVariant::Secondary)
                        .clicked()
                    {
                        open_pending = true;
                    }
                    if stale
                        && widgets::button(
                            ui,
                            &tokens,
                            "重新生成",
                            widgets::ButtonVariant::Secondary,
                        )
                        .clicked()
                    {
                        regenerate = true;
                    }
                });
            }

            let history: Vec<_> = state
                .ai_proposal_history
                .iter()
                .filter(|entry| entry.note_id == note_id)
                .cloned()
                .collect();
            if !history.is_empty() {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("历史")
                        .size(12.0)
                        .color(tokens.colors.text_tertiary),
                );
                for entry in &history {
                    shown_any = true;
                    ui.label(
                        RichText::new(entry.summary.chars().take(80).collect::<String>())
                            .size(12.0)
                            .color(tokens.colors.text_secondary),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            entry.status.label(),
                            source_label(&entry.source)
                        ))
                        .size(11.0)
                        .color(tokens.colors.text_tertiary),
                    );
                    if matches!(
                        entry.status,
                        super::AiProposalStatus::Expired | super::AiProposalStatus::Invalid
                    ) && widgets::button(
                        ui,
                        &tokens,
                        "重新生成",
                        widgets::ButtonVariant::Secondary,
                    )
                    .clicked()
                    {
                        regenerate = true;
                    }
                    ui.add_space(6.0);
                }
            }
            if !shown_any {
                ui.label(
                    RichText::new("还没有 AI 提案。点击上方按钮为当前笔记生成排版建议。")
                        .size(12.0)
                        .color(tokens.colors.text_tertiary),
                );
            }
        });

    if collapse {
        state.right_panel_open = false;
    }
    if let Some(note_id) = current_note_id {
        if open_pending {
            state.open_pending_ai_proposal(&note_id);
        }
    }
    if regenerate {
        state.regenerate_ai_proposal(backend);
    }
    if request_new {
        state.request_ai_proposal(backend);
    }
}

fn proposal_card(
    ui: &mut egui::Ui,
    tokens: &crate::design::DesignTokens,
    proposal: &AiProposal,
    status: &str,
    stale: bool,
) {
    egui::Frame::NONE
        .fill(tokens.colors.bg_content)
        .stroke(egui::Stroke::new(1.0, tokens.colors.border))
        .corner_radius(tokens.radius.md)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(proposal.summary.chars().take(120).collect::<String>())
                    .size(12.0)
                    .color(tokens.colors.text_primary),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!("{status} · {}", source_label(&proposal.source)))
                    .size(11.0)
                    .color(if stale {
                        tokens.colors.warning
                    } else {
                        tokens.colors.text_tertiary
                    }),
            );
        });
}
