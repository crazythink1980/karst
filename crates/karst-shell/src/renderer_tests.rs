use super::*;

#[test]
fn default_and_auto_resolve_to_glow() {
    assert_eq!(resolve_renderer_choice(None), RendererChoice::Glow);
    assert_eq!(resolve_renderer_choice(Some("auto")), RendererChoice::Glow);
    assert_eq!(resolve_renderer_choice(Some("glow")), RendererChoice::Glow);
    assert_eq!(
        resolve_renderer_choice(Some(" GLOW ")),
        RendererChoice::Glow
    );
    assert_eq!(resolve_renderer_choice(Some("")), RendererChoice::Glow);
    assert_eq!(
        resolve_renderer_choice(Some("unknown")),
        RendererChoice::Glow
    );
}

#[test]
fn wgpu_is_only_selected_when_feature_is_enabled() {
    #[cfg(feature = "wgpu-backend")]
    assert_eq!(resolve_renderer_choice(Some("wgpu")), RendererChoice::Wgpu);
    #[cfg(not(feature = "wgpu-backend"))]
    assert_eq!(
        resolve_renderer_choice(Some("wgpu")),
        RendererChoice::Glow,
        "未启用 wgpu-backend 时 wgpu 设置应回退 glow"
    );
}
