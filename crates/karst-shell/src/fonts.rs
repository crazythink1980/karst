//! 系统字体注册（R4 的 M1 解决路径 + 系统默认字体接入）。
//!
//! 启动时通过 `fontdb` 枚举系统字体：
//! 1. 优先使用系统默认比例字体 / 等宽字体（Linux 上向 fontconfig 的 `fc-match`
//!    查询 `sans-serif` / `monospace`；其它平台或查询失败时按平台候选族名查找）；
//! 2. 若系统默认字体不含中文，再找第一个可用的 CJK 字体作为 fallback；
//! 3. 把找到的字体放到 egui `Proportional` / `Monospace` family 的**最前面**（主字体），
//!    保留 egui 自带字体作为缺字回退。
//!
//! **必须在 `egui_wgpu::winit::Painter::new` 之前调用**（字体图集/字体定义在首次
//! Painter 初始化时读取）；由 `Shell::new` 在构造 `egui::Context` 后立即执行。
//!
//! 本机（Fedora GNOME）实测：`fc-match sans-serif` → `Noto Sans CJK SC`，
//! `fc-match monospace` → `Noto Sans Mono CJK SC`。这样中文与英文使用同一个字体，
//! 避免 fallback 字体与主字体字重不一致。TTC 内的 face 索引通过 `FaceInfo.index`
//! 传给 `FontData.index`。

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, epaint::text::VariationCoords};
use karst_ui::STRONG_FONT_FAMILY;

use crate::error::ShellError;

/// 查找顺序（先中文黑体，再兜底字体）。
pub(crate) const CJK_CANDIDATES: &[&str] = &[
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Source Han Sans SC",
    "Droid Sans Fallback",
    "WenQuanYi Micro Hei",
    "WenQuanYi Zen Hei",
    "Microsoft YaHei",
    "PingFang SC",
];

/// 可选拉丁/等宽优先字体：已安装时优先于系统 UI 字体，得到更紧凑的字面。
pub(crate) const PREFERRED_LATIN_CANDIDATES: &[&str] = &["Inter"];
pub(crate) const PREFERRED_MONO_CANDIDATES: &[&str] = &["JetBrains Mono"];

/// 符号/emoji 回退候选：放在 CJK 回退之前，避免 ✅/⚠/❌ 被 CJK 字体里的
/// 窄符号字形截成竖条。
pub(crate) const EMOJI_CANDIDATES: &[&str] = &[
    "Noto Emoji",
    "Symbola",
    "Noto Color Emoji",
    "Apple Color Emoji",
    "Segoe UI Emoji",
];

/// 系统默认比例字体候选（fontconfig 不可用或查询失败时使用）。
pub(crate) const SYSTEM_SANS_CANDIDATES: &[&str] = &[
    // Windows
    "Segoe UI",
    "Microsoft YaHei UI",
    "Microsoft YaHei",
    // macOS
    ".AppleSystemUIFont",
    "SF Pro Text",
    "Helvetica Neue",
    "PingFang SC",
    // Linux / GNOME
    "Adwaita Sans",
    "Cantarell",
    "Noto Sans",
    "Ubuntu",
    "DejaVu Sans",
    "Liberation Sans",
];

/// 系统默认等宽字体候选（fontconfig 不可用或查询失败时使用）。
pub(crate) const SYSTEM_MONO_CANDIDATES: &[&str] = &[
    // Windows
    "Cascadia Mono",
    "Cascadia Code",
    "Consolas",
    // macOS
    "SF Mono",
    "Menlo",
    // Linux / 通用
    "JetBrains Mono",
    "DejaVu Sans Mono",
    "Noto Sans Mono",
    "Liberation Mono",
];

const SANS_KEY: &str = "karst-system-sans";
const SANS_STRONG_KEY: &str = "karst-system-sans-semibold";
const MONO_KEY: &str = "karst-system-mono";
const CJK_KEY: &str = "karst-cjk-fallback";
const CJK_STRONG_KEY: &str = "karst-cjk-fallback-semibold";
const EMOJI_KEY: &str = "karst-emoji-fallback";

/// 找到一个字体：族名、字体文件字节、TTC 内的 face 索引。
#[derive(Clone)]
pub(crate) struct FoundFont {
    pub family: String,
    pub bytes: Arc<Vec<u8>>,
    pub index: u32,
}

impl FoundFont {
    /// 是否是同一个字体 face（用于避免把同一份字体重复加载进 egui）。
    fn same_face(&self, other: &FoundFont) -> bool {
        self.family == other.family && self.index == other.index
    }
}

/// 系统默认字体族（来自 fontconfig；非 Linux 或查询失败为 `None`）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DefaultFamilies {
    pub proportional: Option<String>,
    pub monospace: Option<String>,
}

/// 向 fontconfig 查询系统默认字体族名（如 `fc-match sans-serif`）。
///
/// 只在 Unix 上尝试；命令不存在、执行失败或输出为空时返回 `None`，由调用方
/// 回退到平台候选列表。
#[cfg(unix)]
pub(crate) fn fontconfig_default_family(generic: &str) -> Option<String> {
    let output = std::process::Command::new("fc-match")
        .args(["-f", "%{family[0]}\n", generic])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    let family = stdout.lines().next()?.trim();
    (!family.is_empty()).then(|| family.to_owned())
}

#[cfg(not(unix))]
pub(crate) fn fontconfig_default_family(_generic: &str) -> Option<String> {
    None
}

/// 查询系统默认比例 / 等宽字体族。
pub(crate) fn system_default_families() -> DefaultFamilies {
    DefaultFamilies {
        proportional: gnome_font_setting("font-name")
            .or_else(|| fontconfig_default_family("sans-serif:lang=en")),
        monospace: gnome_font_setting("monospace-font-name")
            .or_else(|| fontconfig_default_family("monospace:lang=en")),
    }
}

/// 读取 GNOME 字体设置并剥离末尾字号（`'Adwaita Sans 11'` → `"Adwaita Sans"`）。
fn gnome_font_setting(key: &str) -> Option<String> {
    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", key])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8(output.stdout).ok()?;
    parse_gnome_font_name(raw.trim())
}

fn parse_gnome_font_name(spec: &str) -> Option<String> {
    let cleaned = spec.trim().trim_matches('\'').trim_matches('"').trim();
    let (family, size) = cleaned.rsplit_once(' ')?;
    size.trim().parse::<f32>().ok()?;
    (!family.trim().is_empty()).then(|| family.trim().to_owned())
}

fn load_face(face: &fontdb::FaceInfo, family: &str) -> Option<FoundFont> {
    let bytes = match &face.source {
        fontdb::Source::File(path) => match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("karst-shell: 读取字体文件失败（{}）：{e}", path.display());
                return None;
            }
        },
        fontdb::Source::Binary(blob) => blob.as_ref().as_ref().to_vec(),
    };
    Some(FoundFont {
        family: family.to_owned(),
        bytes: Arc::new(bytes),
        index: face.index,
    })
}

/// 在字体库里按族名找一个 face，优先 Regular/Normal 字重。
fn find_font_by_family(db: &fontdb::Database, family: &str) -> Option<FoundFont> {
    let faces: Vec<&fontdb::FaceInfo> = db.faces().collect();
    let mut best: Option<&fontdb::FaceInfo> = None;
    for face in faces {
        if !face.families.iter().any(|(name, _)| name == family) {
            continue;
        }
        let is_regular =
            face.weight == fontdb::Weight::NORMAL && face.style == fontdb::Style::Normal;
        if is_regular {
            best = Some(face);
            break;
        }
        if best.is_none() {
            best = Some(face);
        }
    }
    load_face(best?, family)
}

/// 按候选族名顺序找到第一个可用字体。
fn find_font_by_candidates(db: &fontdb::Database, candidates: &[&str]) -> Option<FoundFont> {
    candidates
        .iter()
        .find_map(|family| find_font_by_family(db, family))
}

/// 选出的系统字体：比例、等宽、以及独立 CJK 回退（若系统字体已覆盖中文则为空）。
struct SelectedFonts {
    sans: Option<FoundFont>,
    mono: Option<FoundFont>,
    cjk_fallback: Option<FoundFont>,
    emoji_fallback: Option<FoundFont>,
}

fn is_cjk_candidate(family: &str) -> bool {
    CJK_CANDIDATES.contains(&family)
}

fn select_fonts(db: &fontdb::Database, preferred: &DefaultFamilies) -> SelectedFonts {
    let sans = find_font_by_candidates(db, PREFERRED_LATIN_CANDIDATES)
        .or_else(|| {
            preferred
                .proportional
                .as_deref()
                .and_then(|family| find_font_by_family(db, family))
        })
        .or_else(|| find_font_by_candidates(db, SYSTEM_SANS_CANDIDATES));
    let mono = find_font_by_candidates(db, PREFERRED_MONO_CANDIDATES)
        .or_else(|| {
            preferred
                .monospace
                .as_deref()
                .and_then(|family| find_font_by_family(db, family))
        })
        .or_else(|| find_font_by_candidates(db, SYSTEM_MONO_CANDIDATES));

    let system_has_cjk = sans.as_ref().is_some_and(|f| is_cjk_candidate(&f.family))
        || mono.as_ref().is_some_and(|f| is_cjk_candidate(&f.family));

    let cjk_fallback = if system_has_cjk {
        None
    } else {
        find_font_by_candidates(db, CJK_CANDIDATES).filter(|cjk| {
            !sans.as_ref().is_some_and(|f| f.same_face(cjk))
                && !mono.as_ref().is_some_and(|f| f.same_face(cjk))
        })
    };

    let emoji_fallback = find_font_by_candidates(db, EMOJI_CANDIDATES).filter(|emoji| {
        !sans.as_ref().is_some_and(|f| f.same_face(emoji))
            && !mono.as_ref().is_some_and(|f| f.same_face(emoji))
            && !cjk_fallback.as_ref().is_some_and(|f| f.same_face(emoji))
    });

    SelectedFonts {
        sans,
        mono,
        cjk_fallback,
        emoji_fallback,
    }
}

fn insert_font(definitions: &mut FontDefinitions, key: &str, font: &FoundFont, weight: f32) {
    let mut data = FontData::from_blob(font.bytes.clone(), font.index);
    data.tweak.coords = VariationCoords::new([(b"wght", weight)]);
    definitions.font_data.insert(key.to_owned(), Arc::new(data));
}

fn prepend_fonts(definitions: &mut FontDefinitions, family: FontFamily, keys: &[&str]) {
    let list = definitions.families.entry(family).or_default();
    let mut new_list: Vec<String> = Vec::with_capacity(keys.len() + list.len());
    for key in keys {
        let key = (*key).to_owned();
        if !new_list.contains(&key) {
            new_list.push(key);
        }
    }
    new_list.extend(list.iter().cloned());
    *list = new_list;
}

/// 用已加载的字体库构建 `FontDefinitions`（拆出便于测试）。
fn build_definitions(db: &fontdb::Database, preferred: &DefaultFamilies) -> FontDefinitions {
    let selected = select_fonts(db, preferred);
    let mut definitions = FontDefinitions::default();

    // 主字体与 CJK 回退分别建立 Regular (400) 和 Semibold (600) 数据；
    // 同一字体文件用 Arc 共享字节，只增加 FontData 元数据，不重复读字体文件。
    if let Some(sans) = &selected.sans {
        insert_font(&mut definitions, SANS_KEY, sans, 400.0);
        insert_font(&mut definitions, SANS_STRONG_KEY, sans, 600.0);
    }
    if let Some(mono) = &selected.mono {
        insert_font(&mut definitions, MONO_KEY, mono, 400.0);
    }
    if let Some(cjk) = &selected.cjk_fallback {
        insert_font(&mut definitions, CJK_KEY, cjk, 400.0);
        insert_font(&mut definitions, CJK_STRONG_KEY, cjk, 600.0);
    }
    if let Some(emoji) = &selected.emoji_fallback {
        insert_font(&mut definitions, EMOJI_KEY, emoji, 400.0);
    }

    // 回退顺序：系统 UI 字体 → 符号/emoji → CJK 字体 → egui 默认字体。
    let mut proportional: Vec<&str> = Vec::new();
    if selected.sans.is_some() {
        proportional.push(SANS_KEY);
    }
    if selected.emoji_fallback.is_some() {
        proportional.push(EMOJI_KEY);
    }
    if selected.cjk_fallback.is_some() {
        proportional.push(CJK_KEY);
    }
    prepend_fonts(&mut definitions, FontFamily::Proportional, &proportional);

    // 独立 strong family：Semibold 系统字体 → 符号/emoji → Semibold CJK → Regular 回退链。
    let mut strong: Vec<&str> = Vec::new();
    if selected.sans.is_some() {
        strong.push(SANS_STRONG_KEY);
    }
    if selected.emoji_fallback.is_some() {
        strong.push(EMOJI_KEY);
    }
    if selected.cjk_fallback.is_some() {
        strong.push(CJK_STRONG_KEY);
    }
    let proportional_fallback = definitions
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    strong.extend(proportional_fallback.iter().map(String::as_str));
    prepend_fonts(
        &mut definitions,
        FontFamily::Name(STRONG_FONT_FAMILY.into()),
        &strong,
    );

    let mut monospace: Vec<&str> = Vec::new();
    if selected.mono.is_some() {
        monospace.push(MONO_KEY);
    }
    if selected.emoji_fallback.is_some() {
        monospace.push(EMOJI_KEY);
    }
    if selected.cjk_fallback.is_some() {
        monospace.push(CJK_KEY);
    }
    prepend_fonts(&mut definitions, FontFamily::Monospace, &monospace);

    definitions
}

/// 注册系统字体到 egui 上下文。
///
/// 找到系统默认比例/等宽字体时把它们作为主字体放到 `Proportional` / `Monospace`
/// family 最前面；没有则保留 egui 自带字体。找不到任何系统字体时只打印警告，不阻断启动。
pub fn register_system_fonts(ctx: &egui::Context) -> Result<(), ShellError> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let preferred = system_default_families();
    let definitions = build_definitions(&db, &preferred);

    if definitions.font_data.is_empty() {
        eprintln!(
            "karst-shell: 未找到系统字体（默认族：{:?}/{:?}，候选：{} / {}）；使用 egui 内置字体",
            preferred.proportional,
            preferred.monospace,
            SYSTEM_SANS_CANDIDATES.join(" / "),
            SYSTEM_MONO_CANDIDATES.join(" / ")
        );
    }
    ctx.set_fonts(definitions);
    Ok(())
}

#[cfg(test)]
#[path = "fonts_tests.rs"]
mod tests;
