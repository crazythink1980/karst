//! 渲染后端选择：wgpu 优先，失败时回退 glutin + glow（UOS/X11 兼容路径）。
//!
//! 默认 `auto`：先尝试 `egui-wgpu`，初始化失败后自动尝试 `egui_glow`。
//! 可通过环境变量 `KARST_RENDERER=auto|wgpu|glow` 强制选择。
//! glow 路径使用 `glutin_winit::DisplayBuilder` 创建显示/配置，再基于已经创建的
//! winit 窗口创建 GL 上下文、窗口表面与 `egui_glow::Painter`。

use std::ffi::CStr;
use std::num::NonZeroU32;
use std::sync::Arc;

use egui::ViewportId;
use egui_glow::glow;
use glutin::config::{Config, ConfigTemplateBuilder};
use glutin::context::{ContextAttributesBuilder, PossiblyCurrentContext};
use glutin::display::{Display, GetGlDisplay};
use glutin::prelude::*;
use glutin::surface::{Surface, WindowSurface};
use glutin_winit::{ApiPreference, DisplayBuilder, GlWindow};
use winit::event_loop::ActiveEventLoop;
use winit::raw_window_handle::HasWindowHandle;
use winit::window::Window;

use crate::error::ShellError;

/// 渲染后端选择结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererChoice {
    Auto,
    Wgpu,
    Glow,
}

impl RendererChoice {
    /// 解析环境变量值；大小写不敏感，未知值按 `auto`。
    fn from_value(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            Some(value) if value.eq_ignore_ascii_case("wgpu") => Self::Wgpu,
            Some(value) if value.eq_ignore_ascii_case("glow") => Self::Glow,
            Some(value) if value.eq_ignore_ascii_case("auto") => Self::Auto,
            _ => Self::Auto,
        }
    }
}

/// 读取 `KARST_RENDERER`（缺省/未知值均为 `auto`）。
pub fn renderer_choice_from_env() -> RendererChoice {
    let value = std::env::var("KARST_RENDERER").ok();
    let choice = RendererChoice::from_value(value.as_deref());
    if let Some(raw) = value.as_deref()
        && !raw.trim().eq_ignore_ascii_case("auto")
        && !raw.trim().eq_ignore_ascii_case("wgpu")
        && !raw.trim().eq_ignore_ascii_case("glow")
    {
        eprintln!("karst-shell: 未知 KARST_RENDERER={raw:?}，按 auto 处理");
    }
    choice
}

/// glow 后端：持有 egui_glow painter 与 glutin 上下文/表面/显示/配置。
pub struct GlowBackend {
    pub painter: egui_glow::Painter,
    pub gl_context: PossiblyCurrentContext,
    pub gl_surface: Surface<WindowSurface>,
    pub display: Display,
    pub config: Config,
    pub gl: Arc<glow::Context>,
}

impl Drop for GlowBackend {
    fn drop(&mut self) {
        // egui_glow 要求 Drop 前显式销毁 GL 资源。
        self.painter.destroy();
    }
}

/// 单窗口运行时使用的渲染后端。
pub enum Renderer {
    Wgpu(Box<egui_wgpu::winit::Painter>),
    Glow(Box<GlowBackend>),
}

impl Renderer {
    /// 当前后端名字（日志/诊断用）。
    pub fn backend_name(&self) -> &'static str {
        match self {
            Self::Wgpu(_) => "wgpu",
            Self::Glow(_) => "glow",
        }
    }

    /// 绘制并提交一帧（与 `egui_wgpu::winit::Painter::paint_and_update_textures` 对齐）。
    #[allow(clippy::too_many_arguments)]
    pub fn paint_and_update_textures(
        &mut self,
        viewport: ViewportId,
        pixels_per_point: f32,
        clear_color: [f32; 4],
        primitives: &[egui::ClippedPrimitive],
        textures_delta: &mut egui::TexturesDelta,
        screenshot: Vec<egui::ScreenshotCallback>,
        window: &Arc<Window>,
    ) -> f32 {
        match self {
            Self::Wgpu(painter) => painter.paint_and_update_textures(
                viewport,
                pixels_per_point,
                clear_color,
                primitives,
                textures_delta,
                screenshot,
                window,
            ),
            Self::Glow(backend) => {
                let screen_size: [u32; 2] = window.inner_size().into();
                backend.painter.clear(screen_size, clear_color);
                backend.painter.paint_and_update_textures(
                    screen_size,
                    pixels_per_point,
                    primitives,
                    textures_delta,
                );
                // egui_glow 已消费这些 delta；显式清空避免调用方留下未处理项。
                textures_delta.set.clear();
                textures_delta.free.clear();
                if let Err(e) = backend.gl_surface.swap_buffers(&backend.gl_context) {
                    eprintln!("karst-shell: glow swap_buffers 失败：{e}");
                }
                0.0
            }
        }
    }

    /// 窗口尺寸变化。
    pub fn on_window_resized(
        &mut self,
        viewport: ViewportId,
        width: NonZeroU32,
        height: NonZeroU32,
    ) {
        match self {
            Self::Wgpu(painter) => painter.on_window_resized(viewport, width, height),
            Self::Glow(backend) => backend
                .gl_surface
                .resize(&backend.gl_context, width, height),
        }
    }
}

/// 按 `KARST_RENDERER` 创建渲染后端。
///
/// - `auto`：先 wgpu；失败后记录原因并回退 glow；两者失败返回 `RendererInit`。
/// - `wgpu`：只走 wgpu，失败返回 `WgpuInit`。
/// - `glow`：只走 glow，失败返回 `RendererInit`（wgpu 侧标注未尝试）。
pub fn create_renderer(
    event_loop: &ActiveEventLoop,
    egui_ctx: &egui::Context,
    window: &Arc<Window>,
) -> Result<Renderer, ShellError> {
    match renderer_choice_from_env() {
        RendererChoice::Wgpu => create_wgpu(egui_ctx, window)
            .map(|painter| Renderer::Wgpu(Box::new(painter)))
            .map_err(ShellError::WgpuInit),
        RendererChoice::Glow => create_glow(event_loop, window)
            .map(|backend| Renderer::Glow(Box::new(backend)))
            .map_err(|glow| ShellError::RendererInit {
                wgpu: "未尝试（KARST_RENDERER=glow）".to_owned(),
                glow,
            }),
        RendererChoice::Auto => match create_wgpu(egui_ctx, window) {
            Ok(painter) => Ok(Renderer::Wgpu(Box::new(painter))),
            Err(wgpu) => {
                eprintln!(
                    "karst-shell: wgpu 初始化失败（{wgpu}），按 KARST_RENDERER=auto 回退 glow"
                );
                create_glow(event_loop, window)
                    .map(|backend| Renderer::Glow(Box::new(backend)))
                    .map_err(|glow| ShellError::RendererInit { wgpu, glow })
            }
        },
    }
}

fn create_wgpu(
    egui_ctx: &egui::Context,
    window: &Arc<Window>,
) -> Result<egui_wgpu::winit::Painter, String> {
    let mut painter = pollster::block_on(egui_wgpu::winit::Painter::new(
        egui_ctx.clone(),
        egui_wgpu::WgpuConfiguration::default(),
        false,
        egui_wgpu::RendererOptions::default(),
    ));
    pollster::block_on(painter.set_window(ViewportId::ROOT, Some(window.clone())))
        .map_err(|e| e.to_string())?;
    Ok(painter)
}

fn create_glow(event_loop: &ActiveEventLoop, window: &Arc<Window>) -> Result<GlowBackend, String> {
    // X11 下先走系统默认（GLX→EGL），若驱动只支持 EGL 再强制 EGL 优先。
    let mut errors = Vec::new();
    for preference in [ApiPreference::FallbackEgl, ApiPreference::PreferEgl] {
        match create_glow_with_preference(event_loop, window, preference) {
            Ok(backend) => return Ok(backend),
            Err(error) => errors.push(format!("{preference:?}: {error}")),
        }
    }
    Err(errors.join("；"))
}

fn create_glow_with_preference(
    event_loop: &ActiveEventLoop,
    window: &Arc<Window>,
    preference: ApiPreference,
) -> Result<GlowBackend, String> {
    let template = ConfigTemplateBuilder::new()
        .with_alpha_size(8)
        .with_depth_size(0)
        .with_stencil_size(0)
        .with_transparency(false);
    let (_, gl_config) = DisplayBuilder::new()
        .with_preference(preference)
        .build(event_loop, template, |configs| {
            configs
                .min_by_key(|config| {
                    (
                        config.num_samples(),
                        u8::from(!config.hardware_accelerated()),
                    )
                })
                .expect("glutin 未返回任何 GL 配置")
        })
        .map_err(|e| format!("创建 GL 显示失败：{e}"))?;

    let gl_display = gl_config.display();
    let raw_window_handle = window.window_handle().ok().map(|handle| handle.as_raw());
    let context_attributes = ContextAttributesBuilder::new().build(raw_window_handle);
    let not_current = unsafe {
        gl_display
            .create_context(&gl_config, &context_attributes)
            .map_err(|e| format!("创建 GL 上下文失败：{e}"))?
    };
    let surface_attributes = window
        .build_surface_attributes(Default::default())
        .map_err(|e| format!("构建 GL 表面属性失败：{e}"))?;
    let gl_surface = unsafe {
        gl_display
            .create_window_surface(&gl_config, &surface_attributes)
            .map_err(|e| format!("创建 GL 窗口表面失败：{e}"))?
    };
    let gl_context = not_current
        .make_current(&gl_surface)
        .map_err(|e| format!("激活 GL 上下文失败：{e}"))?;
    let gl = Arc::new(unsafe {
        glow::Context::from_loader_function_cstr(|symbol: &CStr| {
            gl_display.get_proc_address(symbol)
        })
    });
    let painter = egui_glow::Painter::new(gl.clone(), "", None, true)
        .map_err(|e| format!("创建 egui_glow Painter 失败：{e}"))?;

    Ok(GlowBackend {
        painter,
        gl_context,
        gl_surface,
        display: gl_display,
        config: gl_config,
        gl,
    })
}

#[cfg(test)]
#[path = "renderer_tests.rs"]
mod tests;
