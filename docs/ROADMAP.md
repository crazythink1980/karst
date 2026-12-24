# Karst 路线图（2026-12 修订版，M3 前置整改后更新）

本文档取代旧文档中的阶段排期（`DESIGN.md` 旧 §16.2 与 `MARKDOWN-EDITOR-SPEC.md` 旧 §9 中的 M3–M6 命名存在冲突）。**旧文档中的 M3–M6 仅作历史参考，后续里程碑以本文为准。**

## 基线

已完成：

- **M0 内核骨架**：核心类型、命令、撤销、布局缓存、IME、Markdown 基础解析/序列化。
- **M1 首个可运行应用**：单窗口、vault 原子保存、journal/session、无托盘关闭路径。
- **M2 Vault 与检索**：notify 矩阵、索引/FTS5/trigram/LIKE、搜索、自动保存、冲突状态、BlockId 高水位与 `.state`。
- **M2.5 设计系统与编辑器体验**：`design`/`widgets`、主题、行内灰色揭示、格式快捷键、硬换行、系统字体。
- **M2.6 工程收敛**：
  - Markdown 抽取为 `karst-markdown`；
  - 单写线程、缓冲 journal、异步打开/保存、最近文档 LRU、启动后台化；
  - 视口懒布局、O(n) 布局缓存更新、revision 缓存；
  - 测试与生产代码分离、超大模块目录化；
  - Markdown 扩展结构闭环（`BlockKind` 能力、`ParseOptions` 矩阵、块解析/序列化规则、行内样式/语义/标记元数据、渲染分发、扩展清单）。
- **M3 前置整改（已完成）**：
  - Git 仓库基线 + `.gitignore` + `scripts/ci.sh` + GitHub Actions 门禁；
  - `karst-app` 拆分：`app.rs` / `backend.rs` / `events.rs` / `startup/{mod,index,reconcile,replay}.rs`；
  - 渲染器：UOS/Deepin 通过 `/etc/os-release` 默认 `glow`，保留 `KARST_RENDERER=auto|wgpu|glow` 覆盖；wgpu 创建实例时注入 winit `OwnedDisplayHandle`；
  - 性能基准骨架 `karst-bench`（`cargo bench -p karst-bench --bench baseline`）及 [BENCH-BASELINE.md](BENCH-BASELINE.md)。

**M3a（任务列表 + Callout）已完成（2026-12-24）**：解析/模型/序列化/渲染/勾选交互/快捷键与测试均已落地，`task_lists`/`callouts` 已移入 `ParseOptions::FULLY_SUPPORTED`；基准对比无回退（见 `BENCH-BASELINE.md`）。

**M3b（图片 + 附件）已完成（2026-12-24）**：`BlockKind::Image { url, alt }` 与行内 `InlineRunKind::Image`/`InlineImage`、内容寻址 `store_attachment`（SHA-256）、本地 PNG/JPEG 纹理渲染、缺失/远程占位、拖放与剪贴板图片粘贴均已落地；剪贴板使用 egui-winit 的 `Event::PasteImage`，Linux Wayland 拖放由 `karst-shell` 原生 `wl_data_device` 桥接补齐；基准对比见 `BENCH-BASELINE.md`。

当前门禁：**689 个测试全绿**；`cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets -- -D warnings`、基准可运行。系统基线：见 `docs/BENCH-BASELINE.md`。

**优先级调整说明**：原设计把剪藏桥放在 M3、AI 放在 M4；考虑到 Markdown 扩展结构刚刚闭环且编辑器是当前核心使用路径，新计划先完成 Markdown/编辑体验（M3a/M3b–M5），再进入剪藏桥、AI、平台与同步（M6–M9）。如产品优先级改变，可将 M6 剪藏桥整体前移。

---

## 里程碑总览

| 里程碑 | 主题 | 主要范围 | 依赖 |
| --- | --- | --- | --- |
| **M3a** ✅ 已完成 | Markdown 扩展 I-a | 任务列表 E2E、Callout（5 种核心类型） | M2.6 扩展结构、M3 前置整改 |
| **M3b** ✅ 已完成 | Markdown 扩展 I-b | 图片与附件（行内/块级、粘贴/拖放、内容寻址附件） | M3a 验证过的规则/渲染链路 |
| **M4** 🔶 核心完成 | Markdown 扩展 II | 脚注、高亮/上下标、链接增强、HTML 粘贴、远程图片开关 | M3a/M3b |
| **M5** 🔶 进行中（仅剩表格单元格编辑/基准场景） | 编辑体验与性能 | 数学降级、语法高亮、表格单元格编辑、跨块选区、Wikilink、命令面板、孤儿附件清理 | M3/M4 语法模型 |
| **M6** | 剪藏桥 | axum、端口协商、token、Joplin 剪藏子集、命令通道 | M2.6 IO/Backend；app 拆分已完成 |
| **M7** | AI 确认层 | `AiProposal`/diff 卡片、确认式写入、语义检索、模型适配与降级 | `karst-core` 提案类型（M5/M6 期间可先补纯类型） |
| **M8** | 平台收口 | Wayland 销毁重建/token、托盘、Windows、无托盘环境 | 先做托盘依赖探测；渲染回退已在 M3 前置完成 |
| **M9** | 同步 | git2 提交/时间线/确认式合并 | M7 的确认式写入模式 |

---

## M3a — Markdown 扩展 I-a（任务列表 + Callout）✅ 已完成

**目标**：用已闭环的扩展结构完成两种相对纯粹的语法，端到端验证解析→模型→序列化→渲染→交互链路。

**范围**：

1. **任务列表 E2E**
   - 块级列表项支持 `checked: Option<bool>`（`#[serde(default)]` 兼容旧数据）；
   - `- [ ]` / `- [x]` 解析、序列化、渲染、勾选交互与撤销/重做；
   - 更新 `ListItem` 不变量、`BlockKind` 能力与 `content_hash` 编码（旧数据哈希保持兼容策略需说明）；
   - `ParseOptions.task_lists` 从 `PARTIAL` 移入 `FULLY_SUPPORTED`（更新 `options.rs`、`MARKDOWN-EXTENSIONS.md`）。
2. **Callout**
   - 先支持 5 种核心类型（Note/Tip/Warning/Important/Caution）；
   - 块级表示扩展（沿用 `Quote` 扩展或新变体，实现前按扩展清单确认）与解析/序列化；
   - 按类型渲染颜色/边框/图标；非法类型降级为普通引用。

**验收**：

- 两种语法 roundtrip 测试全部通过；旧笔记可正常打开（`#[serde(default)]` 兼容）。
- 重启/崩溃恢复路径对新增字段/块类型保持 BlockId 高水位与 journal 回放正确。
- `MARKDOWN-EXTENSIONS.md` 支持矩阵与 `MARKDOWN-EDITOR-SPEC.md` 语法矩阵同步更新。
- 运行 `cargo bench -p karst-bench --bench baseline`，与 [BENCH-BASELINE.md](BENCH-BASELINE.md) 对比无异常回退。
- 独立验收并打 tag `m3a`，再进入 M3b。

**完成记录（2026-12-24）**：已实现 `ListItem.checked`、`Command::SetListItemChecked`、checkbox 手绘/点击/`Ctrl/Cmd+Shift+Enter`、任务项回车续项；`Quote { callout }` 5 种类型解析/序列化/类型色背景边框图标、`[!TYPE]` 输入转换；`ParseOptions` 矩阵更新；598 测试通过，基准无回退。tag：`m3a`。

**风险**：任务列表勾选交互必须走 `Command` 通道（不能绕过 journal/撤销）；`content_hash` 编码变更需考虑已存索引/`.state` 的兼容与重建。

---

## M3b — Markdown 扩展 I-b（图片 + 附件）✅ 已完成

> 状态：已完成（2026-12-24）。摘要算法已确认使用 **SHA-256**（`sha2 = "=0.10.9"`）；附件写入 `attachments/<sha256>.<ext>`，内容相同时复用。

**目标**：补齐图片与本地附件，首次建立“内容寻址附件”路径。

**开工前需确认的决策**：

- `karst-vault::store_attachment` 的 API 签名与摘要算法：建议使用 **SHA-256** 做内容寻址（附件去重避免碰撞），笔记 `content_hash` 仍保留 fnv1a64；引入 `sha2` 依赖需在开工前确认（离线缓存/版本锁定）；若暂不引入新依赖，可先用 fnv1a64 但需在文档中明确碰撞风险并限制为本地内部路径。
- 附件目录布局：`<vault>/attachments/<sha256>.<ext>`（见 `MARKDOWN-EDITOR-SPEC.md` §5.3），返回相对 vault 的 Markdown 路径。

**范围**：

- 行内图片与独立块图片（按 MARKDOWN-EDITOR-SPEC MD-1）；
- 粘贴/拖放插入、缺失图片降级占位、渲染与命中/光标处理、宽高比布局；
- `karst-vault::store_attachment`（内容寻址、去重、原子写、相对路径）；
- 远程图片默认关闭（M4 再做 opt-in）；
- 孤儿附件清理只做设计预留（M5 实现手动清理工具）。

**验收**：

- 粘贴图片 → 附件落盘（去重）→ 渲染；缺失附件降级占位且不丢源码。
- 图片语法 roundtrip、序列化、未识别/远程图片降级测试通过。
- M3b 独立验收并打 tag `m3b`。

**风险**：附件写路径必须走 vault/单写线程的既有原子写与去重约定；图片纹理缓存/布局失效可能影响滚动帧时间（基准对比）；远程图片裁剪/加载涉及隐私与安全边界。

**完成记录（2026-12-24）**：

- `karst-vault::store_attachment(bytes, ext)`：SHA-256 内容寻址、扩展名清洗、相同内容复用、原子写；新增 2 个单测。
- `karst-core`：新增 `BlockKind::Image { url, alt }`（自定义 Deserialize、`kind_tag=7`、哈希编码含 url/alt）；`karst-markdown` 新增独立图片识别规则与序列化规则，行内解析产出 `InlineImage { url, alt }` 与 `InlineRunKind::Image`，标记元数据支持 `![` / `](url)` 灰色揭示；图片语法 roundtrip/行内/块级测试通过。
- `karst-editor-egui`：`view/image.rs` 按 URL 缓存解码纹理；`image 0.25.9` 启用 PNG/JPEG；块级图片宽度自适应容器、高度按宽高比；缺失/未解析/远程/解码失败显示占位卡片（含 alt 与状态）；当前块进入源码编辑，离开恢复图片渲染。行内图片当前渲染 alt 文本 + 链接样式 + 灰色揭示（行内位图绘制留待后续）。
- `karst-ui`/`karst-app`：`Backend` 增加 `vault_root`/`store_attachment`（默认实现兼容测试 mock）；拖放 PNG/JPEG 写入附件并插入图片块，其它文件写入附件并插入链接；`Ctrl/Cmd+V` 剪贴板图片处理 egui-winit 的 `Event::PasteImage`（`ColorImage` → PNG 编码 → 附件 → 插入图片）；远程 URL 默认不下载。
- `karst-shell`：winit 0.30 Wayland 后端不派发 `DroppedFile`，新增 `wayland_dnd.rs` 通过 `RawDisplayHandle::Wayland` 的 `wl_display`（guest 队列）绑定 `wl_data_device`，接收 `text/uri-list` 并在后台线程解析路径，经 `ShellEvent::DroppedFiles` 注入 egui `RawInput.dropped_files`，复用 UI 拖放处理。
- 手工反馈修复（2026-12-24）：剪贴板图片粘贴原先等待 `Key::V`（egui-winit 实际直接生成 `Event::PasteImage`），已改为处理 `PasteImage` 并新增 UI 事件级测试；Wayland 文件拖放已补原生桥接。
- 验证：619 测试全绿，fmt/clippy 通过；基准对比见 `BENCH-BASELINE.md`（首次加入逐段 `parse_inline` 探测导致 10k 块解析回退，已加 `![` 前缀快速过滤修复）。
- 已知限制：行内图片不绘制位图；GIF/WebP 未启用（PNG/JPEG 已启用，其它格式按占位降级）；图片解码在首次可见布局时同步进行（后台解码留待性能优化）；悬停预览/外部打开与孤儿附件清理分别在后续里程碑。

---

## M4 — Markdown 扩展 II

**目标**：补齐常见 GFM/扩展行内语法与输入降级能力。

**范围**：

- 脚注定义与引用（块 + 行内 `FootnoteRef`，跳转/回退）；
- 高亮 `==text==`、上标/下标（解析 + `InlineStyle` 渲染）；
- 引用式链接、自动链接、多反引号行内代码的渲染层完整暴露；
- HTML 粘贴转换（纯文本/片段降级策略）；
- 远程图片 opt-in 与本地缓存；
- 更新 `ParseOptions` 矩阵：将已实现字段移入 `FULLY_SUPPORTED`。

**验收**：

- 每种语法具备解析、序列化、渲染、降级与快捷键/输入测试（如适用）；
- `ParseOptions` 开关有对应正反测试；
- 粘贴 HTML/Markdown 不丢失不可识别内容。

**风险**：HTML/远程图片涉及安全与隐私边界（默认关闭、仅本地/显式 opt-in）；脚注引用需要与块级跳转/光标规则协调。

**进展（2026-12-24）**：核心语法已完成——脚注定义块 `BlockKind::FootnoteDef` + 行内 `FootnoteRef`（后处理确保单块渲染也能识别）、`==text==` 高亮后处理与 `Ctrl/Cmd+Shift+H`、上标/下标（pulldown-cmark 选项）、引用式链接后处理 + 引用定义行保留为 Paragraph、自动链接/多反引号行内代码渲染测试、HTML→Markdown 保守转换（`karst-markdown::html_to_markdown`）与 `karst-ui` 读取系统 HTML 剪贴板；`ParseOptions` 将 footnotes/highlight/superscript/subscript 移入 `FULLY_SUPPORTED`。测试 641 个全绿，基准见 `BENCH-BASELINE.md`。
**仍待后续**：远程图片 opt-in 与本地缓存（当前离线依赖中没有 HTTP/TLS 客户端，远程图片保持默认关闭占位）；脚注引用点击跳转/回退及脚注定义源码编辑显示 `[^label]: ` 前缀（当前仅编辑正文内容）。

---

## M5 — 编辑体验与性能

**目标**：把编辑体验从“行编辑 + 稳定渲染”推进到“接近完整块编辑器”。

**范围**：

- 数学块/行内数学：先降级显示源码，独立 ADR 决定公式排版；
- 代码块语法高亮（按决策使用 `syntect`，按块缓存 `LayoutJob`）；
- 表格单元格编辑（从当前整块源码编辑升级）；
- 跨块选区、Shift+方向键扩展、Home/End、Ctrl+A；
- Wikilink 解析/补全/跳转；
- 命令面板（`Ctrl/Cmd+P`；已确认当前代码未占用该快捷键）；
- 孤儿附件清理（不自动删除，需手动确认）；
- 扩展性能基准场景（启动耗时、滚动到底部后的重排等；基础 4 场景已在 M3 前置建立）。

**验收**：

- 跨块选区/撤销/复制粘贴/IME 交互通过自动化与手工回归；
- 性能基准可重复运行，结果记录在文档/CI 报告中；
- 代码高亮/表格编辑不破坏 roundtrip 与缓存失效逻辑。

**风险**：表格单元格编辑会冲击现有“单块源码 + 网格渲染”双模式，需控制状态机复杂度；跨块选区影响输入/IME/剪切板多个路径，应分步交付。

**进展（2026-12-24）**：编辑体验已完成——数学块 `BlockKind::MathBlock` 与行内数学降级显示；Wikilink `[[页面]]` / `[[页面|显示]]` 解析/渲染/点击跳转（按标题打开笔记）与 `[[` 自动补全弹窗（Enter/Tab 接受、Esc 关闭）；`Ctrl/Cmd+P` 命令面板（保存/切换主题/撤销/重做/打开笔记/清理孤儿附件）；Home/End、Ctrl/Cmd+A、Shift+左右/上下方向键选区扩展、跨块鼠标拖选（含修复行内块按下事件被激活分支吞掉的问题；拖选经过图片/表格/源码块时吸附边界且不切换其渲染/编辑模式）、双击选词、跨块选区绘制/复制/删除（复制完整块按 Markdown 序列化：标题/列表 marker/代码围栏/引用/任务项/脚注/表格图片源码；图片/表格/代码块/数学块/分隔线选中时绘制淡 accent 底色 + accent 边框）；孤儿附件扫描 → 确认弹窗 → 手动删除（`Vault::orphan_attachments`/`delete_attachments` + Backend + 命令面板）；`AiProposal`/`DiffHunk`/`AiSource`/`ProposalId`/`DiffOp` 纯类型已预置在 `karst-core`；`ParseOptions` 的 `math`/`wikilinks` 已移入 `FULLY_SUPPORTED`。测试 689 个全绿，基准见 `BENCH-BASELINE.md`。
**后续补充（2026-12-24）**：代码块语法高亮已用自包含轻量词法分析实现（Rust/Python/JS/TS/JSON/Shell/C-like/通用；注释/字符串/数字/关键字着色，离线无 `syntect` 依赖）；脚注引用点击跳转定义块与 `Alt+Left` 返回已实现；图片/表格/代码块/数学块/分隔线增加块级选区高亮；上下标增强（关闭显式 line_height 让 valign 生效并缩小字号）；中英文混排链接改由渲染层按行统一自绘下划线；修复滚动后 checkbox 命中坐标重复加偏移；Callout 改实心圆徽标图标并加大文本偏移；带显示文本的 Wikilink 在按下时捕获目标，避免揭示标记改变布局导致松手命中失效；Callout/引用多行编辑：Enter 插入换行、空尾行 Enter 退出为普通段落、行首 Backspace 合并上一行；列表/任务列表空项 Enter 退出（顶层转 Paragraph，嵌套回退上一级并沿用父级列表类型，命令 `ExitBlock` 走撤销/journal；M5 收尾收敛：`block_policy` 集中行边界/拆块类型/块首退格/列表父级回退策略，`ExitBlock` 统一列表与引用/Callout 退出，`AppliedRecord` 记录实际分配 BlockId 数以保证撤销/重做分配器一致；修复有序列表多级嵌套保存后重开丢失层级（序列化按父级列表标记实际宽度累计缩进：有序按编号位数+2、无序/任务按 2））。
**仍待后续**：表格单元格编辑、启动/滚动性能基准场景；M4 遗留的远程图片 opt-in/本地缓存与脚注定义前缀编辑（`[^label]: `）。

**可并行前置项**：`AiProposal`、`DiffHunk`、`AiSource`、`ProposalId` 等纯类型可在 M5 或 M6 期间加入 `karst-core`（无需等 M7 开工），以便 M7/M6 的 API 设计稳定。

---

## M6 — 剪藏桥（`karst-clipper`）

**目标**：实现 Joplin Web Clipper/Data API 的剪藏子集，写入统一走命令通道/vault。

**前置工程项**：`karst-app` 模块拆分已完成（`app/backend/events/startup`）；仍需梳理 `Backend` 方法分组；引入最小结构化日志（替换关键路径 `eprintln!`）。

**范围**：

- axum 本地 HTTP 服务、端口协商（127.0.0.1:41184–41194）、token 校验；
- 支持矩阵内的 POST/PUT/DELETE 与 ping；
- 剪藏请求翻译为 `Command` 批次/原子写入，更新索引；
- 与 GUI 的 notify/冲突矩阵保持一致；
- 如适用，提供 AI/后台任务入队骨架。

**验收**：

- 用真实 Joplin Web Clipper 剪藏网页（标题/正文/来源）成功写入并出现在笔记列表；
- 无自身写入引起的 notify 冲突提示；
- 未授权请求 401/403，未知路径 404；
- 写入失败不破坏原 `.md`。

**风险**：与 GUI 并发写同一路径的冲突处理；HTTP 服务线程不能直接触碰 UI 状态。

---

## M7 — AI 确认层（`karst-ai`）

**目标**：所有 AI 写入都必须经过用户确认的 diff 卡片，且可撤销/拒绝零改动。

**范围**：

- `karst-core` 补 `AiProposal`、`DiffHunk`、`AiSource`、`ProposalId` 等类型（建议 M5/M6 期间先加纯类型）；
- 检索查询构造与本地 embedding（ONNX，默认）适配，Ollama 可选探测；无模型时降级；
- 提案/diff 卡片（`karst-ui` + `karst-editor-egui` 的 `apply_batch` 入口）；
- 接受 → 作为一次可撤销批次进入 journal；拒绝 → 不产生文件改动；
- 标签建议与来源标记（遵循既有 D-6 决策）。

**验收**：

- 每个 AI 写入都有确认步骤；拒绝后磁盘与内存均无变化；
- 无模型/模型损坏时全功能降级不崩溃；
- 接受后可撤销并正确写入 journal/自动保存。

**风险**：模型体积/启动时延与内存；本地推理线程不得阻塞主线程；提案只能作用于当前打开笔记的首版约束需保持。

---

## M8 — 平台收口

**目标**：补齐桌面平台行为与托盘；渲染后端回退已前置到 M3（UOS/Deepin 默认 glow + display_handle 注入）。

**开工前依赖探测（M6 后、M8 前）**：

- `ksni`（≥0.3.7）是否提供 `current_xdg_activation_token()`、zbus 依赖与版本兼容；
- `tray-icon` 的 Linux KSNI/feature 与 X11 运行依赖；
- 确认前不写入 `Cargo.toml`，避免 M8 开工后返工。

**范围**：

- Wayland 销毁重建 + activation token；
- 托盘（ksni / Windows tray / 无托盘环境行为）；
- Windows 托盘与平台验证；
- 关闭到托盘、托盘点击重建窗口、无托盘关闭即退出；
- 渲染后端回退的回归验证（不在 M8 新实现，仅验收 UOS/Deepin/Fedora 行为）。

**验收**：

- 三平台相关手工矩阵逐项通过并记录；
- 有托盘环境关闭窗口进程存活，托盘点击能恢复窗口；
- 无托盘环境关闭即退出，重新运行能恢复 session；
- 渲染后端降级不影响编辑/保存。

**风险**：Wayland 协议/桌面环境差异；托盘库依赖；多窗口若纳入需另行设计 session/状态隔离。

---

## M9 — 同步（`karst-sync`）

**目标**：Git 作为首期同步后端，合并必须确认且产出命令批次。

**范围**：

- git2 封装、时间线/提交浏览；
- 确认式合并（不自动覆盖未保存工作）；
- 合并结果转为 `Command` 批次并通过既有撤销/journal/保存路径应用。

**验收**：

- 本地/远程冲突时不会静默覆盖工作区；
- 合并可预览、可撤销；
- 断网/损坏仓库不崩溃，错误可见。

**风险**：合并算法与块模型冲突；凭据存储（沿用 D-8，明文 0600 或系统钥匙串后置）。

---

## 跨里程碑工程项

这些工作不单独设里程碑，但应随各阶段推进：

1. **性能基准**：`karst-bench` 基础 4 场景已建立并记录 [BENCH-BASELINE.md](BENCH-BASELINE.md)；M3a/M3b/M4 每接入一种语法后对比基线并更新记录；M5 补启动耗时/滚动重排等场景。
2. **质量门禁**：Git 基线、`scripts/ci.sh` 与 `.github/workflows/ci.yml` 已建立；所有改动在本地门禁通过后提交，每个里程碑打 tag（`m3a`、`m3b` 等）。
3. **日志与可观测性**：用结构化日志替换关键路径的临时 `eprintln!`；保留启动、保存、冲突、索引、剪藏事件字段（M6 前）。
4. **应用层拆分**：`karst-app` 的 `app.rs`/`startup.rs` 已拆分为 `app/backend/events/startup`；继续整理 `Backend` 方法分组（M6 前）。
5. **文档同步**：每个里程碑结束更新 `DESIGN.md`、`MARKDOWN-EXTENSIONS.md`、`MARKDOWN-EDITOR-SPEC.md` 的支持矩阵，必要时新增该日期评审报告；历史报告归档。
6. **命令/回放兼容**：新增块类型或 `BlockKind` 变体必须检查 `content_hash`、序列化、journal/state 回放与旧数据反序列化默认值。

---

## 里程碑完成定义（DoD）

每个里程碑关闭前需满足：

- 对应范围的实现与单元/集成测试通过，`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全绿（本地用 `scripts/ci.sh`）。
- 新增语法/功能遵循 `MARKDOWN-EXTENSIONS.md` 清单并更新支持矩阵。
- 涉及 GUI/IME/文件监听的路径有手工验收记录。
- 数据安全路径（保存、冲突、崩溃回放、BlockId 分配）有回归测试或手工验证。
- 性能基准对比完成（至少运行 `cargo bench -p karst-bench --bench baseline` 并与基线对比）。
- 文档状态与实际代码一致，过期报告归档。
