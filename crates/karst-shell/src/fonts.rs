//! 系统字体注册（R4 的 M1 解决路径 + 系统默认字体接入）。
//!
//! 启动时通过 `fontdb` 枚举系统字体：
//! 1. 比例/等宽主字体优先使用小体积拉丁字体，避免把 30MB 级 CJK TTC 当主字体；
//! 2. CJK 字体作为独立 fallback 只加载一份：Windows 优先微软雅黑、macOS 优先苹方、
//!    其余平台优先文泉驿 → Droid → Noto 等；
//!    `KARST_CJK_FONT` 可用族名或文件路径覆盖；
//! 3. 主字体放到 `Proportional` / `Monospace` family 最前面，CJK fallback 追加在其后，
//!    同一份 CJK `Arc<FontData>` 同时被两个 family 引用，不重复读取字体文件。
//!
//! **必须在渲染器 Painter 初始化之前调用**（字体图集/字体定义在首次
//! 渲染器初始化时读取）；由 `Shell::new` 在构造 `egui::Context` 后立即执行。
//! TTC 内的 face 索引通过 `FaceInfo.index` 传给 `FontData.index`。

use std::path::Path;
use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, epaint::text::VariationCoords};
use karst_ui::STRONG_FONT_FAMILY;

use crate::error::ShellError;

/// CJK fallback 查找顺序：Windows 优先微软雅黑；macOS 优先苹方；其余平台优先小体积字体。
#[cfg(target_os = "windows")]
pub(crate) const CJK_CANDIDATES: &[&str] = &[
    "Microsoft YaHei",
    "Microsoft YaHei UI",
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Source Han Sans SC",
    "WenQuanYi Micro Hei",
    "WenQuanYi Zen Hei",
    "Droid Sans Fallback",
    "PingFang SC",
];

#[cfg(target_os = "macos")]
pub(crate) const CJK_CANDIDATES: &[&str] = &[
    "PingFang SC",
    "Hiragino Sans GB",
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Source Han Sans SC",
    "WenQuanYi Micro Hei",
    "Droid Sans Fallback",
    "Microsoft YaHei",
];

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub(crate) const CJK_CANDIDATES: &[&str] = &[
    "WenQuanYi Micro Hei",
    "WenQuanYi Zen Hei",
    "Droid Sans Fallback",
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Source Han Sans SC",
    "Microsoft YaHei",
    "PingFang SC",
];

/// CJK 粗体 fallback 候选（可变字重或自带 Bold 的字体）；用于 strong family。
#[cfg(target_os = "windows")]
pub(crate) const BOLD_CJK_CANDIDATES: &[&str] = &[
    "Microsoft YaHei",
    "Microsoft YaHei UI",
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Source Han Sans SC",
];
#[cfg(target_os = "macos")]
pub(crate) const BOLD_CJK_CANDIDATES: &[&str] = &[
    "PingFang SC",
    "Noto Sans CJK SC",
    "Noto Sans SC",
    "Source Han Sans SC",
];
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub(crate) const BOLD_CJK_CANDIDATES: &[&str] =
    &["Noto Sans CJK SC", "Noto Sans SC", "Source Han Sans SC"];

/// 拉丁比例主字体优先候选（按存在性）；不使用 CJK 字体作为拉丁主字体。
pub(crate) const PREFERRED_LATIN_CANDIDATES: &[&str] = &[
    "Inter",
    "Noto Sans",
    "DejaVu Sans",
    "Liberation Sans",
    "Cantarell",
    "Adwaita Sans",
];
/// 拉丁等宽主字体优先候选（按存在性）；不使用 CJK 等宽 TTC。
pub(crate) const PREFERRED_MONO_CANDIDATES: &[&str] = &[
    "JetBrains Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Noto Sans Mono",
    "Adwaita Mono",
];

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
const CJK_BOLD_KEY: &str = "karst-cjk-fallback-bold";
const EMOJI_KEY: &str = "karst-emoji-fallback";

/// 找到一个字体：族名、字体文件字节、TTC 内的 face 索引、字重。
#[derive(Clone)]
pub(crate) struct FoundFont {
    pub family: String,
    pub bytes: Arc<Vec<u8>>,
    pub index: u32,
    pub weight: fontdb::Weight,
}

impl FoundFont {
    /// 是否是同一个字体 face（用于避免把同一份字体重复加载进 egui）。
    fn same_face(&self, other: &FoundFont) -> bool {
        self.family == other.family && self.index == other.index && self.weight == other.weight
    }

    fn size_mb(&self) -> f64 {
        self.bytes.len() as f64 / (1024.0 * 1024.0)
    }
}

/// 字体查找抽象：真实实现查 `fontdb`，测试可注入假字体验证优先级与回退。
trait FontSource {
    fn by_family(&self, family: &str) -> Option<FoundFont>;
    /// 取同一族中可用于粗体的 face（独立 Bold 文件 / 字重 >= 600 的 face）。
    /// 没有独立粗体 face 时返回 `None`，由调用方回退到常规 face + `wght` 可变轴。
    fn bold_by_family(&self, family: &str) -> Option<FoundFont> {
        self.by_family(family)
    }
    fn by_override(&self, value: &str) -> Option<FoundFont> {
        self.by_family(value)
    }
}

struct DbFontSource<'a>(&'a fontdb::Database);

impl FontSource for DbFontSource<'_> {
    fn by_family(&self, family: &str) -> Option<FoundFont> {
        find_font_by_family(self.0, family)
    }

    fn bold_by_family(&self, family: &str) -> Option<FoundFont> {
        find_bold_font_by_family(self.0, family)
    }

    fn by_override(&self, value: &str) -> Option<FoundFont> {
        let path = Path::new(value);
        if path.is_file() {
            if let Some(found) = load_font_file_override(path) {
                return Some(found);
            }
        }
        self.by_family(value)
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
        weight: face.weight,
    })
}

fn load_font_file_override(path: &Path) -> Option<FoundFont> {
    let mut db = fontdb::Database::new();
    if db.load_font_file(path).is_err() {
        eprintln!(
            "karst-shell: KARST_CJK_FONT 指定文件无法加载：{}",
            path.display()
        );
        return None;
    }
    let faces: Vec<&fontdb::FaceInfo> = db.faces().collect();
    let face = faces
        .iter()
        .copied()
        .find(|face| face.weight == fontdb::Weight::NORMAL && face.style == fontdb::Style::Normal)
        .or_else(|| faces.first().copied())?;
    let family = face
        .families
        .first()
        .map(|(name, _)| name.clone())
        .unwrap_or_else(|| path.display().to_string());
    load_face(face, &family)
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

/// 在同一族里查找粗体 face：选 style=Normal 且 weight >= 600、最接近 700 的 face。
///
/// UOS 等系统的 Noto Sans CJK SC 是静态分开的 Regular/Bold face，不能通过 `wght`
/// 可变轴得到粗体，必须加载独立 Bold face；可变字体只有一个默认 face，返回 `None`
/// 后由调用方沿用常规 face + `wght=700`。
fn find_bold_font_by_family(db: &fontdb::Database, family: &str) -> Option<FoundFont> {
    let faces: Vec<&fontdb::FaceInfo> = db.faces().collect();
    let mut best: Option<&fontdb::FaceInfo> = None;
    let mut best_delta: u16 = u16::MAX;
    for face in faces {
        if !face.families.iter().any(|(name, _)| name == family)
            || face.style != fontdb::Style::Normal
            || face.weight.0 < 600
        {
            continue;
        }
        let delta = face.weight.0.abs_diff(700);
        if best.is_none() || delta < best_delta {
            best = Some(face);
            best_delta = delta;
        }
    }
    load_face(best?, family)
}

/// 按候选族名顺序找到第一个可用字体。
#[cfg(test)]
fn find_font_by_candidates(db: &fontdb::Database, candidates: &[&str]) -> Option<FoundFont> {
    candidates
        .iter()
        .find_map(|family| find_font_by_family(db, family))
}

/// 选出的系统字体：比例、等宽、以及独立 CJK 回退（若系统字体已覆盖中文则为空）。
struct SelectedFonts {
    sans: Option<FoundFont>,
    /// 拉丁粗体 face；系统有独立 Bold 时取 Bold，否则复用 sans（可变字体走 wght）。
    sans_bold: Option<FoundFont>,
    mono: Option<FoundFont>,
    cjk_fallback: Option<FoundFont>,
    /// strong family 用的粗体 CJK 回退；没有粗体候选时与 `cjk_fallback` 同 face。
    cjk_bold: Option<FoundFont>,
    emoji_fallback: Option<FoundFont>,
}

fn is_cjk_family(family: &str) -> bool {
    CJK_CANDIDATES.contains(&family)
        || family.contains("CJK")
        || family.starts_with("WenQuanYi")
        || family == "Droid Sans Fallback"
        || family.starts_with("Noto Sans SC")
        || family.starts_with("Noto Serif SC")
        || family.starts_with("Source Han")
        || family == "Microsoft YaHei"
        || family == "Microsoft YaHei UI"
        || family == "PingFang SC"
}

fn find_latin_font(source: &impl FontSource, candidates: &[&str]) -> Option<FoundFont> {
    candidates.iter().find_map(|family| {
        source
            .by_family(family)
            .filter(|found| !is_cjk_family(&found.family))
    })
}

/// 比例主字体的同族等宽配对：相同字体设计通常有相同 ascent/descent，
/// 行内代码与正文混排时基线不会错位（例如 Noto Sans ↔ Noto Sans Mono）。
fn mono_counterpart(family: &str) -> Option<&'static str> {
    match family {
        "Noto Sans" => Some("Noto Sans Mono"),
        "Noto Sans CJK SC" => Some("Noto Sans Mono CJK SC"),
        "DejaVu Sans" => Some("DejaVu Sans Mono"),
        "Liberation Sans" => Some("Liberation Mono"),
        "Adwaita Sans" => Some("Adwaita Mono"),
        _ => None,
    }
}

fn select_fonts_from(
    source: &impl FontSource,
    preferred: &DefaultFamilies,
    cjk_override: Option<&str>,
) -> SelectedFonts {
    let sans = find_latin_font(source, PREFERRED_LATIN_CANDIDATES)
        .or_else(|| {
            preferred
                .proportional
                .as_deref()
                .filter(|family| !is_cjk_family(family))
                .and_then(|family| source.by_family(family))
        })
        .or_else(|| find_latin_font(source, SYSTEM_SANS_CANDIDATES));
    let mono = sans
        .as_ref()
        .and_then(|sans| mono_counterpart(&sans.family))
        .and_then(|family| find_latin_font(source, &[family]))
        .or_else(|| find_latin_font(source, PREFERRED_MONO_CANDIDATES))
        .or_else(|| {
            preferred
                .monospace
                .as_deref()
                .filter(|family| !is_cjk_family(family))
                .and_then(|family| source.by_family(family))
        })
        .or_else(|| find_latin_font(source, SYSTEM_MONO_CANDIDATES));

    let sans_bold = sans.as_ref().map(|sans| {
        source
            .bold_by_family(&sans.family)
            .unwrap_or_else(|| sans.clone())
    });

    // 如果一个 CJK 字体同时具备粗体能力（Noto Sans CJK SC 等，可变字重或独立 Bold face），
    // 就用它服务常规正文并在 strong family 中使用对应 Bold face，避免再额外加载文泉驿/Droid。
    // 只有在没有这种字体时，才退回小体积常规候选（文泉驿 → Droid → Noto）并在 strong 中复用同一份。
    let override_font = cjk_override.and_then(|value| source.by_override(value));
    let bold_capable_font = override_font
        .clone()
        .filter(|font| BOLD_CJK_CANDIDATES.contains(&font.family.as_str()))
        .or_else(|| find_font_by_source(source, BOLD_CJK_CANDIDATES));
    let cjk_fallback = override_font
        .clone()
        .or_else(|| bold_capable_font.clone())
        .or_else(|| find_font_by_source(source, CJK_CANDIDATES));
    // 粗体跟随最终选中的常规 CJK fallback（如 Windows 的 Microsoft YaHei）：
    // 有独立 Bold face 就使用它，否则沿用常规 face。
    let cjk_bold = cjk_fallback
        .as_ref()
        .and_then(|font| source.bold_by_family(&font.family))
        .or_else(|| cjk_fallback.clone());

    let emoji_fallback = find_font_by_source(source, EMOJI_CANDIDATES).filter(|emoji| {
        !sans.as_ref().is_some_and(|f| f.same_face(emoji))
            && !mono.as_ref().is_some_and(|f| f.same_face(emoji))
            && !cjk_fallback.as_ref().is_some_and(|f| f.same_face(emoji))
    });

    SelectedFonts {
        sans,
        sans_bold,
        mono,
        cjk_fallback,
        cjk_bold,
        emoji_fallback,
    }
}

fn find_font_by_source(source: &impl FontSource, candidates: &[&str]) -> Option<FoundFont> {
    candidates
        .iter()
        .find_map(|family| source.by_family(family))
}

#[cfg(test)]
fn select_fonts(db: &fontdb::Database, preferred: &DefaultFamilies) -> SelectedFonts {
    select_fonts_from(&DbFontSource(db), preferred, None)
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

fn build_definitions_from_selected(selected: &SelectedFonts) -> FontDefinitions {
    let mut definitions = FontDefinitions::default();

    // 主字体与 CJK 回退分别建立数据；同一字体文件用 Arc 共享字节，不重复读字体文件。
    if let Some(sans) = &selected.sans {
        insert_font(&mut definitions, SANS_KEY, sans, 400.0);
    }
    if let Some(sans_bold) = &selected.sans_bold {
        insert_font(&mut definitions, SANS_STRONG_KEY, sans_bold, 700.0);
    }
    if let Some(mono) = &selected.mono {
        insert_font(&mut definitions, MONO_KEY, mono, 400.0);
    }
    if let Some(cjk) = &selected.cjk_fallback {
        // 常规 CJK fallback：Proportional / Monospace / strong 回退链共享同一份字节。
        insert_font(&mut definitions, CJK_KEY, cjk, 400.0);
    }
    if let Some(cjk_bold) = &selected.cjk_bold {
        // 独立粗体 CJK fallback：仅 strong family 使用；无粗体候选时与常规字体同 face，
        // 两个 FontData 共享同一 Arc<Vec<u8>>，不会重复读取文件。
        insert_font(&mut definitions, CJK_BOLD_KEY, cjk_bold, 700.0);
    }
    if let Some(emoji) = &selected.emoji_fallback {
        insert_font(&mut definitions, EMOJI_KEY, emoji, 400.0);
    }

    // 回退顺序：拉丁主字体 → 符号/emoji → CJK 字体 → egui 默认字体。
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

    // 独立 strong family：Semibold 系统字体 → 符号/emoji → CJK → Regular 回退链。
    let mut strong: Vec<&str> = Vec::new();
    if selected.sans.is_some() {
        strong.push(SANS_STRONG_KEY);
    }
    if selected.emoji_fallback.is_some() {
        strong.push(EMOJI_KEY);
    }
    if selected.cjk_bold.is_some() {
        strong.push(CJK_BOLD_KEY);
    } else if selected.cjk_fallback.is_some() {
        strong.push(CJK_KEY);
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

#[cfg(test)]
fn build_definitions(db: &fontdb::Database, preferred: &DefaultFamilies) -> FontDefinitions {
    let selected = select_fonts(db, preferred);
    build_definitions_from_selected(&selected)
}

#[cfg(test)]
fn build_definitions_with_override(
    source: &impl FontSource,
    preferred: &DefaultFamilies,
    cjk_override: Option<&str>,
) -> FontDefinitions {
    let selected = select_fonts_from(source, preferred, cjk_override);
    build_definitions_from_selected(&selected)
}

fn cjk_override_from_env() -> Option<String> {
    std::env::var("KARST_CJK_FONT")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn describe_fonts(selected: &SelectedFonts) -> String {
    fn part(label: &str, font: &Option<FoundFont>) -> String {
        match font {
            Some(font) => format!(
                "{label}={} (wght {}, {:.2}MB, index={})",
                font.family,
                font.weight.0,
                font.size_mb(),
                font.index
            ),
            None => format!("{label}=egui-default"),
        }
    }
    let cjk_bold = match (&selected.cjk_bold, &selected.cjk_fallback) {
        (Some(bold), Some(fallback)) if bold.same_face(fallback) => {
            "cjk_bold=reuse-cjk_fallback".to_owned()
        }
        (Some(bold), _) => part("cjk_bold", &Some(bold.clone())),
        (None, _) => "cjk_bold=egui-default".to_owned(),
    };
    [
        part("proportional", &selected.sans),
        part("monospace", &selected.mono),
        part("cjk_fallback", &selected.cjk_fallback),
        cjk_bold,
        part("emoji", &selected.emoji_fallback),
    ]
    .join(", ")
}

/// 注册系统字体到 egui 上下文。
///
/// 找到系统默认比例/等宽字体时把它们作为主字体放到 `Proportional` / `Monospace`
/// family 最前面；没有则保留 egui 自带字体。找不到任何系统字体时只打印警告，不阻断启动。
pub fn register_system_fonts(ctx: &egui::Context) -> Result<(), ShellError> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let preferred = system_default_families();
    let cjk_override = cjk_override_from_env();
    let source = DbFontSource(&db);
    let selected = select_fonts_from(&source, &preferred, cjk_override.as_deref());
    let definitions = build_definitions_from_selected(&selected);

    eprintln!("karst-shell: {}", describe_fonts(&selected));
    if let Some(override_value) = &cjk_override {
        let loaded = Path::new(override_value).is_file()
            || selected
                .cjk_fallback
                .as_ref()
                .is_some_and(|font| font.family == *override_value);
        if !loaded {
            eprintln!(
                "karst-shell: KARST_CJK_FONT={override_value:?} 未找到或无法加载，已回退候选顺序"
            );
        }
    }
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
