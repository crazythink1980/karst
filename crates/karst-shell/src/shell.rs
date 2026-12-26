//! `Shell`：winit 事件循环与窗口生命周期的持有者（`ApplicationHandler` 实现，单进程、不用 eframe）。
//!
//! M2 行为（DESIGN.md §6.5，无托盘环境路径）：
//! - 启动：`resumed` 创建窗口（`WindowRuntime::create`，两次 `pollster::block_on`）→ 注入
//!   `WindowHostImpl` → `karst_ui::init` 构造 `UiState` → 请求重绘；
//! - 渲染：`RedrawRequested` → `egui_state.take_egui_input` → `egui_ctx.run_pass(.., |ctx|
//!   karst_ui::render(ctx, &backend, ui))` → `handle_platform_output` → `tessellate` →
//!   `Painter::paint_and_update_textures`（消费 `textures_delta`）→ 若 `repaint_delay == 0` 再请求重绘；
//! - `about_to_wait`：按 `UiState::next_auto_save_deadline` 驱动自动保存与失败重试；
//! - 关闭按钮：`CloseRequested` → `ui.flush(&backend)`（保存笔记 → 写 session）→ 成功 `el.exit()`；
//!   失败（包括未解决冲突）保留窗口并在 UI 显示错误（不丢数据优先）；
//! - 托盘/关闭到托盘/隐藏窗口：当前不做（M5 平台收口）。
//!
//! `ShellEvent::Wake` 由后台任务完成（waker）投递并唤起重绘；`Backend::poll_events` 在
//! `render` 中取走事件。搜索/索引/notify 消费完成后都通过 waker 唤醒。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::ViewportId;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use karst_core::WindowSession;
use karst_ui::{Backend, UiState, WindowHost};

use crate::error::ShellError;
use crate::fonts::register_system_fonts;
use crate::window::{ROOT_VIEWPORT, WindowRuntime};
use crate::window_host::WindowHostImpl;

/// winit 自定义事件（经 `EventLoopProxy` 从其它线程/回调发送到事件循环）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellEvent {
    /// 后台任务完成或需要唤醒重绘
    Wake,
    /// Wayland 原生拖放读取到的本地文件路径（Linux；X11/Windows/macOS 由 egui-winit 直接提供）
    DroppedFiles(Vec<PathBuf>),
}

/// 是否需要立刻再请求一次重绘：`repaint_delay` 为 0 表示 egui 要求连续重绘
/// （例如动画/文本输入使布局失效）；非零延迟 M1 不设定时器（光标不闪烁）。
pub(crate) fn should_request_redraw(repaint_delay: Duration) -> bool {
    repaint_delay.is_zero()
}

/// 把 egui 的非零 `repaint_delay` 转为可调度的截止时间；零延迟由立即重绘处理，
/// `Duration::MAX`/超长延迟视为“无需定时唤醒”。
pub(crate) fn delayed_repaint_deadline(repaint_delay: Duration, now: Instant) -> Option<Instant> {
    if repaint_delay.is_zero() || repaint_delay >= Duration::from_secs(3600) {
        None
    } else {
        Some(now + repaint_delay)
    }
}

/// `egui-winit` 对 `RedrawRequested` 也返回 `repaint: true`；若直接据此再次
/// `request_redraw` 会形成永久重绘循环。重绘事件只由本次帧的 `repaint_delay` 决定。
pub(crate) fn should_request_redraw_for_event(event: &WindowEvent, response_repaint: bool) -> bool {
    response_repaint && !matches!(event, WindowEvent::RedrawRequested)
}

/// Linux glibc 会保留已释放的中等大小堆块，导致图片解码后 VmRSS 长期偏高。
/// 大纹理上传完成后把空闲堆页归还给系统；其它平台/分配器为空操作。
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn trim_allocator_after_large_upload() {
    unsafe extern "C" {
        fn malloc_trim(pad: usize) -> i32;
    }
    unsafe {
        let _ = malloc_trim(0);
    }
}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
fn trim_allocator_after_large_upload() {}

/// 事件循环持有者。
pub struct Shell {
    egui_ctx: egui::Context,
    backend: Arc<dyn Backend>,
    /// 事件循环代理（Wayland 拖放读取线程等后台源用来唤醒事件循环）
    proxy: EventLoopProxy<ShellEvent>,
    /// Wayland 拖放读取线程回传、待注入下一帧 RawInput 的路径
    pending_dropped_files: Vec<PathBuf>,
    /// Wayland 原生拖放接收端（winit 0.30 Wayland 后端不派发 DroppedFile）
    #[cfg(target_os = "linux")]
    wayland_dnd: Option<crate::wayland_dnd::WaylandDnd>,
    window: Option<WindowRuntime>,
    ui_state: Option<Box<UiState>>,
    /// M1 恒为 false（托盘 M5 才接入）
    #[allow(dead_code)]
    tray_attached: bool,
    /// egui 的延迟重绘截止时间（Toast 淡出、模态/加载动画等）。
    repaint_deadline: Option<Instant>,
}

impl Shell {
    /// 创建 Shell：构造 `egui::Context` 并**在 Painter 之前**注册系统默认字体（含 CJK fallback）。
    pub fn new(backend: Arc<dyn Backend>, proxy: EventLoopProxy<ShellEvent>) -> Self {
        let egui_ctx = egui::Context::default();
        if let Err(e) = register_system_fonts(&egui_ctx) {
            eprintln!("karst-shell: 注册系统字体失败：{e}");
        }
        Self {
            egui_ctx,
            backend,
            proxy,
            pending_dropped_files: Vec::new(),
            #[cfg(target_os = "linux")]
            wayland_dnd: None,
            window: None,
            ui_state: None,
            tray_attached: false,
            repaint_deadline: None,
        }
    }

    /// 渲染并处理一帧。
    fn render_frame(&mut self) {
        let Some(rt) = self.window.as_mut() else {
            return;
        };
        let Some(ui_state) = self.ui_state.as_mut() else {
            return;
        };

        // egui 输入（窗口事件已由 egui-winit 累积）；Wayland 拖放路径以 DroppedFile 注入
        let mut raw_input = rt.egui_state.take_egui_input(&rt.window);
        for path in self.pending_dropped_files.drain(..) {
            raw_input
                .dropped_files
                .push(Arc::new(ShellDroppedFile { path }));
        }
        let backend = &self.backend;
        let egui_ctx = &self.egui_ctx;
        let full_output = egui_ctx.run_pass(raw_input, |ctx| {
            karst_ui::render(ctx, backend, ui_state);
        });

        // 平台输出（剪贴板/IME 等）
        rt.egui_state
            .handle_platform_output(&rt.window, full_output.platform_output);

        let pixels_per_point = full_output.pixels_per_point;
        let repaint_delay = full_output
            .viewport_output
            .get(&ViewportId::ROOT)
            .map(|v| v.repaint_delay)
            .unwrap_or(Duration::MAX);

        // 三角化 + 上屏（textures_delta 必须交给 paint_and_update_textures 消费，
        // 否则 TexturesDelta 在 Drop 时 debug panic）
        let primitives = egui_ctx.tessellate(full_output.shapes, pixels_per_point);
        let mut textures_delta = full_output.textures_delta;
        let large_texture_upload = textures_delta
            .set
            .values()
            .flatten()
            .any(|delta| delta.image.width() * delta.image.height() * 4 >= 256 * 1024);
        let clear_color = [0.0, 0.0, 0.0, 0.0];
        rt.renderer.paint_and_update_textures(
            ROOT_VIEWPORT,
            pixels_per_point,
            clear_color,
            &primitives,
            &mut textures_delta,
            Vec::new(),
            &rt.window,
        );
        if large_texture_upload {
            trim_allocator_after_large_upload();
        }

        let request_now = should_request_redraw(repaint_delay);
        let next_repaint_deadline = delayed_repaint_deadline(repaint_delay, Instant::now());
        if request_now {
            rt.window.request_redraw();
        }
        self.repaint_deadline = next_repaint_deadline;
    }

    /// 关闭流程：`ui.flush(&backend)` → 成功退出；失败保留窗口并显示错误。
    fn handle_close_requested(&mut self, event_loop: &ActiveEventLoop) {
        let flush_result = match self.ui_state.as_mut() {
            Some(ui) => ui.flush(&self.backend),
            None => Ok(()),
        };
        match flush_result {
            Ok(()) => event_loop.exit(),
            Err(e) => {
                eprintln!("karst-shell: 关闭前 flush 失败，保留窗口：{e}");
                if let Some(ui) = self.ui_state.as_mut() {
                    ui.show_error(format!("保存失败，窗口保持打开：{e}"));
                }
                if let Some(rt) = self.window.as_ref() {
                    rt.window.request_redraw();
                }
            }
        }
    }
}

impl ApplicationHandler<ShellEvent> for Shell {
    /// 窗口创建入口（Wayland 下 `resumed` 可能多次触发：已有窗口则忽略）。
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // 窗口尺寸来自 session（缺省 1000×700）
        let window_size: WindowSession = match self.backend.load_session(karst_ui::WINDOW_ID) {
            Ok(Some(session)) => session.window,
            _ => WindowSession::default(),
        };
        match WindowRuntime::create(event_loop, &self.egui_ctx, &window_size) {
            Ok(rt) => {
                eprintln!("karst-shell: 渲染后端：{}", rt.renderer.backend_name());
                // WindowHostImpl 通过 karst_ui::WindowHost（re-export）实现 trait
                let host: Arc<dyn WindowHost> = Arc::new(WindowHostImpl::new(rt.window.clone()));
                let ui_state = karst_ui::init_async(&self.backend, host);
                #[cfg(target_os = "linux")]
                {
                    self.wayland_dnd =
                        crate::wayland_dnd::WaylandDnd::new(&rt.window, self.proxy.clone());
                }
                self.window = Some(rt);
                self.ui_state = Some(Box::new(ui_state));
                if let Some(rt) = self.window.as_ref() {
                    rt.window.request_redraw();
                }
            }
            Err(e) => {
                eprintln!("karst-shell: 创建窗口/渲染器失败，退出：{e}");
                eprintln!(
                    "karst-shell: 可尝试 WINIT_UNIX_BACKEND=x11；并检查显卡驱动 / OpenGL 安装"
                );
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        // 关闭按钮：M1 无托盘环境路径 = flush 后退出应用（保留窗口 on 失败）
        if matches!(event, WindowEvent::CloseRequested) {
            self.handle_close_requested(event_loop);
            return;
        }

        // 先交给 egui-winit（除 CloseRequested 外的全部事件）
        let response = {
            let Some(rt) = self.window.as_mut() else {
                return;
            };
            let response = rt.egui_state.on_window_event(&rt.window, &event);
            if let WindowEvent::Resized(size) = &event
                && let (Some(w), Some(h)) = (
                    std::num::NonZeroU32::new(size.width),
                    std::num::NonZeroU32::new(size.height),
                )
            {
                rt.renderer.on_window_resized(ROOT_VIEWPORT, w, h);
            }
            response
        };

        if matches!(&event, WindowEvent::RedrawRequested) {
            self.render_frame();
        } else if should_request_redraw_for_event(&event, response.repaint)
            && let Some(rt) = self.window.as_ref()
        {
            rt.window.request_redraw();
        }
        #[cfg(target_os = "linux")]
        if let Some(dnd) = self.wayland_dnd.as_mut() {
            dnd.dispatch();
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: ShellEvent) {
        match event {
            ShellEvent::Wake => {
                if let Some(rt) = self.window.as_ref() {
                    rt.window.request_redraw();
                }
            }
            ShellEvent::DroppedFiles(paths) => {
                self.pending_dropped_files.extend(paths);
                if let Some(rt) = self.window.as_ref() {
                    rt.window.request_redraw();
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Wayland 拖放事件与 winit 共用 wl_display 连接；winit 读取 socket 后事件会排队到
        // 我们的 guest 队列，这里周期派发（无事件时开销很小）。
        #[cfg(target_os = "linux")]
        if let Some(dnd) = self.wayland_dnd.as_mut() {
            dnd.dispatch();
        }
        // M2：自动保存定时器（`render` 每帧处理后台事件，这里不 `poll_events`——
        // 事件靠 `ShellEvent::Wake` 唤醒重绘后由 `render` 取走）

        // 1) 自动保存：UiState 合并 debounce 与失败重试 deadline
        let mut next_deadline: Option<Instant> = None;
        if let Some(ui) = self.ui_state.as_mut() {
            if let Some(deadline) = ui.next_auto_save_deadline() {
                if Instant::now() >= deadline {
                    if let Err(e) = ui.auto_save(&self.backend) {
                        ui.show_error(format!("自动保存失败：{e}"));
                    }
                }
                next_deadline = ui.next_auto_save_deadline();
            }
        }

        // 2) ControlFlow 优先级：立即重绘由 render_frame 直接 request_redraw；
        //    延迟重绘（Toast/动画/加载）与自动保存统一走 WaitUntil 定时唤醒。
        //    不能使用 egui_ctx.has_requested_repaint()：它对延迟重绘也返回 true，
        //    会导致 about_to_wait 每帧立即唤醒，CPU 空转。
        if let Some(repaint_at) = self.repaint_deadline {
            if Instant::now() >= repaint_at {
                self.repaint_deadline = None;
                if let Some(rt) = self.window.as_ref() {
                    rt.window.request_redraw();
                }
            } else {
                next_deadline = Some(match next_deadline {
                    Some(existing) => existing.min(repaint_at),
                    None => repaint_at,
                });
            }
        }
        if let Some(deadline) = next_deadline {
            event_loop.set_control_flow(ControlFlow::WaitUntil(deadline));
        } else {
            event_loop.set_control_flow(ControlFlow::Wait);
        }
    }
}

/// 启动应用：创建带 user event 的事件循环，构造 [`Shell`]，运行 `ApplicationHandler`。
///
/// `EventLoop::with_user_event().build()`（winit 0.30 的 builder；`build(&mut self)`）。
pub fn run(backend: Arc<dyn Backend>) -> Result<(), ShellError> {
    let mut builder = EventLoop::<ShellEvent>::with_user_event();
    let event_loop = builder.build()?;
    let proxy = event_loop.create_proxy();

    // M2：创建 Waker 并注入 Backend（后台任务完成后唤醒事件循环）
    let waker_proxy = proxy.clone();
    let waker: karst_ui::backend::Waker = Arc::new(move || {
        let _ = waker_proxy.send_event(ShellEvent::Wake);
    });
    backend.set_waker(waker);

    let mut shell = Shell::new(backend, proxy);
    event_loop.run_app(&mut shell)?;
    Ok(())
}

/// 注入 egui RawInput 的拖放文件（Wayland 桥接路径）。
#[derive(Debug)]
struct ShellDroppedFile {
    path: PathBuf,
}

impl egui::DroppedFile for ShellDroppedFile {
    fn path(&self) -> &Path {
        &self.path
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.path).map_err(|err| err.to_string())
    }
}

#[cfg(test)]
#[path = "shell_tests.rs"]
mod tests;
