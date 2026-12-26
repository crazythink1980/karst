//! `WindowRuntime`：单个窗口的 winit 窗口 + `egui-winit::State` + `Renderer`。
//!
//! 单窗口（`ViewportId::ROOT`）。创建在 `resumed` 中发生：
//! - 先创建 winit 窗口与 `egui-winit::State`，再调用 [`create_renderer`]；
//! - 默认渲染后端为 glow；wgpu 仅在启用 `wgpu-backend` feature 并显式设置
//!   `KARST_RENDERER=wgpu` 时启用；
//! - 初始化失败时由调用方 `el.exit()`。

use std::sync::Arc;

use egui::ViewportId;
use karst_core::WindowSession;
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

use crate::error::ShellError;
use crate::renderer::{Renderer, create_renderer};

/// egui 根视口 id（M1 唯一窗口）。
pub const ROOT_VIEWPORT: ViewportId = ViewportId::ROOT;

/// 单窗口运行时资源。
pub struct WindowRuntime {
    pub window: Arc<Window>,
    pub egui_state: egui_winit::State,
    pub renderer: Renderer,
}

/// 构造窗口属性：标题 "Karst"，尺寸来自 session（夹到最小 600×400 以上），最小 600×400。
pub(crate) fn window_attributes(size: &WindowSession) -> WindowAttributes {
    let width = if size.width.is_finite() && size.width >= 600.0 {
        size.width as f64
    } else {
        1000.0
    };
    let height = if size.height.is_finite() && size.height >= 400.0 {
        size.height as f64
    } else {
        700.0
    };
    Window::default_attributes()
        .with_title("Karst")
        .with_inner_size(LogicalSize::new(width, height))
        .with_min_inner_size(LogicalSize::new(600.0_f64, 400.0_f64))
}

impl WindowRuntime {
    /// 创建窗口、`egui-winit::State`，再按 `KARST_RENDERER` 创建渲染器（默认 glow）。
    pub fn create(
        event_loop: &ActiveEventLoop,
        egui_ctx: &egui::Context,
        size: &WindowSession,
    ) -> Result<Self, ShellError> {
        // 1) winit 窗口
        let window = event_loop
            .create_window(window_attributes(size))
            .map_err(|e| ShellError::WindowCreate(format!("{e:?}")))?;
        let window = Arc::new(window);

        // 2) egui-winit 状态（每窗口一个）：State::new(egui_ctx, viewport_id, display_target,
        //    native_pixels_per_point, theme, max_texture_side)
        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            ROOT_VIEWPORT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            None,
            None,
        );

        // 3) 渲染后端（默认 glow；wgpu 为可选 feature）
        let renderer = create_renderer(event_loop, egui_ctx, &window)?;

        Ok(Self {
            window,
            egui_state,
            renderer,
        })
    }
}
