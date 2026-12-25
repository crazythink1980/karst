//! M2.5 设计系统：token、主题与 egui Visuals/Spacing 映射。
//!
//! 所有颜色集中在这里定义；业务 UI 不应再硬编码 `Color32::from_rgb`。
//! 亮/暗主题只改颜色，间距、圆角、字体完全一致（零布局偏移）。

use std::time::Duration;

use egui::{
    Color32, CornerRadius, FontFamily, FontId, Stroke, Style, TextStyle, ThemePreference, Vec2,
    Visuals,
};

/// 颜色 token（DESIGN-UI §2）。
#[derive(Clone, Debug, PartialEq)]
pub struct ColorTokens {
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_tertiary: Color32,
    /// 行内标记灰色（Bear 规则）
    pub text_marker: Color32,
    pub bg_content: Color32,
    pub bg_sidebar: Color32,
    pub bg_topbar: Color32,
    /// 表头/浮层等表面层（与画布、侧栏拉开一级）。
    pub bg_surface: Color32,
    /// 输入框表面（搜索框）：亮色比侧栏更亮，暗色比侧栏更亮一级。
    pub bg_input: Color32,
    pub bg_hover: Color32,
    pub bg_selected: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub accent: Color32,
    pub accent_weak: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub error: Color32,
    pub error_weak: Color32,
    /// 危险按钮底色（暗色使用柔和红，避免亮鲑鱼色）。
    pub danger: Color32,
    /// 模态遮罩：暗色 rgba(0,0,0,0.55)，亮色 rgba(0,0,0,0.32)。
    pub backdrop: Color32,
    pub code_bg: Color32,
    pub highlight_bg: Color32,
    /// 13 级中性色阶（0 最亮 → 12 最暗；暗色主题反向）。
    pub neutral: [Color32; 13],
}

/// 间距 token（4px 基础网格）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpacingTokens {
    pub xs: f32,
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
    pub xl: f32,
    pub xxl: f32,
}

/// 圆角 token。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadiusTokens {
    pub sm: f32,
    pub md: f32,
    pub lg: f32,
}

/// 字体 token。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypographyTokens {
    pub body_size: f32,
    pub line_height_body: f32,
    pub heading_scale: [f32; 6],
    pub mono_size: f32,
}

/// 动效 token。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionTokens {
    pub fast: Duration,
    pub normal: Duration,
}

/// 设计 token 集合。
#[derive(Clone, Debug, PartialEq)]
pub struct DesignTokens {
    pub colors: ColorTokens,
    pub spacing: SpacingTokens,
    pub radius: RadiusTokens,
    pub typography: TypographyTokens,
    pub motion: MotionTokens,
}

/// 主题（M2.5）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Theme {
    #[default]
    Light,
    Dark,
}

fn alpha(color: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

fn light_tokens() -> DesignTokens {
    let text_primary = Color32::from_rgb(0x37, 0x35, 0x2F);
    let text_secondary = Color32::from_rgb(0x78, 0x77, 0x74);
    let text_tertiary = Color32::from_rgb(0x9B, 0x9A, 0x97);
    let accent = Color32::from_rgb(0x23, 0x83, 0xE2);
    let warning = Color32::from_rgb(0xD9, 0x77, 0x06);
    let error = Color32::from_rgb(0xDC, 0x26, 0x26);
    DesignTokens {
        colors: ColorTokens {
            text_primary,
            text_secondary,
            text_tertiary,
            text_marker: Color32::from_rgb(0xB5, 0xB5, 0xB5),
            bg_content: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_sidebar: Color32::from_rgb(0xF7, 0xF7, 0xF5),
            bg_topbar: Color32::from_rgb(0xF4, 0xF4, 0xF2),
            bg_surface: Color32::from_rgb(0xF1, 0xF1, 0xEE),
            bg_input: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            bg_hover: Color32::from_rgb(0xEF, 0xEE, 0xEB),
            bg_selected: Color32::from_rgb(0xE8, 0xE7, 0xE4),
            // 低透明度边框：比实心灰线更柔和，亮/暗主题都能透出底色。
            border: Color32::from_rgba_unmultiplied(0, 0, 0, 18),
            border_subtle: Color32::from_rgba_unmultiplied(0, 0, 0, 18),
            accent,
            accent_weak: alpha(accent, 34),
            warning,
            warning_bg: alpha(warning, 31),
            error,
            error_weak: alpha(error, 31),
            danger: Color32::from_rgb(0xDC, 0x26, 0x26),
            backdrop: Color32::from_rgba_unmultiplied(0, 0, 0, 82),
            code_bg: Color32::from_rgb(0xF4, 0xF3, 0xF0),
            highlight_bg: Color32::from_rgb(0xFF, 0xF3, 0xA3),
            neutral: [
                Color32::from_rgb(0xFF, 0xFF, 0xFF),
                Color32::from_rgb(0xFA, 0xFA, 0xF9),
                Color32::from_rgb(0xF5, 0xF5, 0xF4),
                Color32::from_rgb(0xEF, 0xEE, 0xEC),
                Color32::from_rgb(0xE7, 0xE6, 0xE3),
                Color32::from_rgb(0xDD, 0xDC, 0xD8),
                Color32::from_rgb(0xCD, 0xCC, 0xC8),
                Color32::from_rgb(0xB5, 0xB4, 0xB0),
                Color32::from_rgb(0x9B, 0x9A, 0x97),
                Color32::from_rgb(0x78, 0x77, 0x74),
                Color32::from_rgb(0x5A, 0x59, 0x56),
                Color32::from_rgb(0x37, 0x35, 0x2F),
                Color32::from_rgb(0x11, 0x11, 0x10),
            ],
        },
        spacing: SpacingTokens {
            xs: 4.0,
            sm: 8.0,
            md: 12.0,
            lg: 16.0,
            xl: 24.0,
            xxl: 32.0,
        },
        radius: RadiusTokens {
            sm: 4.0,
            md: 8.0,
            lg: 12.0,
        },
        typography: TypographyTokens {
            body_size: 15.0,
            line_height_body: 1.65,
            heading_scale: [1.9, 1.4, 1.17, 1.07, 1.0, 1.0],
            mono_size: 13.0,
        },
        motion: MotionTokens {
            fast: Duration::from_millis(150),
            normal: Duration::from_millis(250),
        },
    }
}

fn dark_tokens() -> DesignTokens {
    let text_primary = Color32::from_rgb(0xE8, 0xE8, 0xE5);
    let text_secondary = Color32::from_rgb(0x9B, 0x9A, 0x97);
    let text_tertiary = Color32::from_rgb(0x6F, 0x6E, 0x6B);
    let accent = Color32::from_rgb(0x5B, 0x9B, 0xF0);
    let warning = Color32::from_rgb(0xF5, 0x9E, 0x0B);
    let error = Color32::from_rgb(0xF8, 0x71, 0x71);
    DesignTokens {
        colors: ColorTokens {
            text_primary,
            text_secondary,
            text_tertiary,
            // 比 DESIGN-UI 初版 #5C5B58 略亮：深色背景上仍能看清灰色揭示标记。
            text_marker: Color32::from_rgb(0x8A, 0x89, 0x85),
            bg_content: Color32::from_rgb(0x18, 0x18, 0x17),
            bg_sidebar: Color32::from_rgb(0x1F, 0x1F, 0x1E),
            bg_topbar: Color32::from_rgb(0x1B, 0x1B, 0x1A),
            bg_surface: Color32::from_rgb(0x25, 0x25, 0x23),
            bg_input: Color32::from_rgb(0x24, 0x24, 0x22),
            bg_hover: Color32::from_rgb(0x2A, 0x2A, 0x28),
            bg_selected: Color32::from_rgb(0x2F, 0x2E, 0x2C),
            border: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            border_subtle: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            accent,
            accent_weak: alpha(accent, 34),
            warning,
            warning_bg: alpha(warning, 31),
            error,
            error_weak: alpha(error, 31),
            danger: Color32::from_rgb(0xB5, 0x45, 0x45),
            backdrop: Color32::from_rgba_unmultiplied(0, 0, 0, 140),
            code_bg: Color32::from_rgb(0x22, 0x22, 0x20),
            highlight_bg: Color32::from_rgb(0x5C, 0x4A, 0x1A),
            neutral: [
                Color32::from_rgb(0x11, 0x11, 0x10),
                Color32::from_rgb(0x1A, 0x1A, 0x19),
                Color32::from_rgb(0x20, 0x20, 0x20),
                Color32::from_rgb(0x26, 0x26, 0x25),
                Color32::from_rgb(0x2A, 0x2A, 0x28),
                Color32::from_rgb(0x2F, 0x2F, 0x2D),
                Color32::from_rgb(0x33, 0x33, 0x30),
                Color32::from_rgb(0x3C, 0x3C, 0x39),
                Color32::from_rgb(0x5C, 0x5B, 0x58),
                Color32::from_rgb(0x6F, 0x6E, 0x6B),
                Color32::from_rgb(0x9B, 0x9A, 0x97),
                Color32::from_rgb(0xC8, 0xC7, 0xC3),
                Color32::from_rgb(0xE8, 0xE8, 0xE5),
            ],
        },
        spacing: light_tokens().spacing,
        radius: light_tokens().radius,
        typography: light_tokens().typography,
        motion: light_tokens().motion,
    }
}

impl Theme {
    /// 主题对应的设计 token。
    pub fn tokens(self) -> DesignTokens {
        match self {
            Theme::Light => light_tokens(),
            Theme::Dark => dark_tokens(),
        }
    }

    /// 应用主题到 egui 上下文（只改颜色与由 token 派生的样式；不改布局尺寸）。
    pub fn apply(self, ctx: &egui::Context) {
        let tokens = self.tokens();
        let visuals = visuals_from_tokens(&tokens, self == Theme::Dark);
        ctx.set_theme(match self {
            Theme::Light => ThemePreference::Light,
            Theme::Dark => ThemePreference::Dark,
        });
        let mut style = (*ctx.global_style()).clone();
        apply_style(&mut style, &tokens, visuals);
        ctx.set_global_style(style);
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    pub fn from_storage(value: &str) -> Self {
        if value.eq_ignore_ascii_case("dark") {
            Theme::Dark
        } else {
            Theme::Light
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Theme::Light => Theme::Dark,
            Theme::Dark => Theme::Light,
        }
    }
}

/// token → egui `Visuals`。
pub fn visuals_from_tokens(tokens: &DesignTokens, dark: bool) -> Visuals {
    let c = &tokens.colors;
    let radius = CornerRadius::same(tokens.radius.md as u8);
    let mut v = Visuals::dark();
    if !dark {
        v = Visuals::light();
    }
    v.dark_mode = dark;
    // 字体 atlas 的写入方式必须跨主题保持不变，否则 egui 每次切主题都会重建
    // 整个字体 atlas（CJK 大字体下会明显卡顿 1–2 秒）。
    v.text_options.color_transfer_function =
        egui::epaint::FontColorTransferFunction::TwoCoverageMinusCoverageSq;
    v.override_text_color = None;
    v.weak_text_color = Some(c.text_secondary);
    v.hyperlink_color = c.accent;
    v.faint_bg_color = c.bg_surface;
    v.extreme_bg_color = c.bg_content;
    v.text_edit_bg_color = Some(c.bg_content);
    v.code_bg_color = c.code_bg;
    v.warn_fg_color = c.warning;
    v.error_fg_color = c.error;
    v.window_fill = c.bg_content;
    v.window_stroke = Stroke::new(1.0, c.border);
    v.window_corner_radius = CornerRadius::same(tokens.radius.lg as u8);
    v.menu_corner_radius = CornerRadius::same(tokens.radius.md as u8);
    v.panel_fill = c.bg_content;
    v.selection.bg_fill = c.accent_weak;
    v.selection.stroke = Stroke::new(1.0, c.accent);
    v.widgets.noninteractive.bg_fill = c.bg_content;
    v.widgets.noninteractive.weak_bg_fill = c.bg_content;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, c.text_primary);
    v.widgets.noninteractive.corner_radius = radius;
    v.widgets.inactive.bg_fill = c.bg_content;
    v.widgets.inactive.weak_bg_fill = c.bg_content;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, c.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, c.text_primary);
    v.widgets.inactive.corner_radius = radius;
    v.widgets.hovered.bg_fill = c.bg_hover;
    v.widgets.hovered.weak_bg_fill = c.bg_hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, c.border);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, c.text_primary);
    v.widgets.hovered.corner_radius = radius;
    v.widgets.active.bg_fill = c.bg_selected;
    v.widgets.active.weak_bg_fill = c.bg_selected;
    v.widgets.active.bg_stroke = Stroke::new(1.0, c.accent);
    v.widgets.active.fg_stroke = Stroke::new(1.0, c.text_primary);
    v.widgets.active.corner_radius = radius;
    v.widgets.open.bg_fill = c.bg_selected;
    v.widgets.open.weak_bg_fill = c.bg_selected;
    v.widgets.open.bg_stroke = Stroke::new(1.0, c.accent);
    v.widgets.open.fg_stroke = Stroke::new(1.0, c.text_primary);
    v.widgets.open.corner_radius = radius;
    v
}

fn apply_style(style: &mut Style, tokens: &DesignTokens, visuals: Visuals) {
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::splat(tokens.spacing.sm);
    style.spacing.button_padding = Vec2::new(tokens.spacing.md, tokens.spacing.xs);
    style.spacing.menu_margin = egui::Margin::same(tokens.spacing.sm as i8);
    style.spacing.window_margin = egui::Margin::same(tokens.spacing.lg as i8);
    style.spacing.indent = tokens.spacing.lg;
    style.spacing.interact_size = Vec2::new(40.0, 32.0);
    style.spacing.text_edit_width = 240.0;
    // 细滚动条：浮动、窄条，不占内容宽度。
    style.spacing.scroll.floating = true;
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.scroll.floating_width = 3.0;
    style.spacing.scroll.handle_min_length = 24.0;
    style.spacing.scroll.bar_inner_margin = 2.0;
    style.spacing.scroll.bar_outer_margin = 2.0;
    style.text_styles.insert(
        TextStyle::Body,
        FontId::proportional(tokens.typography.body_size),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::proportional(tokens.typography.body_size),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::proportional(tokens.typography.body_size - 3.0),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::monospace(tokens.typography.mono_size),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(
            tokens.typography.body_size * tokens.typography.heading_scale[0],
            FontFamily::Name(crate::STRONG_FONT_FAMILY.into()),
        ),
    );
}

/// 生成编辑器块样式（字号/行高/标题缩放/等宽字号来自设计 token）。
pub fn editor_style(tokens: &DesignTokens) -> karst_editor::Style {
    karst_editor::Style {
        font_size: tokens.typography.body_size,
        line_height: tokens.typography.body_size * tokens.typography.line_height_body,
        paragraph_gap: tokens.spacing.md,
        heading_gap_before: tokens.spacing.xl - tokens.spacing.md,
        list_gap: tokens.spacing.xs,
        heading_scale: tokens.typography.heading_scale,
        code_font_size: tokens.typography.mono_size,
    }
}

/// 生成编辑器渲染样式（由 `karst-ui` 注入 `karst-editor-egui`）。
pub fn render_style(tokens: &DesignTokens) -> karst_editor_egui::RenderStyle {
    karst_editor_egui::RenderStyle {
        text_primary: tokens.colors.text_primary,
        text_secondary: tokens.colors.text_secondary,
        bg_content: tokens.colors.bg_content,
        text_marker: tokens.colors.text_marker,
        accent: tokens.colors.accent,
        accent_weak: tokens.colors.accent_weak,
        code_bg: tokens.colors.code_bg,
        border: tokens.colors.border,
        border_subtle: tokens.colors.border_subtle,
        warning: tokens.colors.warning,
        warning_bg: tokens.colors.warning_bg,
        error: tokens.colors.error,
        error_weak: tokens.colors.error_weak,
        header_bg: tokens.colors.bg_surface,
        hover_bg: tokens.colors.bg_hover,
        highlight_bg: tokens.colors.highlight_bg,
        radius_md: tokens.radius.md,
    }
}

#[cfg(test)]
#[path = "design_tests.rs"]
mod tests;
