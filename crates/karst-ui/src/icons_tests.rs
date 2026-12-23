use super::*;
use crate::design::Theme;

#[test]
fn all_icons_paint_without_panicking() {
    let ctx = egui::Context::default();
    let tokens = Theme::Light.tokens();
    let out = ctx.run_pass(egui::RawInput::default(), |ctx| {
        ctx.root_ui(|ui| {
            for icon in [
                Icon::Search,
                Icon::Sun,
                Icon::Moon,
                Icon::Note,
                Icon::Close,
                Icon::Warning,
                Icon::Info,
                Icon::Check,
                Icon::More,
            ] {
                let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                paint_icon(
                    ui.painter(),
                    rect,
                    icon,
                    tokens.colors.text_primary,
                    tokens.colors.bg_content,
                );
            }
        });
    });
    out.drop_without_applying_deltas();
}
