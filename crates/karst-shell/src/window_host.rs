//! `WindowHostImpl`：`karst-ui::WindowHost`（re-export 自 `karst-editor-egui`）的 winit 实现。
//!
//! `karst-shell` 只通过 `karst_ui::WindowHost` 使用 trait（不直接依赖 `karst-editor-egui`）。
//! 坐标约定：`set_ime_cursor_area` 的 `pos/size` 为 **逻辑像素**、相对窗口客户区左上角
//! （egui 的 `Pos2`/`Vec2` 是逻辑点，直接转 f64）；`window_size` 返回**逻辑像素**
//! （物理像素 ÷ `scale_factor`）。

use std::sync::Arc;

use egui::{Pos2, Vec2};
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::window::Window;

/// 包装真实 winit 窗口的 `WindowHost` 实现（由 `karst-shell::resumed` 创建并注入 `karst-ui::init`）。
pub struct WindowHostImpl {
    window: Arc<Window>,
}

impl WindowHostImpl {
    pub fn new(window: Arc<Window>) -> Self {
        Self { window }
    }
}

/// 物理像素尺寸 → 逻辑像素尺寸（`scale_factor <= 0` 或非有限时按 1.0 处理）。
pub(crate) fn to_logical_size(width_px: u32, height_px: u32, scale_factor: f64) -> (f32, f32) {
    let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    (
        width_px as f32 / scale as f32,
        height_px as f32 / scale as f32,
    )
}

impl karst_ui::WindowHost for WindowHostImpl {
    fn set_ime_allowed(&self, allowed: bool) {
        self.window.set_ime_allowed(allowed);
    }

    fn set_ime_cursor_area(&self, pos: Pos2, size: Vec2) {
        // egui 逻辑点 → winit 逻辑像素（相对窗口客户区）
        self.window.set_ime_cursor_area(
            LogicalPosition::new(pos.x as f64, pos.y as f64),
            LogicalSize::new(size.x as f64, size.y as f64),
        );
    }

    fn window_size(&self) -> (f32, f32) {
        let phys = self.window.inner_size();
        to_logical_size(phys.width, phys.height, self.window.scale_factor())
    }
}

#[cfg(test)]
#[path = "window_host_tests.rs"]
mod tests;
