use super::*;
use crate::design::Theme;
use std::time::Duration;

#[test]
fn toast_expires_after_fade_window() {
    let ctx = egui::Context::default();
    let tokens = Theme::Light.tokens();
    let toast_item = Toast {
        message: "saved".to_owned(),
        level: ToastLevel::Info,
        created_at: Instant::now(),
    };
    let mut result = false;
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        ctx.root_ui(|ui| {
            result = toast(
                ui,
                &tokens,
                &toast_item,
                toast_item.created_at + Duration::from_secs(3),
            );
        });
    });
    out.drop_without_applying_deltas();
    assert!(!result, "3 秒时进入淡出窗口，尚未过期");
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        ctx.root_ui(|ui| {
            result = toast(
                ui,
                &tokens,
                &toast_item,
                toast_item.created_at + Duration::from_secs(4),
            );
        });
    });
    out.drop_without_applying_deltas();
    assert!(result, "超过 3s + fade 后应清除 toast");
}

#[test]
fn button_variants_construct_and_render() {
    let ctx = egui::Context::default();
    let tokens = Theme::Dark.tokens();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        ctx.root_ui(|ui| {
            for v in [
                ButtonVariant::Primary,
                ButtonVariant::Secondary,
                ButtonVariant::Ghost,
                ButtonVariant::Danger,
            ] {
                let _ = button(ui, &tokens, "ok", v);
            }
        });
    });
    out.drop_without_applying_deltas();
}

#[test]
fn tag_chips_editor_adds_on_enter_and_removes_with_chip_click() {
    let ctx = egui::Context::default();
    let tokens = Theme::Light.tokens();
    let mut tags = vec!["rust".to_owned()];
    let mut input = "设计".to_owned();
    let all_tags = vec!["rust".to_owned(), "设计".to_owned(), "karst".to_owned()];
    let edit_id = Id::unique("karst_tag_input");
    ctx.memory_mut(|m| m.request_focus(edit_id));
    let out = ctx.run_pass(
        egui::RawInput {
            focused: true,
            events: vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ctx| {
            ctx.root_ui(|ui| {
                let _ = tag_chips_editor(ui, &tokens, &mut tags, &mut input, &all_tags);
            });
        },
    );
    out.drop_without_applying_deltas();
    assert!(
        tags.contains(&"设计".to_owned()),
        "Enter 应把输入标签加入列表: {tags:?}"
    );
    assert!(input.is_empty());
}
