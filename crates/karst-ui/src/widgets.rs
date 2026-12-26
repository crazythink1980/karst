//! M2.5 核心组件原语（Button / Card / Sidebar / TextEdit / Toast / ConflictBar / EmptyState / Loading / Modal）。
//!
//! 组件只接收 [`DesignTokens`] 与业务数据，不直接读全局样式；所有颜色/间距/圆角来自 token。

use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Button, Color32, Context, CornerRadius, FontFamily, FontId, Frame, Id, Layout,
    Margin, Order, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};

use crate::design::DesignTokens;
use crate::icons::{Icon, paint_icon};
use crate::state::{ConflictState, Toast, ToastLevel};

/// 按钮变体。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonVariant {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// 按钮的常态 / hover / active 颜色与描边（全部来自 token）。
fn button_palette(
    tokens: &DesignTokens,
    variant: ButtonVariant,
) -> (Color32, Color32, Color32, Stroke, Stroke, Stroke, Color32) {
    let c = &tokens.colors;
    match variant {
        ButtonVariant::Primary => (
            c.accent,
            c.accent.lerp_to_gamma(Color32::WHITE, 0.14),
            c.accent.lerp_to_gamma(Color32::BLACK, 0.12),
            Stroke::NONE,
            Stroke::NONE,
            Stroke::NONE,
            Color32::WHITE,
        ),
        ButtonVariant::Secondary => (
            Color32::TRANSPARENT,
            c.bg_hover,
            c.bg_selected,
            Stroke::new(1.0, c.border),
            Stroke::new(1.0, c.accent),
            Stroke::new(1.0, c.accent),
            c.text_primary,
        ),
        ButtonVariant::Ghost => (
            Color32::TRANSPARENT,
            c.bg_hover,
            c.bg_selected,
            Stroke::NONE,
            Stroke::NONE,
            Stroke::NONE,
            c.text_primary,
        ),
        ButtonVariant::Danger => (
            c.danger,
            c.danger.lerp_to_gamma(Color32::WHITE, 0.14),
            c.danger.lerp_to_gamma(Color32::BLACK, 0.12),
            Stroke::NONE,
            Stroke::NONE,
            Stroke::NONE,
            Color32::WHITE,
        ),
    }
}

fn add_button(
    ui: &mut Ui,
    tokens: &DesignTokens,
    label: &str,
    variant: ButtonVariant,
    min_size: Option<egui::Vec2>,
) -> egui::Response {
    let (normal, hover, active, stroke_normal, stroke_hover, stroke_active, text) =
        button_palette(tokens, variant);
    let mut text_widget = RichText::new(label).color(text);
    if variant == ButtonVariant::Primary {
        text_widget = text_widget.family(FontFamily::Name(crate::STRONG_FONT_FAMILY.into()));
    }
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.weak_bg_fill = normal;
        widgets.hovered.weak_bg_fill = hover;
        widgets.active.weak_bg_fill = active;
        widgets.inactive.bg_stroke = stroke_normal;
        widgets.hovered.bg_stroke = stroke_hover;
        widgets.active.bg_stroke = stroke_active;
        let mut button = Button::new(text_widget)
            .corner_radius(tokens.radius.sm)
            .sense(Sense::click());
        if let Some(min_size) = min_size {
            button = button.min_size(min_size);
        }
        ui.add(button)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

/// 按钮：Primary / Secondary / Ghost / Danger（hover/active 使用 token 反馈）。
pub fn button(
    ui: &mut Ui,
    tokens: &DesignTokens,
    label: &str,
    variant: ButtonVariant,
) -> egui::Response {
    add_button(ui, tokens, label, variant, None)
}

/// 固定最小尺寸的按钮（小尺寸工具栏/侧栏操作使用）。
pub fn button_sized(
    ui: &mut Ui,
    tokens: &DesignTokens,
    label: &str,
    variant: ButtonVariant,
    min_size: egui::Vec2,
) -> egui::Response {
    add_button(ui, tokens, label, variant, Some(min_size))
}

/// 卡片容器：实色内容背景 + 细边框 + radius-md。
pub fn card<R>(
    ui: &mut Ui,
    tokens: &DesignTokens,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    Frame::NONE
        .fill(tokens.colors.bg_content)
        .stroke(Stroke::new(1.0, tokens.colors.border))
        .corner_radius(tokens.radius.md)
        .inner_margin(tokens.spacing.md)
        .show(ui, add_contents)
}

/// 侧边栏：Panel::left + 半透明侧栏背景 + 右侧细边框。
pub fn sidebar<R>(
    ui: &mut Ui,
    tokens: &DesignTokens,
    width: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Panel::left("karst_sidebar")
        .resizable(true)
        .show_separator_line(false)
        .default_size(width)
        .size_range(150.0..=400.0)
        .frame(
            Frame::NONE
                .fill(tokens.colors.bg_sidebar)
                .stroke(Stroke::new(1.0, tokens.colors.border_subtle))
                .inner_margin(Margin::symmetric(12, 12)),
        )
        .show(ui, add_contents)
}

/// token 化的单行搜索框：左侧矢量搜索图标、focus 时 accent 边框、固定 34px 高。
pub fn text_edit(
    ui: &mut Ui,
    tokens: &DesignTokens,
    text: &mut String,
    hint: &str,
) -> egui::Response {
    let id = Id::unique("karst_search");
    let frame = Frame::NONE
        .fill(tokens.colors.bg_input)
        .corner_radius(tokens.radius.md)
        .inner_margin(Margin {
            left: 34,
            right: 10,
            top: 7,
            bottom: 7,
        });
    let mut edit_response = None;
    let inner = frame.show(ui, |ui| {
        ui.set_min_height(20.0);
        let response = ui.add(
            egui::TextEdit::singleline(text)
                .id(id)
                .frame(Frame::NONE)
                .hint_text(RichText::new(hint).color(tokens.colors.text_tertiary))
                .desired_width(f32::INFINITY)
                .margin(Margin::ZERO)
                .align(Align2::LEFT_CENTER),
        );
        edit_response = Some(response);
    });
    let rect = inner.response.rect;
    let focused = edit_response
        .as_ref()
        .is_some_and(|response| response.has_focus());
    let border = if focused {
        tokens.colors.accent
    } else {
        tokens.colors.border
    };
    ui.painter().rect_stroke(
        rect,
        tokens.radius.md,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 19.0, rect.center().y), vec2(15.0, 15.0));
    paint_icon(
        ui.painter(),
        icon_rect,
        Icon::Search,
        if focused {
            tokens.colors.accent
        } else {
            tokens.colors.text_tertiary
        },
        tokens.colors.bg_input,
    );
    edit_response.expect("搜索框应已创建")
}

/// 标签 chip：小胶囊按钮；选中态使用 accent 弱背景与 accent 文本。
pub fn chip(ui: &mut Ui, tokens: &DesignTokens, label: &str, selected: bool) -> egui::Response {
    let c = &tokens.colors;
    let text_color = if selected { c.accent } else { c.text_secondary };
    let (normal, hover, active, stroke_normal, stroke_hover, stroke_active) = if selected {
        (
            c.accent_weak,
            c.accent_weak.lerp_to_gamma(c.accent, 0.16),
            c.accent_weak.lerp_to_gamma(c.accent, 0.24),
            Stroke::new(1.0, c.accent),
            Stroke::new(1.0, c.accent),
            Stroke::new(1.0, c.accent),
        )
    } else {
        (
            Color32::TRANSPARENT,
            c.bg_hover,
            c.bg_selected,
            Stroke::new(1.0, c.border),
            Stroke::new(1.0, c.accent),
            Stroke::new(1.0, c.accent),
        )
    };
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.weak_bg_fill = normal;
        widgets.hovered.weak_bg_fill = hover;
        widgets.active.weak_bg_fill = active;
        widgets.inactive.bg_stroke = stroke_normal;
        widgets.hovered.bg_stroke = stroke_hover;
        widgets.active.bg_stroke = stroke_active;
        ui.add(
            Button::new(RichText::new(label).size(12.5).color(text_color))
                .corner_radius(CornerRadius::same(12))
                .min_size(vec2(0.0, 24.0)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

/// 右下角 Toast：3 秒后淡出，返回 true 表示应当清除。
pub fn toast(ui: &mut Ui, tokens: &DesignTokens, toast: &Toast, now: Instant) -> bool {
    let age = now.saturating_duration_since(toast.created_at);
    let life = 3.0 + tokens.motion.fast.as_secs_f32();
    if age.as_secs_f32() >= life {
        return true;
    }
    let alpha = if age.as_secs_f32() <= 3.0 {
        1.0
    } else {
        1.0 - (age.as_secs_f32() - 3.0) / tokens.motion.fast.as_secs_f32()
    };
    let (icon, icon_color) = match toast.level {
        ToastLevel::Info => (Icon::Info, tokens.colors.accent),
        ToastLevel::Warn => (Icon::Warning, tokens.colors.warning),
        ToastLevel::Error => (Icon::Close, tokens.colors.error),
    };
    // 前 3 秒无需逐帧重绘，只在淡出开始/进行中请求下一次绘制。
    if age.as_secs_f32() < 3.0 {
        ui.ctx().request_repaint_after(Duration::from_secs_f32(
            (3.0 - age.as_secs_f32()).max(0.001),
        ));
    } else {
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
    egui::Area::new(Id::unique("karst_toast"))
        .anchor(
            Align2::RIGHT_BOTTOM,
            [-tokens.spacing.lg, -tokens.spacing.lg],
        )
        .order(Order::Foreground)
        .show(ui.ctx(), |ui| {
            ui.set_opacity(alpha);
            Frame::NONE
                .fill(tokens.colors.bg_content)
                .stroke(Stroke::new(1.0, tokens.colors.border))
                .corner_radius(tokens.radius.lg)
                .inner_margin(tokens.spacing.md)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        paint_icon(
                            ui.painter(),
                            rect,
                            icon,
                            icon_color,
                            tokens.colors.bg_content,
                        );
                        ui.label(RichText::new(&toast.message).color(tokens.colors.text_primary));
                    });
                });
        });
    false
}

/// 冲突条：warning 背景 + 细边框 + A/B 两个按钮。
pub fn conflict_bar(
    ui: &mut Ui,
    tokens: &DesignTokens,
    conflict: &ConflictState,
    mut on_action: impl FnMut(ConflictChoice),
) {
    Frame::NONE
        .fill(tokens.colors.warning_bg)
        .stroke(Stroke::new(1.0, tokens.colors.warning))
        .corner_radius(tokens.radius.md)
        .inner_margin(tokens.spacing.md)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                paint_icon(
                    ui.painter(),
                    icon_rect,
                    Icon::Warning,
                    tokens.colors.warning,
                    tokens.colors.warning_bg,
                );
                ui.label(
                    RichText::new(format!("冲突：{}", conflict.reason))
                        .color(tokens.colors.text_primary),
                );
                let reload_label = if conflict.is_deleted {
                    "放弃我的修改并关闭"
                } else {
                    "以磁盘版本重载（丢弃我的修改）"
                };
                let keep_label = if conflict.is_deleted {
                    "保留我的修改并重新创建文件"
                } else {
                    "保留我的修改（覆盖磁盘）"
                };
                if button(ui, tokens, reload_label, ButtonVariant::Secondary).clicked() {
                    on_action(ConflictChoice::ReloadDisk);
                }
                if button(ui, tokens, keep_label, ButtonVariant::Danger).clicked() {
                    on_action(ConflictChoice::KeepLocal);
                }
            });
        });
}

/// 冲突条选择。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictChoice {
    ReloadDisk,
    KeepLocal,
}

/// 弹出菜单统一外观（上下文菜单/顶栏菜单）。
pub fn menu_frame(tokens: &DesignTokens) -> Frame {
    Frame::NONE
        .fill(tokens.colors.bg_surface)
        .stroke(Stroke::new(1.0, tokens.colors.border))
        .corner_radius(tokens.radius.md)
        .inner_margin(Margin::symmetric(6, 6))
}

/// 菜单项：固定 32px 高、hover 圆角背景、token 化文字。
pub fn menu_item(ui: &mut Ui, tokens: &DesignTokens, label: &str) -> egui::Response {
    let width = ui.available_width().max(180.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let fill = if response.is_pointer_button_down_on() {
        tokens.colors.bg_selected
    } else if response.hovered() {
        tokens.colors.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, tokens.radius.sm, fill);
    }
    ui.painter().text(
        pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        tokens.colors.text_primary,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 图标选择按钮（新建笔记本图标选择）：36px 方框，选中 accent 边框/弱背景。
pub fn icon_choice(
    ui: &mut Ui,
    tokens: &DesignTokens,
    icon: crate::icons::Icon,
    selected: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
    let fill = if selected {
        tokens.colors.accent_weak
    } else if response.hovered() {
        tokens.colors.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, tokens.radius.md, fill);
    }
    if selected {
        ui.painter().rect_stroke(
            rect,
            tokens.radius.md,
            Stroke::new(1.0, tokens.colors.accent),
            egui::StrokeKind::Inside,
        );
    }
    let icon_rect = Rect::from_center_size(rect.center(), vec2(18.0, 18.0));
    crate::icons::paint_icon(
        ui.painter(),
        icon_rect,
        icon,
        if selected {
            tokens.colors.accent
        } else {
            tokens.colors.text_secondary
        },
        tokens.colors.bg_content,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 列表行按钮（命令面板/补全候选）：32px 高，hover/active 有 token 化反馈。
pub fn list_item(
    ui: &mut Ui,
    tokens: &DesignTokens,
    label: &str,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width().max(120.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let fill = if response.is_pointer_button_down_on() {
        tokens.colors.bg_selected
    } else if response.hovered() {
        tokens.colors.bg_hover
    } else if selected {
        tokens.colors.accent_weak
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, tokens.radius.sm, fill);
    }
    ui.painter().text(
        pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        if selected {
            tokens.colors.accent
        } else {
            tokens.colors.text_primary
        },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 菜单分组分隔线。
pub fn menu_separator(ui: &mut Ui, tokens: &DesignTokens) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, tokens.colors.border_subtle);
    ui.add_space(4.0);
}

/// 弹出菜单的全屏遮罩。
///
/// 使用 `Order::Middle`：高于主界面（root UI 在 `Order::Background`），低于菜单弹层
/// （`Order::Foreground`）。遮罩拦截指针与滚轮，点击遮罩返回 true（由调用方关闭菜单）。
pub fn menu_backdrop(ctx: &Context, tokens: &DesignTokens) -> bool {
    let mut clicked = false;
    egui::Area::new(Id::unique("karst_menu_backdrop"))
        .order(Order::Middle)
        .fade_in(false)
        .interactable(true)
        .fixed_pos(ctx.content_rect().min)
        .show(ctx, |ui| {
            ui.set_min_size(ctx.content_rect().size());
            let rect = ui.max_rect();
            ui.painter().rect_filled(rect, 0.0, tokens.colors.backdrop);
            let response = ui.allocate_rect(rect, Sense::click());
            if response.clicked() {
                clicked = true;
            }
        });
    clicked
}

/// 设置弹窗左侧分区导航项：34px 高、左侧矢量图标、hover 底色、选中态 accent 弱背景。
pub fn nav_item(
    ui: &mut Ui,
    tokens: &DesignTokens,
    icon: Icon,
    label: &str,
    selected: bool,
) -> egui::Response {
    let width = ui.available_width().max(100.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    let fill = if response.is_pointer_button_down_on() {
        tokens.colors.bg_selected
    } else if response.hovered() {
        tokens.colors.bg_hover
    } else if selected {
        tokens.colors.bg_selected
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, tokens.radius.sm, fill);
    }
    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(15.0, 15.0));
    paint_icon(
        ui.painter(),
        icon_rect,
        icon,
        if selected {
            tokens.colors.accent
        } else {
            tokens.colors.text_secondary
        },
        tokens.colors.bg_sidebar,
    );
    ui.painter().text(
        pos2(rect.left() + 34.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        if selected {
            tokens.colors.text_primary
        } else {
            tokens.colors.text_secondary
        },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 设置区标题（12px secondary/600）。
pub fn section_title(ui: &mut Ui, tokens: &DesignTokens, title: &str) {
    ui.label(
        RichText::new(title)
            .size(12.0)
            .strong()
            .color(tokens.colors.text_primary),
    );
}

/// 设置分区之间的细分隔线。
pub fn section_separator(ui: &mut Ui, tokens: &DesignTokens) {
    ui.add_space(12.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, 0.0, tokens.colors.border_subtle);
    ui.add_space(12.0);
}

/// 模态表单统一列宽：标签列 120px，列间距 16px。
pub const FORM_LABEL_WIDTH: f32 = 120.0;
pub const FORM_LABEL_GAP: f32 = 16.0;
const FORM_ROW_HEIGHT: f32 = 24.0;

fn setting_row_inner<R>(
    ui: &mut Ui,
    tokens: &DesignTokens,
    label: &str,
    top_aligned: bool,
    add_control: impl FnOnce(&mut Ui) -> R,
) -> R {
    let add = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(
            vec2(FORM_LABEL_WIDTH, FORM_ROW_HEIGHT),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(FORM_LABEL_WIDTH);
                ui.label(
                    RichText::new(label)
                        .size(13.0)
                        .color(tokens.colors.text_secondary),
                );
            },
        );
        ui.add_space(FORM_LABEL_GAP);
        add_control(ui)
    };
    let result = if top_aligned {
        ui.horizontal_top(add).inner
    } else {
        ui.horizontal(add).inner
    };
    ui.add_space(4.0);
    result
}

/// 只读值/文本控件：按 TextEdit 的左右内边距缩进，使文本与输入框内文字左对齐。
pub fn form_value<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let indent = ui.spacing().button_padding.x;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(indent);
        add(ui)
    })
    .inner
}

/// 设置行：左侧固定 120px 标签列、右侧控件，默认按行高垂直居中。
pub fn setting_row<R>(
    ui: &mut Ui,
    tokens: &DesignTokens,
    label: &str,
    add_control: impl FnOnce(&mut Ui) -> R,
) -> R {
    setting_row_inner(ui, tokens, label, false, add_control)
}

/// 多行控件（标签 chips 等）使用顶对齐，标签与控件首行对齐。
pub fn setting_row_top<R>(
    ui: &mut Ui,
    tokens: &DesignTokens,
    label: &str,
    add_control: impl FnOnce(&mut Ui) -> R,
) -> R {
    setting_row_inner(ui, tokens, label, true, add_control)
}

/// 快捷键行：左列固定 120px 键帽，右列说明。
pub fn kbd_row(ui: &mut Ui, tokens: &DesignTokens, key: &str, description: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.allocate_ui_with_layout(
            vec2(FORM_LABEL_WIDTH, 24.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_min_width(FORM_LABEL_WIDTH);
                Frame::NONE
                    .fill(tokens.colors.bg_hover)
                    .stroke(Stroke::new(1.0, tokens.colors.border))
                    .corner_radius(4.0)
                    .inner_margin(Margin::symmetric(6, 2))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(key)
                                .monospace()
                                .size(11.0)
                                .color(tokens.colors.text_secondary),
                        );
                    });
            },
        );
        ui.add_space(FORM_LABEL_GAP);
        ui.label(
            RichText::new(description)
                .size(13.0)
                .color(tokens.colors.text_secondary),
        );
    });
    ui.add_space(4.0);
}

/// 空状态：居中图标 + 标题 + 副标题。
pub fn empty_state(ui: &mut Ui, tokens: &DesignTokens, icon: Icon, title: &str, subtitle: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(tokens.spacing.xl);
        let (icon_rect, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
        paint_icon(
            ui.painter(),
            icon_rect,
            icon,
            tokens.colors.text_secondary,
            tokens.colors.bg_sidebar,
        );
        ui.add_space(tokens.spacing.sm);
        ui.label(
            RichText::new(title)
                .size(tokens.typography.body_size + 2.0)
                .family(FontFamily::Name(crate::STRONG_FONT_FAMILY.into()))
                .color(tokens.colors.text_primary),
        );
        if !subtitle.is_empty() {
            ui.label(RichText::new(subtitle).color(tokens.colors.text_tertiary));
        }
    });
}

/// 三点脉冲 loading（`time` 为秒）。
pub fn loading_three_dots(ui: &mut Ui, tokens: &DesignTokens, time: f32) {
    ui.horizontal(|ui| {
        for i in 0..3 {
            let phase = time * 2.4 + i as f32 * 0.5;
            let alpha = 0.35 + 0.65 * ((phase.sin() + 1.0) * 0.5);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(
                rect.center(),
                3.0,
                tokens.colors.accent.gamma_multiply(alpha),
            );
        }
    });
    ui.ctx().request_repaint_after(Duration::from_millis(33));
}

/// 模态弹窗关闭请求（X / 遮罩 / Esc）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModalDialogResponse {
    pub close_requested: bool,
}

/// 统一模态框：`egui::Modal` 全屏遮罩 + header/body/footer 三段结构。
///
/// - `dismissible=true`：header 右上角显示 28px X，点击遮罩或 Esc 关闭；
/// - `dismissible=false`：确认类弹窗不提供 X，遮罩/Esc 不关闭，必须明确点击 footer 按钮；
/// - body 固定最大高度内滚动，footer 固定且按钮右对齐；
/// - 宽度由调用方按规范传入（属性 480 / 删除 420 / 帮助 560 / 命令面板 560）。
#[allow(clippy::too_many_arguments)]
pub fn modal_dialog(
    ctx: &Context,
    tokens: &DesignTokens,
    id: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    width: f32,
    dismissible: bool,
    body: impl FnOnce(&mut Ui),
    footer: impl FnOnce(&mut Ui),
) -> ModalDialogResponse {
    modal_dialog_impl(
        ctx,
        tokens,
        id,
        title,
        width,
        None,
        dismissible,
        body,
        footer,
    )
}

/// 固定宽高的模态框：用于设置窗口等需要“左导航 + 右滚动区”的固定布局。
///
/// body 获得完整 `height - header(48) - footer(56)` 高度且不套外层滚动；
/// 调用方自行决定内部哪个区域滚动。
#[allow(clippy::too_many_arguments)]
pub fn modal_dialog_fixed(
    ctx: &Context,
    tokens: &DesignTokens,
    id: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    width: f32,
    height: f32,
    dismissible: bool,
    body: impl FnOnce(&mut Ui),
    footer: impl FnOnce(&mut Ui),
) -> ModalDialogResponse {
    modal_dialog_impl(
        ctx,
        tokens,
        id,
        title,
        width,
        Some(height),
        dismissible,
        body,
        footer,
    )
}

#[allow(clippy::too_many_arguments)]
fn modal_dialog_impl(
    ctx: &Context,
    tokens: &DesignTokens,
    id: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    width: f32,
    fixed_height: Option<f32>,
    dismissible: bool,
    body: impl FnOnce(&mut Ui),
    footer: impl FnOnce(&mut Ui),
) -> ModalDialogResponse {
    let mut close_button_clicked = false;
    let screen_height = ctx.content_rect().height();
    let max_total = (screen_height * 0.75).min(640.0);
    let body_max = (max_total - 48.0 - 56.0 - 40.0).max(80.0);
    let modal_id = Id::unique(id);
    let drag_id = modal_id.with("title_drag_offset");
    let drag_offset = ctx.data(|data| data.get_temp::<egui::Vec2>(drag_id).unwrap_or_default());
    let modal = egui::Modal::new(modal_id)
        .area(egui::Modal::default_area(modal_id).anchor(egui::Align2::CENTER_CENTER, drag_offset))
        .backdrop_color(tokens.colors.backdrop)
        .frame(
            Frame::NONE
                .fill(tokens.colors.bg_content)
                .stroke(Stroke::new(1.0, tokens.colors.border))
                .corner_radius(tokens.radius.lg),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.set_max_width(width);
            if let Some(height) = fixed_height {
                ui.set_min_height(height);
                ui.set_max_height(height);
            }

            // Header：左侧标题、右侧 28px 关闭按钮；标题栏区域可拖动整个弹窗。
            let (header_rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
            let drag_rect = Rect::from_min_max(
                header_rect.min,
                pos2(
                    header_rect.right() - if dismissible { 48.0 } else { 0.0 },
                    header_rect.bottom(),
                ),
            );
            let header_drag = ui
                .interact(drag_rect, modal_id.with("title_drag"), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::Grab);
            if header_drag.dragged() {
                let delta = header_drag.drag_delta();
                if delta != egui::Vec2::ZERO {
                    ui.ctx().data_mut(|data| {
                        *data.get_temp_mut_or_default::<egui::Vec2>(drag_id) += delta;
                    });
                }
            }
            ui.painter().text(
                pos2(header_rect.left() + 20.0, header_rect.center().y),
                Align2::LEFT_CENTER,
                title,
                FontId::new(
                    17.0,
                    egui::FontFamily::Name(crate::STRONG_FONT_FAMILY.into()),
                ),
                tokens.colors.text_primary,
            );
            if dismissible {
                let close_rect = Rect::from_center_size(
                    pos2(header_rect.right() - 20.0 - 14.0, header_rect.center().y),
                    vec2(28.0, 28.0),
                );
                let clicked = ui
                    .scope_builder(
                        egui::UiBuilder::new().max_rect(close_rect).layout(
                            egui::Layout::centered_and_justified(egui::Direction::TopDown),
                        ),
                        |ui| {
                            crate::icons::icon_button_sized(
                                ui,
                                tokens,
                                Icon::Close,
                                "关闭",
                                tokens.colors.bg_content,
                                28.0,
                            )
                            .clicked()
                        },
                    )
                    .inner;
                close_button_clicked = clicked;
            }
            ui.painter().line_segment(
                [header_rect.left_bottom(), header_rect.right_bottom()],
                Stroke::new(1.0, tokens.colors.border_subtle),
            );

            if let Some(height) = fixed_height {
                // 固定窗口：body 获得确定高度，内部自行布局（通常为左导航 + 右滚动）。
                Frame::NONE.inner_margin(Margin::ZERO).show(ui, |ui| {
                    let body_height = (height - 48.0 - 56.0).max(1.0);
                    ui.set_min_height(body_height);
                    ui.set_max_height(body_height);
                    body(ui);
                });
            } else {
                // Body：固定 20px 内边距，内容超出时内部滚动。
                Frame::NONE
                    .inner_margin(Margin::symmetric(20, 20))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(body_max)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                body(ui);
                            });
                    });
            }

            // Footer：固定 56px 高，按钮右对齐（Secondary / Primary / Danger）。
            let footer_resp = Frame::NONE
                .inner_margin(Margin {
                    left: 20,
                    right: 20,
                    top: 0,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    ui.allocate_ui_with_layout(
                        vec2(ui.available_width(), 56.0),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            footer(ui);
                        },
                    );
                });
            let footer_rect = footer_resp.response.rect;
            ui.painter().line_segment(
                [footer_rect.left_top(), footer_rect.right_top()],
                Stroke::new(1.0, tokens.colors.border_subtle),
            );
        });

    // 遮罩只拦截背景交互，不负责关闭弹窗；关闭只来自 X、footer 按钮或 Esc。
    let escape = dismissible
        && modal.is_top_modal
        && !modal.any_popup_open
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let close_requested = close_button_clicked || escape;
    // 新模态 Area 需要下一帧才能进入 egui 图层顺序并绘制；这次重绘由 UiState
    // 在“无模态 → 有模态”的切换帧统一请求，避免模态打开期间每帧空转。
    ModalDialogResponse { close_requested }
}

#[cfg(test)]
#[path = "widgets_tests.rs"]
mod tests;

/// 标签 chips 编辑器（M5.5a）：chips 删除、输入框添加、Enter/逗号提交、空输入 Backspace 删除、
/// 从已有标签中自动补全。返回标签列表是否有变更。
pub fn tag_chips_editor(
    ui: &mut Ui,
    tokens: &DesignTokens,
    tags: &mut Vec<String>,
    input: &mut String,
    all_tags: &[String],
) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        let mut remove: Option<usize> = None;
        for (index, tag) in tags.iter().enumerate() {
            if chip(ui, tokens, &format!("#{tag} ×"), true).clicked() {
                remove = Some(index);
            }
        }
        if let Some(index) = remove {
            tags.remove(index);
            changed = true;
        }
    });
    let resp = ui.add(
        egui::TextEdit::singleline(input)
            .id(Id::unique("karst_tag_input"))
            .hint_text("输入标签，回车添加")
            .desired_width(f32::INFINITY),
    );
    if resp.has_focus()
        && input.is_empty()
        && ui.input(|i| i.key_pressed(egui::Key::Backspace))
        && tags.pop().is_some()
    {
        changed = true;
    }
    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    if enter || input.contains(',') || input.contains('，') {
        let raw = std::mem::take(input);
        for candidate in normalize_tag_text(&raw) {
            if !tags.iter().any(|existing| existing == &candidate) {
                tags.push(candidate);
                changed = true;
            }
        }
        if enter {
            resp.request_focus();
        }
    }
    let query = input.trim().trim_start_matches('#').to_lowercase();
    let suggestions: Vec<String> = all_tags
        .iter()
        .filter(|tag| {
            !tags.iter().any(|existing| existing == *tag)
                && (query.is_empty() || tag.to_lowercase().contains(&query))
        })
        .take(8)
        .cloned()
        .collect();
    if !suggestions.is_empty() {
        ui.horizontal_wrapped(|ui| {
            for tag in &suggestions {
                if chip(ui, tokens, &format!("#{tag}"), false).clicked()
                    && !tags.iter().any(|existing| existing == tag)
                {
                    tags.push(tag.clone());
                    input.clear();
                    changed = true;
                }
            }
        });
    }
    changed
}

fn normalize_tag_text(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in input.split([',', '，', '\n']) {
        let tag = raw.trim().trim_start_matches('#').trim();
        if tag.is_empty() || out.iter().any(|existing| existing == tag) {
            continue;
        }
        out.push(tag.to_owned());
    }
    out
}
