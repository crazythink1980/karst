//! M5.5 笔记属性、删除确认与设置弹窗。

use std::sync::Arc;

use egui::Context;

use crate::backend::{AiMode, Backend};
use crate::design::{DesignTokens, Theme};
use crate::icons::Icon;
use crate::widgets;

use super::format::{format_local_datetime, truncate_to_width};
use super::{SettingsSection, UiState};

/// 笔记属性弹窗：title / tags / source_url（通过 SetMeta 命令批次保存）。
pub(crate) fn render_note_properties(ctx: &Context, state: &mut UiState) {
    if !state.properties_open {
        return;
    }
    let tokens = state.tokens.clone();
    let meta = state.editor.document().meta.clone();
    let created_iso = karst_core::format_rfc3339(&meta.created);
    let updated_iso = karst_core::format_rfc3339(&meta.updated);
    let created = format_local_datetime(&meta.created);
    let updated = format_local_datetime(&meta.updated);
    let extra: Vec<(String, String)> = meta
        .extra
        .iter()
        .map(|(key, value)| (key.clone(), value.to_string()))
        .collect();
    let all_tags: Vec<String> = {
        let mut set = std::collections::BTreeSet::new();
        for note in &state.note_list {
            for tag in &note.tags {
                set.insert(tag.clone());
            }
        }
        set.into_iter().collect()
    };
    let mut save = false;
    let mut cancel = false;
    let response = widgets::modal_dialog(
        ctx,
        &tokens,
        "karst_note_properties",
        "笔记属性",
        480.0,
        true,
        |ui| {
            widgets::setting_row(ui, &tokens, "标题", |ui| {
                let title_resp = ui.add(
                    egui::TextEdit::singleline(&mut state.properties_title)
                        .id(egui::Id::unique("karst_props_title"))
                        .hint_text("无标题笔记")
                        .desired_width(f32::INFINITY),
                );
                if state.properties_needs_focus {
                    title_resp.request_focus();
                    state.properties_needs_focus = false;
                }
            });
            ui.add_space(12.0);
            widgets::setting_row_top(ui, &tokens, "标签", |ui| {
                ui.vertical(|ui| {
                    widgets::tag_chips_editor(
                        ui,
                        &tokens,
                        &mut state.properties_tags,
                        &mut state.properties_tag_input,
                        &all_tags,
                    );
                });
            });
            ui.add_space(12.0);
            widgets::setting_row(ui, &tokens, "来源 URL", |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut state.properties_source_url)
                        .id(egui::Id::unique("karst_props_source_url"))
                        .hint_text("https://...")
                        .desired_width(f32::INFINITY),
                );
            });
            ui.add_space(16.0);
            widgets::section_title(ui, &tokens, "只读信息");
            ui.add_space(6.0);
            widgets::setting_row(ui, &tokens, "创建时间", |ui| {
                widgets::form_value(ui, |ui| {
                    ui.label(
                        egui::RichText::new(&created)
                            .size(13.0)
                            .color(tokens.colors.text_tertiary),
                    )
                    .on_hover_text(created_iso);
                });
            });
            widgets::setting_row(ui, &tokens, "更新时间", |ui| {
                widgets::form_value(ui, |ui| {
                    ui.label(
                        egui::RichText::new(&updated)
                            .size(13.0)
                            .color(tokens.colors.text_tertiary),
                    )
                    .on_hover_text(updated_iso);
                });
            });
            for (key, value) in &extra {
                widgets::setting_row(ui, &tokens, key, |ui| {
                    widgets::form_value(ui, |ui| {
                        ui.label(
                            egui::RichText::new(value)
                                .size(13.0)
                                .color(tokens.colors.text_tertiary),
                        )
                        .on_hover_text(value);
                    });
                });
            }
        },
        |ui| {
            if widgets::button(ui, &tokens, "保存属性", widgets::ButtonVariant::Primary).clicked()
            {
                save = true;
            }
            ui.add_space(8.0);
            if widgets::button(ui, &tokens, "取消", widgets::ButtonVariant::Secondary).clicked() {
                cancel = true;
            }
        },
    );
    if response.close_requested || cancel {
        state.properties_open = false;
        state.editor.request_focus();
    }
    if save {
        let title = state.properties_title.clone();
        let tags = state.properties_tags.clone();
        let source_url = state.properties_source_url.clone();
        match state.save_note_properties(&title, &tags, &source_url) {
            Ok(()) => {}
            Err(e) => {
                state.error_message = Some(format!("保存属性失败：{e}"));
            }
        }
    }
}

/// 删除笔记确认弹窗。
pub(crate) fn render_delete_confirm(
    ctx: &Context,
    backend: &Arc<dyn Backend>,
    state: &mut UiState,
) {
    let Some(note_id) = state.confirm_delete_note.clone() else {
        return;
    };
    let tokens = state.tokens.clone();
    let title = state
        .note_list
        .iter()
        .find(|note| note.id == note_id)
        .map(|note| {
            let title = note.title.trim();
            if title.is_empty() {
                "无标题笔记".to_owned()
            } else {
                title.to_owned()
            }
        })
        .unwrap_or_else(|| "当前笔记".to_owned());
    let mut confirm = false;
    let mut cancel = false;
    let deleting_current = state.current_note_id.as_ref() == Some(&note_id);
    let dirty_current = deleting_current && state.dirty;
    let _ = widgets::modal_dialog(
        ctx,
        &tokens,
        "karst_delete_note",
        "删除笔记",
        420.0,
        false,
        |ui| {
            ui.label(
                egui::RichText::new(format!("将《{title}》移入垃圾箱？"))
                    .size(14.0)
                    .color(tokens.colors.text_primary),
            );
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("笔记文件会保存到 .karst/trash/，不会永久删除。")
                    .size(13.0)
                    .color(tokens.colors.text_secondary),
            );
            if dirty_current {
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("当前笔记有未保存的修改，确认后将丢弃这些修改。")
                        .size(13.0)
                        .color(tokens.colors.warning),
                );
            }
        },
        |ui| {
            if widgets::button(ui, &tokens, "移到垃圾箱", widgets::ButtonVariant::Danger).clicked()
            {
                confirm = true;
            }
            ui.add_space(8.0);
            if widgets::button(ui, &tokens, "取消", widgets::ButtonVariant::Secondary).clicked() {
                cancel = true;
            }
        },
    );
    if cancel {
        state.confirm_delete_note = None;
        state.editor.request_focus();
    }
    if confirm {
        let note_id = note_id.clone();
        match state.delete_note(backend, &note_id) {
            Ok(()) => {
                state.push_toast("已移入垃圾箱", super::ToastLevel::Info);
            }
            Err(e) => {
                state.confirm_delete_note = None;
                state.error_message = Some(format!("删除笔记失败：{e}"));
            }
        }
    }
}

fn settings_card(
    ui: &mut egui::Ui,
    tokens: &DesignTokens,
    title: &str,
    badge: Option<&str>,
    add: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::NONE
        .fill(tokens.colors.bg_sidebar)
        .stroke(egui::Stroke::new(1.0, tokens.colors.border_subtle))
        .corner_radius(tokens.radius.md)
        .inner_margin(egui::Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(title)
                        .size(13.0)
                        .strong()
                        .color(tokens.colors.text_primary),
                );
                if let Some(badge) = badge {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(badge)
                                .size(11.5)
                                .color(tokens.colors.text_tertiary),
                        );
                    });
                }
            });
            ui.add_space(10.0);
            add(ui);
        });
}

fn settings_field<R>(
    ui: &mut egui::Ui,
    tokens: &DesignTokens,
    label: &str,
    add_control: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    widgets::setting_row(ui, tokens, label, add_control)
}

fn theme_segment(
    ui: &mut egui::Ui,
    tokens: &DesignTokens,
    label: &str,
    selected: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(88.0, 28.0), egui::Sense::click());
    let fill = if selected {
        tokens.colors.bg_content
    } else if response.hovered() {
        tokens.colors.bg_hover
    } else {
        egui::Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, tokens.radius.sm, fill);
    if selected {
        ui.painter().rect_stroke(
            rect,
            tokens.radius.sm,
            egui::Stroke::new(1.0, tokens.colors.border),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(13.0),
        if selected {
            tokens.colors.text_primary
        } else {
            tokens.colors.text_secondary
        },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 设置弹窗：固定尺寸（默认 760×540），左侧图标分区导航 + 右侧可滚动卡片内容；
/// 快捷键在独立“快捷键与帮助”窗口。
pub(crate) fn render_settings(ctx: &Context, backend: &Arc<dyn Backend>, state: &mut UiState) {
    if !state.settings_open {
        return;
    }
    let tokens = state.tokens.clone();
    let mut close = false;
    let mut open_trash = false;
    let mut open_help = false;
    let mut pick_theme: Option<Theme> = None;
    let mut clipper_toggle: Option<bool> = None;
    let mut apply_clipper_port = false;
    let mut regenerate_clipper_token = false;
    let mut copy_clipper_token = false;
    let mut save_ai_config = false;

    let clipper_status = backend.clipper_status();
    if !state.ai_config_loaded {
        state.ai_config = backend.ai_config().unwrap_or_default();
        state.ai_config_loaded = true;
    }
    if !state.clipper_token_loaded {
        state.clipper_token = backend.clipper_token().unwrap_or_default();
        state.clipper_token_loaded = true;
    }

    let screen = ctx.content_rect();
    let modal_width = 760.0_f32.min((screen.width() - 32.0).max(320.0));
    let modal_height = 540.0_f32.min((screen.height() - 32.0).max(320.0));
    let body_height = (modal_height - 48.0 - 56.0).max(1.0);
    let sidebar_width = 188.0;

    let response = widgets::modal_dialog_fixed(
        ctx,
        &tokens,
        "karst_settings",
        "设置",
        modal_width,
        modal_height,
        true,
        |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let sidebar = ui.allocate_ui_with_layout(
                    egui::vec2(sidebar_width, body_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_width(sidebar_width);
                        ui.set_max_width(sidebar_width);
                        ui.set_min_height(body_height);
                        egui::Frame::NONE
                            .fill(tokens.colors.bg_sidebar)
                            .inner_margin(egui::Margin::symmetric(12, 16))
                            .show(ui, |ui| {
                                ui.set_min_width(sidebar_width - 24.0);
                                ui.set_max_width(sidebar_width - 24.0);
                                ui.set_min_height((body_height - 32.0).max(1.0));
                                ui.vertical(|ui| {
                                    for (section, icon, label) in [
                                        (SettingsSection::Appearance, Icon::Sun, "外观"),
                                        (SettingsSection::General, Icon::Settings, "常规"),
                                        (SettingsSection::Features, Icon::Star, "剪藏与 AI"),
                                    ] {
                                        if widgets::nav_item(
                                            ui,
                                            &tokens,
                                            icon,
                                            label,
                                            state.settings_section == section,
                                        )
                                        .clicked()
                                        {
                                            state.settings_section = section;
                                        }
                                        ui.add_space(3.0);
                                    }
                                });
                            });
                    },
                );
                let sidebar_rect = sidebar.response.rect;
                ui.painter().line_segment(
                    [
                        egui::pos2(sidebar_rect.right(), sidebar_rect.top()),
                        egui::pos2(sidebar_rect.right(), sidebar_rect.bottom()),
                    ],
                    egui::Stroke::new(1.0, tokens.colors.border_subtle),
                );

                let content_width = ui.available_width().max(1.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(content_width, body_height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_min_width(content_width);
                        ui.set_min_height(body_height);
                        ui.set_max_height(body_height);
                        egui::ScrollArea::vertical()
                            .id_salt(("karst_settings_scroll", state.settings_section))
                            .max_height(body_height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                egui::Frame::NONE
                                    .inner_margin(egui::Margin {
                                        left: 24,
                                        right: 24,
                                        top: 20,
                                        bottom: 20,
                                    })
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        match state.settings_section {
                                            SettingsSection::Appearance => {
                                                settings_card(ui, &tokens, "主题外观", None, |ui| {
                                                    settings_field(ui, &tokens, "界面主题", |ui| {
                                                        egui::Frame::NONE
                                                            .fill(tokens.colors.bg_input)
                                                            .stroke(egui::Stroke::new(
                                                                1.0,
                                                                tokens.colors.border_subtle,
                                                            ))
                                                            .corner_radius(tokens.radius.md)
                                                            .inner_margin(egui::Margin::symmetric(4, 3))
                                                            .show(ui, |ui| {
                                                                ui.horizontal(|ui| {
                                                                    ui.spacing_mut().item_spacing.x = 2.0;
                                                                    if theme_segment(
                                                                        ui,
                                                                        &tokens,
                                                                        "亮色",
                                                                        state.theme == Theme::Light,
                                                                    )
                                                                    .clicked()
                                                                    {
                                                                        pick_theme = Some(Theme::Light);
                                                                    }
                                                                    if theme_segment(
                                                                        ui,
                                                                        &tokens,
                                                                        "暗色",
                                                                        state.theme == Theme::Dark,
                                                                    )
                                                                    .clicked()
                                                                    {
                                                                        pick_theme = Some(Theme::Dark);
                                                                    }
                                                                });
                                                            });
                                                    });
                                                    ui.label(
                                                        egui::RichText::new(
                                                            "主题立即应用到窗口、侧栏和编辑器，不改变正文排版宽度。",
                                                        )
                                                        .size(12.0)
                                                        .color(tokens.colors.text_tertiary),
                                                    );
                                                });
                                            }
                                            SettingsSection::General => {
                                                settings_card(ui, &tokens, "笔记与存储", None, |ui| {
                                                    settings_field(ui, &tokens, "笔记数量", |ui| {
                                                        widgets::form_value(ui, |ui| {
                                                            ui.label(
                                                                egui::RichText::new(format!(
                                                                    "{} 篇",
                                                                    state.note_list.len()
                                                                ))
                                                                .size(13.0)
                                                                .color(tokens.colors.text_primary),
                                                            );
                                                        });
                                                    });
                                                    if let Some(root) = state.vault_root.as_ref() {
                                                        settings_field(ui, &tokens, "存储目录", |ui| {
                                                            let full = root.display().to_string();
                                                            let shown = truncate_to_width(
                                                                ui.ctx(),
                                                                &full,
                                                                egui::FontId::proportional(12.5),
                                                                320.0,
                                                            );
                                                            widgets::form_value(ui, |ui| {
                                                                ui.label(
                                                                    egui::RichText::new(shown)
                                                                        .monospace()
                                                                        .size(12.5)
                                                                        .color(tokens.colors.text_primary),
                                                                )
                                                                .on_hover_text(full);
                                                            });
                                                        });
                                                    }
                                                    settings_field(ui, &tokens, "垃圾箱", |ui| {
                                                        if widgets::button(
                                                            ui,
                                                            &tokens,
                                                            "打开垃圾箱目录",
                                                            widgets::ButtonVariant::Secondary,
                                                        )
                                                        .clicked()
                                                        {
                                                            open_trash = true;
                                                        }
                                                    });
                                                });
                                                ui.add_space(12.0);
                                                settings_card(ui, &tokens, "帮助", None, |ui| {
                                                    settings_field(ui, &tokens, "快捷键与帮助", |ui| {
                                                        if widgets::button(
                                                            ui,
                                                            &tokens,
                                                            "查看",
                                                            widgets::ButtonVariant::Secondary,
                                                        )
                                                        .clicked()
                                                        {
                                                            open_help = true;
                                                        }
                                                    });
                                                    ui.label(
                                                        egui::RichText::new(
                                                            "查看已实现快捷键与表格/代码块等块操作说明。",
                                                        )
                                                        .size(12.0)
                                                        .color(tokens.colors.text_tertiary),
                                                    );
                                                });
                                            }
                                            SettingsSection::Features => {
                                                settings_card(ui, &tokens, "剪藏服务", None, |ui| {
                                                    settings_field(ui, &tokens, "状态", |ui| {
                                                        widgets::form_value(ui, |ui| {
                                                            let (text, color) = if clipper_status.running {
                                                                (
                                                                    format!(
                                                                        "运行中（端口 {}）",
                                                                        clipper_status.port.unwrap_or(0)
                                                                    ),
                                                                    tokens.colors.text_primary,
                                                                )
                                                            } else if let Some(reason) = &clipper_status.reason {
                                                                (
                                                                    format!("启动失败：{reason}"),
                                                                    tokens.colors.error,
                                                                )
                                                            } else {
                                                                (
                                                                    "已停止".to_owned(),
                                                                    tokens.colors.text_tertiary,
                                                                )
                                                            };
                                                            ui.label(
                                                                egui::RichText::new(text)
                                                                    .size(13.0)
                                                                    .color(color),
                                                            );
                                                        });
                                                    });
                                                    settings_field(ui, &tokens, "服务", |ui| {
                                                        widgets::form_value(ui, |ui| {
                                                            let label = if clipper_status.running {
                                                                "停用剪藏服务"
                                                            } else {
                                                                "启用剪藏服务"
                                                            };
                                                            if widgets::button(
                                                                ui,
                                                                &tokens,
                                                                label,
                                                                widgets::ButtonVariant::Secondary,
                                                            )
                                                            .clicked()
                                                            {
                                                                clipper_toggle =
                                                                    Some(!clipper_status.running);
                                                            }
                                                        });
                                                    });
                                                    settings_field(ui, &tokens, "起始端口", |ui| {
                                                        ui.horizontal(|ui| {
                                                            ui.add(
                                                                egui::TextEdit::singleline(
                                                                    &mut state.clipper_port_input,
                                                                )
                                                                .id(egui::Id::unique("karst_clipper_port"))
                                                                .hint_text("自动（41184–41194）")
                                                                .desired_width(160.0),
                                                            );
                                                            if widgets::button(
                                                                ui,
                                                                &tokens,
                                                                "应用",
                                                                widgets::ButtonVariant::Secondary,
                                                            )
                                                            .clicked()
                                                            {
                                                                apply_clipper_port = true;
                                                            }
                                                            ui.label(
                                                                egui::RichText::new("留空=自动")
                                                                    .size(12.0)
                                                                    .color(tokens.colors.text_tertiary),
                                                            );
                                                        });
                                                    });
                                                    settings_field(ui, &tokens, "Token", |ui| {
                                                        ui.horizontal(|ui| {
                                                            let shown = if state.clipper_token.is_empty() {
                                                                "未生成".to_owned()
                                                            } else {
                                                                format!(
                                                                    "{}…",
                                                                    state
                                                                        .clipper_token
                                                                        .chars()
                                                                        .take(8)
                                                                        .collect::<String>()
                                                                )
                                                            };
                                                            ui.label(
                                                                egui::RichText::new(shown)
                                                                    .monospace()
                                                                    .size(13.0)
                                                                    .color(if state.clipper_token.is_empty() {
                                                                        tokens.colors.text_tertiary
                                                                    } else {
                                                                        tokens.colors.text_primary
                                                                    }),
                                                            );
                                                            if widgets::button(
                                                                ui,
                                                                &tokens,
                                                                "复制",
                                                                widgets::ButtonVariant::Secondary,
                                                            )
                                                            .clicked()
                                                            {
                                                                copy_clipper_token = true;
                                                            }
                                                            if widgets::button(
                                                                ui,
                                                                &tokens,
                                                                "重新生成",
                                                                widgets::ButtonVariant::Secondary,
                                                            )
                                                            .clicked()
                                                            {
                                                                state.clipper_regenerate_confirm = true;
                                                            }
                                                        });
                                                    });
                                                    if state.clipper_regenerate_confirm {
                                                        ui.label(
                                                            egui::RichText::new(
                                                                "重新生成后旧 Token 立即失效，请同步更新浏览器扩展配置。",
                                                            )
                                                            .size(12.0)
                                                            .color(tokens.colors.warning),
                                                        );
                                                        ui.horizontal(|ui| {
                                                            if widgets::button(
                                                                ui,
                                                                &tokens,
                                                                "确认重新生成",
                                                                widgets::ButtonVariant::Danger,
                                                            )
                                                            .clicked()
                                                            {
                                                                regenerate_clipper_token = true;
                                                                state.clipper_regenerate_confirm = false;
                                                            }
                                                            if widgets::button(
                                                                ui,
                                                                &tokens,
                                                                "取消",
                                                                widgets::ButtonVariant::Secondary,
                                                            )
                                                            .clicked()
                                                            {
                                                                state.clipper_regenerate_confirm = false;
                                                            }
                                                        });
                                                    }
                                                    ui.label(
                                                        egui::RichText::new(
                                                            "剪藏服务只监听 127.0.0.1，浏览器扩展需配置对应端口与 Token。",
                                                        )
                                                        .size(12.0)
                                                        .color(tokens.colors.text_tertiary),
                                                    );
                                                });
                                                ui.add_space(12.0);
                                                settings_card(
                                                    ui,
                                                    &tokens,
                                                    "AI 排版建议",
                                                    Some("M7b"),
                                                    |ui| {
                                                        settings_field(ui, &tokens, "提供方", |ui| {
                                                            widgets::form_value(ui, |ui| {
                                                                ui.horizontal(|ui| {
                                                                    for (mode, label) in [
                                                                        (AiMode::Off, "关闭"),
                                                                        (AiMode::Ollama, "Ollama"),
                                                                        (AiMode::Remote, "远程"),
                                                                    ] {
                                                                        if theme_segment(
                                                                            ui,
                                                                            &tokens,
                                                                            label,
                                                                            state.ai_config.mode == mode,
                                                                        )
                                                                        .clicked()
                                                                        {
                                                                            state.ai_config.mode = mode;
                                                                        }
                                                                    }
                                                                });
                                                            });
                                                        });
                                                        match state.ai_config.mode {
                                                            AiMode::Off => {
                                                                ui.label(
                                                                    egui::RichText::new(
                                                                        "未启用 AI 排版建议；剪藏与编辑不受影响。",
                                                                    )
                                                                    .size(12.0)
                                                                    .color(tokens.colors.text_tertiary),
                                                                );
                                                            }
                                                            AiMode::Ollama => {
                                                                settings_field(ui, &tokens, "服务地址", |ui| {
                                                                    ui.add(
                                                                        egui::TextEdit::singleline(
                                                                            &mut state.ai_config.ollama_host,
                                                                        )
                                                                        .id(egui::Id::unique("karst_ai_ollama_host"))
                                                                        .hint_text("http://127.0.0.1:11434")
                                                                        .desired_width(f32::INFINITY),
                                                                    );
                                                                });
                                                                settings_field(ui, &tokens, "模型", |ui| {
                                                                    ui.add(
                                                                        egui::TextEdit::singleline(
                                                                            &mut state.ai_config.ollama_model,
                                                                        )
                                                                        .id(egui::Id::unique("karst_ai_ollama_model"))
                                                                        .hint_text("例如 qwen2.5:3b（留空自动选第一个）")
                                                                        .desired_width(f32::INFINITY),
                                                                    );
                                                                });
                                                            }
                                                            AiMode::Remote => {
                                                                ui.label(
                                                                    egui::RichText::new(
                                                                        "远程模式会把当前剪藏笔记内容发送到所配置服务；仅在你明确信任该服务时启用。",
                                                                    )
                                                                    .size(12.0)
                                                                    .color(tokens.colors.warning),
                                                                );
                                                                settings_field(ui, &tokens, "Base URL", |ui| {
                                                                    ui.add(
                                                                        egui::TextEdit::singleline(
                                                                            &mut state.ai_config.remote_base_url,
                                                                        )
                                                                        .id(egui::Id::unique("karst_ai_remote_base"))
                                                                        .hint_text("https://api.openai.com/v1")
                                                                        .desired_width(f32::INFINITY),
                                                                    );
                                                                });
                                                                settings_field(ui, &tokens, "模型", |ui| {
                                                                    ui.add(
                                                                        egui::TextEdit::singleline(
                                                                            &mut state.ai_config.remote_model,
                                                                        )
                                                                        .id(egui::Id::unique("karst_ai_remote_model"))
                                                                        .hint_text("例如 gpt-4o-mini")
                                                                        .desired_width(f32::INFINITY),
                                                                    );
                                                                });
                                                                settings_field(ui, &tokens, "API Key", |ui| {
                                                                    ui.add(
                                                                        egui::TextEdit::singleline(
                                                                            &mut state.ai_config.remote_api_key,
                                                                        )
                                                                        .id(egui::Id::unique("karst_ai_remote_key"))
                                                                        .password(true)
                                                                        .hint_text("Bearer API Key（保存在 0600 config.json）")
                                                                        .desired_width(f32::INFINITY),
                                                                    );
                                                                });
                                                            }
                                                        }
                                                        settings_field(ui, &tokens, "自动建议", |ui| {
                                                            widgets::form_value(ui, |ui| {
                                                                ui.checkbox(
                                                                    &mut state.ai_config.auto_on_clip,
                                                                    "剪藏后自动生成排版建议（不自动应用）",
                                                                );
                                                            });
                                                        });
                                                        ui.label(
                                                            egui::RichText::new(
                                                                "本地 ONNX/Candle 模型运行时待依赖确认；当前支持 Ollama 与 OpenAI 兼容远程 API。",
                                                            )
                                                            .size(12.0)
                                                            .color(tokens.colors.text_tertiary),
                                                        );
                                                        ui.add_space(6.0);
                                                        if widgets::button(
                                                            ui,
                                                            &tokens,
                                                            "保存 AI 设置",
                                                            widgets::ButtonVariant::Secondary,
                                                        )
                                                        .clicked()
                                                        {
                                                            save_ai_config = true;
                                                        }
                                                    },
                                                );
                                            }
                                        }
                                    });
                            });
                    },
                );
            });
        },
        |ui| {
            if widgets::button(ui, &tokens, "关闭", widgets::ButtonVariant::Secondary).clicked() {
                close = true;
            }
        },
    );

    if let Some(theme) = pick_theme
        && theme != state.theme
    {
        state.toggle_theme(ctx);
    }
    if open_trash {
        match backend.open_trash_dir() {
            Ok(()) => state.push_toast("已打开垃圾箱目录", super::ToastLevel::Info),
            Err(e) => state.error_message = Some(format!("打开垃圾箱目录失败：{e}")),
        }
    }
    if response.close_requested || close {
        state.settings_open = false;
        state.editor.request_focus();
    }
    if let Some(start) = clipper_toggle {
        let result = if start {
            backend.start_clipper()
        } else {
            backend.stop_clipper()
        };
        match result {
            Ok(status) => {
                let (message, level) = if start {
                    if status.running {
                        (
                            format!("剪藏服务已启动（端口 {}）", status.port.unwrap_or(0)),
                            super::ToastLevel::Info,
                        )
                    } else {
                        (
                            format!(
                                "剪藏服务启动失败：{}",
                                status.reason.unwrap_or_else(|| "未知原因".to_owned())
                            ),
                            super::ToastLevel::Error,
                        )
                    }
                } else {
                    ("剪藏服务已停用".to_owned(), super::ToastLevel::Info)
                };
                state.push_toast(message, level);
                state.clipper_token = backend.clipper_token().unwrap_or_default();
                state.clipper_token_loaded = true;
            }
            Err(e) => state.error_message = Some(format!("剪藏服务操作失败：{e}")),
        }
    }
    if apply_clipper_port {
        let raw = state.clipper_port_input.trim().to_owned();
        let parsed: Result<Option<u16>, String> = if raw.is_empty() {
            Ok(None)
        } else {
            raw.parse::<u16>()
                .map(Some)
                .map_err(|_| "端口必须是数字".to_owned())
        };
        match parsed {
            Ok(port) => match backend.set_clipper_port(port) {
                Ok(status) => {
                    let (message, level) = if status.running {
                        (
                            format!("剪藏端口已应用（实际端口 {}）", status.port.unwrap_or(0)),
                            super::ToastLevel::Info,
                        )
                    } else if let Some(reason) = status.reason {
                        (
                            format!("剪藏服务启动失败：{reason}"),
                            super::ToastLevel::Error,
                        )
                    } else {
                        ("已保存剪藏端口配置".to_owned(), super::ToastLevel::Info)
                    };
                    state.push_toast(message, level);
                    state.clipper_port_input.clear();
                }
                Err(e) => state.error_message = Some(format!("设置剪藏端口失败：{e}")),
            },
            Err(e) => state.error_message = Some(format!("剪藏端口无效：{e}")),
        }
    }
    if regenerate_clipper_token {
        match backend.regenerate_clipper_token() {
            Ok(token) => {
                state.clipper_token = token;
                state.clipper_token_loaded = true;
                state.push_toast(
                    "Token 已重新生成，旧 Token 已失效，请更新浏览器扩展配置",
                    super::ToastLevel::Info,
                );
            }
            Err(e) => state.error_message = Some(format!("重新生成 Token 失败：{e}")),
        }
    }
    if copy_clipper_token {
        if state.clipper_token.is_empty() {
            state.push_toast("Token 尚未生成", super::ToastLevel::Warn);
        } else {
            match arboard::Clipboard::new()
                .and_then(|mut clipboard| clipboard.set_text(state.clipper_token.clone()))
            {
                Ok(()) => state.push_toast("已复制 Token", super::ToastLevel::Info),
                Err(e) => {
                    state.push_toast(format!("复制 Token 失败：{e}"), super::ToastLevel::Error)
                }
            }
        }
    }
    if save_ai_config {
        match backend.set_ai_config(&state.ai_config) {
            Ok(()) => state.push_toast("AI 设置已保存", super::ToastLevel::Info),
            Err(e) => state.error_message = Some(format!("保存 AI 设置失败：{e}")),
        }
    }
    if open_help {
        state.open_help();
    }
}

/// 新建笔记本弹窗：名称 + 图标选择。
pub(crate) fn render_new_notebook(ctx: &Context, backend: &Arc<dyn Backend>, state: &mut UiState) {
    if !state.new_notebook_open {
        return;
    }
    let tokens = state.tokens.clone();
    let mut create_from_enter = false;
    let mut create_button = false;
    let mut cancel = false;
    let response = widgets::modal_dialog(
        ctx,
        &tokens,
        "karst_new_notebook",
        "新建笔记本",
        460.0,
        true,
        |ui| {
            widgets::setting_row(ui, &tokens, "名称", |ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.new_notebook_name)
                        .id(egui::Id::unique("karst_new_notebook_name"))
                        .hint_text("例如：工作 / 学习 / 项目")
                        .desired_width(f32::INFINITY),
                );
                if state.new_notebook_needs_focus {
                    resp.request_focus();
                    state.new_notebook_needs_focus = false;
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    create_from_enter = true;
                }
            });
            widgets::setting_row(ui, &tokens, "图标", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (key, label) in crate::icons::NOTEBOOK_ICON_CHOICES {
                        let resp = widgets::icon_choice(
                            ui,
                            &tokens,
                            crate::icons::notebook_icon(key),
                            state.new_notebook_icon == *key,
                        );
                        if resp.clicked() {
                            state.new_notebook_icon = (*key).to_owned();
                        }
                        resp.on_hover_text(*label);
                    }
                });
            });
            if let Some(error) = &state.new_notebook_error {
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(error)
                        .size(12.5)
                        .color(tokens.colors.error),
                );
            }
        },
        |ui| {
            if widgets::button(ui, &tokens, "创建", widgets::ButtonVariant::Primary).clicked() {
                create_button = true;
            }
            ui.add_space(8.0);
            if widgets::button(ui, &tokens, "取消", widgets::ButtonVariant::Secondary).clicked() {
                cancel = true;
            }
        },
    );
    if response.close_requested || cancel {
        state.new_notebook_open = false;
        state.new_notebook_error = None;
        state.editor.request_focus();
    }
    if create_from_enter || create_button {
        let name = state.new_notebook_name.clone();
        let icon = state.new_notebook_icon.clone();
        if let Err(e) = state.create_notebook(backend, &name, &icon) {
            state.new_notebook_error = Some(e.to_string());
        }
    }
}

/// 快捷键与帮助独立弹窗。
pub(crate) fn render_help(ctx: &Context, state: &mut UiState) {
    if !state.help_open {
        return;
    }
    let tokens = state.tokens.clone();
    let mut close = false;
    let response = widgets::modal_dialog(
        ctx,
        &tokens,
        "karst_help",
        "快捷键与帮助",
        560.0,
        true,
        |ui| {
            widgets::section_title(ui, &tokens, "笔记与文件");
            ui.add_space(6.0);
            for (key, description) in [
                ("Ctrl/Cmd+N", "新建笔记"),
                ("Ctrl/Cmd+S", "保存当前笔记"),
                ("Ctrl/Cmd+P", "命令面板"),
                ("Ctrl/Cmd+Shift+P", "笔记属性"),
                ("Ctrl/Cmd+Shift+T", "切换主题"),
            ] {
                widgets::kbd_row(ui, &tokens, key, description);
            }
            widgets::section_separator(ui, &tokens);
            widgets::section_title(ui, &tokens, "编辑与撤销");
            ui.add_space(6.0);
            for (key, description) in [
                ("Ctrl/Cmd+Z", "撤销"),
                ("Ctrl/Cmd+Shift+Z", "重做"),
                ("Ctrl/Cmd+Y", "重做（备选）"),
                ("Ctrl/Cmd+A", "全选"),
                ("Shift+方向键", "扩展选区"),
                ("F2", "重命名标题（侧栏选中优先）"),
                ("Delete", "删除选中的笔记（侧栏焦点）"),
            ] {
                widgets::kbd_row(ui, &tokens, key, description);
            }
            widgets::section_separator(ui, &tokens);
            widgets::section_title(ui, &tokens, "块编辑");
            ui.add_space(6.0);
            for (key, description) in [
                ("Ctrl/Cmd+Enter", "整表/整图/代码块源码编辑"),
                ("双击", "进入表格单元格 / 代码块编辑"),
            ] {
                widgets::kbd_row(ui, &tokens, key, description);
            }
        },
        |ui| {
            if widgets::button(ui, &tokens, "关闭", widgets::ButtonVariant::Secondary).clicked() {
                close = true;
            }
        },
    );
    if response.close_requested || close {
        state.help_open = false;
        state.editor.request_focus();
    }
}

/// 重命名标题弹窗（当前笔记走 SetMeta 批次，非当前笔记走 Backend 直接更新）。
pub(crate) fn render_rename_note(ctx: &Context, backend: &Arc<dyn Backend>, state: &mut UiState) {
    if state.rename_note_id.is_none() {
        return;
    }
    let tokens = state.tokens.clone();
    let mut save = false;
    let mut cancel = false;
    let response = widgets::modal_dialog(
        ctx,
        &tokens,
        "karst_rename_note",
        "重命名标题",
        460.0,
        true,
        |ui| {
            widgets::setting_row(ui, &tokens, "标题", |ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut state.rename_title)
                        .id(egui::Id::unique("karst_rename_title"))
                        .hint_text("无标题笔记")
                        .desired_width(f32::INFINITY),
                );
                if state.rename_needs_focus {
                    resp.request_focus();
                    state.rename_needs_focus = false;
                }
            });
        },
        |ui| {
            if widgets::button(ui, &tokens, "保存标题", widgets::ButtonVariant::Primary).clicked()
            {
                save = true;
            }
            ui.add_space(8.0);
            if widgets::button(ui, &tokens, "取消", widgets::ButtonVariant::Secondary).clicked() {
                cancel = true;
            }
        },
    );
    if response.close_requested || cancel {
        state.rename_note_id = None;
        state.editor.request_focus();
    }
    if save {
        let title = state.rename_title.clone();
        match state.save_rename_note(backend, &title) {
            Ok(()) => {}
            Err(e) => state.error_message = Some(format!("重命名失败：{e}")),
        }
    }
}
