//! M5.5 笔记属性、删除确认与设置弹窗。

use std::sync::Arc;

use egui::Context;

use crate::backend::Backend;
use crate::widgets;

use super::UiState;

/// 笔记属性弹窗：title / tags / source_url（通过 SetMeta 命令批次保存）。
pub(crate) fn render_note_properties(ctx: &Context, state: &mut UiState) {
    if !state.properties_open {
        return;
    }
    let tokens = state.tokens.clone();
    let meta = state.editor.document().meta.clone();
    let created = karst_core::format_rfc3339(&meta.created);
    let updated = karst_core::format_rfc3339(&meta.updated);
    let extra: Vec<(String, String)> = meta
        .extra
        .iter()
        .map(|(key, value)| (key.clone(), value.to_string()))
        .collect();
    let mut save = false;
    let mut cancel = false;
    widgets::modal(ctx, &tokens, "karst_note_properties", "笔记属性", |ui| {
        ui.label("标题");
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
        ui.add_space(8.0);
        ui.label("标签");
        let all_tags: Vec<String> = {
            let mut set = std::collections::BTreeSet::new();
            for note in &state.note_list {
                for tag in &note.tags {
                    set.insert(tag.clone());
                }
            }
            set.into_iter().collect()
        };
        widgets::tag_chips_editor(
            ui,
            &tokens,
            &mut state.properties_tags,
            &mut state.properties_tag_input,
            &all_tags,
        );
        ui.add_space(8.0);
        ui.label("来源 URL");
        ui.add(
            egui::TextEdit::singleline(&mut state.properties_source_url)
                .id(egui::Id::unique("karst_props_source_url"))
                .hint_text("https://...")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(format!("创建时间：{created}")).color(tokens.colors.text_tertiary),
        );
        ui.label(
            egui::RichText::new(format!("更新时间：{updated}")).color(tokens.colors.text_tertiary),
        );
        for (key, value) in &extra {
            ui.label(
                egui::RichText::new(format!("{key}: {value}")).color(tokens.colors.text_tertiary),
            );
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, &tokens, "取消", widgets::ButtonVariant::Ghost).clicked() {
                cancel = true;
            }
            if widgets::button(ui, &tokens, "保存属性", widgets::ButtonVariant::Primary).clicked()
            {
                save = true;
            }
        });
    });
    if cancel {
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
    widgets::modal(ctx, &tokens, "karst_delete_note", "删除笔记", |ui| {
        ui.label(format!("将《{title}》移入垃圾箱？"));
        ui.label(
            egui::RichText::new("笔记文件会保存到 .karst/trash/，不会永久删除。")
                .color(tokens.colors.text_secondary),
        );
        if dirty_current {
            ui.label(
                egui::RichText::new("当前笔记有未保存的修改，确认后将丢弃这些修改。")
                    .color(tokens.colors.warning),
            );
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, &tokens, "取消", widgets::ButtonVariant::Ghost).clicked() {
                cancel = true;
            }
            if widgets::button(ui, &tokens, "移到垃圾箱", widgets::ButtonVariant::Danger).clicked()
            {
                confirm = true;
            }
        });
    });
    if cancel {
        state.confirm_delete_note = None;
        state.editor.request_focus();
    }
    if confirm {
        let note_id = note_id.clone();
        match state.delete_note(backend, &note_id) {
            Ok(()) => {
                state.toast = Some(super::Toast {
                    message: "已移入垃圾箱".to_owned(),
                    level: super::ToastLevel::Info,
                    created_at: std::time::Instant::now(),
                });
            }
            Err(e) => {
                state.confirm_delete_note = None;
                state.error_message = Some(format!("删除笔记失败：{e}"));
            }
        }
    }
}

/// 设置弹窗（M5.5 最小版：主题、路径/笔记数、快捷键说明与 M6/M7 占位）。
pub(crate) fn render_settings(ctx: &Context, backend: &Arc<dyn Backend>, state: &mut UiState) {
    if !state.settings_open {
        return;
    }
    let tokens = state.tokens.clone();
    let mut close = false;
    let mut toggle = false;
    let mut open_trash = false;
    widgets::modal(ctx, &tokens, "karst_settings", "设置", |ui| {
        ui.label("外观");
        ui.horizontal(|ui| {
            if widgets::button(ui, &tokens, "切换主题", widgets::ButtonVariant::Secondary).clicked()
            {
                toggle = true;
            }
            ui.label(
                egui::RichText::new(if state.theme == crate::design::Theme::Dark {
                    "当前：暗色"
                } else {
                    "当前：亮色"
                })
                .color(tokens.colors.text_secondary),
            );
        });
        ui.add_space(8.0);
        ui.separator();
        ui.label(format!("笔记数量：{}", state.note_list.len()));
        if let Some(root) = state.vault_root.as_ref() {
            ui.label(
                egui::RichText::new(format!("Vault：{}", root.display()))
                    .color(tokens.colors.text_secondary),
            );
        }
        ui.add_space(8.0);
        ui.separator();
        ui.label("快捷键");
        for line in [
            "Ctrl/Cmd+N  新建笔记",
            "Ctrl/Cmd+P  命令面板",
            "Ctrl/Cmd+S  保存",
            "Ctrl/Cmd+Shift+T  切换主题",
        ] {
            ui.label(egui::RichText::new(line).color(tokens.colors.text_secondary));
        }
        ui.add_space(8.0);
        ui.separator();
        ui.label(
            egui::RichText::new("剪藏桥：计划 M6；AI 排版建议：计划 M7")
                .color(tokens.colors.text_tertiary),
        );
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
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, &tokens, "关闭", widgets::ButtonVariant::Ghost).clicked() {
                close = true;
            }
        });
    });
    if toggle {
        state.toggle_theme(ctx);
    }
    if open_trash {
        if let Err(e) = backend.open_trash_dir() {
            state.error_message = Some(format!("打开垃圾箱目录失败：{e}"));
        }
    }
    if close {
        state.settings_open = false;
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
    widgets::modal(ctx, &tokens, "karst_rename_note", "重命名标题", |ui| {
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
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if widgets::button(ui, &tokens, "取消", widgets::ButtonVariant::Ghost).clicked() {
                cancel = true;
            }
            if widgets::button(ui, &tokens, "保存标题", widgets::ButtonVariant::Primary).clicked()
            {
                save = true;
            }
        });
    });
    if cancel {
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
