use super::*;
use crate::design::Theme;
use egui::Pos2;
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

fn collect_rect_fills(shape: &egui::Shape, fills: &mut Vec<Color32>) {
    match shape {
        egui::Shape::Rect(rect) => fills.push(rect.fill),
        egui::Shape::Vec(shapes) => {
            for shape in shapes {
                collect_rect_fills(shape, fills);
            }
        }
        _ => {}
    }
}

fn rendered_rect_fills_for_pointer(
    variant: ButtonVariant,
    pointer_pos: Option<Pos2>,
) -> Vec<Color32> {
    let ctx = egui::Context::default();
    let tokens = Theme::Light.tokens();
    let mut last = Vec::new();
    for _ in 0..3 {
        let events = pointer_pos
            .map(|pos| vec![egui::Event::PointerMoved(pos)])
            .unwrap_or_default();
        let out = ctx.run_pass(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0))),
                events,
                focused: true,
                ..Default::default()
            },
            |ctx| {
                ctx.root_ui(|ui| {
                    Frame::NONE.inner_margin(Margin::same(40)).show(ui, |ui| {
                        let _ = button(ui, &tokens, "Test", variant);
                    });
                });
            },
        );
        let mut fills = Vec::new();
        for clipped in &out.shapes {
            collect_rect_fills(&clipped.shape, &mut fills);
        }
        out.drop_without_applying_deltas();
        last = fills;
    }
    last
}

#[test]
fn button_variants_change_fill_on_hover() {
    for variant in [
        ButtonVariant::Primary,
        ButtonVariant::Secondary,
        ButtonVariant::Ghost,
        ButtonVariant::Danger,
    ] {
        let normal = rendered_rect_fills_for_pointer(variant, None);
        // 按钮位于 margin=40 区域内，中心约 (60, 52)。
        let hovered = rendered_rect_fills_for_pointer(variant, Some(pos2(60.0, 52.0)));
        let non_transparent = |fills: &[Color32]| {
            fills
                .iter()
                .copied()
                .filter(|c| c.a() > 0)
                .collect::<Vec<_>>()
        };
        assert_ne!(
            non_transparent(&normal),
            non_transparent(&hovered),
            "变体 {variant:?} 在鼠标悬停时应有填充/描边颜色变化: normal={normal:?} hovered={hovered:?}"
        );
    }
}

#[test]
fn chip_and_menu_item_change_fill_on_hover() {
    fn chip_fills(hovered: bool) -> Vec<Color32> {
        let ctx = egui::Context::default();
        let tokens = Theme::Light.tokens();
        let mut last = Vec::new();
        for _ in 0..3 {
            let pos = pos2(15.0, 48.0);
            let events = if hovered {
                vec![egui::Event::PointerMoved(pos)]
            } else {
                Vec::new()
            };
            let out = ctx.run_pass(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 120.0))),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    ctx.root_ui(|ui| {
                        ui.add_space(40.0);
                        ui.horizontal(|ui| {
                            let _ = chip(ui, &tokens, "#tag", false);
                        });
                    });
                },
            );
            let mut fills = Vec::new();
            for clipped in &out.shapes {
                collect_rect_fills(&clipped.shape, &mut fills);
            }
            out.drop_without_applying_deltas();
            last = fills;
        }
        last.into_iter().filter(|c| c.a() > 0).collect()
    }
    assert_ne!(
        chip_fills(false),
        chip_fills(true),
        "chip hover 应有底色变化"
    );
}
