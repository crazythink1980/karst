//! 自绘矢量图标（M2.5.1）。
//!
//! 不依赖系统 emoji/Unicode 字体，避免 Linux 上出现竖条或 tofu；
//! 所有图标由 `egui::Painter` 用线段/圆/折线绘制，尺寸随按钮矩形缩放。

use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, vec2};

use crate::design::DesignTokens;

/// 图标种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Search,
    Sun,
    Moon,
    Note,
    Close,
    Warning,
    Info,
    Check,
    More,
    Settings,
    Plus,
    Folder,
    FolderOpen,
    Book,
    Briefcase,
    Star,
    Tag,
    Heart,
    Trash,
    ChevronRight,
    ChevronDown,
    ChevronUp,
    Replace,
    ReplaceAll,
}

/// 新建笔记本可选的图标（存储名, 中文名）。
pub const NOTEBOOK_ICON_CHOICES: &[(&str, &str)] = &[
    ("folder", "文件夹"),
    ("book", "书本"),
    ("briefcase", "公文包"),
    ("star", "星标"),
    ("tag", "标签"),
    ("heart", "爱心"),
];

/// 把笔记本元数据里的图标名映射为矢量图标（未知值回退文件夹）。
pub fn notebook_icon(name: &str) -> Icon {
    match name {
        "book" => Icon::Book,
        "briefcase" => Icon::Briefcase,
        "star" => Icon::Star,
        "tag" => Icon::Tag,
        "heart" => Icon::Heart,
        _ => Icon::Folder,
    }
}

/// 在 `rect` 内绘制图标（`color` 为线条/填充色，`bg` 用于月牙的镂空）。
pub fn paint_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32, bg: Color32) {
    let s = rect.width().min(rect.height());
    let c = rect.center();
    let p = |x: f32, y: f32| Pos2::new(rect.left() + x * s, rect.top() + y * s);
    let stroke = Stroke::new((s * 0.085).clamp(1.2, 2.0), color);
    match icon {
        Icon::Search => {
            let center = p(0.42, 0.42);
            painter.circle_stroke(center, s * 0.24, stroke);
            painter.line_segment([p(0.60, 0.60), p(0.84, 0.84)], stroke);
        }
        Icon::Sun => {
            painter.circle_stroke(c, s * 0.20, stroke);
            for i in 0..8 {
                let angle = std::f32::consts::TAU * i as f32 / 8.0;
                let (sin, cos) = angle.sin_cos();
                let inner = Pos2::new(c.x + cos * s * 0.30, c.y + sin * s * 0.30);
                let outer = Pos2::new(c.x + cos * s * 0.40, c.y + sin * s * 0.40);
                painter.line_segment([inner, outer], stroke);
            }
        }
        Icon::Moon => {
            // 实心圆 + 背景色偏移圆：在均匀顶栏背景上形成月牙。
            painter.circle_filled(c, s * 0.34, color);
            painter.circle_filled(Pos2::new(c.x + s * 0.16, c.y - s * 0.12), s * 0.30, bg);
        }
        Icon::Note => {
            let r = Rect::from_min_max(p(0.22, 0.14), p(0.78, 0.86));
            painter.rect_stroke(r, s * 0.08, stroke, egui::StrokeKind::Inside);
            painter.line_segment([p(0.34, 0.38), p(0.66, 0.38)], stroke);
            painter.line_segment([p(0.34, 0.54), p(0.66, 0.54)], stroke);
            painter.line_segment([p(0.34, 0.70), p(0.56, 0.70)], stroke);
        }
        Icon::Close => {
            painter.line_segment([p(0.25, 0.25), p(0.75, 0.75)], stroke);
            painter.line_segment([p(0.75, 0.25), p(0.25, 0.75)], stroke);
        }
        Icon::Warning => {
            let points = vec![p(0.50, 0.14), p(0.86, 0.82), p(0.14, 0.82)];
            painter.add(Shape::closed_line(points, stroke));
            painter.line_segment([p(0.50, 0.36), p(0.50, 0.58)], stroke);
            painter.circle_filled(p(0.50, 0.70), (s * 0.045).max(1.0), color);
        }
        Icon::Info => {
            painter.circle_stroke(c, s * 0.36, stroke);
            painter.line_segment([p(0.50, 0.44), p(0.50, 0.68)], stroke);
            painter.circle_filled(p(0.50, 0.30), (s * 0.045).max(1.0), color);
        }
        Icon::Check => {
            let points = vec![p(0.22, 0.52), p(0.42, 0.72), p(0.78, 0.30)];
            painter.add(Shape::line(points, stroke));
        }
        Icon::More => {
            for x in [0.28, 0.50, 0.72] {
                painter.circle_filled(p(x, 0.50), (s * 0.065).max(1.4), color);
            }
        }
        Icon::Settings => {
            painter.circle_stroke(c, s * 0.19, stroke);
            painter.circle_filled(c, (s * 0.055).max(1.2), color);
            for i in 0..8 {
                let angle = std::f32::consts::TAU * i as f32 / 8.0;
                let (sin, cos) = angle.sin_cos();
                let inner = Pos2::new(c.x + cos * s * 0.28, c.y + sin * s * 0.28);
                let outer = Pos2::new(c.x + cos * s * 0.42, c.y + sin * s * 0.42);
                painter.line_segment([inner, outer], stroke);
            }
        }
        Icon::Plus => {
            painter.line_segment([p(0.50, 0.22), p(0.50, 0.78)], stroke);
            painter.line_segment([p(0.22, 0.50), p(0.78, 0.50)], stroke);
        }
        Icon::Folder | Icon::FolderOpen => {
            // 文件夹轮廓：顶部小标签 + 主体。
            let body = Rect::from_min_max(p(0.12, 0.30), p(0.88, 0.80));
            painter.rect_stroke(body, s * 0.06, stroke, egui::StrokeKind::Inside);
            painter.rect_stroke(
                Rect::from_min_max(p(0.12, 0.20), p(0.48, 0.36)),
                s * 0.04,
                stroke,
                egui::StrokeKind::Inside,
            );
            if matches!(icon, Icon::FolderOpen) {
                painter.line_segment([p(0.16, 0.40), p(0.84, 0.40)], stroke);
            }
        }
        Icon::Book => {
            let left = Rect::from_min_max(p(0.16, 0.20), p(0.50, 0.82));
            let right = Rect::from_min_max(p(0.50, 0.20), p(0.84, 0.82));
            painter.rect_stroke(left, s * 0.04, stroke, egui::StrokeKind::Inside);
            painter.rect_stroke(right, s * 0.04, stroke, egui::StrokeKind::Inside);
            painter.line_segment([p(0.50, 0.22), p(0.50, 0.80)], stroke);
        }
        Icon::Briefcase => {
            let body = Rect::from_min_max(p(0.14, 0.32), p(0.86, 0.82));
            painter.rect_stroke(body, s * 0.07, stroke, egui::StrokeKind::Inside);
            painter.rect_stroke(
                Rect::from_min_max(p(0.36, 0.18), p(0.64, 0.34)),
                s * 0.05,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(0.16, 0.52), p(0.84, 0.52)], stroke);
        }
        Icon::Star => {
            let mut points = Vec::with_capacity(10);
            for i in 0..10 {
                let angle = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * i as f32 / 10.0;
                let radius = if i % 2 == 0 { 0.36 } else { 0.16 };
                points.push(Pos2::new(
                    c.x + angle.cos() * s * radius,
                    c.y + angle.sin() * s * radius,
                ));
            }
            painter.add(Shape::closed_line(points, stroke));
        }
        Icon::Tag => {
            let points = vec![
                p(0.16, 0.44),
                p(0.44, 0.16),
                p(0.84, 0.16),
                p(0.84, 0.56),
                p(0.56, 0.84),
            ];
            painter.add(Shape::closed_line(points, stroke));
            painter.circle_filled(p(0.68, 0.32), (s * 0.045).max(1.2), color);
        }
        Icon::Heart => {
            let points = vec![
                p(0.50, 0.82),
                p(0.16, 0.48),
                p(0.16, 0.30),
                p(0.30, 0.18),
                p(0.50, 0.32),
                p(0.70, 0.18),
                p(0.84, 0.30),
                p(0.84, 0.48),
            ];
            painter.add(Shape::closed_line(points, stroke));
        }
        Icon::Trash => {
            painter.line_segment([p(0.24, 0.28), p(0.76, 0.28)], stroke);
            painter.line_segment([p(0.42, 0.18), p(0.58, 0.18)], stroke);
            painter.rect_stroke(
                Rect::from_min_max(p(0.28, 0.30), p(0.72, 0.84)),
                s * 0.04,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(0.42, 0.42), p(0.42, 0.72)], stroke);
            painter.line_segment([p(0.58, 0.42), p(0.58, 0.72)], stroke);
        }
        Icon::ChevronRight => {
            painter.add(Shape::line(
                vec![p(0.36, 0.24), p(0.66, 0.50), p(0.36, 0.76)],
                stroke,
            ));
        }
        Icon::ChevronDown => {
            painter.add(Shape::line(
                vec![p(0.24, 0.36), p(0.50, 0.66), p(0.76, 0.36)],
                stroke,
            ));
        }
        Icon::ChevronUp => {
            painter.add(Shape::line(
                vec![p(0.24, 0.64), p(0.50, 0.34), p(0.76, 0.64)],
                stroke,
            ));
        }
        Icon::Replace => {
            painter.line_segment([p(0.20, 0.50), p(0.80, 0.50)], stroke);
            painter.add(Shape::line(
                vec![p(0.60, 0.30), p(0.80, 0.50), p(0.60, 0.70)],
                stroke,
            ));
        }
        Icon::ReplaceAll => {
            for y in [0.34, 0.66] {
                painter.line_segment([p(0.20, y), p(0.80, y)], stroke);
                painter.add(Shape::line(
                    vec![p(0.60, y - 0.14), p(0.80, y), p(0.60, y + 0.14)],
                    stroke,
                ));
            }
        }
    }
}

/// 图标按钮：32×32，hover/pressed 背景，不显示文本符号。
pub fn icon_button(
    ui: &mut Ui,
    tokens: &DesignTokens,
    icon: Icon,
    tooltip: &str,
    bg: Color32,
) -> Response {
    icon_button_sized(ui, tokens, icon, tooltip, bg, 32.0)
}

/// 指定热区边长的图标按钮（顶栏 32px、弹窗关闭 28px）。
pub fn icon_button_sized(
    ui: &mut Ui,
    tokens: &DesignTokens,
    icon: Icon,
    tooltip: &str,
    bg: Color32,
    size: f32,
) -> Response {
    let size = vec2(size, size);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let fill = if response.is_pointer_button_down_on() {
        tokens.colors.bg_selected
    } else if response.hovered() {
        tokens.colors.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, tokens.radius.md, fill);
    }
    let icon_rect = Rect::from_center_size(rect.center(), vec2(size.x * 0.5, size.y * 0.5));
    let hovered = response.hovered() || response.is_pointer_button_down_on();
    let color = if hovered {
        tokens.colors.text_primary
    } else {
        tokens.colors.text_secondary
    };
    let icon_bg = if response.is_pointer_button_down_on() {
        tokens.colors.bg_selected
    } else if hovered {
        tokens.colors.bg_hover
    } else {
        bg
    };
    paint_icon(ui.painter(), icon_rect, icon, color, icon_bg);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tooltip)
}

#[cfg(test)]
#[path = "icons_tests.rs"]
mod tests;
