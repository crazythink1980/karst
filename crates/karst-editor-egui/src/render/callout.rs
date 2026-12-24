//! Callout 颜色映射与背景/边框/图标绘制。

use egui::{Color32, Painter, Pos2, Rect, pos2, vec2};
use karst_core::CalloutKind;

/// Callout 类型对应的强调色与浅背景色。
#[derive(Clone, Copy)]
pub(crate) struct CalloutPalette {
    pub accent: Color32,
    pub accent_weak: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub error: Color32,
    pub error_weak: Color32,
}

/// Callout 的强调色与背景色。
#[derive(Clone, Copy)]
pub(crate) struct CalloutStyle {
    pub accent: Color32,
    pub background: Color32,
}

/// 按类型映射强调色与浅背景色。
pub(crate) fn callout_colors(kind: CalloutKind, palette: CalloutPalette) -> CalloutStyle {
    let (accent, background) = match kind {
        CalloutKind::Note | CalloutKind::Tip => (palette.accent, palette.accent_weak),
        CalloutKind::Important | CalloutKind::Warning => (palette.warning, palette.warning_bg),
        CalloutKind::Caution => (palette.error, palette.error_weak),
    };
    CalloutStyle { accent, background }
}

fn icon_glyph(kind: CalloutKind) -> &'static str {
    match kind {
        CalloutKind::Note => "i",
        CalloutKind::Tip => "?",
        CalloutKind::Important => "!",
        CalloutKind::Warning => "!",
        CalloutKind::Caution => "x",
    }
}

/// 绘制 Callout 背景、左侧 3px 类型色条与图标（`pos` 为块左上，`width` 为块总宽）。
pub(crate) fn paint_callout_chrome(
    painter: &Painter,
    pos: Pos2,
    width: f32,
    height: f32,
    kind: CalloutKind,
    style: CalloutStyle,
    line_height: f32,
) {
    let height = height.max(line_height);
    let rect = Rect::from_min_size(pos, vec2(width.max(1.0), height));
    painter.rect_filled(rect, 4.0, style.background);
    let bar = Rect::from_min_size(pos, vec2(3.0, height));
    painter.rect_filled(bar, 1.0, style.accent);
    // 类型徽标：实心圆 + 白色字形，比原来的小字符图标更清晰。
    let icon_pos = pos2(pos.x + 14.0, pos.y + line_height * 0.5);
    painter.circle_filled(icon_pos, 8.0, style.accent);
    painter.text(
        icon_pos,
        egui::Align2::CENTER_CENTER,
        icon_glyph(kind),
        egui::FontId::new(
            12.0,
            egui::FontFamily::Name(crate::STRONG_FONT_FAMILY.into()),
        ),
        Color32::WHITE,
    );
}
