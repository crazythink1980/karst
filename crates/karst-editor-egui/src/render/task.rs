//! 任务列表 checkbox 的几何与绘制。

use egui::{Color32, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

/// checkbox 边长（逻辑像素）。
pub(crate) const TASK_CHECKBOX_SIZE: f32 = 14.0;
/// 点击热区边长（逻辑像素）。
pub(crate) const TASK_CHECKBOX_HIT_SIZE: f32 = 20.0;

/// 列表项 checkbox 的绘制矩形（相对块左上 `block_pos`）。
pub(crate) fn task_checkbox_rect(block_pos: Pos2, indent: u8, line_height: f32) -> Rect {
    let x = block_pos.x + f32::from(indent) * 16.0 + 2.0;
    let y = block_pos.y + ((line_height - TASK_CHECKBOX_SIZE) * 0.5).max(0.0);
    Rect::from_min_size(pos2(x, y), vec2(TASK_CHECKBOX_SIZE, TASK_CHECKBOX_SIZE))
}

/// 列表项 checkbox 的点击热区（20×20，围绕绘制矩形居中）。
pub(crate) fn task_checkbox_hit_rect(block_pos: Pos2, indent: u8, line_height: f32) -> Rect {
    let rect = task_checkbox_rect(block_pos, indent, line_height);
    let grow = (TASK_CHECKBOX_HIT_SIZE - TASK_CHECKBOX_SIZE) * 0.5;
    rect.expand(grow)
}

/// 手绘 checkbox：未勾选为 `bg_content` + `border` 描边；勾选为 `accent` 填充 + 白勾。
pub(crate) fn paint_task_checkbox(
    painter: &Painter,
    rect: Rect,
    checked: bool,
    accent: Color32,
    border: Color32,
    bg: Color32,
) {
    let radius = 3.0;
    if checked {
        painter.rect_filled(rect, radius, accent);
        let stroke = Stroke::new(1.5, Color32::WHITE);
        let p1 = pos2(rect.left() + 3.2, rect.center().y);
        let p2 = pos2(rect.left() + 6.0, rect.bottom() - 3.6);
        let p3 = pos2(rect.right() - 3.0, rect.top() + 3.6);
        painter.line_segment([p1, p2], stroke);
        painter.line_segment([p2, p3], stroke);
    } else {
        painter.rect_filled(rect, radius, bg);
        painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
    }
}
