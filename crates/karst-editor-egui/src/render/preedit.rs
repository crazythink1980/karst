//! IME preedit 绘制。

use egui::{Color32, FontId, Painter, Pos2, Rect, Stroke};
use karst_editor::Style;

use crate::measurer::layout_galley;

/// 绘制 IME preedit（在光标位置，带下划线；不进文档）。
pub(crate) fn paint_preedit(
    painter: &Painter,
    ctx: &egui::Context,
    pos: Pos2,
    text: &str,
    style: &Style,
    accent: Color32,
) {
    let font_id = FontId::proportional(style.font_size);
    let galley = layout_galley(ctx, text, font_id, style.line_height, f32::INFINITY, accent);
    let rect = Rect::from_min_size(pos, galley.rect.size());
    painter.galley(pos, galley, accent);
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, accent),
    );
}
