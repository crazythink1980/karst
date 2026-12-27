//! 剪藏 HTML 图片本地化（M6c）。
//!
//! 流程：扫描 HTML 中的 `<img>`（含懒加载 `data-src`/`srcset`）→ 校验并下载远程图片
//! （仅 http/https、禁止内网/回环、大小/数量/超时上限）→ 通过 `ClipSink::store_image`
//! 写入 Karst 附件（内容寻址）→ 把标签 `src` 改写为本地 `attachments/<hash>.<ext>`。
//! 失败、超限或非 PNG/JPEG 时保留/回退原远程 URL，不阻塞剪藏落盘。

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use reqwest::Url;
use reqwest::redirect::Policy;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tracing::{debug, info, warn};

use crate::sink::ClipSink;

pub(crate) const MAX_CLIP_IMAGES: usize = 20;
pub(crate) const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const MAX_TOTAL_IMAGE_BYTES: usize = 30 * 1024 * 1024;
const MAX_IMAGE_PIXELS: u64 = 50_000_000;
const IMAGE_TIMEOUT: Duration = Duration::from_secs(5);
const TOTAL_BUDGET: Duration = Duration::from_secs(12);
const MAX_REDIRECTS: usize = 5;
const CONCURRENCY: usize = 3;

#[derive(Clone)]
pub(crate) struct ImageDownloader {
    client: Option<reqwest::Client>,
    allow_private: bool,
}

impl ImageDownloader {
    pub(crate) fn new() -> Self {
        Self::build(false)
    }

    #[cfg(test)]
    fn new_for_test_allow_private() -> Self {
        Self::build(true)
    }

    fn build(allow_private: bool) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(concat!("Karst/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(3))
            .redirect(Policy::none())
            .build()
            .map_err(|err| warn!(error = %err, "karst-clipper: build image HTTP client failed"))
            .ok();
        Self {
            client,
            allow_private,
        }
    }
}

struct DownloadedImage {
    bytes: Vec<u8>,
    ext: &'static str,
}

struct ImgTag {
    start: usize,
    end: usize,
    attrs: Vec<(String, Option<String>)>,
    resolved: Option<String>,
}

/// 把 HTML 正文中的图片下载到本地附件，并改写 `<img src>`。
pub(crate) async fn localize_html_images(
    html: &str,
    base_url: Option<&str>,
    sink: &dyn ClipSink,
    downloader: &ImageDownloader,
) -> String {
    let base = base_url.and_then(|raw| Url::parse(raw.trim()).ok());
    let tags = scan_img_tags(html, base.as_ref());
    if tags.is_empty() {
        return html.to_owned();
    }

    let mut seen = HashSet::new();
    let mut sources = Vec::new();
    for tag in &tags {
        let Some(src) = tag.resolved.as_deref() else {
            continue;
        };
        if seen.len() >= MAX_CLIP_IMAGES {
            break;
        }
        if seen.insert(src.to_owned()) {
            sources.push(src.to_owned());
        }
    }

    let mut downloaded: HashMap<String, DownloadedImage> = HashMap::new();
    let mut total_bytes = 0usize;
    let mut remote_urls = Vec::new();
    for source in &sources {
        if source.starts_with("data:") {
            if let Some(image) = decode_data_image(source)
                && total_bytes.saturating_add(image.bytes.len()) <= MAX_TOTAL_IMAGE_BYTES
            {
                total_bytes += image.bytes.len();
                downloaded.insert(source.clone(), image);
            }
        } else {
            remote_urls.push(source.clone());
        }
    }
    if !remote_urls.is_empty() {
        let results = fetch_remote_images(downloader, &remote_urls).await;
        for (url, image) in results {
            if total_bytes.saturating_add(image.bytes.len()) <= MAX_TOTAL_IMAGE_BYTES {
                total_bytes += image.bytes.len();
                downloaded.insert(url, image);
            }
        }
    }

    let mut local_paths: HashMap<String, String> = HashMap::new();
    for source in &sources {
        let Some(image) = downloaded.get(source) else {
            continue;
        };
        match sink.store_image(&image.bytes, image.ext) {
            Ok(path) => {
                local_paths.insert(source.clone(), path);
            }
            Err(err) => debug!(error = %err, "karst-clipper: store clipped image failed"),
        }
    }
    if !sources.is_empty() {
        info!(
            localized = local_paths.len(),
            kept_remote = sources.len().saturating_sub(local_paths.len()),
            "karst-clipper: clip images processed"
        );
    }

    let mut out = html.to_owned();
    for tag in tags.iter().rev() {
        let Some(src) = tag.resolved.as_deref() else {
            continue;
        };
        if let Some(local) = local_paths.get(src) {
            let replacement = rebuild_img_tag(&tag.attrs, local);
            out.replace_range(tag.start..tag.end, &replacement);
        } else if src.starts_with("http://") || src.starts_with("https://") {
            // 懒加载原 src 可能是占位符；下载失败时统一回退为解析后的远程 URL。
            let replacement = rebuild_img_tag(&tag.attrs, src);
            if replacement != html[tag.start..tag.end] {
                out.replace_range(tag.start..tag.end, &replacement);
            }
        }
    }
    out
}

async fn fetch_remote_images(
    downloader: &ImageDownloader,
    urls: &[String],
) -> HashMap<String, DownloadedImage> {
    let mut results = HashMap::new();
    if urls.is_empty() || downloader.client.is_none() {
        return results;
    }
    let semaphore = Arc::new(Semaphore::new(CONCURRENCY));
    let total_bytes = Arc::new(AtomicUsize::new(0));
    let mut set = JoinSet::new();
    for url in urls {
        let url = url.clone();
        let downloader = downloader.clone();
        let semaphore = semaphore.clone();
        set.spawn(async move {
            let Ok(_permit) = semaphore.acquire_owned().await else {
                return (url, Err("image concurrency closed".to_owned()));
            };
            let result = downloader.fetch_remote(&url).await;
            (url, result)
        });
    }
    let deadline = tokio::time::Instant::now() + TOTAL_BUDGET;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            set.abort_all();
            break;
        }
        match tokio::time::timeout(remaining, set.join_next()).await {
            Ok(Some(Ok((url, Ok(image))))) => {
                let len = image.bytes.len();
                let prev = total_bytes.fetch_add(len, Ordering::SeqCst);
                if prev.saturating_add(len) <= MAX_TOTAL_IMAGE_BYTES {
                    results.insert(url, image);
                } else {
                    total_bytes.fetch_sub(len, Ordering::SeqCst);
                }
            }
            Ok(Some(Ok(_))) | Ok(Some(Err(_))) => {}
            Ok(None) => break,
            Err(_) => {
                set.abort_all();
                break;
            }
        }
    }
    results
}

impl ImageDownloader {
    async fn fetch_remote(&self, url: &str) -> Result<DownloadedImage, String> {
        let Some(client) = self.client.as_ref() else {
            return Err("http client unavailable".to_owned());
        };
        tokio::time::timeout(IMAGE_TIMEOUT, self.fetch_remote_inner(client, url))
            .await
            .map_err(|_| "image download timeout".to_owned())?
    }

    async fn fetch_remote_inner(
        &self,
        client: &reqwest::Client,
        url: &str,
    ) -> Result<DownloadedImage, String> {
        let mut current = Url::parse(url).map_err(|_| "invalid image URL".to_owned())?;
        for redirect in 0..=MAX_REDIRECTS {
            self.validate_public_url(&current).await?;
            let mut response = client
                .get(current.clone())
                .send()
                .await
                .map_err(|_| "image request failed".to_owned())?;
            let status = response.status();
            if status.is_redirection() {
                if redirect == MAX_REDIRECTS {
                    return Err("too many image redirects".to_owned());
                }
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| "image redirect missing location".to_owned())?;
                current = current
                    .join(location)
                    .map_err(|_| "invalid image redirect".to_owned())?;
                continue;
            }
            if !status.is_success() {
                return Err(format!("image http status {}", status.as_u16()));
            }
            if let Some(length) = response.content_length()
                && length > MAX_IMAGE_BYTES as u64
            {
                return Err("image too large".to_owned());
            }
            let mut bytes =
                Vec::with_capacity(response.content_length().unwrap_or(0).min(256 * 1024) as usize);
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| "read image failed".to_owned())?
            {
                if bytes.len().saturating_add(chunk.len()) > MAX_IMAGE_BYTES {
                    return Err("image too large".to_owned());
                }
                bytes.extend_from_slice(&chunk);
            }
            let (ext, _width, _height) =
                sniff_image(&bytes).ok_or_else(|| "unsupported or invalid image".to_owned())?;
            return Ok(DownloadedImage { bytes, ext });
        }
        Err("too many image redirects".to_owned())
    }

    async fn validate_public_url(&self, url: &Url) -> Result<(), String> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err("unsupported image scheme".to_owned());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("image URL credentials not allowed".to_owned());
        }
        let host = url
            .host_str()
            .filter(|host| !host.is_empty())
            .ok_or_else(|| "image URL missing host".to_owned())?;
        let host = host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = host.parse::<IpAddr>() {
            if !self.allow_private && is_forbidden_ip(ip) {
                return Err("blocked image host".to_owned());
            }
            return Ok(());
        }
        let lower = host.to_ascii_lowercase();
        if !self.allow_private
            && (lower == "localhost" || lower.ends_with(".localhost") || lower.ends_with(".local"))
        {
            return Err("blocked image host".to_owned());
        }
        let port = url
            .port_or_known_default()
            .unwrap_or(if url.scheme() == "https" { 443 } else { 80 });
        let lookup = tokio::time::timeout(
            Duration::from_secs(2),
            tokio::net::lookup_host((host, port)),
        )
        .await
        .map_err(|_| "image host lookup timeout".to_owned())?
        .map_err(|_| "image host lookup failed".to_owned())?;
        let mut found = false;
        for addr in lookup {
            found = true;
            if !self.allow_private && is_forbidden_ip(addr.ip()) {
                return Err("blocked image host".to_owned());
            }
        }
        if !found {
            return Err("image host not found".to_owned());
        }
        Ok(())
    }
}

fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => forbidden_v4(v4),
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
                return true;
            }
            if (first & 0xffc0) == 0xfe80 || (first & 0xfe00) == 0xfc00 {
                return true;
            }
            v6.to_ipv4_mapped().is_some_and(forbidden_v4)
        }
    }
}

fn forbidden_v4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_unspecified()
        || ip.is_multicast()
        || octets[0] == 0
        || (octets[0] == 100 && (octets[1] & 0xc0) == 64)
}

fn sniff_image(bytes: &[u8]) -> Option<(&'static str, u32, u32)> {
    let (ext, width, height) =
        if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
            if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
                return None;
            }
            let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
            let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
            ("png", width, height)
        } else if bytes.starts_with(&[0xff, 0xd8]) {
            let (width, height) = jpeg_dimensions(bytes)?;
            ("jpg", width, height)
        } else {
            return None;
        };
    if width == 0 || height == 0 || (width <= 2 && height <= 2) {
        return None;
    }
    if u64::from(width).saturating_mul(u64::from(height)) > MAX_IMAGE_PIXELS {
        return None;
    }
    Some((ext, width, height))
}

fn jpeg_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize;
    while i + 1 < bytes.len() {
        if bytes[i] != 0xff {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xff {
            i += 1;
        }
        if i >= bytes.len() {
            return None;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xd9 || marker == 0xda {
            return None;
        }
        if marker == 0x01 || (0xd0..=0xd7).contains(&marker) || marker == 0xd8 {
            continue;
        }
        if i + 2 > bytes.len() {
            return None;
        }
        let segment_len = usize::from(u16::from_be_bytes([bytes[i], bytes[i + 1]]));
        if segment_len < 2 || i + segment_len > bytes.len() {
            return None;
        }
        if matches!(
            marker,
            0xc0 | 0xc1
                | 0xc2
                | 0xc3
                | 0xc5
                | 0xc6
                | 0xc7
                | 0xc9
                | 0xca
                | 0xcb
                | 0xcd
                | 0xce
                | 0xcf
        ) {
            if segment_len < 7 {
                return None;
            }
            let height = u32::from(u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]));
            let width = u32::from(u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]));
            return Some((width, height));
        }
        i += segment_len;
    }
    None
}

/// 把 `data:image/png|jpeg;base64,...` 直接存入附件；成功返回 Markdown 相对路径。
pub(crate) fn store_data_image(url: &str, sink: &dyn ClipSink) -> Option<String> {
    let image = decode_data_image(url)?;
    sink.store_image(&image.bytes, image.ext).ok()
}

fn decode_data_image(url: &str) -> Option<DownloadedImage> {
    let rest = url.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let meta_lower = meta.to_ascii_lowercase();
    if !meta_lower.contains(";base64") {
        return None;
    }
    let mime = meta_lower.split(';').next().unwrap_or_default();
    if !matches!(mime, "image/png" | "image/jpeg" | "image/jpg") {
        return None;
    }
    if payload.len() > MAX_IMAGE_BYTES.div_ceil(3) * 4 + 4 {
        return None;
    }
    let bytes = base64_decode(payload)?;
    if bytes.len() > MAX_IMAGE_BYTES {
        return None;
    }
    let (ext, _width, _height) = sniff_image(&bytes)?;
    Some(DownloadedImage { bytes, ext })
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    let mut padding = 0usize;
    for byte in input.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            padding += 1;
            if padding > 2 {
                return None;
            }
            continue;
        }
        if padding > 0 {
            return None;
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            if bits == 0 {
                buffer = 0;
            } else {
                buffer &= (1 << bits) - 1;
            }
        }
    }
    if bits >= 6 {
        return None;
    }
    Some(out)
}

fn scan_img_tags(html: &str, base: Option<&Url>) -> Vec<ImgTag> {
    let lower = html.to_ascii_lowercase();
    let mut tags = Vec::new();
    let mut i = 0usize;
    while let Some(rel) = html[i..].find('<') {
        let start = i + rel;
        let Some((name, closing, name_end)) = tag_name_at(&lower, start) else {
            i = start + 1;
            continue;
        };
        if !closing && matches!(name.as_str(), "script" | "style" | "noscript") {
            let close_needle = format!("</{name}");
            if let Some(pos) = lower[start + 1..].find(&close_needle) {
                let abs = start + 1 + pos;
                if let Some(gt) = lower[abs..].find('>') {
                    i = abs + gt + 1;
                    continue;
                }
            }
            break;
        }
        if !closing && name == "img" {
            let Some(gt) = find_tag_end(html, name_end) else {
                break;
            };
            let inner = &html[name_end..gt];
            let attrs = parse_attrs(inner);
            let resolved = resolve_img_attrs(&attrs, base);
            tags.push(ImgTag {
                start,
                end: gt + 1,
                attrs,
                resolved,
            });
            i = gt + 1;
        } else {
            i = start + 1;
        }
    }
    tags
}

fn tag_name_at(lower: &str, start: usize) -> Option<(String, bool, usize)> {
    let bytes = lower.as_bytes();
    if bytes.get(start) != Some(&b'<') {
        return None;
    }
    let mut i = start + 1;
    let closing = bytes.get(i) == Some(&b'/');
    if closing {
        i += 1;
    }
    let name_start = i;
    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
        i += 1;
    }
    if i == name_start {
        return None;
    }
    let next = bytes.get(i).copied().unwrap_or(b'>');
    if !(next.is_ascii_whitespace() || next == b'>' || next == b'/') {
        return None;
    }
    Some((lower[name_start..i].to_owned(), closing, i))
}

fn find_tag_end(html: &str, from: usize) -> Option<usize> {
    let bytes = html.as_bytes();
    let mut i = from;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

fn parse_attrs(inner: &str) -> Vec<(String, Option<String>)> {
    let bytes = inner.as_bytes();
    let mut attrs = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
            && bytes[i] != b'>'
        {
            i += 1;
        }
        if i == name_start {
            i += 1;
            continue;
        }
        let name = inner[name_start..i].to_ascii_lowercase();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let value = if bytes.get(i) == Some(&b'=') {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if let Some(quote) = bytes.get(i).copied().filter(|b| *b == b'"' || *b == b'\'') {
                i += 1;
                let value_start = i;
                while i < bytes.len() && bytes[i] != quote {
                    i += 1;
                }
                let raw = &inner[value_start..i];
                if i < bytes.len() {
                    i += 1;
                }
                Some(decode_attr_entities(raw))
            } else {
                let value_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                Some(decode_attr_entities(&inner[value_start..i]))
            }
        } else {
            None
        };
        attrs.push((name, value));
    }
    attrs
}

fn decode_attr_entities(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        if let Some(semi) = after.find(';').filter(|semi| *semi <= 10) {
            let entity = &after[1..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &after[1..];
    }
    out.push_str(rest);
    out
}

fn attr_value<'a>(attrs: &'a [(String, Option<String>)], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(key, _)| key == name)
        .and_then(|(_, value)| value.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn resolve_img_attrs(attrs: &[(String, Option<String>)], base: Option<&Url>) -> Option<String> {
    let lazy = [
        "data-src",
        "data-original",
        "data-lazy-src",
        "data-actualsrc",
        "data-original-src",
    ]
    .iter()
    .find_map(|name| {
        attr_value(attrs, name).filter(|value| !value.to_ascii_lowercase().starts_with("data:"))
    });
    let src = attr_value(attrs, "src");
    let srcset = attr_value(attrs, "srcset")
        .or_else(|| attr_value(attrs, "data-srcset"))
        .and_then(best_srcset_candidate);
    let chosen = if let Some(lazy) = lazy {
        lazy.to_owned()
    } else if let Some(src) = src {
        if is_tiny_placeholder_data(src) {
            srcset.unwrap_or_else(|| src.to_owned())
        } else {
            src.to_owned()
        }
    } else {
        srcset?
    };
    resolve_image_url(&chosen, base)
}

fn best_srcset_candidate(srcset: &str) -> Option<String> {
    let mut best: Option<(f64, String)> = None;
    for part in srcset.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let mut pieces = part.split_whitespace();
        let Some(url) = pieces.next() else {
            continue;
        };
        let score = pieces
            .next()
            .and_then(|descriptor| {
                let descriptor = descriptor.trim();
                if descriptor.len() < 2 {
                    return None;
                }
                let number = descriptor[..descriptor.len() - 1].parse::<f64>().ok()?;
                let unit = descriptor.as_bytes()[descriptor.len() - 1].to_ascii_lowercase();
                match unit {
                    b'w' => Some(number * 1000.0),
                    b'x' => Some(number),
                    _ => None,
                }
            })
            .unwrap_or(0.0);
        if best.as_ref().is_none_or(|(current, _)| score >= *current) {
            best = Some((score, url.to_owned()));
        }
    }
    best.map(|(_, url)| url)
}

fn is_tiny_placeholder_data(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    lower.starts_with("data:image/gif")
}

fn resolve_image_url(raw: &str, base: Option<&Url>) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("data:") {
        if lower.starts_with("data:image/png")
            || lower.starts_with("data:image/jpeg")
            || lower.starts_with("data:image/jpg")
        {
            return Some(raw.to_owned());
        }
        return None;
    }
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Url::parse(raw).ok().map(|url| url.to_string());
    }
    let base = base?;
    base.join(raw)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .map(|url| url.to_string())
}

fn rebuild_img_tag(attrs: &[(String, Option<String>)], new_src: &str) -> String {
    let mut out = String::from("<img");
    let mut wrote_src = false;
    for (name, value) in attrs {
        if name == "src" {
            if !wrote_src {
                out.push_str(" src=\"");
                out.push_str(&escape_attr(new_src));
                out.push('"');
                wrote_src = true;
            }
            continue;
        }
        out.push(' ');
        out.push_str(name);
        if let Some(value) = value {
            out.push_str("=\"");
            out.push_str(&escape_attr(value));
            out.push('"');
        }
    }
    if !wrote_src {
        out.push_str(" src=\"");
        out.push_str(&escape_attr(new_src));
        out.push('"');
    }
    out.push('>');
    out
}

fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockSink;
    use karst_markdown::html_to_markdown;
    use std::sync::Arc;

    const TEST_PNG_B64: &str =
        "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA==";

    fn synthetic_png() -> Vec<u8> {
        base64_decode(TEST_PNG_B64).unwrap()
    }

    async fn spawn_image_server(
        body: Vec<u8>,
        content_type: &'static str,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let body = body.clone();
                tokio::spawn(async move {
                    use tokio::io::{AsyncReadExt, AsyncWriteExt};
                    let mut buf = [0u8; 1024];
                    let _ = stream.read(&mut buf).await;
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    #[tokio::test]
    async fn data_image_is_stored_and_rewritten() {
        let mock = Arc::new(MockSink::new());
        let downloader = ImageDownloader::new();
        let html =
            format!(r#"<p><img src="data:image/png;base64,{TEST_PNG_B64}" alt="Inline"></p>"#);
        let out = localize_html_images(&html, None, mock.as_ref(), &downloader).await;
        assert!(out.contains("attachments/mock-1.png"), "out={out}");
        assert_eq!(mock.images().len(), 1);
        assert_eq!(mock.images()[0].1, synthetic_png());
        let md = html_to_markdown(&out);
        assert!(md.contains("![Inline](attachments/mock-1.png)"), "md={md}");
    }

    #[tokio::test]
    async fn lazy_remote_image_is_resolved_and_downloaded() {
        let png = synthetic_png();
        let (base, server) = spawn_image_server(png.clone(), "image/png").await;
        let mock = Arc::new(MockSink::new());
        let downloader = ImageDownloader::new_for_test_allow_private();
        let html = r#"<p><img data-src="/lazy.png" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==" alt="Lazy"></p>"#;
        let page = format!("{base}/article/page.html");
        let out = localize_html_images(html, Some(&page), mock.as_ref(), &downloader).await;
        assert!(out.contains("attachments/mock-1.png"), "out={out}");
        assert!(!out.contains("data:image/gif"), "out={out}");
        assert_eq!(mock.images().len(), 1);
        assert_eq!(mock.images()[0].1, png);
        let md = html_to_markdown(&out);
        assert!(md.contains("![Lazy](attachments/mock-1.png)"), "md={md}");
        server.abort();
    }

    #[tokio::test]
    async fn blocked_private_and_unresolvable_images_stay_remote() {
        let mock = Arc::new(MockSink::new());
        let downloader = ImageDownloader::new();
        let html = r#"<p><img src="http://127.0.0.1:9/blocked.png" alt="Blocked"><img src="file:///etc/passwd" alt="File"></p>"#;
        let out = localize_html_images(html, None, mock.as_ref(), &downloader).await;
        assert!(mock.images().is_empty());
        assert!(out.contains("http://127.0.0.1:9/blocked.png"), "out={out}");
        assert!(out.contains("file:///etc/passwd"), "out={out}");
        let md = html_to_markdown(&out);
        assert!(
            md.contains("![Blocked](http://127.0.0.1:9/blocked.png)"),
            "md={md}"
        );
    }

    #[tokio::test]
    async fn non_image_and_too_large_responses_are_not_stored() {
        let (base, server) =
            spawn_image_server(b"<html>not an image</html>".to_vec(), "text/html").await;
        let mock = Arc::new(MockSink::new());
        let downloader = ImageDownloader::new_for_test_allow_private();
        let html = format!(r#"<img src="{base}/fake.png" alt="Fake">"#);
        let out = localize_html_images(&html, None, mock.as_ref(), &downloader).await;
        assert!(mock.images().is_empty());
        assert!(out.contains("fake.png"), "out={out}");
        server.abort();

        let huge = vec![0u8; MAX_IMAGE_BYTES + 1];
        let (base, server) = spawn_image_server(huge, "image/png").await;
        let html = format!(r#"<img src="{base}/huge.png" alt="Huge">"#);
        let out = localize_html_images(&html, None, mock.as_ref(), &downloader).await;
        assert!(mock.images().is_empty());
        assert!(out.contains("huge.png"), "out={out}");
        server.abort();
    }

    #[test]
    fn sniff_image_accepts_png_and_jpeg_and_rejects_tiny_or_invalid() {
        let png = synthetic_png();
        assert_eq!(sniff_image(&png), Some(("png", 64, 64)));

        let jpeg = [
            0xff, 0xd8, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0x40, 0x00, 0x40, 0x03, 0x01, 0x11,
            0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xff, 0xd9,
        ];
        assert_eq!(sniff_image(&jpeg), Some(("jpg", 64, 64)));

        let mut tiny = png.clone();
        tiny[16..20].copy_from_slice(&1u32.to_be_bytes());
        tiny[20..24].copy_from_slice(&1u32.to_be_bytes());
        assert_eq!(sniff_image(&tiny), None);
        assert_eq!(sniff_image(b"<html>not image</html>"), None);
    }

    #[test]
    fn srcset_prefers_largest_descriptor() {
        assert_eq!(
            best_srcset_candidate("small.png 480w, large.png 1200w, mid.png 800w"),
            Some("large.png".to_owned())
        );
        assert_eq!(
            best_srcset_candidate("a.png 1x, b.png 2x"),
            Some("b.png".to_owned())
        );
        assert_eq!(best_srcset_candidate("  "), None);
    }

    #[test]
    fn base64_rejects_invalid_padding_and_chars() {
        assert_eq!(base64_decode("TQ=="), Some(b"M".to_vec()));
        assert!(base64_decode("TQ===").is_none());
        assert!(base64_decode("TQ==AAAA").is_none());
        assert!(base64_decode("!!!").is_none());
    }

    #[test]
    fn private_ranges_are_forbidden() {
        for ip in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "::1",
            "fe80::1",
            "fc00::1",
            "::ffff:127.0.0.1",
        ] {
            assert!(is_forbidden_ip(ip.parse().unwrap()), "should block {ip}");
        }
        assert!(!is_forbidden_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_forbidden_ip("2606:4700:4700::1111".parse().unwrap()));
    }
}
