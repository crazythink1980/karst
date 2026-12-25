//! M2.5 核心组件原语（Button / Card / Sidebar / TextEdit / Toast / ConflictBar / EmptyState / Loading / Modal）。
//!
//! 组件只接收 [`DesignTokens`] 与业务数据，不直接读全局样式；所有颜色/间距/圆角来自 token。

use std::time::Instant;

use egui::{
    Align2, Button, Color32, Context, CornerRadius, FontFamily, Frame, Id, Margin, Order, Rect,
    RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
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

/// 按钮：Primary / Secondary / Ghost / Danger。
pub fn button(
    ui: &mut Ui,
    tokens: &DesignTokens,
    label: &str,
    variant: ButtonVariant,
) -> egui::Response {
    let c = &tokens.colors;
    let (bg, text, stroke) = match variant {
        ButtonVariant::Primary => (c.accent, Color32::WHITE, Stroke::NONE),
        ButtonVariant::Secondary => (
            Color32::TRANSPARENT,
            c.text_primary,
            Stroke::new(1.0, c.border),
        ),
        ButtonVariant::Ghost => (Color32::TRANSPARENT, c.text_primary, Stroke::NONE),
        ButtonVariant::Danger => (c.error, Color32::WHITE, Stroke::NONE),
    };
    let mut text_widget = RichText::new(label).color(text);
    if variant == ButtonVariant::Primary {
        text_widget = text_widget.family(FontFamily::Name(crate::STRONG_FONT_FAMILY.into()));
    }
    let button = Button::new(text_widget)
        .fill(bg)
        .stroke(stroke)
        .corner_radius(tokens.radius.sm);
    ui.add(button)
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
    let text_color = if selected {
        tokens.colors.accent
    } else {
        tokens.colors.text_secondary
    };
    let fill = if selected {
        tokens.colors.accent_weak
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if selected {
        Stroke::new(1.0, tokens.colors.accent)
    } else {
        Stroke::new(1.0, tokens.colors.border)
    };
    ui.add(
        Button::new(RichText::new(label).size(12.5).color(text_color))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(12))
            .min_size(vec2(0.0, 24.0)),
    )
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
    ui.ctx().request_repaint();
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
        .fill(tokens.colors.bg_content)
        .stroke(Stroke::new(1.0, tokens.colors.border))
        .corner_radius(tokens.radius.md)
        .inner_margin(tokens.spacing.xs)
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
    ui.ctx().request_repaint();
}

/// 基础 Modal：居中 `egui::Window`，内容由调用方提供。
pub fn modal(
    ctx: &Context,
    tokens: &DesignTokens,
    id: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    content: impl FnOnce(&mut Ui),
) -> Option<egui::InnerResponse<Option<()>>> {
    egui::Window::new(title)
        .id(Id::unique(id))
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(
            Frame::NONE
                .fill(tokens.colors.bg_content)
                .stroke(Stroke::new(1.0, tokens.colors.border))
                .corner_radius(tokens.radius.lg)
                .inner_margin(tokens.spacing.lg),
        )
        .show(ctx, |ui| {
            ui.set_min_width(320.0);
            content(ui);
        })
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
