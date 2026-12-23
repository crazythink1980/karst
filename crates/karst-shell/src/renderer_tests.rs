use super::*;

#[test]
fn renderer_choice_env_parses_values_and_defaults() {
    let fedora = Some("ID=fedora\n");
    assert_eq!(resolve_renderer_choice(None, None), RendererChoice::Auto);
    assert_eq!(resolve_renderer_choice(None, fedora), RendererChoice::Auto);
    assert_eq!(
        resolve_renderer_choice(Some("auto"), None),
        RendererChoice::Auto
    );
    assert_eq!(
        resolve_renderer_choice(Some("wgpu"), None),
        RendererChoice::Wgpu
    );
    assert_eq!(
        resolve_renderer_choice(Some("glow"), None),
        RendererChoice::Glow
    );
    assert_eq!(
        resolve_renderer_choice(Some(" GLOW "), None),
        RendererChoice::Glow
    );
    assert_eq!(
        resolve_renderer_choice(Some("unknown"), None),
        RendererChoice::Auto
    );
}

#[test]
fn os_release_detects_uos_and_deepin() {
    assert!(os_release_prefers_glow("ID=uos\nID_LIKE=debian\n"));
    assert!(os_release_prefers_glow("ID=deepin\n"));
    assert!(os_release_prefers_glow("ID=linuxdeepin\n"));
    assert!(os_release_prefers_glow("ID=\"uos\"\nID_LIKE=\"debian\"\n"));
    assert!(os_release_prefers_glow(
        "ID=some\nID_LIKE=\"debian deepin\"\n"
    ));
    assert!(!os_release_prefers_glow("ID=fedora\n"));
    assert!(!os_release_prefers_glow("ID=ubuntu\nID_LIKE=debian\n"));
    assert!(!os_release_prefers_glow(""));
}

#[test]
fn env_overrides_os_default_and_unset_uses_os() {
    let uos = Some("ID=uos\n");
    let fedora = Some("ID=fedora\n");
    assert_eq!(resolve_renderer_choice(None, uos), RendererChoice::Glow);
    assert_eq!(resolve_renderer_choice(None, fedora), RendererChoice::Auto);
    assert_eq!(resolve_renderer_choice(None, None), RendererChoice::Auto);
    assert_eq!(
        resolve_renderer_choice(Some("wgpu"), uos),
        RendererChoice::Wgpu
    );
    assert_eq!(
        resolve_renderer_choice(Some("auto"), uos),
        RendererChoice::Auto
    );
    assert_eq!(
        resolve_renderer_choice(Some("glow"), fedora),
        RendererChoice::Glow
    );
    assert_eq!(
        resolve_renderer_choice(Some("  "), uos),
        RendererChoice::Glow
    );
    assert_eq!(
        resolve_renderer_choice(Some("bogus"), fedora),
        RendererChoice::Auto
    );
}
