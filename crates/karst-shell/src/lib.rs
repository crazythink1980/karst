//! `karst-shell`：winit 事件循环、窗口生命周期与平台适配（M2 实现）。
//!
//! 职责（DESIGN.md §4.2）：winit `ApplicationHandler`（[`Shell`]）、事件循环、窗口创建
//! （[`WindowRuntime`]：winit 窗口 + `egui-winit::State` + wgpu/glow `Renderer`）、
//! 系统默认字体注册（[`register_system_fonts`]，R4；含 CJK 回退）、
//! `WindowHostImpl`（实现 `karst_ui::WindowHost`）。
//!
//! M2 范围：单窗口、`ApplicationHandler`、`run_pass` 渲染、关闭前 `UiState::flush`
//! （冲突未解决时保留窗口）、`ShellEvent::Wake` 唤醒、自动保存/重试 deadline 驱动。
//! **不做**：托盘（tray-icon/ksni）、关闭到托盘、Wayland 销毁重建 + activation token、
//! 多窗口、全局快捷键（M5 平台收口）；[`renderer`] 支持 wgpu 失败时自动回退 glow（UOS/X11）。
//!
//! 依赖规则：只依赖 `karst-ui`（`Backend`/`UiState`/`WindowHost` re-export）与 `karst-core`，
//! 不依赖业务模块（vault/index/clipper/ai/sync），也不直接依赖 `karst-editor*`；
//! 不使用 eframe。

pub mod error;
pub mod fonts;
pub mod renderer;
pub mod shell;
#[cfg(target_os = "linux")]
mod wayland_dnd;
pub mod window;
pub mod window_host;

pub use error::ShellError;
pub use fonts::register_system_fonts;
pub use shell::{Shell, ShellEvent, run};
pub use window::WindowRuntime;
pub use window_host::WindowHostImpl;
