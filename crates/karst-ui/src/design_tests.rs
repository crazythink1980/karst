use super::*;

#[test]
fn theme_tokens_have_expected_neutrals() {
    let light = Theme::Light.tokens();
    let dark = Theme::Dark.tokens();
    assert_eq!(light.colors.neutral[0], Color32::from_rgb(0xFF, 0xFF, 0xFF));
    assert_eq!(dark.colors.neutral[0], Color32::from_rgb(0x11, 0x11, 0x10));
    assert_eq!(
        light.spacing, dark.spacing,
        "两套主题间距必须一致（零布局偏移）"
    );
    assert_eq!(light.radius, dark.radius);
    assert_eq!(light.typography, dark.typography);
    assert_eq!(light.motion, dark.motion);
    assert_eq!(
        light.typography.heading_scale,
        [1.9, 1.4, 1.17, 1.07, 1.0, 1.0]
    );
}

#[test]
fn theme_apply_and_switch_do_not_panic_or_change_spacing() {
    let ctx = egui::Context::default();
    let light = Theme::Light.tokens();
    let dark = Theme::Dark.tokens();
    Theme::Light.apply(&ctx);
    let light_style = ctx.global_style();
    let light_text = light_style.visuals.text_color();
    Theme::Dark.apply(&ctx);
    let dark_style = ctx.global_style();
    let dark_text = dark_style.visuals.text_color();
    assert_ne!(light_text, dark_text, "亮/暗主题文字颜色应不同");
    Theme::Light.apply(&ctx);
    assert_eq!(light.spacing, dark.spacing);
    assert_eq!(
        light_style.spacing.item_spacing, dark_style.spacing.item_spacing,
        "主题切换不得改变间距"
    );
    assert_eq!(
        light_style.spacing.button_padding,
        dark_style.spacing.button_padding
    );
    assert_eq!(
        light_style.spacing.window_margin,
        dark_style.spacing.window_margin
    );
}

#[test]
fn theme_storage_roundtrip() {
    for theme in [Theme::Light, Theme::Dark] {
        assert_eq!(Theme::from_storage(theme.as_str()), theme);
    }
    assert_eq!(Theme::Light.toggled(), Theme::Dark);
    assert_eq!(Theme::Dark.toggled(), Theme::Light);
}

#[test]
fn light_and_dark_use_same_text_options() {
    let light = visuals_from_tokens(&Theme::Light.tokens(), false);
    let dark = visuals_from_tokens(&Theme::Dark.tokens(), true);
    assert_eq!(light.text_options, dark.text_options);
}
