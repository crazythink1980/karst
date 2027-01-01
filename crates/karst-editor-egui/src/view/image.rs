//! 图片块渲染：本地图片解码/纹理缓存、宽高比布局与占位降级。

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, SystemTime};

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
    Ready {
        texture: TextureHandle,
        size: Vec2,
    },
    /// 本地图片已进入单线程后台解码队列，当前帧使用占位布局。
    Loading,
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

/// 本地图片源文件标识（mtime + 长度变化时缓存失效）。
#[derive(Clone, PartialEq, Eq)]
struct ImageSource {
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
}

struct ImageEntry {
    state: ImageState,
    pixels: usize,
    last_used: Cell<u64>,
    source: Option<ImageSource>,
}

#[derive(Clone)]
struct PendingLoad {
    generation: u64,
    source: ImageSource,
}

struct ImageLoader {
    jobs: Sender<ImageJob>,
    results: Receiver<ImageResult>,
}

struct ImageJob {
    url: String,
    path: PathBuf,
    generation: u64,
}

struct ImageResult {
    url: String,
    generation: u64,
    result: Result<DecodedImage, DecodeFailure>,
}

struct DecodedImage {
    color: ColorImage,
    size: Vec2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DecodeFailure {
    Missing,
    Failed,
}

/// 图片纹理缓存：按纹理数量与总像素预算做 LRU；被驱逐后滚回会重新加载。
///
/// 本地图片解码在单个后台线程（FIFO 队列、generation 取消）执行；主线程只做
/// `poll_results` 接收 + 上传纹理。缓存按 `(path, mtime, len)` 失效。
pub(crate) struct ImageCache {
    entries: HashMap<String, ImageEntry>,
    tick: Cell<u64>,
    total_pixels: usize,
    max_entries: usize,
    max_pixels: usize,
    loader: Option<ImageLoader>,
    pending: HashMap<String, PendingLoad>,
    next_generation: u64,
    #[cfg(test)]
    pub(crate) dispatched_jobs: usize,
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
            loader: None,
            pending: HashMap::new(),
            next_generation: 1,
            #[cfg(test)]
            dispatched_jobs: 0,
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
        self.pending.clear();
        // 丢弃发送端/接收端后后台线程在 recv/send 失败时自然退出，旧请求结果被丢弃。
        self.loader = None;
        self.next_generation = self.next_generation.wrapping_add(1);
        #[cfg(test)]
        {
            self.dispatched_jobs = 0;
        }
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

    #[cfg(test)]
    pub(crate) fn insert(&mut self, url: String, state: ImageState) {
        self.pending.remove(&url);
        self.set_state(&url, state, None);
    }

    fn set_state(&mut self, url: &str, state: ImageState, source: Option<ImageSource>) {
        let pixels = state.pixel_count();
        if let Some(old) = self.entries.remove(url) {
            self.total_pixels = self.total_pixels.saturating_sub(old.pixels);
        }
        let tick = self.next_tick();
        self.entries.insert(
            url.to_owned(),
            ImageEntry {
                state,
                pixels,
                last_used: Cell::new(tick),
                source,
            },
        );
        self.total_pixels = self.total_pixels.saturating_add(pixels);
        self.evict(url);
    }

    fn touch(&mut self, url: &str) -> &ImageState {
        let tick = self.next_tick();
        let entry = self
            .entries
            .get_mut(url)
            .expect("ensure 后应存在图片缓存项");
        entry.last_used.set(tick);
        &entry.state
    }

    /// 接收后台解码结果并在主线程上传纹理；返回是否有缓存项状态变化。
    pub(crate) fn poll_results(&mut self, ctx: &Context) -> bool {
        let Some(loader) = &self.loader else {
            return false;
        };
        let mut incoming = Vec::new();
        while let Ok(result) = loader.results.try_recv() {
            incoming.push(result);
        }
        let mut changed = false;
        for result in incoming {
            let Some(pending) = self.pending.get(&result.url).cloned() else {
                continue;
            };
            if pending.generation != result.generation {
                continue;
            }
            if !self
                .entries
                .get(&result.url)
                .is_some_and(|entry| matches!(entry.state, ImageState::Loading))
            {
                self.pending.remove(&result.url);
                continue;
            }
            self.pending.remove(&result.url);
            let state = match result.result {
                Ok(decoded) => ready_state(&result.url, decoded, ctx),
                Err(DecodeFailure::Missing) => ImageState::Missing,
                Err(DecodeFailure::Failed) => ImageState::Failed,
            };
            let source = match state {
                ImageState::Ready { .. } | ImageState::Failed => Some(pending.source),
                _ => None,
            };
            self.set_state(&result.url, state, source);
            changed = true;
        }
        changed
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
        // 即使调用方没有额外 poll，也先合并已完成的后台结果。
        let _ = self.poll_results(ctx);
        match resolve_target(root, url) {
            ImageTarget::Remote => {
                self.pending.remove(url);
                self.set_state(url, ImageState::Remote, None);
            }
            ImageTarget::Missing => {
                self.pending.remove(url);
                self.set_state(url, ImageState::Missing, None);
            }
            ImageTarget::Unresolved => {
                self.pending.remove(url);
                self.set_state(url, ImageState::Unresolved, None);
            }
            ImageTarget::Local(path) => {
                let source = std::fs::metadata(&path).ok().map(|metadata| ImageSource {
                    path: path.clone(),
                    modified: metadata.modified().ok(),
                    len: metadata.len(),
                });
                let Some(source) = source else {
                    self.pending.remove(url);
                    self.set_state(url, ImageState::Missing, None);
                    return self.touch(url);
                };
                if let Some(entry) = self.entries.get(url) {
                    match &entry.state {
                        ImageState::Loading => {
                            if self
                                .pending
                                .get(url)
                                .is_some_and(|pending| pending.source == source)
                            {
                                ctx.request_repaint_after(Duration::from_millis(16));
                                return self.touch(url);
                            }
                        }
                        _ if entry.source.as_ref() == Some(&source) => {
                            // (path, mtime, len) 未变化：命中缓存，不重复解码。
                            return self.touch(url);
                        }
                        _ => {}
                    }
                }

                // 源文件新建/变化：generation 递增，旧结果即使晚到也会被丢弃。
                let generation = self.next_generation;
                self.next_generation = self.next_generation.wrapping_add(1);
                self.pending.insert(
                    url.to_owned(),
                    PendingLoad {
                        generation,
                        source: source.clone(),
                    },
                );
                self.set_state(url, ImageState::Loading, Some(source));
                if self.loader.is_none() {
                    self.loader = spawn_loader();
                }
                let mut dispatched = false;
                if let Some(loader) = &self.loader {
                    let job = ImageJob {
                        url: url.to_owned(),
                        path: path.clone(),
                        generation,
                    };
                    if loader.jobs.send(job).is_ok() {
                        dispatched = true;
                        #[cfg(test)]
                        {
                            self.dispatched_jobs += 1;
                        }
                        ctx.request_repaint_after(Duration::from_millis(16));
                    } else {
                        self.loader = None;
                    }
                }
                if !dispatched {
                    // 极端情况下后台线程创建/投递失败：退回同步解码，保证仍可显示。
                    self.pending.remove(url);
                    let state = match decode_file(&path) {
                        Ok(decoded) => ready_state(url, decoded, ctx),
                        Err(DecodeFailure::Missing) => ImageState::Missing,
                        Err(DecodeFailure::Failed) => ImageState::Failed,
                    };
                    let source = match state {
                        ImageState::Ready { .. } | ImageState::Failed => {
                            self.entries.get(url).and_then(|entry| entry.source.clone())
                        }
                        _ => None,
                    };
                    self.set_state(url, state, source);
                }
            }
        }
        self.touch(url)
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

/// 后台线程：读取/解码/降采样为可直接上传纹理的 `ColorImage`。
fn decode_file(path: &Path) -> Result<DecodedImage, DecodeFailure> {
    let bytes = std::fs::read(path).map_err(|_| DecodeFailure::Missing)?;
    let decoded = image::load_from_memory(&bytes).map_err(|_| DecodeFailure::Failed)?;
    // 压缩字节不再需要；提前释放，避免和高分辨率 RGBA 同时驻留。
    drop(bytes);
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 {
        return Err(DecodeFailure::Failed);
    }
    let (target_width, target_height) = fit_texture_dimensions(width, height);
    // 降采样前先按源通道格式缩放，避免常见 RGB PNG 先扩成整张 RGBA 再缩小。
    let rgba = resize_to_rgba(decoded, target_width, target_height);
    let color = ColorImage::from_rgba_unmultiplied(
        [target_width as usize, target_height as usize],
        rgba.as_raw(),
    );
    Ok(DecodedImage {
        color,
        size: Vec2::new(width as f32, height as f32),
    })
}

fn ready_state(url: &str, decoded: DecodedImage, ctx: &Context) -> ImageState {
    let texture = ctx.load_texture(
        format!("karst-image:{url}"),
        decoded.color,
        TextureOptions::LINEAR,
    );
    ImageState::Ready {
        texture,
        // 布局/显示使用原图比例；纹理本身可能已按最大边长降采样。
        size: decoded.size,
    }
}

fn spawn_loader() -> Option<ImageLoader> {
    let (job_tx, job_rx) = mpsc::channel::<ImageJob>();
    let (result_tx, result_rx) = mpsc::channel::<ImageResult>();
    let spawned = thread::Builder::new()
        .name("karst-image-decode".to_owned())
        .spawn(move || {
            while let Ok(job) = job_rx.recv() {
                let result = decode_file(&job.path);
                if result_tx
                    .send(ImageResult {
                        url: job.url,
                        generation: job.generation,
                        result,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
    spawned.ok().map(|_| ImageLoader {
        jobs: job_tx,
        results: result_rx,
    })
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
                Some(ImageState::Loading) => "图片加载中…",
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
