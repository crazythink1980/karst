# Windows 修复记录：glow/WGL 后端与微软雅黑字体

日期：2026-12-27

## 问题

1. Windows 下 glow 渲染后端初始化失败。
2. Windows 下中文字体希望使用微软雅黑（Microsoft YaHei）。

## 根因

1. 根 `Cargo.toml` 中 `glutin` / `glutin-winit` 使用 `default-features = false` 且只启用了 `["egl", "glx", "x11", "wayland"]`，**未启用 `wgl`**。Windows 上没有 GLX/EGL 系统显示，WGL 是 glutin 的 Windows OpenGL 后端；同时 `egui` 的 `ApiPreference` 在该特征组合下不可用，导致 glow 初始化失败。
2. 即使启用 WGL，原 `DisplayBuilder` 调用未把真实 winit 窗口句柄交给 WGL 显示/配置模板；glutin 文档指出 WGL 没有 window handle 时扩展加载受限（仅能做基础操作），会导致现代 OpenGL 上下文/扩展不可用。
3. 字体候选顺序在 Windows 上把微软雅黑排在文泉驿/Droid/Noto 之后，且粗体候选 `BOLD_CJK_CANDIDATES` 不含微软雅黑，导致 strong 字重可能退化为常规 face。

## 修复

- `Cargo.toml`：`glutin` 与 `glutin-winit` 特性加入 `wgl`（`glutin_wgl_sys` / `windows-sys 0.52` 已在 `Cargo.lock` 与离线缓存中，无新增外部 crate）。
- `crates/karst-shell/src/renderer.rs`：
  - Windows 专用 `create_glow_wgl`：`window.window_handle()` / `window.display_handle()` 取原生句柄，`Display::new(raw_display, DisplayApiPreference::Wgl(Some(raw_window)))`，配置模板 `.compatible_with_native_window(raw_window)`。
  - 抽取 `finish_glow_backend` 供 WGL 与 Linux EGL/GLX 共用；Linux/macOS 行为不变。
  - `GetGlDisplay` 仅在非 Windows 引入，避免 Windows 编译告警。
- `crates/karst-shell/src/fonts.rs`：
  - 平台化 `CJK_CANDIDATES`：Windows 优先 `Microsoft YaHei` / `Microsoft YaHei UI`；macOS 优先 `PingFang SC`；Linux/其它保持文泉驿 → Droid → Noto 顺序。
  - 平台化 `BOLD_CJK_CANDIDATES`（Windows 含微软雅黑）；粗体 face 改为跟随最终选中的常规 CJK fallback 的 `bold_by_family`（有独立 Bold face 用 Bold，否则沿用常规）。
  - 新增测试 `windows_yahei_regular_and_bold_faces_are_selected`（模拟 Segoe UI + Microsoft YaHei Regular/Bold，验证 sans 用 Segoe UI、CJK regular/bold 均使用 Microsoft YaHei 且字重 400/700）。

## 验证

- Linux 工作区：`./scripts/ci.sh` 全绿，**909 个测试**通过。
- **Windows 真机编译/运行未在本环境验证**（本机为 Linux，未安装 Windows Rust target，无法交叉编译链接）。请在 Windows 上重新执行 `cargo build --release -p karst-app`（或 `cargo run -p karst-app -- --vault=...`）；若仍失败，请把终端中 `karst-shell: 渲染器初始化失败（wgpu：…；glow：…）` 的完整错误发给我。
- 字体选择结果会在启动日志打印：`karst-shell: proportional=... cjk_fallback=Microsoft YaHei ...`，可据此确认 Windows 使用微软雅黑。
