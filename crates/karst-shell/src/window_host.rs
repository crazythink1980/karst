//! `WindowHostImpl`：`karst-ui::WindowHost`（re-export 自 `karst-editor-egui`）的 winit 实现。
//!
//! `karst-shell` 只通过 `karst_ui::WindowHost` 使用 trait（不直接依赖 `karst-editor-egui`）。
//! 坐标约定：`set_ime_cursor_area` 的 `pos/size` 为 **逻辑像素**、相对窗口客户区左上角
//! （egui 的 `Pos2`/`Vec2` 是逻辑点，直接转 f64）；`window_size` 返回**逻辑像素**
//! （物理像素 ÷ `scale_factor`）。

use std::sync::{Arc, Mutex};

use egui::{Pos2, Vec2};
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::window::Window;

/// 包装真实 winit 窗口的 `WindowHost` 实现（由 `karst-shell::resumed` 创建并注入 `karst-ui::init`）。
pub struct WindowHostImpl {
    window: Arc<Window>,
    /// 上一次发送给 winit 的 IME 候选框区域（量化到逻辑整数像素）。
    ///
    /// Wayland/IME 在每次 `set_cursor_rectangle` 后可能回发 `Ime::Preedit("")`；
    /// 如果每帧无条件发送，会形成“设置候选框 → Ime 事件 → 立即重绘 → 再设置”的
    /// 自激循环。只在区域实际变化时转发。
    ime_cursor_area: ImeAreaCache,
}

/// 用系统默认程序打开 URL（Linux: xdg-open；Windows: cmd /C start；macOS: open）。
pub(crate) fn open_url_with_system(url: &str) -> Result<(), String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("链接为空".to_owned());
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("打开链接失败：{e}"))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(|e| format!("打开链接失败：{e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("打开链接失败：{e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
    {
        let _ = url;
        Err("当前平台暂不支持打开链接".to_owned())
    }
}

impl WindowHostImpl {
    pub fn new(window: Arc<Window>) -> Self {
        Self {
            window,
            ime_cursor_area: ImeAreaCache::default(),
        }
    }
}

/// 把逻辑坐标的候选框区域量化为 winit/IME 实际使用的整数像素键。
pub(crate) fn ime_area_key(pos: Pos2, size: Vec2) -> (i32, i32, i32, i32) {
    (
        pos.x.round() as i32,
        pos.y.round() as i32,
        size.x.round().max(1.0) as i32,
        size.y.round().max(1.0) as i32,
    )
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

/// 只有候选框区域变化时才转发给 winit，避免 Wayland IME 回发 Preedit 形成重绘循环。
#[derive(Default)]
pub(crate) struct ImeAreaCache {
    last: Mutex<Option<(i32, i32, i32, i32)>>,
}

impl ImeAreaCache {
    pub(crate) fn changed(&self, pos: Pos2, size: Vec2) -> bool {
        let key = ime_area_key(pos, size);
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *last == Some(key) {
            false
        } else {
            *last = Some(key);
            true
        }
    }
}

impl karst_ui::WindowHost for WindowHostImpl {
    fn set_ime_allowed(&self, allowed: bool) {
        self.window.set_ime_allowed(allowed);
    }

    fn set_ime_cursor_area(&self, pos: Pos2, size: Vec2) {
        if !self.ime_cursor_area.changed(pos, size) {
            return;
        }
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

    fn open_url(&self, url: &str) -> Result<(), String> {
        open_url_with_system(url)
    }
}

#[cfg(test)]
#[path = "window_host_tests.rs"]
mod tests;
