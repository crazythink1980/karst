# Karst 路线图（2026-12-25 复审修订版）

本文档取代旧文档中的阶段排期（`DESIGN.md` 旧 §16.2 与 `MARKDOWN-EDITOR-SPEC.md` 旧 §9 中的 M3–M6 命名存在冲突）。**旧文档中的 M3–M6 仅作历史参考，后续里程碑以本文为准。**

> **2026-12-25 复审调整**：新增 **M5.5 UI 补全与设计收口**（置于 M6 剪藏桥之前）；把“剪藏内容 AI 优化排版建议”明确纳入 M7 AI 确认层的第一个垂直场景。详细评审与理由见 [PROJECT-REVIEW-2026-12-25.md](PROJECT-REVIEW-2026-12-25.md)。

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
  - 渲染器：默认且唯一发布后端为 `glutin + egui_glow`（OpenGL）；`wgpu` 降级为默认关闭的 Cargo feature `wgpu-backend`，仅显式启用并通过 `KARST_RENDERER=wgpu` 选择；
  - 性能基准骨架 `karst-bench`（`cargo bench -p karst-bench --bench baseline`）及 [BENCH-BASELINE.md](BENCH-BASELINE.md)。

**M3a（任务列表 + Callout）已完成（2026-12-24）**：解析/模型/序列化/渲染/勾选交互/快捷键与测试均已落地，`task_lists`/`callouts` 已移入 `ParseOptions::FULLY_SUPPORTED`；基准对比无回退（见 `BENCH-BASELINE.md`）。

**M3b（图片 + 附件）已完成（2026-12-24）**：`BlockKind::Image { url, alt }` 与行内 `InlineRunKind::Image`/`InlineImage`、内容寻址 `store_attachment`（SHA-256）、本地 PNG/JPEG 纹理渲染、缺失/远程占位、拖放与剪贴板图片粘贴均已落地；剪贴板使用 egui-winit 的 `Event::PasteImage`，Linux Wayland 拖放由 `karst-shell` 原生 `wl_data_device` 桥接补齐；基准对比见 `BENCH-BASELINE.md`。

当前门禁：**963 个测试全绿**；`cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets -- -D warnings`、基准可运行。系统基线：见 `docs/BENCH-BASELINE.md`。

**优先级调整说明**：原设计把剪藏桥放在 M3、AI 放在 M4；考虑到 Markdown 扩展结构刚刚闭环且编辑器是当前核心使用路径，新计划先完成 Markdown/编辑体验（M3a/M3b–M5），再进入 UI 产品闭环、剪藏桥、AI、平台与同步（M5.5、M6–M9）。**当前 UI 缺少新建/删除/重命名笔记、标签编辑、属性/设置等基本产品能力，因此 UI 补全（M5.5）必须先于剪藏桥。**

---

## 里程碑总览

| 里程碑 | 主题 | 主要范围 | 依赖 |
| --- | --- | --- | --- |
| **M3a** ✅ 已完成 | Markdown 扩展 I-a | 任务列表 E2E、Callout（5 种核心类型） | M2.6 扩展结构、M3 前置整改 |
| **M3b** ✅ 已完成 | Markdown 扩展 I-b | 图片与附件（行内/块级、粘贴/拖放、内容寻址附件） | M3a 验证过的规则/渲染链路 |
| **M4** 🔶 核心完成 | Markdown 扩展 II | 脚注、高亮/上下标、链接增强、HTML 粘贴、远程图片开关 | M3a/M3b |
| **M5** ✅ 已完成（表格单元格编辑 + 启动/滚动基准） | 编辑体验与性能 | 数学降级、语法高亮、表格单元格编辑、跨块选区、Wikilink、命令面板、孤儿附件清理 | M3/M4 语法模型 |
| **M5.5a** ✅ 已完成 | UI 补全（笔记生命周期与标签/属性） | NoteStore/Annotations、writer 创建/删除、trash/.state 清理、新建/删除/重命名、属性/标签 chips、侧栏键盘导航、快捷键 | M5 收尾；现有 `Backend`/`UiState` |
| **M5.5b** ✅ 已完成 | UI 补全与设计收口 | 设置页扩展、帮助/快捷键说明、保存状态指示、上下文菜单视觉、空/错误/加载态打磨、手工验收清单 | M5.5a |
| **M6** ✅ 已完成 | 剪藏桥 | hyper 本地 HTTP 服务、端口协商、token、Joplin 剪藏子集、确定性 HTML 清洗；M6b：ClipSinkImpl/writer CreateNoteFromClip/ReplaceNoteFromClip、journal 409、config.json（0600）、App 自动启停、ClipperControl/设置页、ClipImported、notify 去重与 tracing；M6c：reqwest 图片本地化到 `attachments/` | M5.5；`Backend` API 分组；依赖边界确认 |
| **M7a** ✅ 已完成 | AI 确认层基础设施 | MockProvider/提案校验、克隆文档试算、diff 卡片、接受/拒绝、journal/撤销/自动保存（无模型依赖） | `karst-core` 提案类型、M5.5 UI |
| **M7b** 🔶 部分完成 | AI 模型适配 + 剪藏排版建议 | 已完成：prompt/严格 JSON schema、Ollama/远程/Mock、设置页、剪藏自动建议（不自动应用）、非当前笔记提案暂存；**待依赖确认：本地 ONNX/Candle 运行时** | M7a |
| **M7c** ✅ 已完成（本地运行时待依赖确认） | AI 来源标记 + 右侧 AI 面板 + 竞态收紧 | `<!-- karst:ai -->` 标记（接受同批写入/渲染隐藏/当前块灰色揭示/光标跳过/一键移除/roundtrip）；右侧可折叠 AI 面板（当前笔记待确认+历史、请求、重新生成、session、`Ctrl/Cmd+Shift+\`）；`document_content_hash` + `base_content_hash` + revision 双校验、历史 20 条、无效提案记录；降级三组自动化 mock；手工验收模板 | M7a/M7b |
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
- `karst-editor-egui`：`view/image.rs` 按 URL 缓存解码纹理；`image 0.25.9` 启用 PNG/JPEG；块级图片宽度自适应容器、高度按宽高比；缺失/未解析/远程/解码失败显示占位卡片（含 alt 与状态）；点击图片只选中并保持渲染，获得焦点后 `Ctrl/Cmd+Enter` 才进入整图源码编辑，Esc 恢复渲染（2026-12-25 修正）。行内图片当前渲染 alt 文本 + 链接样式 + 灰色揭示（行内位图绘制留待后续）。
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
- 代码块语法高亮（M5 已用轻量词法实现替代离线不可用的 `syntect`；后续可评估增强/缓存）；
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

**进展（2026-12-24）**：编辑体验已完成——数学块 `BlockKind::MathBlock` 与行内数学降级显示；Wikilink `[[页面]]` / `[[页面|显示]]` 解析/渲染/点击跳转（按标题打开笔记）与 `[[` 自动补全弹窗（Enter/Tab 接受、Esc 关闭）；`Ctrl/Cmd+P` 命令面板（保存/切换主题/撤销/重做/打开笔记/清理孤儿附件）；Home/End、Ctrl/Cmd+A、Shift+左右/上下方向键选区扩展、跨块鼠标拖选（含修复行内块按下事件被激活分支吞掉的问题；拖选经过图片/表格/源码块时吸附边界且不切换其渲染/编辑模式）、双击选词、跨块选区绘制/复制/删除（复制完整块按 Markdown 序列化：标题/列表 marker/代码围栏/引用/任务项/脚注/表格图片源码；图片/表格/代码块/数学块/分隔线选中时绘制淡 accent 底色 + accent 边框）；孤儿附件扫描 → 确认弹窗 → 手动删除（`Vault::orphan_attachments`/`delete_attachments` + Backend + 命令面板）；`AiProposal`/`DiffHunk`/`AiSource`/`ProposalId`/`DiffOp` 纯类型已预置在 `karst-core`；`ParseOptions` 的 `math`/`wikilinks` 已移入 `FULLY_SUPPORTED`。测试 859 个全绿，基准见 `BENCH-BASELINE.md`。
**后续补充（2026-12-24）**：代码块语法高亮已用自包含轻量词法分析实现（Rust/Python/JS/TS/JSON/Shell/C-like/通用；注释/字符串/数字/关键字着色，离线无 `syntect` 依赖）；脚注引用点击跳转定义块与 `Alt+Left` 返回已实现；图片/表格/代码块/数学块/分隔线增加块级选区高亮；上下标增强（关闭显式 line_height 让 valign 生效并缩小字号）；中英文混排链接改由渲染层按行统一自绘下划线；修复滚动后 checkbox 命中坐标重复加偏移；Callout 改实心圆徽标图标并加大文本偏移；带显示文本的 Wikilink 在按下时捕获目标，避免揭示标记改变布局导致松手命中失效；Callout/引用多行编辑：Enter 插入换行、空尾行 Enter 退出为普通段落、行首 Backspace 合并上一行；列表/任务列表空项 Enter 退出（顶层转 Paragraph，嵌套回退上一级并沿用父级列表类型，命令 `ExitBlock` 走撤销/journal；M5 收尾收敛：`block_policy` 集中行边界/拆块类型/块首退格/列表父级回退策略，`ExitBlock` 统一列表与引用/Callout 退出，`AppliedRecord` 记录实际分配 BlockId 数以保证撤销/重做分配器一致；修复有序列表多级嵌套保存后重开丢失层级（序列化按父级列表标记实际宽度累计缩进：有序按编号位数+2、无序/任务按 2））。
**M5 表格完善（2026-12-25）**：表格、列表/checkbox、引用/Callout 的 Enter 空行退出统一到 `ExitBlock` + 共享空行判定；代码块整块选中（围栏源码揭示、语言编辑、双击编辑、整块删除/复制/粘贴）；手工输入 `|||` / `| a | b |` 回车创建两行表格（标题栏 + 空数据行）；表格源码末尾连续两次回车退出表格并生成普通段落；文件末尾插入表格/代码/图片等块后自动追加空普通段落；测试 859 个全绿。**M5 收尾（2026-12-25）**：表格/图片块选中（单击选中整块、不显示光标、Delete 删除、Ctrl+C/X/V 复制/剪切/替换粘贴；表格双击单元格才进入单元格编辑；图片 Ctrl/Cmd+Enter 才进入源码；`Enter` 下移、`Tab`/`Shift+Tab` 左右移动、`Shift+Enter` 上移，越过表尾结束编辑；`Esc`/点击外部退出；`Ctrl/Cmd+Enter` 保留整表源码逃生通道；提交走 `DeleteRange+InsertText` 批次并支持撤销）与启动/滚动重排基准场景已完成，基准记录见 `BENCH-BASELINE.md`。**M5 已完成**。
**移入编辑器打磨 backlog**：M4 遗留的远程图片 opt-in/本地缓存、脚注定义前缀编辑（`[^label]: `），以及行内图片位图、GIF/WebP、大图后台解码；这些不再阻塞产品 UI 与剪藏/AI 里程碑。

**可并行前置项**：`AiProposal`、`DiffHunk`、`AiSource`、`ProposalId` 等纯类型可在 M5 或 M6 期间加入 `karst-core`（无需等 M7 开工），以便 M7/M6 的 API 设计稳定。

---

## M5.5 — UI 补全与设计收口（🆕 2026-12-25 复审新增，核心已完成）

**目标**：把当前“能打开、能写、能保存”的最小外壳补齐为可日常使用的桌面笔记应用；不新增 Markdown 语法。

**背景**：当前侧栏标签只读筛选、只有自动创建首篇笔记，没有新建/删除/重命名、标签编辑、frontmatter 属性、设置页与笔记行操作。详见 [PROJECT-REVIEW-2026-12-25.md](PROJECT-REVIEW-2026-12-25.md) §4。

**范围**：

- **笔记生命周期**：新建笔记（侧栏主按钮、`Ctrl/Cmd+N`、命令面板；新 `NoteId`、`notes/<id>.md`、frontmatter、空 `Paragraph`）；删除笔记（确认弹窗、移入 `.karst/trash/`、更新索引/列表/session/LRU、当前笔记安全切换）；重命名/编辑标题（frontmatter `title`，文件仍按 NoteId 命名）。
- **标签与属性**：当前笔记属性面板（`title`、`tags`、`source_url`；`created`/`updated` 只读）；标签添加/删除/自动补全/trim/去重；通过 `SetMeta`/命令批次写回 frontmatter，走 journal 与撤销规则。
- **应用外壳**：侧栏新建按钮、笔记行 hover/右键菜单、空状态 CTA；顶栏笔记操作菜单/保存状态/设置入口；设置弹窗（主题；M6 剪藏状态与 M7 AI 来源的占位）；快捷键与帮助（`Ctrl/Cmd+N`、搜索聚焦、`F2` 重命名、`Delete` 删除确认、命令面板动作补齐）。
- **组件与无障碍**：确认弹窗、表单/标签编辑、上下文菜单、空/加载/错误/禁用态，全部使用 `DesignTokens`；键盘焦点顺序、Esc 关闭、模态焦点约束、窄窗口行为。
- **数据一致性**：新建/删除/重命名走 `Backend` 显式 API 与单写线程/索引更新；notify 去重；脏编辑时的保存/取消/丢弃规则与冲突 A/B 一致。
- **交互测试**：为新建/删除/标签/弹窗/笔记行操作补 egui 帧测试与手工验收清单。

**验收**：

- 空 vault：新建 → 编辑正文/标题/标签 → 关闭重启 → 内容与 frontmatter 完整恢复；标签筛选与搜索索引正确。
- 删除：确认/取消、当前/非当前笔记、移入 trash、索引/列表一致；重启不复活。
- 键盘/鼠标交互与弹窗焦点测试通过；Fedora Wayland 手工 smoke 通过；全量 fmt/clippy/test 通过。
- 文档同步：`DESIGN-UI.md`、`ROADMAP.md`、验收记录。

**进展（2026-12-25，M5.5a 完成）**：`Backend: Send + Sync + NoteStore + Annotations`（M2 方法签名不变）；`App` 实现 `create_new_note() -> (NoteId, PathBuf)`、`delete_note(&NoteId)`、`rename_note_title`、`open_trash_dir`、`set_tags`、`set_property`；`karst-app::writer` 新增 `CreateNote`/`DeleteNote`/`UpdateMeta`（创建失败回滚；删除先原子写 trash 副本再删原文件，清 journal + `.state`，不删附件）；`Vault::trash_dir`/`journal_state_clear`；当前笔记 title/tags/source_url 走单个 `SetMeta` 批次（一次撤销）；非当前重命名走 Backend 并失效 LRU；`UiState` 新建/删除/重命名/属性/标签 chips 自动补全、删除确认（脏编辑提示并丢弃、空 vault 空编辑器 + CTA）、侧栏上下键/Enter/F2/Delete 焦点门控、`Ctrl/Cmd+N`、`Ctrl/Cmd+Shift+P`、命令面板/右键菜单入口；设置弹窗归 M5.5b 冻结。测试：无新增依赖；全量 **707** 测试通过（UI 新建/删除/重命名/标签/快捷键/焦点，App 创建/删除/trash/元数据）。**M5.5a 已完成**。
**M5.5b+ 侧栏笔记本树（2026-12-26）**：`notes/<notebook>/` 文件夹 = 笔记本，支持带图标新建笔记本（`Vault::create_notebook`/`.karst-notebook.json` 元数据）、扁平扫描（根/顶层笔记本，深层与隐藏路径忽略）与 orphan 扫描、统一 `is_valid_note_path` 的递归 watcher、`NoteStore::list_notebooks`/`create_notebook`/`create_new_note_in_notebook`；侧栏改为“笔记本 → 笔记”树（单行标题 + 时间、折叠、每笔记本 `+` 新建笔记）、最下方回收站、下方“全部笔记 + 标签计数”筛选区；新建笔记本模态支持 6 种矢量图标。**内存与字体优化（2026-12-26）**：拉丁主字体优先小字体，CJK fallback 文泉驿 → Droid → Noto 且只加载一份；`NoteSummary.notebook`、严格笔记本错误、`None` 落根目录；note cache 2、undo 256/8MB、图片 LRU、离屏布局裁剪；模态/Toast 延迟重绘调度、RedrawRequested 重绘循环、notify Access 自激循环与 IME 候选框重复上报修复空闲 CPU 占用；测试 859 个全绿。**M5.5b（2026-12-25 完成）**：`BackendEvent::Saved` + `SaveState`（Saved/Unsaved/Saving/Error/Conflict，无 Idle；无当前笔记时隐藏）；顶栏保存状态；设置/帮助弹窗分卡片展示只读 M6 剪藏占位与 M7 AI 占位（复制 Token 禁用）；上下文菜单自定义 `menu_frame` + `widgets::button` 并加入“在文件管理器中显示”，`NoteStore::reveal_note_in_file_manager`；Toast 队列（最多 5 条顺序显示）；初始加载/空 vault 中央空态与 CTA；新增创建故障注入回滚、删除保留附件、索引创建/更新/删除命中、异步保存 `Saved` 事件与 UI 保存状态/Toast/设置渲染测试；手工验收清单见 [M5.5b-ACCEPTANCE.md](M5.5b-ACCEPTANCE.md)。

**风险**：当前笔记脏编辑与新建/删除/切换的交互；外部 watcher 与自身写入冲突；frontmatter 变更与撤销/搜索索引一致性；删除误操作（必须确认并保留 trash）。

---

## M6 — 剪藏桥（`karst-clipper`）

**目标**：实现 Joplin Web Clipper/Data API 的剪藏子集，写入统一走命令通道/vault。

**前置工程项**：`karst-app` 模块拆分已完成（`app/backend/events/startup`）；M5.5a 已完成笔记生命周期与 `Backend` API 分组；引入最小结构化日志（替换关键路径 `eprintln!`）；确认 `karst-clipper` 是否可依赖纯函数 `karst-markdown`（建议允许，仍禁止依赖 vault/ui/editor）。

**进展（2026-12-27，M6b 完成，M6 已完成）**：`karst-vault` 新增 `config.json` 读写（`AppConfig`/`ClipperSettings`/`AiSettings`，0600、原子写、未知字段保留）、`journal_is_empty`、`read_note_body`、`note_path_for_id`；`karst-core` 新增 `datetime_from_unix_millis`/`unix_millis_from_datetime`；`ClipSink::update_clip` 改为传目标 `(Frontmatter, blocks)`，删除 `ClipRecord.blocks`，PUT 不再在 clipper 内构造 Command/块差异；`karst-app` 新增 `WriterClient`/`CreateNoteFromClip`/`ReplaceNoteFromClip`（journal 非空 → 409；元数据+blocks 无变化 no-op；`match_block_ids_with_batch_alloc` 复用 BlockId；保留旧 `created`/`extra`；失败回滚）与 `ClipSinkImpl`（主动 push `NoteChangedExternally`、`ClipImported`）；`App` 按 config 自动启停剪藏、`ClipperControl`（start/stop/status/token/regenerate/port）实现；`karst-ui` 新增 `ClipperStatus`/`ClipperControl`/`BackendEvent::ClipImported`，设置页“剪藏与 AI”卡片启用/停用/端口/Token 复制与重新生成（行内确认）；`karst-bench` `BenchBackend` 使用默认实现；writer/notify/index 补 tracing；curl 全链路（含 409）通过；补充 Joplin Web Clipper 扩展兼容：`/auth` + `/auth/check` 授权握手（启用服务时自动批准；只接受本次 `POST /auth` 签发的 `auth_token`）、`body_html` 正文与逗号分隔 `tags` 载荷解析；`/folders` 返回 Karst 笔记本（`未分类` + 各笔记本），`POST /notes` 的 `parent_id` 映射到指定笔记本；集成测试模拟扩展完整握手/剪藏/笔记本路由；真实 Firefox 扩展验收待用户手工确认；全量 **859** 测试通过。

**M7a 进展（2026-12-27）**：`karst-ai` 实现 `AiProvider`/`MockProvider`/`validate_proposal`（仅依赖 `karst-core`）；`karst-editor`/`karst-editor-egui` 新增无副作用 `validate_batch`；`karst-ui` 新增 AI 提案事件/Intent、diff 卡片模态、接受/拒绝、过期/非法提案丢弃、journal/自动保存/撤销集成、命令面板“AI 排版建议”；`karst-app` 后台 MockProvider 流程；新增 10 个测试；全量 **859** 测试通过；详见 [M7a-REPORT-2026-12-27.md](M7a-REPORT-2026-12-27.md)。

**M6d HTML 表格转换（2026-12-27）**：`html_to_markdown` 支持顶层 HTML `<table>` → Markdown 管道表格（表头/分隔行、行内格式、`|` 转义、`<caption>`、`colspan`、单元格内 `<br>`/`<p>` 折叠；嵌套表格/rowspan 降级）；新增 4 个 markdown 测试与 app 端到端表格断言；全量 **859** 测试通过。

**M6d 图片解析修复（2026-12-27）**：修复剪藏图片因 `<br>`/`<figure>` 与相邻文字同段而被解析为行内图片（编辑器只显示 alt 链接）的问题：段落内独立图片行拆为 `BlockKind::Image`、支持 `[![alt](url)](href)` 链接包裹图片并保留源码、`<figure>`/`<figcaption>` 按块级转换；新增 4 个 markdown 测试并强化 app 端到端测试；全量 **859** 测试通过。

**M6d 进展（2026-12-27）**：DESIGN §12.1 增加安全边界小节（`/auth` 自动批准的单用户桌面威胁模型；预留 `BackendEvent::ClipAuthRequest { token_preview }` 用户确认接口，未实现）；确认 `__karst_unfiled__` 映射测试覆盖；`POST /notes` 支持扩展截图 `image_data_url`（data URL 解码 → `store_image` → `![Screenshot](attachments/...)`，空正文+非法 data URL → 400）；请求体上限 2 MiB → 10 MiB；新增 [UOS-ACCEPTANCE.md](UOS-ACCEPTANCE.md)（含 `aws-lc-rs` 构建、静态粗体、glow release CPU 等）；全量 **859** 测试通过；详见 [M6d-REPORT-2026-12-27.md](M6d-REPORT-2026-12-27.md)。

**M6c 进展（2026-12-27）**：采用 `reqwest = 0.13.5`（`rustls` + `system-proxy`，关闭默认特性）作为剪藏/后续 AI/同步统一 HTTP 客户端；新增 `karst-clipper::images`：HTML `<img>` 扫描（懒加载 `data-src*`、`srcset`、相对 URL 按 `base_url` 解析）、`data:image/png|jpeg` base64 解码、SSRF/重定向/大小/数量/超时限额、PNG/JPEG magic 与尺寸校验、失败回退远程 URL；新增 `ClipSink::store_image`，`ClipSinkImpl` 写入 `Vault::store_attachment`，MockSink 存内存；`POST /notes` HTML 路径本地化图片并改写为 `attachments/<sha256>.<ext>`；新增 8 个图片单元测试 + 1 个扩展载荷集成测试 + 真实 HTTPS curl 验证（W3C PNG → 附件落盘）；全量 **859** 测试通过；详见 [M6c-REPORT-2026-12-27.md](M6c-REPORT-2026-12-27.md)。

**M6a 进展（2026-12-26）**：`karst-clipper` 已实现独立本地 HTTP 服务（hyper 1.12 + hyper-util `TokioIo`/`TokioTimer`，不引入 axum；`127.0.0.1:41184–41194` 端口协商；`Connection: close`；请求体上限 2 MiB；请求头读超时 5s / 请求体读超时 10s；token 常量时间校验；`/ping`、`/notes` CRUD 子集、`/folders` 空实现、`/tags` 聚合；`ClipSink`/`ClipRecord`/`ClipSummary`/`ClipError` 与内存 `MockSink`）；`karst-markdown::html_to_markdown` 补齐 `<noscript>`、隐藏元素与危险链接过滤，新增 `looks_like_html` 保守分流；`karst-app::logging::init` + `--log-level` 接入（M6a 仅 clipper 打 tracing）；真实 TcpListener 集成测试与 curl 手工验证通过；全量 **814** 测试通过。**未完成（M6b）**：`karst-app` 实现 `ClipSinkImpl`（writer 新命令 `CreateNoteFromClip`/`ApplyClipUpdate`/`DeleteNote`、索引/notify 去重、`BlockId` 重映射）、GUI 设置页端口/运行状态、启动/关闭生命周期、真实 Joplin Web Clipper 扩展验收、writer/notify/index 的 tracing；详见 [M6a-REPORT-2026-12-26.md](M6a-REPORT-2026-12-26.md)。

**范围**：

- hyper 1.x 本地 HTTP 服务、端口协商（127.0.0.1:41184–41194）、token 校验；
- 支持矩阵内的 POST/PUT/DELETE 与 ping；
- 剪藏请求翻译为 `Command` 批次/原子写入，更新索引；
- **确定性预处理**：HTML→Markdown 保守清洗（`script/style` 丢弃、实体解码、标题/段落/列表/表格/链接/图片降级、请求体上限、危险链接过滤）；
- **先落盘返回 201**：剪藏先创建保底笔记（title/source_url/tags），并产生剪藏事件；AI 建议不阻塞响应；无模型时 no-op；
- **AI 建议入队钩子**：剪藏成功后异步触发 M7 的排版建议任务（不在 clipper 内做推理/写盘）；
- 与 GUI 的 notify/冲突矩阵保持一致；
- 设置页展示端口/运行状态（M5.5 预留）。

**验收**：

- 用真实 Joplin Web Clipper 剪藏网页（标题/正文/来源）成功写入并出现在笔记列表；
- HTML→Markdown 清洗保留正文文本与来源 URL，脚本/导航残留按规则处理；图片/资源不支持时降级并提示；
- POST 在模型不可用时不阻塞，仍返回 201；
- 无自身写入引起的 notify 冲突提示；
- 未授权请求 401/403，未知路径 404；请求体超限 413；
- 写入失败不破坏原 `.md`。

**风险**：与 GUI 并发写同一路径的冲突处理；HTTP 服务线程不能直接触碰 UI 状态；网页 HTML 是不可信输入，必须限制危险协议/脚本并做请求限流；AI 提案只能异步、可拒绝，不能阻塞剪藏响应。

---

## M7 — AI 确认层（`karst-ai`）

**目标**：所有 AI 写入都必须经过用户确认的 diff 卡片，且可撤销/拒绝零改动。**第一个垂直场景是“剪藏内容优化排版建议”。**

> **M7a 已完成（2026-12-27）**：`karst-ai` 仅依赖 `karst-core`，实现 `AiProvider`/`MockProvider`/`validate_proposal`；`EditorView::validate_batch` 克隆试算；`karst-ui` 实现 `ModalKind::AiProposal` diff 卡片、接受/拒绝、过期/非法提案零改动、journal/自动保存/撤销；`karst-app` 通过 `Intent::RequestAiProposal` + `BackendEvent::AiProposalReady/AiProposalUnavailable` 接 MockProvider；命令面板新增“AI 排版建议”。详见 [M7a-REPORT-2026-12-27.md](M7a-REPORT-2026-12-27.md)。全量 **859** 测试通过。
>
> **M7c 已完成（2026-12-27）**：`karst-core` 新增 AI 标记辅助（`AI_MARKER`/`strip_ai_marker`/`visible_char_len`/`append_ai_marker` 去重/`kind_supports_ai_marker`/`remove_ai_markers_commands`）与 `document_content_hash`（去标记；排除 updated/created/extra）；`AiProposal.base_content_hash`；`karst-ai` prompt/diff 使用可见文本并写基线哈希；`karst-editor` `apply_ai_batch` 同批次写标记且 Split/Merge/跨块删除/Exit/SetBlockKind 标记感知；`karst-editor-egui` 非当前块剔除标记、当前块灰色揭示、光标跳过标记区间与 End 跳可见末尾；`karst-ui` 手动请求携带编辑器快照、双校验过期、历史 20 条、右侧可折叠 AI 面板（当前笔记待确认/暂存/历史、请求、查看、重新生成；默认折叠；顶栏按钮/关闭按钮/`Ctrl/Cmd+Shift+\`；session 持久化）、命令面板与顶栏 `…` 菜单“移除当前笔记的 AI 标记”；`karst-app` `AiRuntime` 接受快照并校验 `base_content_hash`，降级三组自动化 mock 测试；全量 **963** 测试通过。真实 Ollama/远程手工验收模板见 [M7c-REPORT-2026-12-27.md](M7c-REPORT-2026-12-27.md)（待用户实测）。本地 ONNX/Candle 运行时仍未实现。
>
> **M7b 部分完成（2026-12-27）**：已实现 `karst-ai` 剪藏排版 prompt（当前笔记 ≤120 块、每块 ≤2000 字符、明确不可信内容）与严格 JSON 白名单解析（`set_meta`/`set_block_kind`/`replace_text`/`delete_block`/`split_block`，删除需摘要含“删除”、不可删唯一块、split 必须中间偏移）；`karst-vault` `AiSettings` 扩展；`karst-ui` `AiMode`/`AiConfigView`/`AiControl`、设置页 AI 卡片、剪藏 `ClipImported` 自动请求（`auto: true`，不自动应用）、非当前笔记提案暂存并在打开时展示；`karst-app` `ai_provider` 实现 Ollama `/api/tags` 500ms 探测 + `/api/chat`、OpenAI 兼容远程 `/chat/completions`（Bearer）、60s 超时与错误脱敏、HTTP 状态/提供方错误信息透出、缺省 `/v1` 回退；全量 **879** 测试通过。**本地 ONNX/Candle 运行时未实现**：`ort`/`candle-*`/`tokenizers` 未离线缓存且需新增依赖确认；真实 Ollama/远程服务需用户环境手工验收；`<!-- karst:ai -->` 标记与右侧面板已由 M7c 补齐。详见 [M7b-REPORT-2026-12-27.md](M7b-REPORT-2026-12-27.md)。

> **第二批 A 评审 P1 修复（2027-01-01）**：报告见 [REVIEW2A-P1-REPORT-2027-01-01.md](REVIEW2A-P1-REPORT-2027-01-01.md)。`open_url` 由 `NoteStore` 迁至 `WindowHost`（shell 平台实现，危险 scheme 白名单不变）；大纲 scroll-spy 改为基于编辑器滚动视口顶部块（`EditorView::top_visible_block`），仅滚动不移动光标也会更新；真实窗口验收（Fedora Wayland 会话，XWayland）发现并修复查找失焦不滚动、同帧 Ctrl/Cmd+Click 丢失、当前匹配高亮遮字三个缺陷；原生 Wayland 输入验收列为用户待验收。全量 **963** 测试通过，无新外部依赖。

> **评审后第二批 A 已完成（2027-01-01）**：实施报告见 [REVIEW-BATCH2A-REPORT-2027-01-01.md](REVIEW-BATCH2A-REPORT-2027-01-01.md)。完成当前笔记查找替换（`Ctrl/Cmd+F`/`Ctrl/Cmd+H`，跨块匹配、大小写、命中高亮、单处/全部替换走单个命令批次可撤销、Esc 恢复光标）；标准 Markdown 链接与 `#标签` `Ctrl/Cmd+Click` 及悬停提示（外部链接安全 scheme 白名单 + Toast，相对 `.md` 尝试打开）；右侧面板“大纲”标签页（标题树、点击跳转、光标 scroll-spy、空状态）；搜索结果 `↑/↓/Enter/Esc` 键盘导航、标题/摘要命中高亮、可清除 `@笔记本`/`#标签` 过滤 chip；`RevealState` bench 新增缓存命中路径（0.5–3.2 µs）并移除 `SidebarModel::groups` 死字段。全量 **963** 测试通过、`check-docs` 通过、无新外部依赖。

> **评审后第一批已完成（2027-01-01）**：实施报告见 [REVIEW-BATCH1-REPORT-2027-01-01.md](REVIEW-BATCH1-REPORT-2027-01-01.md)。完成 `check-docs.sh`（断链/测试计数/ParseOptions/crate 列表 + CI 接入）、公共行内谓词抽取、模块文档、`karst-bench` 11 场景与规模/随机测试；5 个性能项独立提交：源码块 `SourcePaint` 缓存 + 大代码块高亮防抖、`RevealState` 缓存、`SidebarModel` 缓存 + 笔记树/标签虚拟化、图片单线程后台解码 + Loading + mtime 失效、`list_notes` 正文标签 hash/LRU 缓存 + 删除清理。基准对比：侧栏稳定帧 3.64 ms→65 µs、10k 行代码块重绘 8.11 ms→461 µs、4K 图片首帧 261 ms→98 µs、`list_notes` 热调用 26.4 ms→24.1 ms；全量 **963** 测试通过、`check-docs` 通过、无新外部依赖。

> **结合 Hortus 的项目评审（2027-01-01）**：完整评审见 [PROJECT-REVIEW-2027-01-01-HORTUS.md](PROJECT-REVIEW-2027-01-01-HORTUS.md)，覆盖代码结构/可扩展性/可读性/Markdown 功能/编辑体验，给出阶段 A（结构清理与度量）、B（渲染性能：源码块缓存、侧栏虚拟化、图片后台解码）、C（查找替换、表格/格式动作、链接/标签交互、大纲）、D（嵌入/反链/数学/Mermaid/阅读模式）的路线与验收清单；本轮不新增实现。

> **参考 Hortus 的 Markdown 语义增强（2027-01-01）**：克隆参考 <https://github.com/groundgrounder/Hortus>（AGPL-3.0-only，仅作设计参考，未复制代码），完成第一轮：`%%...%%` 与 HTML `<!--...-->` 注释（源码保留；非活动块隐藏、当前块灰色显示；代码/数学/链接目标等受保护；支持跨行与表格单元格）；正文行内标签 `#tag`/`#父/子`（`InlineRunKind::Tag` 链接色、`extract_inline_tags`、并入 `NoteSummary.tags`，侧栏标签/搜索 `#标签` 可用）；表格单元格编辑提交时转义 `|` 防止拆列。差异矩阵与后续 P1/P2 清单见 [HORTUS-MARKDOWN-REFERENCE-2027-01-01.md](HORTUS-MARKDOWN-REFERENCE-2027-01-01.md)：表格无损模型/CJK 对齐与行列操作、完整格式动作、Wikilink 锚点/嵌入/反链/大纲、代码高亮语言扩展、公式/Mermaid（依赖决策）、独立阅读模式、`list_notes` 标签扫描性能优化。全量 **963** 测试通过。

> **搜索与侧栏小项（2026-12-28）**：侧栏标签区改为固定“标签”标题与“全部笔记”行，标签列表在剩余高度内独立垂直滚动（不限制标签数）；搜索框支持 `@笔记本` / `#标签` 过滤（多个 `#标签` 为 AND；`@未分类` 匹配无笔记本笔记；名称含空格用引号）、`@`/`#` 自动补全弹窗（↑/↓ 选择，Enter/Tab 补全，Esc 关闭，点击候选）；`Intent::Search` 增加 `allowed_note_ids`，`karst-index::search_with_filter` 在 SQL 中先过滤再 LIMIT 50（FTS5 与 LIKE 分支）。全量 **963** 测试通过。

**范围**：

- `karst-core` 的 `AiProposal`、`DiffHunk`、`AiSource`、`ProposalId` 已预置；按需补充剪藏/提案状态类型；
- **M7a 确认层基础设施**：模型适配抽象与 mock、提示/输出 schema、命令批次在克隆文档上的校验、非法输出丢弃、提案/diff 卡片（`karst-ui` + `karst-editor-egui::apply_batch`）、接受/拒绝/撤销、journal/自动保存；无模型/超时/模型损坏时降级；
- **M7b 剪藏排版建议（首个场景）**：输入剪藏笔记（标题、正文块、`source_url`、原始 HTML/Markdown）；建议标题/标签、标题层级、段落拆分、列表/表格/代码块规范化、明显导航/广告残留提示；输出必须是合法 `AiProposal`（命令批次 + `DiffHunk` 预览）；
- **安全约束**：剪藏内容是**不可信输入**（可能含提示注入/脚本/隐藏文本）；模型仅可产出当前剪藏笔记的结构化排版建议，不得写文件/访问网络/越出当前笔记；拒绝或校验失败零改动；删除类变更需在摘要中明确；远程模型默认关闭、显式 opt-in；
- 保留检索查询/本地 embedding、问答、标签建议等后续落点；先打通“剪藏 → 建议 → 确认”链路；
- 模型依赖（ONNX/Candle/Ollama/远程 HTTP）开工前单独确认离线缓存与许可证；无模型时确定性转换与普通编辑仍完整可用。

**验收**：

- 无模型环境：剪藏先落盘并可正常编辑；UI 提示 AI 建议不可用，不崩溃；
- 有 mock 模型：剪藏生成合法 `AiProposal` → diff 卡片展示 → 接受后一个原子可撤销批次、journal 正确；拒绝后磁盘与内存无变化；
- 非法/超时/提示注入/越界提案被丢弃；不改变文档、不产生外部副作用；
- 提案过期（文档已变化）时整批回滚并提示重新生成；
- 每个 AI 写入都有确认步骤；接受后可撤销并正确自动保存。

**风险**：模型体积/启动时延与内存；本地推理线程不得阻塞主线程；网页内容提示注入；模型输出格式不稳定；提案只能作用于当前笔记的首版约束需保持。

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
