//! M7a：AI 提案 diff 卡片模态（确认层 UI）。
//!
//! 只展示 `AiProposal` 的摘要/来源/diff 预览，并提供“接受/拒绝”；真正的写入由
//! `UiState::accept_ai_proposal` 经 `EditorView::apply_batch` 走统一 Command 通道。

use egui::{Context, RichText};

use karst_core::{AiSource, DiffOp};

use crate::widgets;

use super::UiState;

pub(crate) fn render_ai_proposal(ctx: &Context, state: &mut UiState) {
    let Some(pending) = state.ai_proposal.clone() else {
        return;
    };
    let tokens = state.tokens.clone();
    let stale = state.current_note_id.as_ref() != Some(&pending.note_id)
        || state.editor.document_revision() != pending.base_revision;
    let mut accept = false;
    let mut reject = false;
    let screen = ctx.content_rect();
    // 固定宽高：diff 内容在内部滚动；长文本折行，避免把弹窗撑到整屏宽/高。
    let modal_width = 640.0_f32.min((screen.width() - 32.0).max(320.0));
    let modal_height = 460.0_f32.min((screen.height() - 32.0).max(280.0));

    let response = widgets::modal_dialog_fixed(
        ctx,
        &tokens,
        "karst_ai_proposal",
        "AI 排版建议",
        modal_width,
        modal_height,
        true,
        |ui| {
            egui::Frame::NONE
                .inner_margin(egui::Margin {
                    left: 20,
                    right: 20,
                    top: 16,
                    bottom: 12,
                })
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let summary: String = pending
                        .proposal
                        .summary
                        .chars()
                        .take(200)
                        .collect::<String>()
                        + if pending.proposal.summary.chars().count() > 200 {
                            "…"
                        } else {
                            ""
                        };
                    ui.add(
                        egui::Label::new(
                            RichText::new(&summary)
                                .size(14.0)
                                .color(tokens.colors.text_primary),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!(
                                "来源：{}",
                                source_label(&pending.proposal.source)
                            ))
                            .size(12.0)
                            .color(tokens.colors.text_tertiary),
                        )
                        .wrap(),
                    );
                    if stale {
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "文档已变化，此提案可能已过期；接受前会重新校验并可能被拒绝。",
                                )
                                .size(12.0)
                                .color(tokens.colors.warning),
                            )
                            .wrap(),
                        );
                    }
                    ui.add_space(10.0);
                    let note_reserve = 26.0;
                    let list_height = (ui.available_height() - note_reserve).max(80.0);
                    egui::ScrollArea::vertical()
                        .id_salt("karst_ai_diff_scroll")
                        .max_height(list_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            for (index, hunk) in pending.proposal.diff_preview.iter().enumerate() {
                                let op_label = match hunk.op {
                                    DiffOp::Insert => "新增",
                                    DiffOp::Replace => "替换",
                                    DiffOp::Delete => "删除",
                                    DiffOp::KindChange => "类型变更",
                                };
                                let block_label = if hunk.block.0 == 0 {
                                    "元数据".to_owned()
                                } else {
                                    format!("块 #{}", hunk.block.0)
                                };
                                ui.horizontal(|ui| {
                                    egui::Frame::NONE
                                        .fill(tokens.colors.accent.gamma_multiply(0.14))
                                        .corner_radius(tokens.radius.sm)
                                        .inner_margin(egui::Margin::symmetric(6, 2))
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(op_label)
                                                    .size(11.0)
                                                    .color(tokens.colors.accent),
                                            );
                                        });
                                    ui.label(
                                        RichText::new(block_label)
                                            .monospace()
                                            .size(11.0)
                                            .color(tokens.colors.text_tertiary),
                                    );
                                });
                                if !hunk.before.is_empty() {
                                    diff_block(
                                        ui,
                                        &tokens,
                                        "原",
                                        &hunk.before,
                                        tokens.colors.text_secondary,
                                    );
                                }
                                if !hunk.after.is_empty() {
                                    diff_block(
                                        ui,
                                        &tokens,
                                        "新",
                                        &hunk.after,
                                        tokens.colors.text_primary,
                                    );
                                }
                                if index + 1 < pending.proposal.diff_preview.len() {
                                    ui.add_space(8.0);
                                }
                            }
                        });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("接受后会作为一个原子批次应用，可撤销并自动保存。")
                            .size(12.0)
                            .color(tokens.colors.text_tertiary),
                    );
                });
        },
        |ui| {
            if widgets::button(ui, &tokens, "拒绝", widgets::ButtonVariant::Secondary).clicked() {
                reject = true;
            }
            ui.add_space(8.0);
            if widgets::button(ui, &tokens, "接受建议", widgets::ButtonVariant::Primary).clicked()
            {
                accept = true;
            }
        },
    );

    if response.close_requested || reject {
        state.reject_ai_proposal();
    }
    if accept && let Err(err) = state.accept_ai_proposal() {
        state.error_message = Some(format!("AI 建议未应用：{err}"));
    }
}

fn source_label(source: &AiSource) -> String {
    match source {
        AiSource::LocalEmbedding => "本地检索".to_owned(),
        AiSource::LocalModel { model } => format!("本地模型（{model}）"),
        AiSource::Ollama { host, model } => format!("Ollama（{host} / {model}）"),
        AiSource::Remote { provider, model } => format!("远程（{provider} / {model}）"),
    }
}

fn diff_block(
    ui: &mut egui::Ui,
    tokens: &crate::design::DesignTokens,
    label: &str,
    text: &str,
    color: egui::Color32,
) {
    ui.horizontal_top(|ui| {
        ui.label(
            RichText::new(label)
                .size(12.0)
                .color(tokens.colors.text_tertiary),
        );
        let box_width = (ui.available_width() - 4.0).max(80.0);
        egui::Frame::NONE
            .fill(tokens.colors.bg_hover)
            .stroke(egui::Stroke::new(1.0, tokens.colors.border))
            .corner_radius(tokens.radius.sm)
            .inner_margin(egui::Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.set_max_width((box_width - 18.0).max(60.0));
                ui.add(
                    egui::Label::new(RichText::new(text).monospace().size(12.0).color(color))
                        .wrap(),
                );
            });
    });
    ui.add_space(4.0);
}
