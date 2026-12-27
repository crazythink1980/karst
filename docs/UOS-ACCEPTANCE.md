# UOS / 信创实机验收清单

日期：2026-12-27  
用途：记录无法由 Fedora 自动化测试覆盖、必须在 UOS/信创（及 Fedora 发布包）实机确认的项目。

## 1. 渲染 / 字体 / 资源

- [ ] `cargo build --release -p karst-app` 在目标架构（x86_64 / arm64 / 龙芯等）成功；重点确认 `reqwest` 的 `rustls` 依赖 `aws-lc-rs`（含 C/汇编）与 `rustls-platform-verifier` 能正常构建（必要时安装 cc/cmake 等构建工具）。
- [ ] 默认渲染后端为 glow（OpenGL 3.3/ES 3.0）；UOS/Deepin 自动走 glow，无 wgpu/Vulkan 卡死。
- [ ] 字体日志：`cjk_bold` 使用静态 Bold face（`wght 700`，如 Noto Sans CJK SC Bold），中文粗体真实生效；无独立 Bold 时回退可变轴 `wght=700`。
- [ ] release 构建：空 vault 空闲 CPU、VmRSS、带图笔记内存增长、IME 输入/候选框；与 M5.5 报告基线对比并记录。
- [ ] Wayland/X11 窗口销毁重建、拖放/剪贴板图片粘贴（如目标环境使用 X11，确认 Wayland DnD 不误触发）。

## 2. 剪藏服务（M6）

- [ ] 设置 → 剪藏与 AI：启用/停用、实际端口显示、起始端口修改、Token 复制、重新生成（旧 Token 失效）均正常。
- [ ] `config.json` 写入后权限为 0600（`stat -c %a ~/.karst/config.json` 或对应 vault 路径）。
- [ ] Firefox Joplin Web Clipper：首次授权握手通过（不再停在 “Permission needed / Starting...”），`/folders` 显示“未分类”与各笔记本，选择笔记本后剪藏落到 `notes/<notebook>/`。
- [ ] 普通网页剪藏：正文图片本地化到 `attachments/<sha256>.<ext>`，Karst 编辑器中图片正常显示；离线（断网）重新打开笔记图片仍可见。
- [ ] 复杂网页（>2 MiB、含多张图片）：确认 10 MiB 请求体上限下可剪藏；超限时提示 413。
- [ ] 剪藏截图（Clip screenshot）：笔记正文为本地截图图片（`![Screenshot](attachments/...)`），不是空笔记。
- [ ] HTTPS 证书校验：公共站点图片可下载；企业代理/自定义 CA 环境如需支持，记录是否需要 native roots 配置。

## 3. 遗留项

- [ ] 图片笔记约 100MB 剩余内存增长：提供图片像素尺寸并在最新 release 复测（M5.5 遗留）。
- [ ] UOS 静态粗体与 glow release CPU 最终数值记录（M5.5 遗留）。
- [ ] 真实 Firefox Joplin Web Clipper 端到端手工验收记录（P1）。
