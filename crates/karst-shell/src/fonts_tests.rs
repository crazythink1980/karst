use super::*;

fn find_cjk_font() -> Option<FoundFont> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    find_font_by_candidates(&db, CJK_CANDIDATES)
}

fn mock_font(family: &str, bytes: usize) -> FoundFont {
    mock_font_with_weight(family, bytes, 400)
}

fn mock_font_with_weight(family: &str, bytes: usize, weight: u16) -> FoundFont {
    FoundFont {
        family: family.to_owned(),
        bytes: Arc::new(vec![0; bytes.max(1)]),
        index: 0,
        weight: fontdb::Weight(weight),
    }
}

struct MockSource {
    fonts: Vec<FoundFont>,
}

impl MockSource {
    fn new(fonts: &[(&str, usize)]) -> Self {
        Self {
            fonts: fonts
                .iter()
                .map(|(family, bytes)| mock_font(family, *bytes))
                .collect(),
        }
    }

    fn with_weights(fonts: &[(&str, usize, u16)]) -> Self {
        Self {
            fonts: fonts
                .iter()
                .map(|(family, bytes, weight)| mock_font_with_weight(family, *bytes, *weight))
                .collect(),
        }
    }
}

impl FontSource for MockSource {
    fn by_family(&self, family: &str) -> Option<FoundFont> {
        self.fonts
            .iter()
            .find(|font| font.family == family && font.weight.0 < 600)
            .or_else(|| self.fonts.iter().find(|font| font.family == family))
            .cloned()
    }

    fn bold_by_family(&self, family: &str) -> Option<FoundFont> {
        self.fonts
            .iter()
            .filter(|font| font.family == family && font.weight.0 >= 600)
            .min_by_key(|font| font.weight.0.abs_diff(700))
            .cloned()
    }
}

#[test]
fn cjk_candidates_prefer_wenquanyi_then_droid_then_noto() {
    assert_eq!(CJK_CANDIDATES[0], "WenQuanYi Micro Hei");
    assert_eq!(CJK_CANDIDATES[1], "WenQuanYi Zen Hei");
    assert_eq!(CJK_CANDIDATES[2], "Droid Sans Fallback");
    let noto = CJK_CANDIDATES
        .iter()
        .position(|family| *family == "Noto Sans CJK SC")
        .expect("Noto 应作为后置候选");
    assert!(noto > 2);
    assert_eq!(PREFERRED_LATIN_CANDIDATES[0], "Inter");
    assert!(PREFERRED_LATIN_CANDIDATES.contains(&"Noto Sans"));
    assert!(PREFERRED_LATIN_CANDIDATES.contains(&"DejaVu Sans"));
    assert!(PREFERRED_LATIN_CANDIDATES.contains(&"Liberation Sans"));
    assert!(PREFERRED_LATIN_CANDIDATES.contains(&"Cantarell"));
    assert_eq!(PREFERRED_MONO_CANDIDATES[0], "JetBrains Mono");
    assert!(PREFERRED_MONO_CANDIDATES.contains(&"Noto Sans Mono"));
    assert_eq!(SYSTEM_SANS_CANDIDATES[0], "Segoe UI");
    assert!(!SYSTEM_MONO_CANDIDATES.is_empty());
}

#[test]
fn find_cjk_font_reads_bytes_and_index_if_installed() {
    // 本机（Fedora）实测应有 Noto/Droid/文泉驿中文字体；若环境确实没有，跳过而不是误报失败
    match find_cjk_font() {
        Some(found) => {
            assert!(!found.family.is_empty());
            assert!(!found.bytes.is_empty(), "字体字节不应为空");
            let mut defs = egui::FontDefinitions::default();
            let data = egui::FontData::from_blob(found.bytes.clone(), found.index);
            defs.font_data
                .insert(found.family.clone(), std::sync::Arc::new(data));
            defs.families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push(found.family);
            let ctx = egui::Context::default();
            ctx.set_fonts(defs);
        }
        None => {
            eprintln!("跳过：本机未找到候选 CJK 字体（中文显示验收将失败，属环境问题）");
        }
    }
}

#[test]
fn register_on_default_context_does_not_error() {
    let ctx = egui::Context::default();
    register_system_fonts(&ctx).expect("注册不应返回错误（找不到也只告警）");
}

#[cfg(unix)]
#[test]
fn fontconfig_returns_a_family_for_sans_serif() {
    if std::process::Command::new("fc-match")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let family = fontconfig_default_family("sans-serif");
    assert!(
        family.as_deref().is_some_and(|f| !f.is_empty()),
        "fontconfig 应返回 sans-serif 族名: {family:?}"
    );
}

#[test]
fn system_font_is_primary_when_available() {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let preferred = system_default_families();
    let selected = select_fonts(&db, &preferred);
    let definitions = build_definitions(&db, &preferred);

    if let Some(sans) = &selected.sans {
        assert!(
            !is_cjk_family(&sans.family),
            "拉丁主字体不应选择 CJK 字体: {}",
            sans.family
        );
        let proportional = &definitions.families[&FontFamily::Proportional];
        assert_eq!(
            proportional.first().map(String::as_str),
            Some(SANS_KEY),
            "拉丁主字体应排在 Proportional 最前: {proportional:?}"
        );
        assert!(
            definitions.font_data.get(SANS_KEY).is_some_and(|data| !data
                .font
                .as_ref()
                .as_ref()
                .is_empty()),
            "应注册拉丁主字体数据"
        );
    }
    if let Some(mono) = &selected.mono {
        assert!(
            !is_cjk_family(&mono.family),
            "拉丁等宽主字体不应选择 CJK 字体: {}",
            mono.family
        );
        let monospace = &definitions.families[&FontFamily::Monospace];
        let expected = if selected
            .sans
            .as_ref()
            .is_some_and(|sans| sans.same_face(mono))
        {
            SANS_KEY
        } else {
            MONO_KEY
        };
        assert_eq!(
            monospace.first().map(String::as_str),
            Some(expected),
            "拉丁等宽字体应排在 Monospace 最前: {monospace:?}"
        );
    }
    if selected.cjk_fallback.is_some() {
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            let keys = &definitions.families[&family];
            assert!(
                keys.iter().any(|key| key == CJK_KEY),
                "{family:?} 应包含 CJK fallback: {keys:?}"
            );
        }
    }
    assert!(
        definitions
            .families
            .get(&FontFamily::Proportional)
            .is_some_and(|list| !list.is_empty())
    );
}

#[test]
fn gnome_font_name_parses() {
    assert_eq!(
        parse_gnome_font_name("'Adwaita Sans 11'"),
        Some("Adwaita Sans".to_owned())
    );
    assert_eq!(
        parse_gnome_font_name("'Cantarell 11'"),
        Some("Cantarell".to_owned())
    );
    assert_eq!(parse_gnome_font_name("'Noto Sans'"), None);
}

#[test]
fn strong_family_uses_semibold_and_cjk_before_defaults() {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let preferred = system_default_families();
    let selected = select_fonts(&db, &preferred);
    let definitions = build_definitions(&db, &preferred);

    if definitions.font_data.contains_key(SANS_KEY) {
        let regular = &definitions.font_data[SANS_KEY];
        let semibold = &definitions.font_data[SANS_STRONG_KEY];
        assert!(
            regular
                .tweak
                .coords
                .as_ref()
                .iter()
                .any(|(_, w)| *w == 400.0)
        );
        assert!(
            semibold
                .tweak
                .coords
                .as_ref()
                .iter()
                .any(|(_, w)| *w == 700.0)
        );
    }

    if selected.sans.is_some()
        && selected.cjk_fallback.is_some()
        && definitions.font_data.contains_key(CJK_KEY)
    {
        let proportional = &definitions.families[&FontFamily::Proportional];
        assert_eq!(proportional.first().map(String::as_str), Some(SANS_KEY));
        let cjk_index = proportional
            .iter()
            .position(|key| key == CJK_KEY)
            .expect("CJK 回退应注册在 Proportional 链中");
        if definitions.font_data.contains_key(EMOJI_KEY) {
            let emoji_index = proportional
                .iter()
                .position(|key| key == EMOJI_KEY)
                .expect("emoji 回退应注册在 Proportional 链中");
            assert!(
                emoji_index < cjk_index,
                "符号/emoji 回退应在 CJK 之前，避免 ✅ 被 CJK 窄字形截断: {proportional:?}"
            );
        }
        let strong = &definitions.families[&FontFamily::Name(STRONG_FONT_FAMILY.into())];
        assert_eq!(strong.first().map(String::as_str), Some(SANS_STRONG_KEY));
        assert!(
            strong
                .iter()
                .any(|key| key == CJK_BOLD_KEY || key == CJK_KEY),
            "strong family 应包含粗体 CJK fallback: {strong:?}"
        );
    }
}

#[test]
fn latin_main_fonts_are_used_even_when_preferred_family_is_cjk() {
    let source = MockSource::new(&[
        ("Noto Sans", 700),
        ("Noto Sans Mono", 600),
        ("Noto Sans CJK SC", 32 * 1024 * 1024),
        ("WenQuanYi Micro Hei", 4 * 1024 * 1024),
    ]);
    let preferred = DefaultFamilies {
        proportional: Some("Noto Sans CJK SC".to_owned()),
        monospace: Some("Noto Sans Mono CJK SC".to_owned()),
    };
    let selected = select_fonts_from(&source, &preferred, None);
    assert_eq!(selected.sans.as_ref().unwrap().family, "Noto Sans");
    assert_eq!(selected.mono.as_ref().unwrap().family, "Noto Sans Mono");
    assert_eq!(
        selected.cjk_fallback.as_ref().unwrap().family,
        "Noto Sans CJK SC",
        "存在可提供粗体的 CJK 字体时，regular/strong 共用一份"
    );
}

#[test]
fn cjk_single_font_prefers_bold_capable_then_wenquanyi_then_droid() {
    let preferred = DefaultFamilies::default();
    let all = MockSource::new(&[
        ("WenQuanYi Micro Hei", 100),
        ("Droid Sans Fallback", 100),
        ("Noto Sans CJK SC", 100),
    ]);
    let selected = select_fonts_from(&all, &preferred, None);
    assert_eq!(
        selected.cjk_fallback.as_ref().unwrap().family,
        "Noto Sans CJK SC",
        "有粗体能力时只加载一份 Noto CJK 同时服务 regular/strong"
    );
    assert_eq!(
        selected.cjk_bold.as_ref().unwrap().family,
        "Noto Sans CJK SC"
    );

    let no_bold = MockSource::new(&[("WenQuanYi Micro Hei", 100), ("Droid Sans Fallback", 100)]);
    assert_eq!(
        select_fonts_from(&no_bold, &preferred, None)
            .cjk_fallback
            .unwrap()
            .family,
        "WenQuanYi Micro Hei"
    );

    let only_droid = MockSource::new(&[("Droid Sans Fallback", 100)]);
    assert_eq!(
        select_fonts_from(&only_droid, &preferred, None)
            .cjk_fallback
            .unwrap()
            .family,
        "Droid Sans Fallback"
    );
}

#[test]
fn cjk_fallback_is_inserted_once_and_reused_by_both_families() {
    let source = MockSource::new(&[
        ("Noto Sans", 700),
        ("Noto Sans Mono", 600),
        ("Droid Sans Fallback", 3_900_000),
        ("Noto Emoji", 100),
    ]);
    let definitions = build_definitions_with_override(
        &source,
        &DefaultFamilies::default(),
        Some("Droid Sans Fallback"),
    );
    let cjk_keys: Vec<&String> = definitions
        .font_data
        .keys()
        .filter(|key| key.starts_with("karst-cjk"))
        .collect();
    assert_eq!(
        cjk_keys.len(),
        2,
        "CJK 常规与粗体各一份 FontData: {cjk_keys:?}"
    );
    assert!(definitions.font_data.contains_key(CJK_KEY));
    assert!(definitions.font_data.contains_key(CJK_BOLD_KEY));
    for family in [
        FontFamily::Proportional,
        FontFamily::Monospace,
        FontFamily::Name(STRONG_FONT_FAMILY.into()),
    ] {
        let keys = &definitions.families[&family];
        assert!(
            keys.iter().any(|key| key == CJK_KEY || key == CJK_BOLD_KEY),
            "{family:?} 应复用同一 CJK fallback: {keys:?}"
        );
    }
}

#[test]
fn cjk_override_can_select_a_specific_family() {
    let source = MockSource::new(&[("WenQuanYi Micro Hei", 400), ("Droid Sans Fallback", 300)]);
    let selected = select_fonts_from(
        &source,
        &DefaultFamilies::default(),
        Some("Droid Sans Fallback"),
    );
    assert_eq!(
        selected.cjk_fallback.as_ref().unwrap().family,
        "Droid Sans Fallback"
    );
}

#[test]
fn font_summary_includes_selected_families_and_sizes() {
    let selected = SelectedFonts {
        sans: Some(mock_font("Noto Sans", 700 * 1024)),
        sans_bold: Some(mock_font_with_weight("Noto Sans", 700 * 1024, 700)),
        mono: Some(mock_font("Noto Sans Mono", 600 * 1024)),
        cjk_fallback: Some(mock_font("WenQuanYi Micro Hei", 4 * 1024 * 1024)),
        cjk_bold: Some(mock_font("Noto Sans CJK SC", 32 * 1024 * 1024)),
        emoji_fallback: None,
    };
    let summary = describe_fonts(&selected);
    assert!(summary.contains("proportional=Noto Sans"));
    assert!(summary.contains("monospace=Noto Sans Mono"));
    assert!(summary.contains("cjk_fallback=WenQuanYi Micro Hei"));
    assert!(summary.contains("MB"));
    assert!(summary.contains("emoji=egui-default"));
}

#[test]
fn mono_pairs_with_matching_proportional_family_for_baseline_alignment() {
    let source = MockSource::new(&[
        ("Noto Sans", 700),
        ("Noto Sans Mono", 600),
        ("Liberation Mono", 500),
        ("Liberation Sans", 500),
    ]);
    let preferred = DefaultFamilies::default();
    let selected = select_fonts_from(&source, &preferred, None);
    assert_eq!(selected.sans.as_ref().unwrap().family, "Noto Sans");
    assert_eq!(
        selected.mono.as_ref().unwrap().family,
        "Noto Sans Mono",
        "应优先使用与正文同族的等宽字体以对齐行内代码基线"
    );
}

#[test]
fn bold_cjk_capable_candidate_is_reused_for_regular_and_strong() {
    let source = MockSource::new(&[
        ("Noto Sans", 700),
        ("Noto Sans Mono", 600),
        ("WenQuanYi Micro Hei", 4_900_000),
        ("Noto Sans CJK SC", 32_000_000),
    ]);
    let selected = select_fonts_from(&source, &DefaultFamilies::default(), None);
    assert_eq!(
        selected.cjk_fallback.as_ref().unwrap().family,
        "Noto Sans CJK SC",
        "只加载一份 Noto CJK 同时服务 regular/strong"
    );
    assert_eq!(
        selected.cjk_bold.as_ref().unwrap().family,
        "Noto Sans CJK SC"
    );
    let definitions = build_definitions_from_selected(&selected);
    assert!(definitions.font_data.contains_key(CJK_KEY));
    assert!(definitions.font_data.contains_key(CJK_BOLD_KEY));
    let proportional = &definitions.families[&FontFamily::Proportional];
    assert!(proportional.iter().any(|key| key == CJK_KEY));
    assert!(
        !proportional.iter().any(|key| key == CJK_BOLD_KEY),
        "常规正文不应直接使用粗体字重 key"
    );
    let strong = &definitions.families[&FontFamily::Name(STRONG_FONT_FAMILY.into())];
    assert!(
        strong.iter().any(|key| key == CJK_BOLD_KEY),
        "strong family 应优先粗体 CJK fallback: {strong:?}"
    );
    let regular_font = &definitions.font_data[CJK_KEY];
    let bold_font = &definitions.font_data[CJK_BOLD_KEY];
    assert!(
        std::sync::Arc::ptr_eq(&regular_font.font, &bold_font.font),
        "常规与粗体 FontData 应共享同一份字体字节"
    );
}

#[test]
fn static_separate_bold_faces_are_loaded_for_cjk_and_latin() {
    // 模拟 UOS：Noto Sans CJK SC / Noto Sans 的 Regular 与 Bold 是分开的静态 face。
    let source = MockSource::with_weights(&[
        ("Noto Sans", 700_000, 400),
        ("Noto Sans", 750_000, 700),
        ("Noto Sans Mono", 600_000, 400),
        ("Noto Sans CJK SC", 31_000_000, 400),
        ("Noto Sans CJK SC", 32_000_000, 700),
    ]);
    let preferred = DefaultFamilies::default();
    let selected = select_fonts_from(&source, &preferred, None);
    assert_eq!(selected.cjk_fallback.as_ref().unwrap().weight.0, 400);
    assert_eq!(
        selected.cjk_bold.as_ref().unwrap().weight.0,
        700,
        "静态系统字体的粗体必须选择独立 Bold face，而不是给 Regular 设 wght=700"
    );
    assert!(
        !selected
            .cjk_bold
            .as_ref()
            .unwrap()
            .same_face(selected.cjk_fallback.as_ref().unwrap()),
        "Regular 与 Bold 是不同 face"
    );
    assert_eq!(
        selected.sans_bold.as_ref().unwrap().weight.0,
        700,
        "拉丁主字体也应使用独立 Bold face"
    );
    let definitions = build_definitions_from_selected(&selected);
    assert_eq!(
        definitions.font_data[CJK_KEY].bytes().len(),
        31_000_000,
        "常规正文应使用 Regular face 字节"
    );
    assert_eq!(
        definitions.font_data[CJK_BOLD_KEY].bytes().len(),
        32_000_000,
        "strong family 应使用独立 Bold face 字节"
    );
    assert_eq!(
        definitions.font_data[SANS_STRONG_KEY].bytes().len(),
        750_000,
        "拉丁 strong 应使用独立 Bold face 字节"
    );
}

#[test]
fn windows_yahei_regular_and_bold_faces_are_selected() {
    // 模拟 Windows：Microsoft YaHei Regular + Bold（msyh.ttc / msyhbd.ttc）。
    let source = MockSource::with_weights(&[
        ("Segoe UI", 800_000, 400),
        ("Microsoft YaHei", 15_000_000, 400),
        ("Microsoft YaHei", 15_500_000, 700),
    ]);
    let selected = select_fonts_from(&source, &DefaultFamilies::default(), None);
    assert_eq!(selected.sans.as_ref().unwrap().family, "Segoe UI");
    assert_eq!(
        selected.cjk_fallback.as_ref().unwrap().family,
        "Microsoft YaHei",
        "Windows 中文字体应使用微软雅黑"
    );
    assert_eq!(
        selected.cjk_fallback.as_ref().unwrap().weight.0,
        400,
        "常规正文使用微软雅黑 Regular"
    );
    let bold = selected.cjk_bold.as_ref().unwrap();
    assert_eq!(bold.family, "Microsoft YaHei");
    assert_eq!(bold.weight.0, 700, "strong 应使用微软雅黑独立 Bold face");
}
