//! `ShellError`：`karst-shell` 的错误类型（手写）。

use std::fmt;

/// shell 层错误。
#[derive(Debug)]
pub enum ShellError {
    /// 事件循环创建/运行失败（winit）
    EventLoop(String),
    /// 创建窗口失败（winit `ActiveEventLoop::create_window`）
    WindowCreate(String),
    /// wgpu 初始化/设置窗口表面失败（`Painter::set_window`）
    WgpuInit(String),
    /// auto 模式下 wgpu 与 glow 均初始化失败；分别保留两边错误。
    RendererInit { wgpu: String, glow: String },
}

impl fmt::Display for ShellError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoop(msg) => write!(f, "事件循环失败：{msg}"),
            Self::WindowCreate(msg) => write!(f, "创建窗口失败：{msg}"),
            Self::WgpuInit(msg) => write!(f, "wgpu 初始化失败：{msg}"),
            Self::RendererInit { wgpu, glow } => {
                write!(f, "渲染器初始化失败（wgpu：{wgpu}；glow：{glow}）")
            }
        }
    }
}

impl std::error::Error for ShellError {}

impl From<winit::error::EventLoopError> for ShellError {
    fn from(e: winit::error::EventLoopError) -> Self {
        Self::EventLoop(e.to_string())
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
