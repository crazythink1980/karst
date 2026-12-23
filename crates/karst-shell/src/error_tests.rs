use super::*;

#[test]
fn display_messages() {
    assert!(
        ShellError::EventLoop("x".into())
            .to_string()
            .contains("事件循环失败")
    );
    assert!(
        ShellError::WindowCreate("y".into())
            .to_string()
            .contains("创建窗口失败")
    );
    assert!(
        ShellError::WgpuInit("z".into())
            .to_string()
            .contains("wgpu 初始化失败")
    );
    let both = ShellError::RendererInit {
        wgpu: "w".into(),
        glow: "g".into(),
    };
    assert!(both.to_string().contains("wgpu：w"));
    assert!(both.to_string().contains("glow：g"));
    // 可作为标准错误
    let e: Box<dyn std::error::Error> = Box::new(ShellError::WgpuInit("z".into()));
    assert!(e.to_string().contains('z'));
}
