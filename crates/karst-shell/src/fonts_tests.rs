use super::*;

fn find_cjk_font() -> Option<FoundFont> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    find_font_by_candidates(&db, CJK_CANDIDATES)
}

#[test]
fn cjk_candidates_are_nonempty_and_prefer_noto() {
    assert_eq!(CJK_CANDIDATES[0], "Noto Sans CJK SC");
    assert!(CJK_CANDIDATES.contains(&"Droid Sans Fallback"));
    assert_eq!(SYSTEM_SANS_CANDIDATES[0], "Segoe UI");
    assert!(!SYSTEM_MONO_CANDIDATES.is_empty());
}

#[test]
fn find_cjk_font_reads_bytes_and_index_if_installed() {
    // 本机（Fedora）实测应有 Noto/Droid 中文字体；若环境确实没有，跳过而不是误报失败
    match find_cjk_font() {
        Some(found) => {
            assert!(!found.family.is_empty());
            assert!(!found.bytes.is_empty(), "字体字节不应为空");
            // TTC 的 index 可能是 0（单 face）或 SC face 的索引；至少应能被 egui 接受
            let mut defs = egui::FontDefinitions::default();
            let data = egui::FontData::from_blob(found.bytes.clone(), found.index);
            defs.font_data
                .insert(found.family.clone(), std::sync::Arc::new(data));
            defs.families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push(found.family);
            // 冒烟：set_fonts 不 panic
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
    // 若系统没有 fc-match/字体配置就跳过，避免环境差异导致误报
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

    if selected.sans.is_some() {
        let proportional = &definitions.families[&FontFamily::Proportional];
        assert_eq!(
            proportional.first().map(String::as_str),
            Some(SANS_KEY),
            "系统比例字体应排在 Proportional 最前: {proportional:?}"
        );
        assert!(
            definitions.font_data.get(SANS_KEY).is_some_and(|data| !data
                .font
                .as_ref()
                .as_ref()
                .is_empty()),
            "应注册系统比例字体数据"
        );
        // CJK 回退（若与主字体不同）应排在主字体之后
        if selected.cjk_fallback.is_some() {
            assert!(
                proportional.iter().any(|key| key == CJK_KEY),
                "CJK 回退应加入 Proportional: {proportional:?}"
            );
        }
    }
    if let Some(mono) = &selected.mono {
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
            "系统等宽字体应排在 Monospace 最前: {monospace:?}"
        );
    }
    // 默认字体应保留为回退（没有系统字体时也不应清空）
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
                .any(|(_, w)| *w == 600.0)
        );
    }

    if selected.sans.is_some()
        && let Some(cjk) = &selected.cjk_fallback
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
        assert!(strong.iter().any(|key| key == CJK_STRONG_KEY));
        assert!(!cjk.bytes.is_empty(), "CJK 回退应有字体数据");
    }
}
