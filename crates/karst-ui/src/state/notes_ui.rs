//! M5.5 笔记属性、删除确认与设置弹窗。

use std::sync::Arc;

use egui::Context;

use crate::backend::Backend;
use crate::widgets;

use super::UiState;
use super::format::format_local_datetime;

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
            widgets::setting_row(ui, &tokens, "标签", |ui| {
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
                ui.label(
                    egui::RichText::new(&created)
                        .size(13.0)
                        .color(tokens.colors.text_tertiary),
                )
                .on_hover_text(created_iso);
            });
            widgets::setting_row(ui, &tokens, "更新时间", |ui| {
                ui.label(
                    egui::RichText::new(&updated)
                        .size(13.0)
                        .color(tokens.colors.text_tertiary),
                )
                .on_hover_text(updated_iso);
            });
            for (key, value) in &extra {
                widgets::setting_row(ui, &tokens, key, |ui| {
                    ui.label(
                        egui::RichText::new(value)
                            .size(13.0)
                            .color(tokens.colors.text_tertiary),
                    )
                    .on_hover_text(value);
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

/// 设置与帮助弹窗（M5.5b：行式设置项、两列快捷键与 M6/M7 紧凑只读占位）。
pub(crate) fn render_settings(ctx: &Context, backend: &Arc<dyn Backend>, state: &mut UiState) {
    if !state.settings_open {
        return;
    }
    let tokens = state.tokens.clone();
    let mut close = false;
    let mut toggle = false;
    let mut open_trash = false;
    let mut open_help = false;
    let response = widgets::modal_dialog(
        ctx,
        &tokens,
        "karst_settings",
        "设置与帮助",
        580.0,
        true,
        |ui| {
            widgets::section_title(ui, &tokens, "外观");
            ui.add_space(6.0);
            widgets::setting_row(ui, &tokens, "主题", |ui| {
                if widgets::button(ui, &tokens, "切换主题", widgets::ButtonVariant::Secondary)
                    .clicked()
                {
                    toggle = true;
                }
                ui.label(
                    egui::RichText::new(if state.theme == crate::design::Theme::Dark {
                        "当前：暗色"
                    } else {
                        "当前：亮色"
                    })
                    .size(13.0)
                    .color(tokens.colors.text_primary),
                );
            });

            widgets::section_separator(ui, &tokens);
            widgets::section_title(ui, &tokens, "笔记与保存");
            ui.add_space(6.0);
            widgets::setting_row(ui, &tokens, "笔记数量", |ui| {
                ui.label(
                    egui::RichText::new(state.note_list.len().to_string())
                        .size(13.0)
                        .color(tokens.colors.text_primary),
                );
            });
            if let Some(root) = state.vault_root.as_ref() {
                widgets::setting_row(ui, &tokens, "Vault", |ui| {
                    ui.label(
                        egui::RichText::new(root.display().to_string())
                            .size(13.0)
                            .color(tokens.colors.text_primary),
                    )
                    .on_hover_text(root.display().to_string());
                });
            }
            widgets::setting_row(ui, &tokens, "垃圾箱", |ui| {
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
            widgets::setting_row(ui, &tokens, "快捷键", |ui| {
                if widgets::button(
                    ui,
                    &tokens,
                    "查看快捷键与帮助",
                    widgets::ButtonVariant::Secondary,
                )
                .clicked()
                {
                    open_help = true;
                }
            });

            widgets::section_separator(ui, &tokens);
            widgets::section_title(ui, &tokens, "剪藏服务（M6 即将支持）");
            ui.add_space(6.0);
            widgets::setting_row(ui, &tokens, "端口", |ui| {
                ui.label(
                    egui::RichText::new("尚未配置")
                        .size(13.0)
                        .color(tokens.colors.text_tertiary),
                );
            });
            widgets::setting_row(ui, &tokens, "Token", |ui| {
                ui.label(
                    egui::RichText::new("尚未配置")
                        .size(13.0)
                        .color(tokens.colors.text_tertiary),
                );
                ui.add_enabled(
                    false,
                    egui::Button::new(
                        egui::RichText::new("复制 Token").color(tokens.colors.text_tertiary),
                    )
                    .fill(egui::Color32::TRANSPARENT)
                    .stroke(egui::Stroke::new(1.0, tokens.colors.border))
                    .corner_radius(tokens.radius.sm),
                );
            });
            ui.label(
                egui::RichText::new("M6 接入剪藏桥后提供端口、Token 与服务状态。")
                    .size(12.0)
                    .color(tokens.colors.text_tertiary),
            );

            widgets::section_separator(ui, &tokens);
            widgets::section_title(ui, &tokens, "AI 排版建议（M7 即将支持）");
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("AI 来源、开关与隐私说明将在 M7 提供；当前不暴露未实现配置。")
                    .size(12.0)
                    .color(tokens.colors.text_tertiary),
            );
        },
        |ui| {
            if widgets::button(ui, &tokens, "关闭", widgets::ButtonVariant::Secondary).clicked() {
                close = true;
            }
        },
    );
    if toggle {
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
    if open_help {
        state.open_help();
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
