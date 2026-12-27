//! 渲染后端选择：默认且唯一的发布后端为 glutin + glow；wgpu 是默认关闭的可选 feature。
//!
//! - 默认构建只包含 glow；`KARST_RENDERER=glow|auto`（未设置时）均选择 glow；
//!   未启用 `wgpu-backend` 时 `KARST_RENDERER=wgpu` 会告警并回退 glow。
//! - 启用 `--features wgpu-backend` 后，只有显式 `KARST_RENDERER=wgpu` 才使用 wgpu；
//!   其它情况仍默认 glow，保证 UOS/信创与普通桌面行为一致。
//! - 未知 `KARST_RENDERER` 值告警后使用 glow；环境变量大小写不敏感。
//! - glow 路径在 Linux/macOS 使用 `glutin_winit::DisplayBuilder` 创建显示/配置；
//!   Windows 使用 WGL（`DisplayApiPreference::Wgl`，传入真实窗口句柄并让配置模板
//!   兼容该原生窗口），再基于已创建的 winit 窗口创建 GL 上下文、窗口表面与
//!   `egui_glow::Painter`。

#[cfg(feature = "glow")]
use std::ffi::CStr;
use std::num::NonZeroU32;
use std::sync::Arc;

use egui::ViewportId;
#[cfg(feature = "glow")]
use egui_glow::glow;
#[cfg(feature = "glow")]
use glutin::config::{Config, ConfigTemplateBuilder};
#[cfg(feature = "glow")]
use glutin::context::{ContextAttributesBuilder, PossiblyCurrentContext};
#[cfg(feature = "glow")]
use glutin::display::Display;
#[cfg(all(feature = "glow", target_os = "windows"))]
use glutin::display::DisplayApiPreference;
#[cfg(all(feature = "glow", not(target_os = "windows")))]
use glutin::display::GetGlDisplay;
#[cfg(feature = "glow")]
use glutin::prelude::*;
#[cfg(feature = "glow")]
use glutin::surface::{Surface, WindowSurface};
#[cfg(feature = "glow")]
use glutin_winit::GlWindow;
#[cfg(all(feature = "glow", not(target_os = "windows")))]
use glutin_winit::{ApiPreference, DisplayBuilder};
use winit::event_loop::ActiveEventLoop;
#[cfg(all(feature = "glow", not(target_os = "windows")))]
use winit::raw_window_handle::HasWindowHandle;
#[cfg(all(feature = "glow", target_os = "windows"))]
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use winit::window::Window;

use crate::error::ShellError;

/// 渲染后端选择结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RendererChoice {
    Glow,
    #[cfg(feature = "wgpu-backend")]
    Wgpu,
}

fn is_known_env_value(value: &str) -> bool {
    value.eq_ignore_ascii_case("auto")
        || value.eq_ignore_ascii_case("wgpu")
        || value.eq_ignore_ascii_case("glow")
}

/// 解析渲染后端选择：默认/auto/未知值 → glow；只有启用 wgpu-backend 且显式请求时才选 wgpu。
fn resolve_renderer_choice(env_value: Option<&str>) -> RendererChoice {
    let Some(value) = env_value.map(str::trim).filter(|value| !value.is_empty()) else {
        return RendererChoice::Glow;
    };
    if value.eq_ignore_ascii_case("glow") || value.eq_ignore_ascii_case("auto") {
        return RendererChoice::Glow;
    }
    if value.eq_ignore_ascii_case("wgpu") {
        #[cfg(feature = "wgpu-backend")]
        {
            return RendererChoice::Wgpu;
        }
        #[cfg(not(feature = "wgpu-backend"))]
        {
            return RendererChoice::Glow;
        }
    }
    RendererChoice::Glow
}

/// 读取 `KARST_RENDERER` 决定渲染后端（默认 glow）。
pub fn renderer_choice_from_env() -> RendererChoice {
    let value = std::env::var("KARST_RENDERER").ok();
    let choice = resolve_renderer_choice(value.as_deref());
    if let Some(raw) = value.as_deref() {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !is_known_env_value(trimmed) {
            eprintln!("karst-shell: 未知 KARST_RENDERER={raw:?}，按 glow 处理");
        } else if trimmed.eq_ignore_ascii_case("wgpu") && !cfg!(feature = "wgpu-backend") {
            eprintln!(
                "karst-shell: 此构建未启用 wgpu-backend，忽略 KARST_RENDERER=wgpu，使用 glow"
            );
        }
    }
    choice
}

#[cfg(feature = "glow")]
/// glow 后端：持有 egui_glow painter 与 glutin 上下文/表面/显示/配置。
#[cfg(feature = "glow")]
pub struct GlowBackend {
    pub painter: egui_glow::Painter,
    pub gl_context: PossiblyCurrentContext,
    pub gl_surface: Surface<WindowSurface>,
    pub display: Display,
    pub config: Config,
    pub gl: Arc<glow::Context>,
}

#[cfg(feature = "glow")]
impl Drop for GlowBackend {
    fn drop(&mut self) {
        // egui_glow 要求 Drop 前显式销毁 GL 资源。
        self.painter.destroy();
    }
}

/// 单窗口运行时使用的渲染后端。
pub enum Renderer {
    #[cfg(feature = "wgpu-backend")]
    Wgpu(Box<egui_wgpu::winit::Painter>),
    #[cfg(feature = "glow")]
    Glow(Box<GlowBackend>),
}

impl Renderer {
    /// 当前后端名字（日志/诊断用）。
    pub fn backend_name(&self) -> &'static str {
        match self {
            #[cfg(feature = "wgpu-backend")]
            Self::Wgpu(_) => "wgpu",
            #[cfg(feature = "glow")]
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
        let _ = (&viewport, &screenshot);
        match self {
            #[cfg(feature = "wgpu-backend")]
            Self::Wgpu(painter) => painter.paint_and_update_textures(
                viewport,
                pixels_per_point,
                clear_color,
                primitives,
                textures_delta,
                screenshot,
                window,
            ),
            #[cfg(feature = "glow")]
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
        let _ = viewport;
        match self {
            #[cfg(feature = "wgpu-backend")]
            Self::Wgpu(painter) => painter.on_window_resized(viewport, width, height),
            #[cfg(feature = "glow")]
            Self::Glow(backend) => backend
                .gl_surface
                .resize(&backend.gl_context, width, height),
        }
    }
}

/// 按 `KARST_RENDERER` 创建渲染后端。
///
/// 默认 glow；只有启用 `wgpu-backend` feature 且显式设置 `KARST_RENDERER=wgpu`
/// 才尝试 wgpu。glow 构建失败时不会偷偷加载 wgpu。
pub fn create_renderer(
    event_loop: &ActiveEventLoop,
    egui_ctx: &egui::Context,
    window: &Arc<Window>,
) -> Result<Renderer, ShellError> {
    let _ = egui_ctx;
    match renderer_choice_from_env() {
        #[cfg(feature = "wgpu-backend")]
        RendererChoice::Wgpu => create_wgpu(event_loop, egui_ctx, window)
            .map(|painter| Renderer::Wgpu(Box::new(painter)))
            .map_err(ShellError::WgpuInit),
        RendererChoice::Glow => {
            #[cfg(feature = "glow")]
            {
                create_glow(event_loop, window)
                    .map(|backend| Renderer::Glow(Box::new(backend)))
                    .map_err(|glow| ShellError::RendererInit {
                        wgpu: "未启用（glow-only 构建）".to_owned(),
                        glow,
                    })
            }
            #[cfg(not(feature = "glow"))]
            {
                Err(ShellError::RendererInit {
                    wgpu: "wgpu-backend 构建未启用 glow".to_owned(),
                    glow: "glow feature 未启用".to_owned(),
                })
            }
        }
    }
}

#[cfg(feature = "wgpu-backend")]
fn create_wgpu(
    event_loop: &ActiveEventLoop,
    egui_ctx: &egui::Context,
    window: &Arc<Window>,
) -> Result<egui_wgpu::winit::Painter, String> {
    // 把 winit 的持久化显示句柄传给 wgpu，避免部分驱动/后端（GL/EGL/Wayland）在
    // 创建 surface 时因缺少显示句柄而失败。
    let configuration = egui_wgpu::WgpuConfiguration {
        wgpu_setup: egui_wgpu::WgpuSetup::from_display_handle(event_loop.owned_display_handle()),
        ..Default::default()
    };
    let mut painter = pollster::block_on(egui_wgpu::winit::Painter::new(
        egui_ctx.clone(),
        configuration,
        false,
        egui_wgpu::RendererOptions::default(),
    ));
    pollster::block_on(painter.set_window(ViewportId::ROOT, Some(window.clone())))
        .map_err(|e| e.to_string())?;
    Ok(painter)
}

#[cfg(feature = "glow")]
fn create_glow(event_loop: &ActiveEventLoop, window: &Arc<Window>) -> Result<GlowBackend, String> {
    // Windows 没有 GLX/EGL 系统显示：必须使用 WGL，并把真实窗口句柄交给
    // WGL 显示与配置模板（否则扩展加载受限/无法创建 GL 上下文）。
    #[cfg(target_os = "windows")]
    {
        let _ = event_loop;
        create_glow_wgl(window)
    }
    #[cfg(not(target_os = "windows"))]
    {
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
}

#[cfg(all(feature = "glow", target_os = "windows"))]
fn create_glow_wgl(window: &Arc<Window>) -> Result<GlowBackend, String> {
    let raw_window = window
        .window_handle()
        .map_err(|e| format!("获取窗口句柄失败：{e}"))?
        .as_raw();
    let raw_display = window
        .display_handle()
        .map_err(|e| format!("获取显示句柄失败：{e}"))?
        .as_raw();
    let template = ConfigTemplateBuilder::new()
        .with_alpha_size(8)
        .with_depth_size(0)
        .with_stencil_size(0)
        .with_transparency(false)
        .compatible_with_native_window(raw_window);
    let gl_display =
        unsafe { Display::new(raw_display, DisplayApiPreference::Wgl(Some(raw_window))) }
            .map_err(|e| format!("创建 WGL 显示失败：{e}"))?;
    let gl_config = unsafe { gl_display.find_configs(template.build()) }
        .map_err(|e| format!("查找 WGL 配置失败：{e}"))?
        .min_by_key(|config| {
            (
                config.num_samples(),
                u8::from(!config.hardware_accelerated()),
            )
        })
        .ok_or_else(|| "WGL 未返回任何 GL 配置".to_owned())?;
    finish_glow_backend(window, gl_display, gl_config)
}

#[cfg(all(feature = "glow", not(target_os = "windows")))]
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
    finish_glow_backend(window, gl_display, gl_config)
}

#[cfg(feature = "glow")]
fn finish_glow_backend(
    window: &Arc<Window>,
    gl_display: Display,
    gl_config: Config,
) -> Result<GlowBackend, String> {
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

#[cfg(not(any(feature = "glow", feature = "wgpu-backend")))]
compile_error!("karst-shell 至少需要启用 glow 或 wgpu-backend 之一");

#[cfg(test)]
#[path = "renderer_tests.rs"]
mod tests;
