# Karst 文档索引

本目录包含 Karst 的设计、规范、评审与路线图。**当前状态与后续计划优先以本页列出的活跃文档为准**；历史阶段报告已移入 `archive/`。

## 活跃文档

| 文档 | 作用 | 维护时机 |
| --- | --- | --- |
| [DESIGN.md](DESIGN.md) | 架构主文档：crate 边界、数据模型、命令模型、持久化、索引、线程/窗口设计 | 架构或契约变更时 |
| [UOS-ACCEPTANCE.md](UOS-ACCEPTANCE.md) | UOS/信创实机验收清单：渲染/字体/CPU、剪藏扩展、图片本地化、reqwest/aws-lc 构建等 | 发布前/目标环境验证时 |
| [REVIEW2A-P1-REPORT-2027-01-01.md](REVIEW2A-P1-REPORT-2027-01-01.md) | 第二批 A 评审 P1 修复报告：open_url 平台能力迁移、大纲视口 scroll-spy、真实窗口验收与验收中缺陷修复 | 核查第二批 A P1 关闭时 |
| [REVIEW-BATCH2A-REPORT-2027-01-01.md](REVIEW-BATCH2A-REPORT-2027-01-01.md) | 评审后第二批 A 实施报告：前置确认 10 项、查找替换/链接标签/大纲/搜索导航、验收与遗留问题 | 阅读第二批 A 改动时 |
| [REVIEW-BATCH1-REPORT-2027-01-01.md](REVIEW-BATCH1-REPORT-2027-01-01.md) | 评审后第一批实施报告：前置确认、4 个前置项、5 个性能项、bench 前后对比、验证与遗留问题 | 阅读第一批改动时 |
| [PROJECT-REVIEW-2027-01-01-HORTUS.md](PROJECT-REVIEW-2027-01-01-HORTUS.md) | 结合 Hortus 的项目评审：代码结构/可扩展性/可读性/Markdown 与编辑体验，分阶段改进路线 | 规划与重构前 |
| [HORTUS-MARKDOWN-REFERENCE-2027-01-01.md](HORTUS-MARKDOWN-REFERENCE-2027-01-01.md) | 参考 Hortus 的 Markdown 设计分析：注释/行内标签/表格转义本轮实现与后续优先级 | Markdown 演进时 |
| [WINDOWS-FIX-2026-12-27.md](WINDOWS-FIX-2026-12-27.md) | Windows 修复记录：glutin WGL 特性与窗口句柄交接、微软雅黑字体优先级/粗体 | 平台修复时 |
| [M7c-REPORT-2026-12-27.md](M7c-REPORT-2026-12-27.md) | M7c 报告：AI 来源标记、右侧 AI 面板、竞态收紧（content_hash + revision）、历史记录、降级三组测试与手工验收模板 | 每次大阶段结束后 |
| [M7b-REPORT-2026-12-27.md](M7b-REPORT-2026-12-27.md) | M7b AI 模型适配报告：prompt/严格 schema、Ollama/远程/Mock、设置页、剪藏自动建议与暂存展示、本地运行时待确认 | 每次大阶段结束后 |
| [M7a-REPORT-2026-12-27.md](M7a-REPORT-2026-12-27.md) | M7a AI 确认层报告：MockProvider/提案校验、克隆文档试算、diff 卡片、接受/拒绝/撤销/journal/自动保存 | 每次大阶段结束后 |
| [M6d-REPORT-2026-12-27.md](M6d-REPORT-2026-12-27.md) | M6d 评审跟进与修复报告：/auth 安全边界与 ClipAuthRequest 预留、截图 image_data_url 入库、10 MiB 请求体、图片块解析、HTML 表格转换 | 每次大阶段结束后 |
| [M6c-REPORT-2026-12-27.md](M6c-REPORT-2026-12-27.md) | M6c 剪藏图片本地化报告：reqwest+rustls 下载、HTML 图片提取改写、SSRF/限额、附件入库与验证 | 每次大阶段结束后 |
| [M6b-REPORT-2026-12-27.md](M6b-REPORT-2026-12-27.md) | M6b 剪藏桥接入报告：ClipSinkImpl/writer/config/设置页/生命周期、journal 409、curl 与测试记录 | 每次大阶段结束后 |
| [M6a-REPORT-2026-12-26.md](M6a-REPORT-2026-12-26.md) | M6a 剪藏桥报告：前置确认、HTTP 服务/ClipSink/HTML 清洗实现、测试与 curl 验证 | 每次大阶段结束后 |
| [M5.5-REPORT-2026-12-26.md](M5.5-REPORT-2026-12-26.md) | M5.5 与近期优化报告：完成项、内存/CPU/字体/体积/粘贴修复、验证结果、未关闭项与 M6 前置决策 | 每次大阶段结束后 |
| [PROJECT-REVIEW-2026-12-25.md](PROJECT-REVIEW-2026-12-25.md) | 2026-12-25 复审：当前状态、UI 缺口、剪藏+AI 排版建议与里程碑调整 | 每次大阶段结束后 |
| [PROJECT-REVIEW-2026-12.md](PROJECT-REVIEW-2026-12.md) | 2026-12 初次整体评审（历史基线，保留发现与整改记录） | 已归档性质，不再更新 |
| [ROADMAP.md](ROADMAP.md) | 当前里程碑计划与验收标准（2026-12-25 复审版：新增 M5.5 UI 补全，M6/M7 含剪藏与 AI 排版建议；取代旧文档中的 M3–M6 排期） | 里程碑调整时 |
| [BENCH-BASELINE.md](BENCH-BASELINE.md) | 性能基线（11 个场景）与回归对比方法 | 每次基准运行后 |
| [PERFORMANCE-GUIDELINES.md](PERFORMANCE-GUIDELINES.md) | 内存、CPU、字体、缓存、重绘/IME 与 notify 的工程规约、测量方法和评审清单 | 性能/缓存/事件循环约定变更时 |
| [DESIGN-UI.md](DESIGN-UI.md) | UI 设计规范：token、组件、主题、行内揭示 | UI 规范变更时 |
| [MARKDOWN-EDITOR-SPEC.md](MARKDOWN-EDITOR-SPEC.md) | Markdown 语法矩阵、交互与渲染规范 | 接入新语法前 |
| [MARKDOWN-EXTENSIONS.md](MARKDOWN-EXTENSIONS.md) | Markdown 扩展结构清单与 `ParseOptions` 支持矩阵 | 新增/调整扩展时 |
| [REUSABLE-RULES.md](REUSABLE-RULES.md) | egui 桌面应用通用 UI/交互与渲染后端规则 | 跨项目经验沉淀时 |
| [EDITOR-REFERENCE-NOTES.md](EDITOR-REFERENCE-NOTES.md) | Vellora / Nomo 等编辑器参考实现调研笔记 | 调研更新时 |

## 历史归档

| 文档 | 内容 |
| --- | --- |
| [archive/M2-REVIEW.md](archive/M2-REVIEW.md) | M2 阶段评审（含 P0/P1/P2 发现） |
| [archive/M2-PHASE-A-REPORT.md](archive/M2-PHASE-A-REPORT.md) | M2 Phase A 修复报告 |
| [archive/M2-PHASE-B-REPORT.md](archive/M2-PHASE-B-REPORT.md) | M2 Phase B 修复报告 |
| [archive/M2-FINAL-REPORT.md](archive/M2-FINAL-REPORT.md) | M2 最终报告（Phase A+B+C 与手工反馈修复） |
| [archive/M2.5-REPORT.md](archive/M2.5-REPORT.md) | M2.5 设计系统、行内揭示、快捷键与 UI 重构报告 |

历史报告中的测试数量、文件路径和结论只代表当时状态；例如 M2 报告中的 397–543 个测试已不代表当前门禁（当前为 963 个）。

## 当前基线（2026-12-25 复审）

- 已实现产品 crate（9）：`karst-core`、`karst-markdown`、`karst-editor`、`karst-editor-egui`、`karst-vault`、`karst-index`、`karst-ui`、`karst-shell`、`karst-app`；另有基准工具 crate `karst-bench`。
- 空壳（1）：`karst-sync`；`karst-clipper` 已完成 M6a/M6b/M6c/M6d；`karst-ai` 已完成 M7a/M7b/M7c（确认层 + MockProvider + 提示词/严格 schema + Ollama/远程适配 + AI 来源标记/右侧面板/竞态收紧；本地 ONNX/Candle 运行时待依赖确认）。
- 测试：963 个全绿；`cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets -- -D warnings` 通过；Git 基线 + `scripts/ci.sh`/GitHub Actions 已建立。
- 工程收敛已完成：Markdown crate 抽取、单写线程与异步保存/打开、缓冲 journal、视口懒布局与 O(log n) 查询、测试与生产代码分离、超大模块目录化、Markdown 扩展结构闭环、`karst-app` 模块拆分、UOS/Deepin glow 默认 + display_handle 注入、性能基准基线。
- M3a 已完成：任务列表（`checked`、checkbox 交互、`SetListItemChecked`）与 Callout（5 种核心类型）。
- M3b 已完成：独立图片块与行内图片 run、内容寻址附件（SHA-256）、本地 PNG/JPEG 纹理渲染与缺失/远程占位、拖放与剪贴板图片粘贴（剪贴板走 egui-winit `Event::PasteImage`；Wayland 拖放由 `karst-shell` 原生桥接补齐）；行内图片当前渲染 alt 文本 + 灰色揭示（行内位图绘制留待后续）。
- M4 核心已完成：高亮 `==text==`（`Ctrl/Cmd+Shift+H`）、上标/下标、脚注定义块与脚注引用、引用式链接/自动链接/多反引号渲染、HTML→Markdown 粘贴转换（含系统 HTML 剪贴板读取）；`ParseOptions` 矩阵更新。远程图片 opt-in/本地缓存与脚注点击跳转待后续。
- M5 已完成（表格单元格内联编辑 + 启动/滚动基准场景）；M5.5a 已完成（`NoteStore`/`Annotations`、writer 创建/删除、删除到 `.karst/trash/` 并清 journal/.state、新建/删除/重命名、属性弹窗与标签 chips、侧栏键盘导航、`Ctrl/Cmd+N`/`Ctrl/Cmd+Shift+P`/`F2`/`Delete` 焦点门控）；M5.5b 已完成设置与帮助、顶栏保存状态、上下文菜单/文件管理器显示、Toast 队列、空/错误/加载态与手工验收清单；M6 剪藏桥与 M7 AI 确认层计划包含“先落盘、AI 异步给出剪藏排版建议、用户确认后应用”。数学块/行内数学降级显示、Wikilink 解析/渲染/点击跳转/`[[` 自动补全、`Ctrl/Cmd+P` 命令面板、Home/End、Ctrl/Cmd+A、Shift+方向键、跨块鼠标拖选/双击选词与跨块复制/删除、块级选区高亮、孤儿附件确认清理、`AiProposal` 纯类型、轻量代码块语法高亮（自包含词法分析，替代离线不可用的 syntect）已完成；脚注引用点击跳转与 `Alt+Left` 返回也已实现。

## 文档维护约定

1. 架构/契约变化更新 `DESIGN.md`；产品阶段变化更新 `ROADMAP.md`。
2. 新 Markdown 语法按 `MARKDOWN-EXTENSIONS.md` 的清单实现，并同步更新支持矩阵与 `MARKDOWN-EDITOR-SPEC.md` 的语法矩阵。
3. 每次大阶段结束更新 `PROJECT-REVIEW-2026-12.md`（或新建对应日期评审），避免结论漂移；每接入一个语法后重跑基准并更新 `BENCH-BASELINE.md`；内存/CPU/事件循环规则变更时更新 `PERFORMANCE-GUIDELINES.md`。
4. 历史报告归档到 `archive/`，不在活跃文档中累计过期状态；归档文件顶部标注“历史归档”提示。
