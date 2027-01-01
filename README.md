# Karst

Karst 是一个本地优先的 Rust 桌面 Markdown 笔记应用：文件系统是唯一真相源，SQLite 仅作为可删除、可重建的索引；编辑器采用块模型，所有写路径统一走命令通道。

## 当前状态

- 9 个 crate 已实现：`karst-core`、`karst-markdown`、`karst-editor`、`karst-editor-egui`、`karst-vault`、`karst-index`、`karst-ui`、`karst-shell`、`karst-app`。
- `karst-sync` 为后续里程碑的预留空壳；`karst-ai` 已完成 M7a/M7b/M7c（确认层 + MockProvider + 提示词/严格 schema + Ollama/远程适配 + AI 来源标记/右侧 AI 面板/提案竞态收紧；本地 ONNX/Candle 运行时待依赖确认）。
- 全工作区 **964 个测试**通过；`scripts/ci.sh`（fmt/clippy/test/check-docs）与 GitHub Actions 门禁已建立；性能基线见 [docs/BENCH-BASELINE.md](docs/BENCH-BASELINE.md)。
- 2026-12-26 内存/模型收口：拉丁主字体优先小字体、CJK fallback 文泉驿 → Droid → Noto 且只加载一份；笔记本采用扁平顶层文件夹模型（`NoteSummary.notebook`）；note cache 2、undo 256/8MB、图片 LRU 与离屏渲染缓存裁剪。
- 搜索框支持 `@笔记本` / `#标签` 过滤（多标签 AND，带自动补全）；侧栏标签区独立滚动不限数量。
- Markdown 支持源码保留注释（`%%...%%` / HTML 注释，参考 Hortus）与正文 `#标签`/层级标签（并入侧栏标签与搜索）；表格单元格输入 `|` 自动转义。
- 已完成 M0–M2.5 功能、工程收敛（IO 异步化、渲染性能优化、模块拆分、测试分离、Markdown 扩展结构闭环）、M3 前置整改、M3a（任务列表 + Callout）、M3b（图片 + 附件）、M4 核心（高亮/上下标、脚注、引用式链接/自动链接、HTML 粘贴）与 M5 编辑体验（数学/Wikilink、命令面板、跨块选区、孤儿附件清理、AiProposal 类型、轻量代码语法高亮、脚注跳转/返回、表格单元格编辑、启动/滚动基准）。后续计划见 [docs/ROADMAP.md](docs/ROADMAP.md)：M5.5a/M5.5b 已完成；**M6 剪藏桥（M6a–M6d）已完成**；**M7a 确认层、M7b 模型适配（Ollama/远程、剪藏自动建议）与 M7c（AI 来源标记、右侧 AI 面板、竞态收紧）已完成，本地 ONNX/Candle 运行时待依赖确认**。

## 快速开始

```sh
# 运行应用（需提供或自动创建 vault 目录）
cargo run -p karst-app -- --vault /tmp/karst-vault

# 发布构建（默认 glow-only + strip/LTO/单 codegen unit/panic=abort，当前约 12.2MB）
cargo build --offline --release -p karst-app
./target/release/karst --vault /tmp/karst-vault

# 可选 wgpu 后端（默认关闭；启用后显式 KARST_RENDERER=wgpu）
cargo build --offline --release -p karst-app --features wgpu-backend
KARST_RENDERER=wgpu ./target/release/karst --vault /tmp/karst-vault

# 全工作区验证（fmt/clippy/test）
./scripts/ci.sh

# 性能基准（11 个基线场景）
cargo bench --offline -p karst-bench --bench baseline
```

> 依赖已锁定在根 `Cargo.toml` 与 `Cargo.lock`；`eframe` 不在允许的依赖范围内。

## 工作区结构

| Crate | 职责 |
| --- | --- |
| `karst-core` | 纯数据模型：块、命令、frontmatter、哈希、BlockId 匹配、session 类型 |
| `karst-markdown` | 纯函数 Markdown 解析/序列化：块规则、行内样式、表格、`ParseOptions` |
| `karst-editor` | 与 UI 无关的编辑器内核：命令处理器、撤销栈、布局缓存、IME、输入翻译 |
| `karst-editor-egui` | egui 适配：视图、输入、命中测试、渲染与块级渲染分发 |
| `karst-vault` | vault 读写、原子写入、journal/.state、notify 监听 |
| `karst-index` | SQLite/FTS5 索引、搜索、重建与对账 |
| `karst-ui` | UI 状态机、Backend trait、侧边栏、主题/组件 |
| `karst-shell` | winit 窗口/事件循环、字体与渲染后端 |
| `karst-app` | 二进制入口、启动流程、Backend 实现、单写线程 |
| `karst-clipper` | M6a/M6b/M6c/M6d 已完成：本地剪藏 HTTP 服务（hyper）、ClipSink/MockSink、HTML 清洗、app writer/config/设置页接入、reqwest 图片本地化到附件、截图入库/10 MiB 请求体 |
| `karst-ai` | M7a/M7b/M7c 已完成：确认层校验、MockProvider、diff 卡片/接受拒绝/撤销集成、剪藏排版 prompt 与严格 JSON 命令白名单、Ollama/OpenAI 兼容远程适配（HTTP 在 `karst-app`）、AI 标记辅助与 `document_content_hash`；本地 ONNX/Candle 运行时待依赖确认 |
| `karst-sync` | Git 同步（后续 M9） |
| `karst-bench` | 性能基准工具（非产品 crate；11 个基线场景） |

## 文档

从 [docs/README.md](docs/README.md) 开始阅读：

- [设计文档](docs/DESIGN.md) — 架构、数据模型、命令模型、持久化与里程碑契约
- [M5.5 与近期优化报告（2026-12-26）](docs/M5.5-REPORT-2026-12-26.md) — M5.5 完成项、性能/体积/字体/粘贴修复、验证结果与 M6 前置事项
- [第二批 A 评审 P1 修复报告（2027-01-01）](docs/REVIEW2A-P1-REPORT-2027-01-01.md) — open_url 迁移至 WindowHost、大纲视口 scroll-spy、真实窗口验收与验收中缺陷修复
- [评审后第二批 A 实施报告（2027-01-01）](docs/REVIEW-BATCH2A-REPORT-2027-01-01.md) — 前置确认、查找替换、链接/标签点击、大纲面板、搜索键盘导航与验收记录
- [评审后第一批实施报告（2027-01-01）](docs/REVIEW-BATCH1-REPORT-2027-01-01.md) — 前置确认、check-docs/谓词/模块文档/bench、5 个性能项与前后对比
- [结合 Hortus 的项目评审（2027-01-01）](docs/PROJECT-REVIEW-2027-01-01-HORTUS.md) — 代码结构、可扩展性、可读性、Markdown 功能与编辑体验的分阶段改进方案
- [Hortus Markdown 参考分析（2027-01-01）](docs/HORTUS-MARKDOWN-REFERENCE-2027-01-01.md) — 参考 Hortus 的差异矩阵、本轮注释/行内标签/表格转义实现与后续优先级
- [Windows 修复记录（2026-12-27）](docs/WINDOWS-FIX-2026-12-27.md) — glow/WGL 后端修复、Windows 微软雅黑字体与粗体选择
- [M7c 报告（2026-12-27）](docs/M7c-REPORT-2026-12-27.md) — AI 来源标记、右侧 AI 面板、快照/哈希竞态收紧、历史记录、降级三组测试与手工验收模板
- [M7b 报告（2026-12-27）](docs/M7b-REPORT-2026-12-27.md) — AI 模型适配：prompt/严格 schema、Ollama/远程/Mock、设置页、剪藏自动建议与暂存展示
- [M7a 报告（2026-12-27）](docs/M7a-REPORT-2026-12-27.md) — AI 确认层：MockProvider/提案校验、克隆文档试算、diff 卡片、接受/拒绝/撤销/journal/自动保存
- [M6d 报告（2026-12-27）](docs/M6d-REPORT-2026-12-27.md) — 评审跟进与修复：安全边界与 ClipAuthRequest 预留、截图 image_data_url 入库、10 MiB 请求体、图片块解析、HTML 表格转换、UOS 验收清单
- [M6c 报告（2026-12-27）](docs/M6c-REPORT-2026-12-27.md) — 剪藏图片本地化：reqwest+rustls、HTML 图片提取、SSRF/限额、附件入库与验证
- [M6b 报告（2026-12-27）](docs/M6b-REPORT-2026-12-27.md) — 剪藏写入路径接入、config/设置页/生命周期、journal 409、curl 与测试记录
- [M6a 报告（2026-12-26）](docs/M6a-REPORT-2026-12-26.md) — 剪藏桥独立 HTTP 服务、ClipSink/MockSink、HTML 清洗、curl 与集成测试记录
- [项目复审（2026-12-25）](docs/PROJECT-REVIEW-2026-12-25.md) — 最新整体评审：UI 补全、剪藏+AI 排版建议与里程碑调整
- [项目评审（2026-12）](docs/PROJECT-REVIEW-2026-12.md) — 初次评审与历史整改记录
- [路线图](docs/ROADMAP.md) — 新的里程碑计划
- [UI 设计规范](docs/DESIGN-UI.md)
- [Markdown 编辑器规范](docs/MARKDOWN-EDITOR-SPEC.md)
- [Markdown 扩展清单](docs/MARKDOWN-EXTENSIONS.md)
- [性能基线](docs/BENCH-BASELINE.md)
- [内存、CPU 与空闲开销工程规约](docs/PERFORMANCE-GUIDELINES.md)

历史 M2/M2.5 评审与验收报告保存在 [docs/archive/](docs/archive/)。
