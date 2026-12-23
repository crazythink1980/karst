//! 渲染后端选择：wgpu 优先，失败时回退 glutin + glow（UOS/X11 兼容路径）。
//!
//! 选择规则：
//! - `KARST_RENDERER=auto|wgpu|glow` 显式指定（大小写不敏感；未知值按 `auto` 处理，空值视为未设置）。
//! - 未设置时按平台默认：读取 `/etc/os-release`（`ID`/`ID_LIKE`），UOS/Deepin 默认 `glow`（Glenfly 等
//!   驱动上 wgpu GL 管线不工作），其它系统默认 `auto`。
//! - `auto`：先尝试 `egui-wgpu`；初始化失败后自动尝试 `egui_glow`。
//! - wgpu 路径创建实例时注入 winit 的 `OwnedDisplayHandle`（`WgpuSetup::from_display_handle`），
//!   提升 GL/EGL/Wayland 等环境下 surface 创建成功率。
//! - glow 路径使用 `glutin_winit::DisplayBuilder` 创建显示/配置，再基于已经创建的
//!   winit 窗口创建 GL 上下文、窗口表面与 `egui_glow::Painter`。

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

fn is_known_env_value(value: &str) -> bool {
    value.eq_ignore_ascii_case("auto")
        || value.eq_ignore_ascii_case("wgpu")
        || value.eq_ignore_ascii_case("glow")
}

/// 解析 `/etc/os-release` 内容：UOS / Deepin 默认使用 glow（Glenfly 等驱动上 wgpu GL
/// 管线存在渲染缺失问题）。
fn os_release_prefers_glow(content: &str) -> bool {
    let unquote = |value: &str| {
        value
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_ascii_lowercase()
    };
    let matches_os = |value: &str| {
        value
            .split_whitespace()
            .any(|token| matches!(token, "uos" | "deepin" | "linuxdeepin" | "uniontech"))
    };
    let mut id = String::new();
    let mut id_like = String::new();
    for line in content.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("ID=") {
            id = unquote(value);
        } else if let Some(value) = line.strip_prefix("ID_LIKE=") {
            id_like = unquote(value);
        }
    }
    matches_os(&id) || matches_os(&id_like)
}

/// 读取系统 os-release 内容（Linux 上 `/etc/os-release`，回退 `/usr/lib/os-release`）。
fn read_os_release() -> Option<String> {
    for path in ["/etc/os-release", "/usr/lib/os-release"] {
        if let Ok(content) = std::fs::read_to_string(path) {
            return Some(content);
        }
    }
    None
}

/// 解析渲染后端选择：显式环境变量优先；未设置时按平台（UOS/Deepin 默认 glow）。
fn resolve_renderer_choice(env_value: Option<&str>, os_release: Option<&str>) -> RendererChoice {
    let env_value = env_value.map(str::trim).filter(|value| !value.is_empty());
    match env_value {
        Some(value) if value.eq_ignore_ascii_case("wgpu") => RendererChoice::Wgpu,
        Some(value) if value.eq_ignore_ascii_case("glow") => RendererChoice::Glow,
        Some(value) if value.eq_ignore_ascii_case("auto") => RendererChoice::Auto,
        Some(_) => RendererChoice::Auto,
        None => {
            if os_release.is_some_and(os_release_prefers_glow) {
                RendererChoice::Glow
            } else {
                RendererChoice::Auto
            }
        }
    }
}

/// 读取 `KARST_RENDERER` 与系统 os-release 决定渲染后端。
pub fn renderer_choice_from_env() -> RendererChoice {
    let value = std::env::var("KARST_RENDERER").ok();
    let os_release = read_os_release();
    let choice = resolve_renderer_choice(value.as_deref(), os_release.as_deref());
    if let Some(raw) = value.as_deref() {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && !is_known_env_value(trimmed) {
            eprintln!("karst-shell: 未知 KARST_RENDERER={raw:?}，按 auto 处理");
        }
    } else if choice == RendererChoice::Glow
        && os_release.as_deref().is_some_and(os_release_prefers_glow)
    {
        eprintln!(
            "karst-shell: 检测到 UOS/Deepin 桌面，默认使用 glow 渲染后端（可用 KARST_RENDERER=wgpu 覆盖）"
        );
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
        RendererChoice::Wgpu => create_wgpu(event_loop, egui_ctx, window)
            .map(|painter| Renderer::Wgpu(Box::new(painter)))
            .map_err(ShellError::WgpuInit),
        RendererChoice::Glow => create_glow(event_loop, window)
            .map(|backend| Renderer::Glow(Box::new(backend)))
            .map_err(|glow| ShellError::RendererInit {
                wgpu: "未尝试（KARST_RENDERER=glow）".to_owned(),
                glow,
            }),
        RendererChoice::Auto => match create_wgpu(event_loop, egui_ctx, window) {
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
