//! 图片块渲染：本地图片解码/纹理缓存、宽高比布局与占位降级。

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use egui::{
    Color32, ColorImage, Context, Painter, Pos2, Rect, TextureHandle, TextureOptions, Vec2,
};
use image::GenericImageView;
use karst_core::{Block, BlockKind};
use karst_editor::{BlockLayout, Style};
use karst_markdown::{InlineRunKind, parse_inline};

use crate::measurer::layout_galley;
use crate::rendered::RenderPalette;

/// 单张图片的缓存状态（按 URL 缓存）。
#[derive(Clone)]
pub(crate) enum ImageState {
    Ready { texture: TextureHandle, size: Vec2 },
    Missing,
    Unresolved,
    Remote,
    Failed,
}

impl ImageState {
    fn pixel_count(&self) -> usize {
        match self {
            ImageState::Ready { texture, .. } => {
                let [width, height] = texture.size();
                width.saturating_mul(height)
            }
            _ => 0,
        }
    }
}

const IMAGE_CACHE_MAX_ENTRIES: usize = 32;
/// 约 64MB RGBA8 纹理（4 字节/像素）的像素预算。
const IMAGE_CACHE_MAX_PIXELS: usize = 16 * 1024 * 1024;
/// 单张纹理上传前的最大边长；编辑器正文通常远小于该尺寸，显示时等比拉伸即可。
/// 避免 4K/8K 截图以原始分辨率常驻纹理内存，也缩短首次上传时间。
const IMAGE_TEXTURE_MAX_SIDE: u32 = 2048;

struct ImageEntry {
    state: ImageState,
    pixels: usize,
    last_used: Cell<u64>,
}

/// 图片纹理缓存：按纹理数量与总像素预算做 LRU；被驱逐后滚回会重新加载。
pub(crate) struct ImageCache {
    entries: HashMap<String, ImageEntry>,
    tick: Cell<u64>,
    total_pixels: usize,
    max_entries: usize,
    max_pixels: usize,
}

impl ImageCache {
    pub(crate) fn new() -> Self {
        Self::with_limits(IMAGE_CACHE_MAX_ENTRIES, IMAGE_CACHE_MAX_PIXELS)
    }

    pub(crate) fn with_limits(max_entries: usize, max_pixels: usize) -> Self {
        Self {
            entries: HashMap::new(),
            tick: Cell::new(0),
            total_pixels: 0,
            max_entries: max_entries.max(1),
            max_pixels: max_pixels.max(1),
        }
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.total_pixels = 0;
        self.tick.set(0);
    }

    fn next_tick(&self) -> u64 {
        let tick = self.tick.get().saturating_add(1);
        self.tick.set(tick);
        tick
    }

    /// 读取图片状态并标记最近使用（用于绘制路径）。
    pub(crate) fn get(&self, url: &str) -> Option<&ImageState> {
        let entry = self.entries.get(url)?;
        entry.last_used.set(self.next_tick());
        Some(&entry.state)
    }

    pub(crate) fn insert(&mut self, url: String, state: ImageState) {
        let pixels = state.pixel_count();
        if let Some(old) = self.entries.remove(&url) {
            self.total_pixels = self.total_pixels.saturating_sub(old.pixels);
        }
        let tick = self.next_tick();
        self.entries.insert(
            url.clone(),
            ImageEntry {
                state,
                pixels,
                last_used: Cell::new(tick),
            },
        );
        self.total_pixels = self.total_pixels.saturating_add(pixels);
        self.evict(&url);
    }

    fn evict(&mut self, keep: &str) {
        while self.entries.len() > self.max_entries || self.total_pixels > self.max_pixels {
            let Some(candidate) = self
                .entries
                .iter()
                .filter(|(key, _)| key.as_str() != keep)
                .min_by_key(|(_, entry)| entry.last_used.get())
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(entry) = self.entries.remove(&candidate) {
                self.total_pixels = self.total_pixels.saturating_sub(entry.pixels);
            }
        }
    }

    fn ensure(&mut self, root: Option<&Path>, url: &str, ctx: &Context) -> &ImageState {
        if !self.entries.contains_key(url) {
            let state = match resolve_target(root, url) {
                ImageTarget::Remote => ImageState::Remote,
                ImageTarget::Missing => ImageState::Missing,
                ImageTarget::Unresolved => ImageState::Unresolved,
                ImageTarget::Local(path) => load_image(&path, url, ctx),
            };
            self.insert(url.to_owned(), state);
        }
        let tick = self.next_tick();
        let entry = self
            .entries
            .get_mut(url)
            .expect("ensure 后应存在图片缓存项");
        entry.last_used.set(tick);
        &entry.state
    }
}

enum ImageTarget {
    Local(PathBuf),
    Remote,
    Missing,
    Unresolved,
}

/// 从图片块取得 `(url, alt)`：优先解析块内保留的 Markdown 源码，保证源码编辑后
/// 离开当前块时渲染能跟随最新内容；源码为空时回退到 `BlockKind::Image` 字段。
pub(crate) fn block_image_data(block: &Block) -> Option<(String, String)> {
    let BlockKind::Image { url, alt } = &block.kind else {
        return None;
    };
    let source = block.text.trim();
    if !source.is_empty() {
        let runs = parse_inline(source);
        if let Some(run) = runs.iter().find(|run| run.kind == InlineRunKind::Image)
            && let Some(image) = &run.image
        {
            return Some((image.url.clone(), image.alt.clone()));
        }
    }
    Some((url.clone(), alt.clone()))
}

fn resolve_target(root: Option<&Path>, url: &str) -> ImageTarget {
    let url = url.trim();
    if url.is_empty() {
        return ImageTarget::Missing;
    }
    if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("data:") {
        return ImageTarget::Remote;
    }
    let path = Path::new(url);
    if path.is_absolute() {
        return ImageTarget::Local(path.to_path_buf());
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return ImageTarget::Missing;
    }
    match root {
        Some(root) => ImageTarget::Local(root.join(path)),
        None => ImageTarget::Unresolved,
    }
}

fn fit_texture_dimensions(width: u32, height: u32) -> (u32, u32) {
    if width <= IMAGE_TEXTURE_MAX_SIDE && height <= IMAGE_TEXTURE_MAX_SIDE {
        return (width, height);
    }
    let scale = IMAGE_TEXTURE_MAX_SIDE as f32 / width.max(height) as f32;
    let target_width = ((width as f32 * scale).round() as u32).clamp(1, IMAGE_TEXTURE_MAX_SIDE);
    let target_height = ((height as f32 * scale).round() as u32).clamp(1, IMAGE_TEXTURE_MAX_SIDE);
    (target_width, target_height)
}

fn resize_to_rgba(
    decoded: image::DynamicImage,
    target_width: u32,
    target_height: u32,
) -> image::RgbaImage {
    let (width, height) = decoded.dimensions();
    if target_width == width && target_height == height {
        return decoded.into_rgba8();
    }
    match decoded {
        image::DynamicImage::ImageRgb8(rgb) => {
            let resized = image::imageops::resize(
                &rgb,
                target_width,
                target_height,
                image::imageops::FilterType::Triangle,
            );
            image::DynamicImage::ImageRgb8(resized).into_rgba8()
        }
        image::DynamicImage::ImageRgba8(rgba) => image::imageops::resize(
            &rgba,
            target_width,
            target_height,
            image::imageops::FilterType::Triangle,
        ),
        other => {
            let rgba = other.into_rgba8();
            image::imageops::resize(
                &rgba,
                target_width,
                target_height,
                image::imageops::FilterType::Triangle,
            )
        }
    }
}

fn load_image(path: &Path, url: &str, ctx: &Context) -> ImageState {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(_) => return ImageState::Missing,
    };
    let decoded = match image::load_from_memory(&bytes) {
        Ok(decoded) => decoded,
        Err(_) => return ImageState::Failed,
    };
    // 压缩字节不再需要；提前释放，避免和高分辨率 RGBA 同时驻留。
    drop(bytes);
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 {
        return ImageState::Failed;
    }
    let (target_width, target_height) = fit_texture_dimensions(width, height);
    // 降采样前先按源通道格式缩放，避免常见 RGB PNG 先扩成整张 RGBA 再缩小。
    let rgba = resize_to_rgba(decoded, target_width, target_height);
    let color_image = ColorImage::from_rgba_unmultiplied(
        [target_width as usize, target_height as usize],
        rgba.as_raw(),
    );
    // ColorImage 已拥有像素；在上传前释放 RGBA 中间缓冲，降低峰值。
    drop(rgba);
    let texture = ctx.load_texture(
        format!("karst-image:{url}"),
        color_image,
        TextureOptions::LINEAR,
    );
    ImageState::Ready {
        texture,
        // 布局/显示使用原图比例；纹理本身可能已按最大边长降采样。
        size: Vec2::new(width as f32, height as f32),
    }
}

/// 确保 URL 对应的图片状态已加载并缓存；返回缓存中的状态。
pub(crate) fn ensure_image_state<'a>(
    cache: &'a mut ImageCache,
    root: Option<&Path>,
    url: &str,
    ctx: &Context,
) -> &'a ImageState {
    cache.ensure(root, url, ctx)
}

/// 图片内容高度（不含块尾间距）：按可用宽度等比缩放；占位状态固定约 3 行高。
pub(crate) fn image_content_height(state: &ImageState, width: f32, style: &Style) -> f32 {
    match state {
        ImageState::Ready { size, .. } if size.x > 0.0 => {
            let display_width = size.x.min(width.max(1.0));
            (size.y * (display_width / size.x)).max(1.0)
        }
        _ => style.line_height * 3.0,
    }
}

/// 图片块的布局：无文本行盒（图片自绘），高度按纹理宽高比或占位高度计算。
pub(crate) fn image_block_layout(state: &ImageState, width: f32, style: &Style) -> BlockLayout {
    BlockLayout {
        height: image_content_height(state, width, style) + style.paragraph_gap,
        lines: Vec::new(),
        width,
    }
}

/// 绘制非当前图片块：本地图片画纹理；缺失/未解析/远程/解码失败画占位卡片。
#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_image_block(
    painter: &Painter,
    block: &Block,
    layout: &BlockLayout,
    pos: Pos2,
    cache: &ImageCache,
    style: &Style,
    palette: &RenderPalette,
    selected: bool,
) {
    let Some((url, alt)) = block_image_data(block) else {
        return;
    };
    let available_width = layout.width.max(1.0);
    let content_height = (layout.height - style.paragraph_gap).max(style.line_height);
    let highlight_rect = match cache.get(&url) {
        Some(ImageState::Ready { texture, size }) if size.x > 0.0 => {
            let display_width = size.x.min(available_width);
            let display_height = size.y * (display_width / size.x);
            let rect = Rect::from_min_size(pos, egui::vec2(display_width, display_height));
            painter.image(
                texture.id(),
                rect,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            rect
        }
        other => {
            let status = match other {
                Some(ImageState::Remote) => "远程图片默认关闭（M4 支持 opt-in）",
                Some(ImageState::Failed) => "无法解码图片",
                Some(ImageState::Unresolved) => "未找到附件目录",
                _ => "图片缺失",
            };
            let rect = Rect::from_min_size(pos, egui::vec2(available_width, content_height));
            painter.rect_filled(rect, 6.0, palette.code_bg);
            painter.rect_stroke(
                rect,
                6.0,
                egui::Stroke::new(1.0, palette.border),
                egui::StrokeKind::Inside,
            );
            let title = if alt.trim().is_empty() {
                "图片".to_owned()
            } else {
                alt.trim().to_owned()
            };
            let text = format!("{title}\n{status}");
            let galley = layout_galley(
                painter.ctx(),
                &text,
                egui::FontId::proportional(style.font_size),
                style.line_height,
                (available_width - 16.0).max(1.0),
                palette.text_secondary,
            );
            let text_pos = egui::pos2(
                rect.left() + 8.0,
                rect.top() + ((content_height - galley.size().y) * 0.5).max(4.0),
            );
            painter.galley(text_pos, galley, palette.text_secondary);
            rect
        }
    };
    if selected {
        painter.rect_stroke(
            highlight_rect.expand(1.0),
            4.0,
            egui::Stroke::new(1.5, palette.accent),
            egui::StrokeKind::Inside,
        );
    }
}
