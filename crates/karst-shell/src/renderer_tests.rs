use super::*;

#[test]
fn renderer_choice_from_env_parses_values_and_defaults() {
    assert_eq!(RendererChoice::from_value(None), RendererChoice::Auto);
    assert_eq!(
        RendererChoice::from_value(Some("auto")),
        RendererChoice::Auto
    );
    assert_eq!(
        RendererChoice::from_value(Some("wgpu")),
        RendererChoice::Wgpu
    );
    assert_eq!(
        RendererChoice::from_value(Some("glow")),
        RendererChoice::Glow
    );
    assert_eq!(
        RendererChoice::from_value(Some(" GLOW ")),
        RendererChoice::Glow
    );
    assert_eq!(
        RendererChoice::from_value(Some("unknown")),
        RendererChoice::Auto
    );

    let expected = RendererChoice::from_value(std::env::var("KARST_RENDERER").ok().as_deref());
    assert_eq!(renderer_choice_from_env(), expected);
}
