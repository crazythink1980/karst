# Karst 设计文档

| 项 | 内容 |
| --- | --- |
| 文档版本 | v0.31（2026-12：M7c AI 来源标记、右侧面板与竞态收紧） |
| 适用阶段 | M0–M2.5、M2.6 工程收敛、M3 前置整改、M3a、M3b、M4 核心、M5 编辑体验、M5.5 UI 补全、M6 剪藏桥、M7a/M7b/M7c AI 确认层、模型适配与来源标记/右侧面板/竞态收紧、M8（参考 Hortus：注释/行内标签/表格转义）已完成（本地 ONNX/Candle 运行时待依赖确认）；其余项以 [ROADMAP.md](ROADMAP.md) 为准 |
| 基线工具链 | `cargo 1.100.1 (3acc79c0c 2026-11-05)`、`rustc 1.100.1 (20ddd0171 2026-11-25)`（本机实测） |
| 需求基线 | 本会话用户提供的项目规格（定位、技术栈、架构原则、硬约束） |

**状态图例**（全文通用）：

- `已实现`：仓库中存在代码且已验证。
- `未实现`：只有设计，无代码。
- `待验证`：设计依赖某个外部事实（crate 是否存在/版本/API/平台能力），实现前必须先确认。

> **2026-12-25 复审**：新增 **M5.5 UI 补全与设计收口**（新建/删除/重命名笔记、标签与属性、设置等），并将“剪藏内容 AI 优化排版建议”纳入 M7 首个垂直场景。详见 [PROJECT-REVIEW-2026-12-25.md](PROJECT-REVIEW-2026-12-25.md) 与 [ROADMAP.md](ROADMAP.md)。

> **当前状态（2027-01-01）**：M0–M2.5、M2.6 工程收敛、M3 前置整改、**M3a（任务列表 + Callout）**、**M3b（图片 + 附件）**、**M4 核心（高亮/上下标、脚注、引用式链接/自动链接、HTML 粘贴）** 与 **M5 编辑体验（数学降级、Wikilink 解析/跳转/补全、命令面板、导航与跨块选区/鼠标拖选/双击选词、孤儿附件清理、AiProposal 类型、表格单元格编辑、启动/滚动基准）** 已完成；9 个产品 crate 已实现（`karst-core`/`karst-markdown`/`karst-editor`/`karst-editor-egui`/`karst-vault`/`karst-index`/`karst-ui`/`karst-shell`/`karst-app`），`karst-clipper` 已完成 M6a/M6b/M6c/M6d（独立剪藏 HTTP 服务 + ClipSink/MockSink + HTML 清洗 + 真实 writer/配置/设置页接入 + reqwest 图片本地化 + 截图入库/10 MiB 请求体），`karst-ai` 已完成 M7a/M7b/M7c（确认层校验 + MockProvider + diff 卡片 + 剪藏排版 prompt/严格 JSON 白名单 + Ollama/OpenAI 兼容远程适配 + AI 来源标记/右侧 AI 面板/提案竞态收紧；本地 ONNX/Candle 运行时待依赖确认），`karst-sync` 仍为空壳；另有基准工具 crate `karst-bench`。全工作区 **966 个测试**通过，`cargo fmt --all -- --check` 与 `cargo clippy --offline --workspace --all-targets -- -D warnings` 通过。
>
> 工程收敛包含：Markdown 解析/序列化抽离为 `karst-markdown`；单写线程、缓冲 journal、异步打开/保存、最近文档 LRU、`StartupGate`；视口懒布局与 O(n) 布局缓存更新；测试与生产代码分离；超大模块目录化；Markdown 扩展结构闭环（块/行内能力、解析与序列化规则、渲染分发、扩展清单）。M3 前置整改已完成：Git 基线 + CI 门禁、`karst-app` 模块拆分、性能基准骨架与 [BENCH-BASELINE.md](BENCH-BASELINE.md)。渲染后端现默认且唯一发布为 `glutin + egui_glow`，`wgpu` 作为默认关闭的可选 Cargo feature。M3a 已实现任务列表（`ListItem.checked`、checkbox 渲染/点击、`SetListItemChecked`）与 Callout（`Quote.callout` 5 种类型）；M3b 已实现 `BlockKind::Image { url, alt }`、行内 `InlineImage` 元数据、内容寻址附件（`store_attachment`，SHA-256）、本地 PNG/JPEG 纹理渲染/占位、拖放与剪贴板图片粘贴（剪贴板走 egui-winit `Event::PasteImage`；Linux Wayland 文件拖放由 `karst-shell` 的 `wayland_dnd` 桥接补齐；行内图片当前渲染 alt 文本 + 灰色揭示）。M4 核心已实现高亮 `==text==`、上标/下标、脚注定义块 `BlockKind::FootnoteDef` 与引用后处理、引用式链接后处理与定义行保留、自动链接/多反引号渲染测试，以及 HTML→Markdown 粘贴转换；M5 已实现数学块/行内数学降级显示、Wikilink 解析/渲染/点击跳转/`[[` 补全、`Ctrl/Cmd+P` 命令面板、Home/End、Ctrl/Cmd+A、Shift+方向键、跨块鼠标拖选/双击选词与跨块复制/删除、块级选区高亮、孤儿附件确认清理、`AiProposal` 纯类型、轻量代码块语法高亮、脚注点击跳转/返回、表格单元格内联编辑（Enter/Tab 单元移动、Ctrl/Cmd+Enter 整表源码）与启动/滚动基准；M5.5a 已实现 `NoteStore`/`Annotations` 后端分组、writer 创建/删除/元数据更新、删除到 `.karst/trash/`（丢弃脏编辑、清 journal/.state、不删附件、空 vault 空状态 CTA）、新建/重命名/属性弹窗（title/tags chips 自动补全/source_url + 只读时间/extra）、侧栏键盘导航与 `Ctrl/Cmd+Shift+P`/`F2`/`Delete`（仅侧栏焦点）、设置弹窗冻结；M5.5b 已实现 SaveState + `BackendEvent::Saved` 顶栏保存状态、设置/帮助分页只读占位、上下文菜单视觉与 reveal API、Toast 队列、空/加载态与手工验收清单；远程图片 opt-in/本地缓存、脚注定义前缀编辑等仍待后续。文档索引见 [README.md](README.md)；最新评审见 [PROJECT-REVIEW-2026-12.md](PROJECT-REVIEW-2026-12.md)，后续里程碑见 [ROADMAP.md](ROADMAP.md)；历史 M2/M2.5 报告已归档到 `docs/archive/`。

---

## 1. 当前状态摘要

| 项目 | 状态 | 说明 |
| --- | --- | --- |
| Cargo workspace | 已实现 | 根 `Cargo.toml`（workspace，resolver 3）+ 9 个产品实现 crate + 空壳 crate `karst-sync` + 工具 crate `karst-bench` + `Cargo.lock`；已纳入 Git（`master` 基线提交 + 阶段性提交） |
| `karst-core` | 已实现（M0/M1 + M3a/M3b + M4 + M5） | 类型、trait、哈希、`match_block_ids`、`Frontmatter`/`yaml_bridge`、`NoteId`、`KarstError`、`SessionState`/`WindowSession`、`Table`/`Image`/`FootnoteDef`/`MathBlock` 块类型、`BlockKind` 结构能力方法、`CalloutKind`、任务 `checked`、`SetListItemChecked` 命令、`InlineKind::Highlight`、`AiProposal`/`DiffHunk`/`AiSource`/`ProposalId`/`DiffOp` 纯类型、AI 标记辅助（`AI_MARKER`/`strip_ai_marker`/`remove_ai_markers_commands`）、`document_content_hash`、旧 `"Quote"` JSON 兼容；55 单测 |
| `karst-markdown` | 已实现（抽取 + 扩展结构闭环 + M3a/M3b + M4 + M5 + M6d + M8） | 块级/行内/表格解析、frontmatter 拆分、序列化、`ParseOptions`、`block/rules`/`serialize/rules`、`InlineStyle`/`InlineRunKind`/`MarkerInfo`；任务列表/Callout、图片、脚注（`FootnoteDef`/`FootnoteRef`）、高亮/上下标、引用式链接/自动链接、HTML 转换（含 HTML 表格→GFM 表格、figure/figcaption、独立图片块）、数学块/行内数学降级、Wikilink（`InlineRunKind::WikiLink`）、注释（`InlineRunKind::Comment`：`%%...%%`/HTML）、行内标签（`InlineRunKind::Tag` + `extract_inline_tags`）、表格单元格 `|` 转义；71 单测 + 48 集成测试（含 AI 标记 roundtrip） |
| `karst-editor` | 已实现（M0/M2 + M3/M4/M5 + M7a 校验） | `DocumentSession`、`DocHandler`、撤销/重做、`BlockIdAllocator`、`LayoutCache`/`MemoryLayoutCache`、`TextMeasurer`、`ImeState`、`translate_input`、输入拦截、布局测量；图片/脚注/数学块换行校验与回车退出、`InlineKind::Highlight` 切换、`validate_batch` 克隆试算、`apply_ai_batch`（同批次 AI 标记写入）；标记感知的 Split/Merge/DeleteRange/ExitBlock/SetBlockKind；Markdown 解析/序列化由 `karst-markdown` 提供，本 crate 仅保留兼容 re-export；189 单测 + 5 集成测试 |
| `karst-editor-egui` | 已实现（M1/M2 + M3a/M3b + M4 + M5 + M7a 校验） | `EditorView`、`EguiTextMeasurer`、渲染、输入翻译、IME、方向键/Tab 焦点锁、基于 galley 的精确命中/光标、行编辑模式、选区/剪贴板、Markdown 粘贴、逐块布局缓存、`RenderStyle`/`RevealState`、格式快捷键；`rendered/` 按职责拆分并通过 `RenderRoute` 分发；任务 checkbox、Callout、图片块纹理缓存/占位；高亮/上下标/脚注引用/数学/Wikilink 渲染与揭示；Home/End、Ctrl/Cmd+A、Shift+方向键、跨块鼠标拖选/双击选词、Wikilink 跳转/补全插入、块级选区高亮、轻量代码语法高亮、脚注跳转/返回、统一自绘链接下划线、Callout 徽标图标、`validate_batch`、AI 标记渲染隐藏（非当前块）/当前块灰色揭示、光标跳过标记与 End 跳可见末尾；注释非活动隐藏/当前块灰色、表格网格隐藏注释、行内标签链接色；159 单测 |
| `karst-vault` | 已实现（M1/M2 + M3b + M5 + M6b/M7b 配置） | 原子写入、Vault 读写、内容寻址附件 `store_attachment`（SHA-256、扩展名清洗、去重）、孤儿附件扫描/指定删除 `orphan_attachments`/`delete_attachments`、缓冲 journal（单调 seq、`next_block_id` hint）、`.state`、session、notify watcher（多 hash 登记 + 二次判定）、`config.json`（`AppConfig`/`ClipperSettings`/`AiSettings`，0600 原子写、未知字段保留）；`list_notes` 合并 frontmatter 与正文行内标签；77 单测 |
| `karst-index` | 已实现（M2） | schema/能力探测、FTS5/trigram + LIKE 搜索、重建与启动对账、`block_ids` 高水位与 block 同步、`note_id_by_path`/`all_note_paths`、`search_with_filter` 白名单过滤；27 单测 |
| `karst-ui` | 已实现（M1/M2.5 + M3b + M4 + M5 + M6/M7） | `Backend`（含 `vault_root`/`store_attachment`/孤儿附件）、`NoteStore`/`Annotations`/`ClipperControl`/`AiControl`、`UiState`、`design`、`widgets`、`icons`、主题切换与持久化、侧边栏/搜索/标签、冲突条 A/B、自动保存与失败重试、`flush`、最近文档缓存；拖放与剪贴板图片/HTML 粘贴；命令面板（`Ctrl/Cmd+P`）、Wikilink 补全/跳转、孤儿附件确认清理；剪藏设置/Token 管理、AI 设置卡片与提案 diff 卡片（接受/拒绝/暂存）、右侧 AI 面板（当前笔记提案/历史/请求/重新生成）、双校验过期、AI 标记移除入口；171 单测 |
| `karst-shell` | 已实现（M1/M2.5 + M3b） | winit 事件循环与单窗口、系统默认字体（含 strong 粗体 CJK fallback；支持独立 Bold face）、默认且唯一发布渲染后端为 glow（`wgpu-backend` 可选 feature）、`WindowHostImpl`、自动保存/重试 deadline 驱动、关闭 flush；Wayland 原生拖放桥接（`wayland_dnd.rs`）；29 单测 |
| `karst-app` | 已实现（M1/M2 + 工程收敛 + 模块拆分 + M6/M7） | 入口、`--vault`；模块：`app.rs`（App 创建/剪藏生命周期）、`backend.rs`（`Backend`/`ClipperControl`/`AiControl` 实现与笔记辅助）、`clip_sink.rs`、`ai_provider.rs`（Ollama/远程/Mock 与后台提案）、`events.rs`（notify 消费/外部事件）、`startup/{mod,index,reconcile,replay}.rs`（重建/对账/回放）、`writer.rs`（单写线程）；异步打开/保存、搜索 request_id/错误回传与白名单过滤、手动快照/自动读盘 AI 请求与降级门控；79 单测 |
| `karst-clipper` | 已实现（M6） | 本地剪藏 HTTP 服务、ClipSink/MockSink、HTML 清洗/表格转换、reqwest 图片本地化、截图入库；M6a–M6d；14 单测 + 10 集成测试 |
| `karst-ai` | 已实现 M7a/M7b/M7c（本地运行时待确认） | `AiProvider`/`MockProvider`、`validate_proposal`、`build_clip_layout_prompt`（隐藏 AI 标记）、`parse_proposal_response`（严格 JSON/命令白名单、`base_content_hash`）；仅依赖 `karst-core`；Ollama/远程 HTTP 在 `karst-app`；本地 ONNX/Candle 待依赖确认；8 单测 |
| `karst-sync` | 未实现（空壳） | 只有 `Cargo.toml` + `lib.rs` 中文 doc 注释；对应后续 M9 |
| 依赖版本锁定 | 已实现 | 精确版本 + `Cargo.lock`；CI（`scripts/ci.sh` + GitHub Actions）与基准见 §15/ROADMAP |
| 平台适配（Windows/X11/Wayland） | 部分实现 | 单窗口与无托盘路径已实现；托盘、Wayland token、Windows 托盘等按 ROADMAP M8 收口 |

当前依赖版本以根 `Cargo.toml` 与 `Cargo.lock` 为准（精确锁定）。当前主要外部依赖：

- UI/平台：`egui`/`egui-winit`/`egui_glow` 0.37.0 系列、`winit 0.30.13`、`glutin`/`glutin-winit`、`fontdb`；`egui-wgpu`/`wgpu`/`pollster` 归入默认关闭的 `wgpu-backend` feature。
- Markdown/存储/索引：`pulldown-cmark 0.13.6`、`rusqlite 0.37.0`（bundled）、`notify 8.2.0`、`chrono 0.4.46`、`sha2 0.10.9`。
- 图片/附件：`image 0.25.9`（启用 PNG/JPEG 解码）、`arboard 3.7.0`（`egui-winit` 用于剪贴板文本/图片读取；`karst-ui` 用于 M4 HTML 剪贴板读取）。
- Wayland 拖放：`wayland-client 0.31.15`、`wayland-backend 0.3.17`（仅 Linux，与 winit 共用 libwayland 连接）。
- 运行时/序列化：`tokio 1.54.2`、`serde 1.0.230`、`serde_json 1.0.154`、`yaml_serde 0.10.7`、`getrandom 0.4.4`。

`eframe` 仍禁止引入（任何 `Cargo.toml` 都不得出现）。新增依赖仍需确认版本/特性并提交更新后的 `Cargo.lock`；详细清单见 §15。

---

## 2. 目标与非目标

### 2.1 目标（首个正式版本内）

1. 单进程、单二进制的 Rust 原生桌面应用，winit 事件循环由 `karst-shell` 直接持有；**不用 eframe**。
2. 文件系统是唯一真相源：每篇笔记是一个带 YAML frontmatter 的 `.md`；SQLite 仅是**可删除、可重建**的索引。
3. 块模型编辑器内核（`karst-editor`，不依赖 egui）从第一天就具备：块级 `LayoutCache` 接口、视口裁剪、命令化编辑、撤销/重做、IME 状态机。
4. 所有写路径（UI 编辑、AI 提案、剪藏桥、外部变更导入、同步合并）统一走 `Command` 通道。
5. 本地优先 AI：默认 ONNX embedding + 本地小模型，Ollama 可选探测，远程 API 必须用户显式 opt-in；AI 输出一律是 `AiProposal`，经 diff 确认层才可写入。
6. 兼容 Joplin Web Clipper / Data API 的**剪藏所需子集**，监听 `127.0.0.1:41184–41194`。
7. 平台差异只存在于 `karst-shell/src/platform/{windows,linux}.rs` 以及 `PlatformShell` 的实现里。
8. 界面克制：内容区实色高对比；毛玻璃/半透明只用于导航层与浮层。

### 2.2 非目标（明确不做，至少 M0–M2 不做）

- 当前行的所见即所得行内编辑、图片内联、块拖拽排序 UI、多栏、公式排版（表格已支持网格内单元格编辑，整表源码作为回退）。
- `eframe`、daemon + GUI 双进程、IPC 服务、子进程分离。
- 完整 Joplin Data API（只做剪藏子集，见 §12.2）。
- 内置云服务；同步首期只做 Git（git2）。
- macOS 验证、移动端。
- “拒绝最小化”：xdg-shell 不提供，用户仍可通过 WM 最小化；恢复走“销毁重建 + token”路径。
- 在 Wayland 下 `set_visible(false)` 隐藏窗口（不可行；见 §6.4）。

---

## 3. 术语

| 术语 | 含义 |
| --- | --- |
| Vault | 用户选定的笔记根目录，包含 `notes/`、`attachments/`、`.karst/` |
| Note | 一个 `.md` 文件 + frontmatter + 块序列 |
| Block | 文档的块级单元（段落/标题/列表项/代码块/引用/分隔线） |
| Command | 对 `Document` 的唯一合法写操作描述（§8） |
| `CommandHandler` | 命令执行器：持有 `Document`，维护撤销所需的逆向记录 |
| Journal | `.karst/journal/<note-id>.log`，每条 Command 一行 JSON |
| Session | 单个窗口的 UI 恢复状态，`.karst/sessions/<window-id>.json` |
| Proposal | `AiProposal`，AI 给出的命令批次 + diff 预览，等待用户确认 |
| Dirty | 内存文档有尚未写入 `.md` 的 Command |

---

## 4. 总体架构

### 4.1 Crate 依赖图（严格单向）

```
karst-app
  ├─> karst-shell
  │     └─> karst-ui
  │           └─> karst-editor-egui
  │                 ├─> karst-editor ─┐
  │                 └─> karst-markdown ┤
  ├─> karst-ui / karst-editor-egui / karst-editor        (装配与实现 Backend 需要)
  ├─> karst-vault ──> karst-markdown ──┤
  ├─> karst-index ─────────────────────┤── 这 5 个业务 crate 只依赖 karst-core / karst-markdown
  ├─> karst-clipper ───────────────────┤
  ├─> karst-ai ────────────────────────┤
  └─> karst-sync ──────────────────────┘
```

硬规则（评审与 CI 都要查）：

| 规则 | 说明 |
| --- | --- |
| `karst-editor`/`karst-core` 不出现 `egui*`/`winit`/`eframe` | 内核与 UI 框架解耦 |
| `karst-shell` 不依赖 vault/index/clipper/ai/sync | shell 只认识 `karst-ui`（及其 trait）与渲染/平台依赖 |
| `karst-ui` 不依赖 vault/index/clipper/ai/sync | UI 通过 `karst_ui::Backend` trait 访问数据，由 `karst-app` 实现 |
| `karst-editor-egui` 只依赖 `egui` + `karst-editor` + `karst-markdown` + `karst-core` | 渲染后端，不含业务 |
| 业务 crate 之间互不依赖 | 需要协作（如 clipper 触发 AI）由 `karst-app` 编排 |
| `karst-clipper` 只依赖 `karst-core`、`karst-markdown` 与 HTTP/日志基础设施（tokio/hyper/http/http-body-util/tracing） | 不依赖 vault/ui/editor/index/shell；写入通过自身 `ClipSink` trait 注入，由 `karst-app` 实现 |
| 不出现 `eframe` | 任何 `Cargo.toml` |

补充说明：

- **`Backend` 定义在 `karst-ui` 的权衡**：`Backend` 同时被 UI 与 shell 使用（shell 的关闭/退出路径要调 `load_session`/`save_session`，M1 起关闭前保存改由 `karst-ui` 的 `UiState::flush(backend)` 完成，见 §4.3），所以放在 `karst-ui`，`karst-shell → karst-ui` 的耦合是可接受的——shell 的职责本来就是驱动 UI 渲染与窗口生命周期。若未来想让 shell 更中立，可把 `Backend`、`Intent`、`BackendEvent`、`SessionState` 移到 `karst-core` 或独立的 `karst-app-api` crate。
- **`CommandHandler` 封装在 `karst-editor-egui` 内部**：`karst-ui` 不直接持有或操作 `CommandHandler`，只通过 `karst-editor-egui` 的 `EditorView` 方法（`apply_batch` / `undo` / `redo`）间接驱动命令通道（见 §4.3）。
- **架构收敛：Markdown 解析/序列化已从 `karst-editor` 抽出为独立 `karst-markdown` crate**（底层是 `pulldown-cmark`，只依赖 `karst-core`）。`karst-vault`、`karst-editor`、`karst-editor-egui`、`karst-ui` 直接依赖 `karst-markdown`；`karst-vault` 不再依赖 `karst-editor`，解除了“存储层反向依赖编辑器内核”的耦合。`karst-editor` 保留同名 re-export 以兼容既有调用。
- **M2 例外：`karst-index` 只依赖 `karst-core` + `rusqlite`，不依赖 `karst-vault` / `karst-editor`。** `NoteSummary`、`SearchHit`、`ParsedNote` 移入 `karst-core`（原 crate re-export 同一类型），文件 I/O 与 `parse_markdown` 由 `karst-app` 编排后把 `ParsedNote` + `content_hash` 传给索引层。`karst-index` 内不读文件。

### 4.2 Crate 职责表

| Crate | 职责 | 明确不做 |
| --- | --- | --- |
| `karst-core` | `Document`、`Block`、`BlockKind`、`NoteId`、`BlockId`、`Cursor`、`Selection`、`Command`、`CommandEffect`、`CommandHandler` trait、`AppliedRecord` 等纯数据类型；`KarstError`；`Frontmatter`；内容哈希。**`AiProposal`、`DiffHunk`、`AiSource`、`ProposalId`、`DiffOp` 纯类型已在 M5 预置** | 不读写文件、不依赖任何 GUI/异步运行时 |
| `karst-markdown` | Markdown 块级解析/序列化、行内 Markdown 与表格解析、灰色揭示标记语法解析（纯函数，底层 `pulldown-cmark`；模块：`block`/`serialize`/`inline`/`frontmatter`/`options`；块规则 `block/rules`、序列化规则 `serialize/rules`；`ParseOptions` 支持矩阵见 `MARKDOWN-EXTENSIONS.md`） | 不依赖编辑器状态机、文件 IO 或 GUI |
| `karst-editor` | 命令处理器实现、撤销/重做栈、`DocumentSession`、`LayoutCache` trait + 默认内存实现（O(n) 批量更新、估算高度与视口懒布局）、视口裁剪、IME 状态机、输入拦截（块级快捷键） | 不依赖 egui；不做文件落盘；不再承载 Markdown 解析器（仅保留 `karst-markdown` 兼容 re-export） |
| `karst-editor-egui` | `EditorView`（封装 `DocumentSession`，暴露 `apply_batch`/`undo`/`redo`）；egui 渲染：块样式绘制、光标/选区/IME preedit 绘制、事件翻译（egui 输入 → 内核事件）、`LayoutCache` 的测量实现；`rendered/dispatch.rs` 按 `RenderRoute` 分发行内/表格/源码渲染 | 不含业务状态机 |
| `karst-ui` | 侧边栏、编辑器视图宿主、命令面板、AI diff 卡片、设置页、Toast、空/加载状态；`Backend` trait、`Intent`、`BackendEvent`、`SessionState` | 不直接碰文件/DB/网络 |
| `karst-shell` | winit `ApplicationHandler`、事件循环、窗口生命周期、托盘、渲染器选择与降级、`platform/{windows,linux}.rs`、`PlatformShell` | 不依赖业务模块 |
| `karst-vault` | 文件读写、frontmatter 序列化、原子写入、notify 监听与去重、journal/session/config 读写 | 不依赖编辑器内核；Markdown 解析/序列化交给 `karst-markdown` |
| `karst-index` | rusqlite(FTS5) schema、增量索引、embedding 存储、混合检索、重建 | 不是真相源 |
| `karst-clipper` | hyper 1.x 本地 HTTP/1.1 服务（127.0.0.1:41184–41194）、token 校验、Joplin 剪藏子集、确定性 HTML 清洗、`ClipSink` trait 与 M6a 内存 MockSink | 不依赖 vault/ui/editor/index/shell；不直接写 `.md`（M6b 经 `karst-app` 的 `ClipSinkImpl` 走 vault/writer） |
| `karst-ai` | 确认层类型与流程、检索查询构造、模型适配（ONNX/Candle/Ollama/远程）、降级 | 没有任何绕过 Command 的写权限 |
| `karst-sync` | git2 封装、时间线/提交浏览、合并产出 Command 批次 | 不自动后台 push 覆盖用户工作区 |
| `karst-app` | 二进制入口、全局状态、tokio runtime、实现 `Backend`（M6b 另实现 `ClipSink`）、日志初始化（`--log-level`/`RUST_LOG`）与启动参数解析 | 不承载 UI 布局逻辑；无子命令 |
| `karst-bench` | 仅用于性能基准的工具 crate：11 个基线场景（10k 块打开/首次布局、文档切换 LRU、Markdown 粘贴、索引重建/搜索） | 不参与产品二进制；结果记录在 `docs/BENCH-BASELINE.md` |

### 4.3 跨 crate 关键接口（设计草案）

**UI ↔ 应用层**（定义在 `karst-ui`，由 `karst-app` 实现；shell 只持有 `Arc<dyn Backend>` 或泛型）：

```rust
/// UI 只通过这个 trait 触达应用层，不理解 vault/index/ai 的存在（注释为中文）
pub trait Backend: Send + Sync + NoteStore + Annotations {
    /// 同步读取一篇笔记（按路径）：返回文档与初始 BlockId 分配器（M2：从索引旧块恢复，缺失时分配新 ID）
    fn open_note(&self, path: &Path) -> Result<(Document, BlockIdAllocator), UiError>;
    /// 同步读写 session.json（窗口生命周期路径必须同步完成）
    fn load_session(&self, window_id: &str) -> Result<Option<SessionState>, UiError>;
    fn save_session(&self, window_id: &str, state: &SessionState) -> Result<(), UiError>;
    /// 主线程同步追加 journal 一行（以批次为单位，见 §10.3）；在命令 apply 成功后立即调用
    fn record_applied(&self, note: &NoteId, batch: &[Command], next_block_id: Option<u64>) -> Result<(), UiError>;
    /// 立即写盘当前笔记（路径为当前文件路径，可能已手动重命名；写 .md → 写 .state → 清对应 journal → 更新索引）
    fn save_note_now(&self, note_id: &NoteId, path: &Path, fm: &Frontmatter, blocks: &[Block]) -> Result<(), UiError>;
    /// 冲突处理 A：丢弃该笔记未落盘的 journal，不改磁盘上的 .md
    fn discard_unsaved(&self, note_id: &NoteId) -> Result<(), UiError>;
    /// 非阻塞投递后台任务（索引/搜索/AI/剪藏状态等）
    fn submit(&self, intent: Intent);
    /// 主线程每帧调用，非阻塞取回后台结果
    fn poll_events(&self) -> Vec<BackendEvent>;
}

/// 后台任务完成后用于唤醒事件循环；由 shell 在 event loop 就绪后注入
pub type Waker = Arc<dyn Fn() + Send + Sync>;
```


**平台能力归属（2027-01-01 P1-1 修正）**：`open_url` 不属于 `NoteStore`/笔记存储职责；外部链接打开由 `WindowHost::open_url`（`karst-editor-egui` 定义 trait，`karst-shell::WindowHostImpl` 实现 Linux `xdg-open`、Windows `cmd /C start`、macOS `open`）提供。UI 的 `open_link_request` 先做 scheme 白名单（http/https/mailto），危险 scheme 拒绝 + Toast；通过 `state.window_host.open_url` 调用平台能力，相对 `.md` 仍走 `Backend::open_note`/`switch_note`。

**M5.5a 后端分组**：`Backend: Send + Sync + NoteStore + Annotations`，M2 的现有方法签名保持不变。`NoteStore` 提供 `create_new_note() -> Result<(NoteId, PathBuf), UiError>`、`delete_note(&NoteId)`、`rename_note_title(&NoteId, &str)`、`open_trash_dir()`；`Annotations` 提供 `set_tags(&NoteId, Vec<String>)`、`set_property(&NoteId, &str, Value)`。**当前打开笔记**的 `title/tags/source_url` 仍由 `UiState` 构造单个 `Command::SetMeta` 批次交 `EditorView::apply_batch`（一次撤销、进 journal）；`Annotations`/`rename_note_title` 的 Backend 实现用于非当前笔记与后续剪藏/AI 的持久化更新。创建/删除在 `karst-app::writer` 的单写线程内执行：创建失败回滚文件/索引/state；删除先原子写 `.karst/trash/<id>-<ms>[-counter].md`，成功后再删原 `.md`。删除当前笔记时先 `discard_unsaved`（丢弃本地修改），空 vault 不自动新建，保留内存空编辑器 + 空状态 CTA。

**M1 调整（已确认）**：`Backend` trait 中**不再有 `flush_all_sync`**。关闭前保存由 UI 层承担：`UiState::flush(&mut self, backend: &Arc<dyn Backend>) -> Result<(), UiError>`（保存当前笔记 → 清 journal → 写 session）。原因是 `Backend` 不持有当前 `Document`，无法在 `&self` 的 `flush_all_sync` 里取到 UI 的编辑状态。`karst-shell` 的关闭处理改为调用 `ui.flush(backend)`（成功 → `event_loop.exit()`；失败 → 不退出并显示错误，D-14 默认）。`submit`/`poll_events` 在 M1 为 stub（无后台任务）。M2 再评估是否把 flush 抽象加回 Backend。

**M2 Phase A 补充**：`discard_unsaved` 用于外部修改冲突选择「以磁盘版本重载」时清除本地未落盘 journal；存在冲突时 `UiState` 的自动保存、Ctrl+S、切换笔记与关闭 flush 都被阻止，必须先走冲突条的 A/B 动作。

**M2 Phase B 补充**：`save_note_now` 增加 `path: &Path`，保存写当前文件路径（手动重命名后不再生成 `notes/<id>.md` 副本）；`NoteChangedExternally` 增加 `kind: ChangeKind { Modified, Removed }`；启动时索引准备完成后 `App::new` 入队一次 `IndexReady`。

`Intent`（UI → 后台，示例，实现时定稿）：`Search { query, request_id }`、`RequestAi(AiRequest)`、`AcceptProposal(ProposalId)`、`RejectProposal(ProposalId)`、`ReloadNote(NoteId)`、`RefreshNoteList`、`ReindexAll`、`OpenSettings` 等。
`BackendEvent`（后台 → UI，示例）：`NoteList(Vec<NoteSummary>)`、`SearchResults { request_id, result: Result<Vec<SearchHit>, String> }`、`IndexReady`、`NoteChangedExternally { note_id, path, kind }`、`Proposal(AiProposal)`、`Toast { level, text }`、`IndexProgress { done, total }`、`Conflict { note, reason }`、`ClipperStatus { port, running }`。

**AI 提案的应用位置（`AcceptProposal` 的落点）**：`CommandHandler` 属于 `karst-editor`，并且始终封装在 `karst-editor-egui` 的 `EditorView` 内部；`karst-ui` 不直接持有或操作 `CommandHandler`。`karst-editor-egui` 暴露：

```rust
impl EditorView {
    /// 把一批命令作为一个原子撤销批次应用到当前文档；布局/光标提示由返回的 effect 给出
    pub fn apply_batch(&mut self, commands: Vec<Command>) -> Result<CommandEffect, EditorError>;
    pub fn undo(&mut self) -> Result<CommandEffect, EditorError>;
    pub fn redo(&mut self) -> Result<CommandEffect, EditorError>;
}
```

`AcceptProposal` 由 `karst-ui` 在编辑器视图内处理：调用 `EditorView::apply_batch(proposal.commands)`（进入同一个撤销栈，成为一组可撤销记录）；成功后 `karst-ui` 立即调用 `Backend::record_applied(note_id, &batch)` 同步追加 journal，之后由防抖自动保存落盘。第一版约束：提案只能对**当前打开的笔记**应用，目标不是当前文档时先打开目标笔记再应用。`karst-ai` 本身没有 `File`/`vault` 的写权限（依赖上就不含 `karst-vault`）。

**shell ↔ app**：`karst-app::main` 创建 `App`（实现 `Backend` + 持有 tokio runtime），调用 `karst_shell::run(app)`。shell 在事件循环启动后把 `Waker` 交给 app 保存（由 app 转发给后台任务）。

---

## 5. 进程、线程与通道模型（单进程与单写线程已实现；多窗口/托盘待后续）

### 5.1 单进程约束

- 只有一个进程：GUI + 剪藏 HTTP 服务 + 索引 + AI 推理线程都在同一进程内。
- 事件循环由 `karst-shell` 持有；窗口关闭 ≠ 事件循环终止。
- `karst-app` 不 `fork`/不 `Command::spawn` 子进程。Ollama 只是对 `127.0.0.1:11434` 的 HTTP 探测（不负责启动它）。

### 5.2 线程职责表

| 线程/执行器 | 拥有者 | 允许做的事 | 禁止 |
| --- | --- | --- | --- |
| 主线程（winit event loop） | `karst-shell` | 窗口事件、egui 帧、编辑 Command 应用到内存文档、journal 追加、命中测试、布局查询、当前笔记自动保存与 session 的原子写盘（同步，文件小）、关闭路径的同步 flush（仅当前窗口脏笔记） | 网络请求、索引查询、模型推理、长文件遍历、全库扫描 |
| tokio runtime（多线程） | `karst-app` | 剪藏 HTTP（hyper）、索引更新、搜索、AI 请求调度、notify 事件处理后的合并、git 操作 | 直接触碰 egui/编辑器状态 |
| 阻塞任务（`spawn_blocking`） | tokio | 全量重建索引、模型加载与推理（Candle/ONNX）、剪藏桥发起的写盘 | 持有 UI 引用 |
| notify 监听线程 | `karst-vault`（由 tokio 侧启动） | 收文件事件、去重、防抖 | 直接改文档模型 |

规则：主线程只接收结果（`BackendEvent`），通过 `Waker`（shell 提供的 `EventLoopProxy` 包装）唤醒重绘。

### 5.2 后台写入与异步 IO（已实现）

- **单写线程**：`karst-app::writer` 启动 `karst-writer` 线程，统一串行处理 journal 追加、保存（`.md` → `.state` → 清 journal → 索引）、`discard_unsaved` 与关闭屏障；UI 线程不再直接落盘。
- **journal 缓冲**：`karst-vault::BufferedJournal` 保持打开的文件句柄，追加直接写 OS 页缓存，按 100ms 时间窗合并 `sync_all`；保存、清空与 `flush_pending` 屏障强制同步。崩溃最多丢失最近一个同步窗口的 journal 记录。
- **异步保存/打开**：`Backend::save_note_now_async` 投递快照后立即返回（失败通过 `BackendEvent::SaveFailed` 回传）；`Intent::OpenNote` 在后台阻塞线程加载笔记并通过 `BackendEvent::NoteLoaded` 回传；`UiState` 维护最近 4 篇文档的 `EditorView` LRU 缓存，命中时直接切换。
- **版本检测**：应用层按笔记记录最近一次打开/保存时的磁盘内容哈希；后台保存前若发现当前磁盘哈希已变化，取消保存并发出 `BackendEvent::Conflict`，避免覆盖外部修改。显式保存、关闭 flush 与冲突处理仍走同步 `save_note_now`/`flush_pending`，保证关闭路径数据安全。
- **启动**：`App::new` 在后台阻塞线程执行索引重建/对账与 journal 回放；`Shell` 使用 `karst_ui::init_async` 先显示窗口并通过 `Intent::OpenNote` / `Intent::OpenInitialNote` 异步加载或创建笔记（加载期间显示 loading，不接收编辑输入）。读取路径在 `StartupGate` 上等待启动完成，保证 ID 空间稳定；`Vault::read_note_with_hash` 一次读盘，`list_notes` 只解析 frontmatter 并轻量推导标题，`replay_journals` 无 journal 文件时直接返回。

### 5.3 通道与唤醒

| 通道 | 方向 | 类型 | 说明 |
| --- | --- | --- | --- |
| `BackendEvent` 队列 | 后台 → 主线程 | `Mutex<Vec<BackendEvent>>` 或 `std::sync::mpsc` | 主线程每帧 `poll_events()` 清空，使用无锁/短锁，不阻塞 |
| `Intent` | 主线程 → 后台 | tokio `mpsc::UnboundedSender<Intent>` | `Backend::submit` 只做入队，不做别的事 |
| wake | 后台 → 事件循环 | `EventLoopProxy<ShellEvent>` 包装为 `Waker` | `ShellEvent::Wake` 触发 `about_to_wait` 重绘 |
| 托盘动作 | 托盘线程 → 事件循环 | `EventLoopProxy<ShellEvent>` | `ShellEvent::TrayShow { token }` / `ShellEvent::TrayQuit` |

`ShellEvent`（winit `UserEvent`）最小集合：

```rust
pub enum ShellEvent {
    Wake,                                   // 后台任务完成，唤醒重绘
    TrayShow { token: Option<String> },     // 托盘点击：Wayland 携带 ksni 提供的 activation token，其余平台为 None
    TrayQuit,                               // 托盘菜单“退出”
}
```

`TrayShow { token }` 仅在有托盘环境产生（见 §6.5）；token 的获取与使用见 §6.4。

---

## 6. 窗口生命周期与平台适配（单窗口路径已实现；托盘/多窗口待 M8）

### 6.1 窗口状态机

```
               ┌──────────── create_window + restore_session ◄───────────┐
               ▼                                                         │
  [NoWindow] ─► [Active] ──关闭按钮──► [Flushing] ──► [Destroyed] ────────┤
                                                       (有托盘) └─ 托盘点击 ─┘
                                                       (无托盘) └─ 退出应用（event_loop.exit）
  [Active] ──托盘“退出”/命令面板“退出”──► [Flushing] ──► [Destroyed] ──► 退出应用
```

- `Active` 只有一个窗口（MVP 单窗口，window-id 固定为 `"main"`）。
- 关闭按钮 → `Flushing` → `Destroyed`：**不是最小化，不是隐藏**。
- **有托盘**：关闭按钮 = 关闭到托盘，之后托盘点击走 `create_window + restore_session` 重建窗口；
  托盘“退出”或命令面板“退出” = 退出应用。
- **无托盘**（`attach_tray` 未成功，见 §6.5）：关闭按钮 = **退出应用**，不保留无窗口进程；再次使用就是重新运行程序。
- 所有“关闭”“退出”路径共用同一个 `flush_all_sync`；退出应用额外调用 `event_loop.exit()` 并 drop runtime。

### 6.2 `create_window` + `restore_session`（启动与托盘唤起共用）

```
fn create_window(app, window_id, activation: Activation) -> Result<WindowRuntime, ShellError>:
  // Activation: Startup（首次启动/重新运行程序）| TrayShow { token: Option<String> }（托盘唤起）
  1. 解析 WindowAttributes（尺寸/标题/图标/最小尺寸；来自上次 session 或默认）
  2. winit create_window → winit::window::Window
  3. egui_winit::State::new(...)（按窗口）       // 0.37 已有，待实现时核对签名
  4. 渲染后端：默认 glutin + egui_glow::Painter（见 §6.6）；
     可选 feature `wgpu-backend` 且 KARST_RENDERER=wgpu 时才使用 egui_wgpu::winit::Painter
  5. app.load_session(window_id)? → Option<SessionState>
  6. 用 session 恢复：活动笔记（app.open_note）、侧栏宽度、右栏开合、光标/选区（按 BlockId 还原，
     块已不存在则光标回到首块开头）、滚动位置、视图模式
  7. 平台激活——**仅当 activation 是 TrayShow（托盘唤起）时执行**：
     - Windows/X11 → set_visible(true) + focus_window()
     - Wayland → 若 token 为 Some(t)：xdg_activation_v1.activate(t, wl_surface)；
                 若 token 为 None：跳过（不报错，由合成器决定是否聚焦）
     - Startup（用户主动启动/重新运行程序）→ 不调用任何激活 API，正常显示窗口即可
  8. 注册防抖定时器（session 1s；autosave 由 app/editor 维护）
```

- 启动应用与托盘唤起**只走这一个函数**，没有第二条创建窗口的路径；两条路径只在第 7 步（`Activation`）上有差异。
- `SessionState` 结构（定义在 `karst-ui`，字段示意）：

```rust
#[derive(Serialize, Deserialize, Default)]
pub struct SessionState {
    pub window: WindowSession,          // 尺寸、位置（位置在 Wayland 可能被忽略）
    pub active_note: Option<NoteId>,
    pub cursor: Option<Cursor>,          // 仅存 BlockId + char offset
    pub selection: Option<Selection>,
    pub sidebar_width: f32,
    pub right_panel_open: bool,
    pub sidebar_scroll: f32,
    pub editor_scroll: f32,
    pub view_mode: ViewMode,             // Single | SplitPreview
}
```

### 6.3 `flush_all_sync` 与关闭流程（关闭到托盘、退出应用共用）

> **M1 实现调整**：`flush_all_sync` 概念保留为关闭流程名，但由 `karst-ui::UiState::flush(&Arc<dyn Backend>)` 执行实际动作（保存当前笔记 → 清 journal → 写 session；`Backend` trait 不再有 `flush_all_sync`，见 §4.3）。关闭按钮在无托盘环境（M1 全部环境）直接 `ui.flush(backend)` → 成功 `event_loop.exit()`，失败保留窗口并提示（D-14 默认）。下方伪代码的多笔记/托盘分支为后续里程碑形态。

```
fn flush_all_sync(app, shell_window) -> Result<(), ShellError>:
  1. 取消所有防抖定时器（session、autosave、AI 建议）
  2. 收集所有脏笔记（已打开且 Dirty 的 Document）
  3. 对每篇脏笔记：块模型 → Markdown 序列化 → vault::atomic_write
  4. 写盘成功后：清空该笔记对应的 journal 文件（截断为 0 或删除，见 §10.3）
  5. 写 session.json（当前窗口状态，原子写）
     任一步失败：记录错误并沿返回值上抛；UI 提示“保存失败”并中止销毁（不丢数据优先）——
     待确认 D-14：失败时是留在窗口内还是强制关闭。
```

随后：

- **关闭到托盘**：`flush_all_sync` → 释放渲染器/编辑器（drop 窗口相关的 `Painter` surface、`egui_winit::State`、`Window`；保留 `egui::Context` 与托盘）→ 事件循环继续。
- **退出应用**：`flush_all_sync` → 同上销毁 → `event_loop.exit()` → 退出后 drop tokio runtime（runtime drop 会等待/取消任务，见风险 R15）。

### 6.4 `PlatformShell` 与平台差异

```rust
pub trait PlatformShell {
    /// 关闭到托盘时的平台动作：
    /// Windows/X11 = set_visible(false)；Wayland = 销毁窗口（drop surface/state/window），不是隐藏
    fn dismiss_window(&self, w: &Window);
    /// 托盘唤起：按平台显示/重建窗口；token 仅 Wayland 使用（来源见下）
    fn show_window(&self, w: &Window, token: Option<String>);
    fn attach_tray(&mut self, proxy: EventLoopProxy<ShellEvent>);
}
```

> 命名说明：方法名由 `hide_window` 改为 `dismiss_window`，因为 Wayland 下它的语义是“销毁窗口”，叫 `hide` 会误导实现者写成 `set_visible(false)`（在 Wayland 无效）。Wayland 的实际销毁动作由 shell 的窗口生命周期代码执行（§6.1、§6.3）。

| 行为 | Windows | Linux X11 | Linux Wayland |
| --- | --- | --- | --- |
| 关闭到托盘（`dismiss_window`） | `set_visible(false)` | `set_visible(false)` | **销毁窗口**（drop surface/state/window） |
| 托盘唤起（`show_window`） | `set_visible(true)` + `focus_window()` | 同 Windows | 创建新窗口（`create_window(.., TrayShow { token })`），若 token 存在则 `xdg_activation_v1.activate(token, wl_surface)` |
| 托盘实现 | `tray-icon`（Win32 后端） | `tray-icon`（启用 KSNI feature，待验证） | `ksni`（参见 R3 的 token 获取） |
| 窗口恢复来源 | session.json | session.json | session.json |
| 平台代码位置 | `platform/windows.rs` | `platform/linux.rs`（X11 分支） | `platform/linux.rs`（Wayland 分支） |

要点：

- Wayland 检测：运行时读取 `WAYLAND_DISPLAY`/`XDG_SESSION_TYPE` 后决定分支，**上层代码不感知**。差异只存在于 `platform/linux.rs` 的 `dismiss_window`/`show_window` 与窗口创建/销毁编排上。
- **Wayland activation token 的来源（R3 修正）**：托盘回调里通过 `ksni` 的 `current_xdg_activation_token()` 取得与用户点击绑定的 token（**待验证**：目标 `ksni` 版本为 0.3.7+ 时提供该函数，实现前用 `cargo info`/读源码确认）。路径：
  ```
  托盘 activate 回调（ksni）
    → ksni::current_xdg_activation_token() -> Option<String>
    → proxy.send_event(ShellEvent::TrayShow { token })
    → create_window(.., Activation::TrayShow { token })
    → 创建窗口后（Wayland）: xdg_activation_v1.activate(token, wl_surface)
  ```
  若该 API 在目标版本不可用，或回调拿到的 token 为 `None`：退化行为是创建窗口但由合成器决定是否聚焦，不报错（Windows/X11 的 `TrayShow` 固定为 `None`）。
- 托盘 attach：`attach_tray` 在事件循环创建后调用一次；托盘回调经 `EventLoopProxy` 发 `TrayShow { token }` / `TrayQuit`，**不直接操作窗口**。
- 不实现“拒绝最小化”；最小化后恢复仍走“销毁重建 + token”路径（对 Wayland）或直接 `set_visible(true)+focus`（Win/X11）。

### 6.5 无托盘环境（不做兜底）

- 是否“有托盘”以 `PlatformShell::attach_tray` 的结果为准（shell 侧记录 `tray_attached: bool`）。
- **有托盘**（Windows；X11 有托盘宿主时的 `tray-icon`；Wayland 有 SNI host 时的 `ksni`）：关闭按钮 = 关闭到托盘（§6.3 第一条路径）；托盘点击 = `create_window + restore_session`；托盘“退出” = 退出应用。
- **无托盘**（GNOME Wayland 无 SNI host、X11 无托盘宿主等）：**不做兜底**。
  1. 关闭按钮 = 退出应用：`flush_all_sync` → 销毁窗口 → `event_loop.exit()`。不保留无窗口的后台进程。
  2. 不提供 `karst show` 子命令，不提供全局快捷键，不写入/监听任何控制文件（`.karst/control/` 取消）。
  3. 想再次使用，**直接重新运行程序**：走正常启动路径（`create_window + restore_session`），session.json 已在退出前写好。
  4. 首次检测到无托盘环境时提示一次（`config.json` 的 `notified_no_tray: true` 记录是否已提示）：说明本环境没有系统托盘，关闭窗口会退出应用。
- CLI：二进制不提供子命令；启动参数仅保留 `--vault <path>` 等启动选项（见 §7.1）。

### 6.6 渲染后端选择（默认 glow，wgpu 可选 feature）

Karst 是 2D 文本编辑器，发布构建默认且唯一启用 **glutin + egui_glow（OpenGL 3.3/ES 3.0）**，以便控制体积/启动成本并保证 UOS/信创/Glenfly 路径。`egui-wgpu` 与 `wgpu` 仅在 Cargo feature `wgpu-backend` 下编译，默认关闭。

Cargo 配置：

- `karst-shell`：`default = ["glow"]`；`glow = ["dep:egui_glow", "dep:glutin", "dep:glutin-winit"]`；`wgpu-backend = ["dep:egui-wgpu", "dep:pollster"]`；`karst-app` 转发同名 feature 且默认 `glow`。
- 默认 `cargo build --release -p karst-app` 不编译 `wgpu`/`naga`；需要时显式：
  `cargo build --release -p karst-app --features wgpu-backend`

运行时规则：

```
未设置 KARST_RENDERER：             → glow
KARST_RENDERER=glow / auto：        → glow
KARST_RENDERER=wgpu：
  未启用 wgpu-backend feature        → 告警并回退 glow
  已启用 wgpu-backend feature        → 只走 wgpu（初始化失败报错，不热切换）
未知 KARST_RENDERER 值：             → 告警并使用 glow
```

- 不再读取 `/etc/os-release` 做平台分支；所有平台默认 glow，行为可预测。
- glow 路径：`glutin` 0.32.3 + `glutin-winit` 0.5.0 创建显示、上下文与窗口表面；Linux 使用 EGL/GLX（`ApiPreference::FallbackEgl` 失败时再试 `PreferEgl`），**Windows 使用 WGL**（启用 glutin/glutin-winit 的 `wgl` feature；`DisplayApiPreference::Wgl(Some(raw_window))` + 配置模板 `compatible_with_native_window(raw_window)`，否则 EGL 不可用/扩展加载受限导致 glow 初始化失败）；`egui_glow` 0.37.0 用 `glow::Context` 绘制；`paint_and_update_textures` 前手动 clear，消费 `textures_delta` 后清空 set/free 并 `swap_buffers`；`GlowBackend::drop` 调 `painter.destroy()`。
- 启动日志打印 `karst-shell: 渲染后端：glow`（启用 feature 且显式 wgpu 时为 `wgpu`）；未启用 `wgpu-backend` 时设置 `KARST_RENDERER=wgpu` 会在日志中提示并继续使用 glow。
- 不保留运行时 wgpu↔glow 自动回退；需要 wgpu 的用户必须使用带 `wgpu-backend` 的构建并显式设置 `KARST_RENDERER=wgpu`。
- 历史背景：wgpu 在 UOS/麒麟/Glenfly 环境存在 Vulkan fence 卡死、GL 后端渲染管线不工作等报告；当前默认构建不包含该风险路径。

---

## 7. 数据模型（已实现）

### 7.1 Vault 目录结构

```
<vault>/
  notes/
    <slug>.md
  attachments/
  .karst/
    index.db                 # SQLite（FTS5 + embedding + BlockId 旁路）
    config.json              # 应用配置（主题、剪藏端口/token、AI 设置等）
    sessions/
      main.json              # MVP 固定 window-id = "main"
    journal/
      <note-id>.log
```

Vault 根路径本身的来源（不在 vault 内，避免鸡生蛋）：`--vault <path>` 参数 > 环境变量 `KARST_VAULT` > 用户配置目录下的 `karst/config.json`（`directories`/`dirs` 类 crate，待选型）> 首次运行引导选择（D-11）。

### 7.2 Frontmatter（YAML）

```yaml
---
id: "9f2c7a1b4e8d4f60a3c5b7d9e1f20304"   # 32 位小写 hex（NoteId，见 §7.4）
title: "示例笔记"
created: "2026-11-05T08:00:00Z"           # RFC 3339（chrono DateTime<Utc>）
updated: "2026-11-05T08:10:00Z"
tags: ["rust", "设计"]
source_url: null                          # 剪藏来源；普通笔记为 null 或省略
---
```

- 必需字段：`id`、`title`、`created`、`updated`、`tags`、`source_url`（`source_url` 无来源时为 `null`）。
- **`updated` 的归属**：由 `CommandHandler` 在每次内容变更时自动维护（不计入撤销/逆操作）；`SetMeta` 拒绝 `key == "updated"`（与 `key == "id"` 一样受保护，见 §8.2）。
- **未知字段必须保留**：`Frontmatter` 结构带 `extra: serde_json::Map<String, Value>`（或等效 YAML value map），写回时原样输出，避免重写笔记时丢别人的字段。
- 缺 `id` 的 `.md`（用户手写或从别处拷贝）：外部变更处理时分配新 `NoteId` 并写回 frontmatter（属于写盘，必须经命令/显式流程，见 §10.5）。
- YAML crate 选型：`待验证`（D-12）。`serde_yaml` 原仓库已停止维护（待确认）；候选 `serde_yaml_ng`、`serde_norway`。若都不合适，可退化为“只支持该字段子集的手写 YAML 序列化 + 宽松解析”，但会影响 `extra` 保留能力，不优先。
- `title` 与文件名：文件名是 `slug`，与 `title` 解耦；改标题默认不改文件名，默认以 `id` 识别笔记（D-13：slug 生成规则，含中文/非法字符/冲突后缀）。
- **时间与 serde_json 辅助（M0 已落地于 `karst-core`）**：`now_utc() -> DateTime<Utc>`、`parse_rfc3339_utc(&str) -> Option<DateTime<Utc>>`、`format_rfc3339(&DateTime<Utc>) -> String`（`+00:00` 形式）；crate 根 `pub use serde_json;` 重导出，下游（如 `karst-editor` 处理 `SetMeta`）用 `karst_core::serde_json`，**不新增 serde_json 依赖边**。`Command::SetMeta` 的 doc 写明：`id`/`updated` 受保护；已知字段做类型校验；其余 key 进 `extra`，值为 `null` 表示删除字段。

### 7.3 核心类型（`karst-core`）

```rust
pub struct NoteId(pub String);          // 32 位小写 hex
pub struct BlockId(pub u64);            // 第一版单调递增；持久化在 index.db 旁路表

pub struct Document {
    pub meta: Frontmatter,              // 笔记身份只在 meta.id（frontmatter）保存一份（真相源），不设冗余的 Document.id
    pub blocks: Vec<Block>,
}

impl Document {
    /// 文档唯一标识 = frontmatter 的 id
    pub fn id(&self) -> &NoteId { &self.meta.id }
}

pub struct Block {
    pub id: BlockId,
    pub kind: BlockKind,
    pub text: String,                   // 行内标记保留源码，如 "**粗体** 与 `code`"
}

pub enum BlockKind {
    Paragraph,
    Heading(u8),                        // 1..=6
    ListItem { ordered: bool, indent: u8, number: u64, checked: Option<bool> }, // checked 仅无序任务项
    CodeBlock { lang: Option<String> },
    Quote { callout: Option<CalloutKind> }, // callout 为 Some 时渲染为 GFM alert
    Divider,                            // text 必须为空
    Table,                              // text 保留原始 Markdown 表格源码（可含换行）
    Image { url: String, alt: String }, // text 保留原始图片源码（M3b）
    FootnoteDef { label: String },      // 脚注定义；text 为正文（M4）
    MathBlock,                          // 数学公式块；text 保留 LaTeX 源码（M5）
}

pub struct Cursor {
    pub block: BlockId,
    pub offset: usize,                  // 字符（char）偏移，不是字节
}

pub struct Selection {
    pub anchor: Cursor,
    pub focus: Cursor,
}
```

文档不变量（`CommandHandler` 必须保证，在 `karst-core` 中以 `debug_assert` + 单元测试保护）：

1. `blocks` 非空。删除唯一块时，把该块退化为空 `Paragraph`，而不是产生空文档。
2. `Heading(n)` 的 `n ∈ 1..=6`。
3. `Divider` 的 `text` 为空；`Paragraph`、`CodeBlock`、`Quote` 与 `Table` 的 `text` 可以含 `\n`（M2.5/MD-7：Paragraph 的软换行存为 `\n`、硬换行存为 `  \n`）；`Heading` / `ListItem` / `Image` 的 `text` 不含 `\n`；`FootnoteDef` 与 `MathBlock` 的 `text` 可含 `\n`。
4. 同一文档内 `BlockId` 唯一。
5. `Cursor.offset <= block.text.chars().count()`。
6. 文档顺序比较：`doc_order(a, b) = (块索引, offset)`；`Selection` 允许 anchor 在 focus 之后，写入时归一化为 `(min, max)`。

**Cursor 的归属**：存在 `karst-editor` 的编辑状态里，不是 `Document` 字段；`Command` 只描述文档变更，光标移动由编辑状态机计算（`CommandEffect::cursor_hint` 辅助）。

### 7.4 `NoteId` 与 `BlockId`

- `NoteId`：128 位随机数的 32 位小写 hex（与 Joplin id 形态一致，剪藏桥直接复用），由 `getrandom` 生成。
- `BlockId`：`u64` 单调递增，**不写入 Markdown**。日常分配器持久化在 `.karst/index.db` 的 `block_ids`；`.karst/journal/<note-id>.state` 另存按 md 顺序的 `block_ids` 与 `next_block_id` 作为索引丢失时的恢复依据。
- 删除 `index.db` 后：若 `.state.saved_md_hash` 与当前 md 一致，重建会恢复该映射；否则 BlockId 重新分配。内容始终安全（真相在 `.md`）；没有可用映射时，session 光标/选区可能失效并回退首块开头。

### 7.5 外部变更后的 BlockId 匹配算法（已实现）

对同一笔记，外部修改（其他编辑器、Git 切换、剪藏桥）后重新解析得到 `new_blocks`；通过“内容哈希”与旧 `old_blocks` 对齐，尽量保住 `BlockId`：

```
hash(b) = fnv1a64(kind_prefix || b.text)    // 稳定哈希；kind_prefix 编码类型标签及 checked/callout/lang/url/alt 等参数
1. 先按顺序做最长公共子序列式的两轮贪心匹配：
   a. 对每个 new 块，若存在尚未使用的 old 块 hash 相同且顺序一致 → 复用该 BlockId
   b. 对剩余 new 块，找尚未使用、hash 相同的 old 块（近邻优先）→ 复用 BlockId
      （重复空段落等相同 hash 的情况按相对顺序就近分配）
2. 未匹配的新块 → 申请新 BlockId
3. 未匹配的旧块 → 丢弃（其光标位置失效）
4. 恢复光标：光标所在 BlockId 若仍存在 → offset 截断到新文本长度；
   否则 → 光标折叠到文档首块 offset 0，选区清空
```

复杂度 O(n·m)（单篇笔记块数通常 < 数千，可接受；若需要可改哈希索引）。`fnv1a64` 冲突（两个不同块哈希相同）只会导致一次 ID 复用错误——内容不会丢，可接受；实现时用完整 64 位并在测试覆盖重复段落场景。

---

## 8. 命令模型（已实现）

### 8.1 定义

```rust
pub enum Command {
    InsertText { at: Cursor, text: String },
    DeleteRange { start: Cursor, end: Cursor },
    SplitBlock { at: Cursor },
    MergeBlock { block: BlockId },
    SetBlockKind { block: BlockId, kind: BlockKind },
    InsertBlock { after: Option<BlockId>, block: Block },
    DeleteBlock { block: BlockId },
    MoveBlock { block: BlockId, to: usize },
    SetMeta { key: String, value: serde_json::Value },
}

pub trait CommandHandler {
    fn apply(&mut self, cmd: &Command) -> Result<CommandEffect, KarstError>;
    fn invert(&self, cmd: &Command) -> Option<Command>;
}
```

沿用规格中的 trait 签名（D-1 已确认）；复合逆由 §8.4 的 `AppliedRecord` 批次处理。

`invert` 的实现语义（M0 已落地，见 §8.4）：只对“最近一次成功**且有变化**（`content_changed == true`）的单条 `apply`”有效；历史命令、非单条批次之后、复合逆场景一律返回 `None`；撤销栈不以它为依据。trait 的 doc 注释写明：“对「刚刚 apply 成功的那一条命令」返回其逆；对任意历史命令、或逆需要多条命令才能表达的场景（`MergeBlock`、跨块 `DeleteRange` 等）返回 `None` 或语义不完整的结果——撤销栈不以本方法为依赖，走 `AppliedRecord`。”

### 8.2 每条命令的语义（M0 已落地；实现契约见本节末）

| 命令 | 前置条件 | 效果 | 逆命令（apply 时记录） |
| --- | --- | --- | --- |
| `InsertText { at, text }` | `text` 含 `\n` 时仅 Paragraph/CodeBlock/Quote/Table 允许；`at` 有效 | 在块内 `at.offset` 处插入 | `DeleteRange { start: at, end: at + text.chars().count() }` |
| `DeleteRange { start, end }` | `start <= end`；跨块时按文档顺序 | 删除文本；被完全覆盖的中间块移除；两端块保留前块，后块剩余文本并入 | `InsertText { at: start, text: 被删文本 }`（跨块删除的逆需要额外“恢复块结构”，见 §8.4，记录为复合逆） |
| `SplitBlock { at }` | `at` 有效 | 原块保留 `[0, offset)`，新建块持有 `[offset, len)`，新块 id 由分配器给出；新块 kind：原块为 `Heading` → `Paragraph`；有序 `ListItem` 的 `number` 加一；其余块沿用原 kind；`Divider` 不能 split（报错） | 记录“新块 id + 原 kind + 边界 offset”：`MergeBlock { block: 原块 }` 可还原结构，但 kind 还原需要复合 |
| `MergeBlock { block }` | `block` 存在且有后继块 | 后继块文本追加到 `block.text`；后继块移除；`block` 的 kind 保留；若后继为 `Divider` 则只删 Divider | 复合逆：`SplitBlock { at: 边界 }` + `SetBlockKind`（后继 kind != 前块 kind 时）+ 边界记录 |
| `SetBlockKind { block, kind }` | 块存在；`Divider` 仅可从空文本块转换而来，转入 `Divider` 会把 `text` 清空 | 只改 kind；**不处理文本里的标记前缀**（前缀由输入拦截层先 `DeleteRange`，见 §8.6） | `SetBlockKind { block, kind: 旧 kind }`（若转 Divider 清空了文本，还需要 `InsertText` → 复合逆） |
| `InsertBlock { after, block }` | `after` 存在或为 `None`（插入开头）；`block.id` 文档内不重复；`block` 满足不变量 | 在 `after` 之后（或开头）插入 | `DeleteBlock { block: block.id }`；redo 需要完整 `block` → 记录在撤销记录里 |
| `DeleteBlock { block }` | 块存在；若文档只有 1 块则**不删除**，改为清空为 `Paragraph`（满足不变量 1） | 移除块 | `InsertBlock { after: 前一块的 id, block: 完整克隆 }` 组合（唯一块退化为清空时逆 = `InsertText`） |
| `MoveBlock { block, to }` | `to` 为移除后插入的目标索引（`0..=len-1`） | 调整顺序 | `MoveBlock { block, to: 原索引 }` |
| `SetMeta { key, value }` | `key != "id"`；有长度上限（如 4 KiB）；`updated` 不允许通过此命令设置（由保存流程写入） | 修改 frontmatter 字段或 `extra` | `SetMeta { key, value: 旧值 }`；旧值不存在时记录“删除字段”语义（需要 `Option`，见 §8.4） |
| `ToggleInlineFormat { kind }` | M2.5：同一块选区或光标所在词；`kind` 为 Bold/Italic/Code/Link/Strikethrough | 已包裹则去标记，否则插入标记（Link 插入 `[]()`，光标在 `[]` 内） | 记录整块旧文本的复合逆（`DeleteRange` + `InsertText`） |

`updated` 时间戳：由命令处理器在每次改动内容时更新 `meta.updated`（不计入撤销/逆操作），避免保存时漏改。

**实现契约（M0 已按此在 `karst-editor::DocHandler` 落地并通过单测/随机往返测试；与上表不一致处以本小节为准）**

- 通用：所有前置条件在修改文档前校验，失败返回 `Err(KarstError::...)`，不 panic、不留半改状态；成功且 `content_changed` 时 `meta.updated = now_utc()`（不进 inverse）。
- `InsertText`：`\n` 仅 `Paragraph`/`CodeBlock`/`Quote`/`Table` 允许（M2.5 起 Paragraph 允许硬换行；其余 `InvalidCommand`）；**`Divider` 上任何 `InsertText`（含空文本）都拒绝**；空 `text` 为无操作（`content_changed=false`、inverse 空、不入撤销栈、不改 `updated`）。
- `DeleteRange`：`start > end` → `InvalidCommand`；空范围为无操作；**端点不得位于 `Divider` 块**（`InvalidCommand`；`Divider` 只能作为被完全覆盖的中间块被移除；M1 UI 需把跨 `Divider` 的选区端点规范化到相邻文本块）；同块删除逆 = `InsertText`；跨块 = `start` 块保留 `prefix + end 块后缀`，移除 `start` 之后到 `end`（含）的全部块，`removed_blocks` = 这些块；合并后缀含 `\n` 而 `start` 块不允许换行（仅 Heading/ListItem 拒绝）→ `InvalidCommand`；逆（按撤销应用顺序）= 可选 `DeleteRange`（删并入的后缀）+ 可选 `InsertText`（还原 `start` 块被删文本）+ 依次 `InsertBlock { after: 前一个, block: 原块 }`。
- `SplitBlock`：`Divider` → `InvalidCommand`；新块 ID 来自 `BlockIdAllocator`；原 `Heading` → 新块 `Paragraph`，其余沿用原 kind；`created_blocks=[new_id]`、`cursor_hint=(new_id,0)`；逆 = 可选 `InsertText` + `DeleteBlock { new_id }`（复合）。
- `MergeBlock`：`block` 不能是 `Divider`（`InvalidCommand`）；无后继 → `InvalidCommand`；后继为 `Divider` → 仅删除该 `Divider`（不并文本）；后继文本含 `\n` 而前块不允许换行 → `InvalidCommand`；`removed_blocks=[后继]`、`cursor_hint=(block, 合并前前块字符数)`；逆 = 可选 `DeleteRange`（删追加文本）+ `InsertBlock { after: block, block: 后继原块 }`。
- `SetBlockKind`：`Heading` 级别必须 1..=6；同 kind → 无操作（`content_changed=false`、inverse 空、不入撤销栈）；转入 `Divider` 清空 `text`；把含 `\n` 的文本转入 `Heading`/`ListItem` → `InvalidCommand`（Paragraph/Quote/Table/CodeBlock 允许）；逆 = `SetBlockKind(old_kind)` + 若文本曾被清空则 `InsertText(old_text)`（先恢复 kind 再恢复文本）。
- `InsertBlock`：校验待插入块形状（`Heading` 1..=6、`Divider` 空文本、换行规则）；`block.id` 已存在 → `InvalidCommand`；`after` 不存在 → `BlockNotFound`；`None` 插到开头；`cursor_hint=(block.id,0)`；逆 = `DeleteBlock`。
- `DeleteBlock`：多块文档 → 移除并 `removed_blocks=[block]`，逆 = `InsertBlock { after: 原前块或 None, block: 原块 }`；**唯一块** → 不删除，退化为空 `Paragraph`（`removed_blocks` 空、`cursor_hint=(block,0)`、已为空 `Paragraph` 时 `content_changed=false`）；退化的逆 = `SetBlockKind(old_kind)`（旧 kind ≠ `Paragraph` 时）+ `InsertText(old_text)`（旧文本非空时）——顺序先 kind 后文本（保证含 `\n` 的原 `CodeBlock`/`Quote` 文本插回时合法）。
- `MoveBlock`：`to >= blocks.len()` → `InvalidCommand`；`to` 为“移除后插入的索引”；**`to == 原索引` → 无操作**（`content_changed=false`、inverse 空、不入撤销栈、不改 `updated`）；否则移动并 `content_changed=true`，逆 = `MoveBlock { to: 原索引 }`。
- `SetMeta`：`id`/`updated` → `InvalidCommand`（受保护）；`key` 非空且 ≤ 4096 字节；`title` 必须字符串、`tags` 必须字符串数组、`source_url` 必须字符串或 `null`、`created` 必须 RFC 3339 字符串；其余 key 写 `extra`，**值为 `null` 表示删除该字段**；`content_changed` 恒为 `true`；逆 = `SetMeta { key, 旧值 }`（`created` 旧值以 `format_rfc3339` 写成 `+00:00` 形式；`extra` 字段原本不存在时旧值为 `null`）。
- `ToggleInlineFormat`（M2.5）：选区（同一块内）或光标所在词；`Bold` 用 `**`、`Italic` 用 `*`、`Code` 用 `` ` ``、`Strikethrough` 用 `~~`；`Link` 用 `[text]()` 且无选区无词时插入 `[]()`、光标落在 `[]` 内。已存在标记时移除，否则插入；逆 = 整块旧文本恢复（`DeleteRange` 全块 + `InsertText`）。
- **无操作命令不入撤销栈、不更新 `last_applied`**（`apply` 与整批无变化的 `apply_batch` 都如此；上一条有效记录保持不变）；撤销栈层数 = 成功且有变化的 apply（或批次）次数。
- **`undo` 回退 `BlockIdAllocator` 计数**：每个 forward 中的 `SplitBlock` 恰消耗 1 个 ID，undo 时 `rewind` 对应个数，使 redo 重放 forward 时 `SplitBlock` 重新得到相同 `BlockId`（后续 forward 命令对它的引用才继续有效）。

### 8.3 `CommandEffect`

```rust
pub struct CommandEffect {
    pub created_blocks: Vec<BlockId>, // 例如 SplitBlock 的新块、InsertBlock 的块
    pub removed_blocks: Vec<BlockId>,
    pub cursor_hint: Option<Cursor>,  // 默认把光标放到变更后的自然位置（如 Split 后新块开头）
    pub content_changed: bool,        // Divider/标题等结构变更也算
}
```

编辑器用 `cursor_hint` 在用户输入路径上移动光标；撤销/重做路径用撤销记录里保存的“操作前后光标快照”，不依赖 hint。

### 8.4 撤销/重做与复合逆（D-1 已确认：不改 trait 签名）

**已确认（D-1）：不改 `CommandHandler` trait 签名；`invert` 保留单条命令查询能力，撤销/重做由 `EditorView` 内部用 `AppliedRecord { forward: Vec<Command>, inverse: Vec<Command>, cursor_before, cursor_after }` 批次记录驱动。** 理由：规格的 `fn invert(&self, cmd: &Command) -> Option<Command>` 签名不变、减少 API 漂移；撤销/重做封装在 `EditorView` 内，`karst-ui` 不感知 `CommandHandler`，调用方无需感知复合逆；批次粒度与 §10.3 的 journal 格式一致，未来若引入 CRDT/协作也更合适。

规格中的 `invert(&self, cmd: &Command) -> Option<Command>` 有两个结构性限制：

1. **需要“先记录后撤销”**：`DeleteRange { start, end }` 的逆需要被删文本，而仅凭命令本身和当前（已删后的）文档算不出来。因此 `CommandHandler` 必须在 `apply` 时把逆操作材料记录下来（`AppliedRecord { forward, inverse }`），`invert(cmd)` 返回最近一条匹配记录中的逆。这意味着 `invert` 描述的是“刚执行过的命令”，对任意历史命令无意义——文档中要写清楚。
2. **存在复合逆**：`MergeBlock`、跨块 `DeleteRange`、`SetBlockKind→Divider`、`DeleteBlock`（恢复后续内容时 OK，单条 `InsertBlock` 已足够）等情况的逆不止一条命令（例如 `SplitBlock + SetBlockKind + InsertText`）。返回单个 `Option<Command>` 表达不了。

实现方式（**已确认**，保持 trait 签名不变）：

```rust
pub struct AppliedRecord {
    pub forward: Vec<Command>,   // 一次原子批次（例如块级快捷键 = DeleteRange + SetBlockKind）
    pub inverse: Vec<Command>,   // 撤销序列：已按撤销时的应用顺序排列（批次内按 forward 逆序拼接，单条命令的复合逆按应用顺序）；undo 按 Vec 顺序逐条 apply；redo 时重新 apply forward 并重新生成 inverse
    pub cursor_before: EditorSelectionSnapshot,
    pub cursor_after: EditorSelectionSnapshot,
}

pub struct UndoStack { pub undo: VecDeque<AppliedRecord>, pub redo: Vec<AppliedRecord>, pub max_depth: usize /* 默认 256 */, max_bytes: usize /* 默认 8MB */ }
```

- 撤销：弹出 `AppliedRecord`，按 `Vec` 顺序逐条 `apply` `inverse`（该列表在记录时已排成撤销应用顺序：批次内各命令的逆按 forward 逆序拼接，单条命令的复合逆按应用顺序；这些新 apply 不进 undo 栈），恢复 `cursor_before`，把原 `forward` 推入 redo。
- 重做：弹出 redo 记录，逐条 `apply` `forward`，恢复 `cursor_after`，其重新生成的逆记录推回 undo。
- **撤销/重做也要写 journal**：撤销成功后把实际应用的 `inverse` 批次作为一行 journal 记录（redo 则记录 `forward` 批次），同样经 `Backend::record_applied(note_id, &batch)` 同步追加。否则“编辑 → 撤销 → 崩溃”后回放 journal 会把已撤销的编辑重新做回来。
- `CommandHandler::invert` 保留为“单条命令的逆”查询，供测试/简单路径使用；编辑器的撤销功能以 `AppliedRecord` 为准。
- 不采用“把 `invert` 改成返回 `Vec<Command>`”的备选方案（D-1 已确认默认方案）。

其他细节：

- 一次原子批次（`Vec<Command>`）对所有 `apply` 应要么全成功、要么回滚：实现为对克隆文档试算或“逐条 apply、失败则按逆记录回退”。因为批次是用户输入路径上的小批次（≤4 条），采用“先克隆 Document 试算 → 成功再替换”简单可靠；小文档克隆成本可接受（大笔记见风险 R16）。
- 撤销深度上限 256 条，并设 8MB 命令文本粗估字节预算（内存保护）；溢出时从最旧记录淘汰，始终保留最新一条。
- 不做输入合并（连续字符各自一条），第一版实现简单为先。
- **`DocHandler` API（M0 已实现）**：`DocHandler::new(document, block_ids)`；`with_undo_depth(document, block_ids, max_depth)`；`document()` / `document_mut()`（整篇替换后调用 `reset_history()`）；`can_undo()` / `can_redo()`；`apply_batch(Vec<Command>) -> Result<Vec<CommandEffect>, KarstError>`（空批次直接返回空、不动栈；克隆试算全成功才提交；整批 effects 全为 `content_changed=false` 时不入栈、不更新 `last_applied`；否则 1 条 `AppliedRecord` 入栈，仅 `commands.len()==1` 时设 `last_applied`）；`undo()` / `redo() -> Result<Option<Vec<CommandEffect>>, KarstError>`（先克隆试算、成功再提交并弹/推栈；redo 重新生成 inverse 经 `push_after_redo` 回 undo，其余 redo 记录保留；两者都清空 `last_applied`；`undo` 同时回退 `BlockIdAllocator` 计数——见 §8.2 实现契约）。
- **光标快照（M1 起）**：`DocHandler` 持有 `current_cursor: EditorSelectionSnapshot`，提供 `cursor()` / `set_cursor(snapshot)`（`set_cursor` 只改光标状态，不入撤销栈、不更新 `last_applied`）。`apply` / `apply_batch` 成功且有变化时：`cursor_before` = 调用前的 `current_cursor`，若最后一个 effect 的 `cursor_hint` 为 `Some(hint)` 则 `current_cursor = { cursor: Some(hint), selection: None }`（否则保持不变），`cursor_after` = 更新后的 `current_cursor`，两者写入 `AppliedRecord`；无操作不改光标。`undo` 成功后 `current_cursor = record.cursor_before`；`redo` 成功后 `current_cursor = record.cursor_after`。（M0 中这两字段固定为 `Default`，M1 已改为由 `DocHandler` 维护。）
- 无变化（`content_changed=false`）的 `apply` 直接返回 `Ok(effect)`，不入栈、不更新 `last_applied`。

### 8.5 输入拦截与块级快捷键

在 `karst-editor` 的输入状态机里，按键/IME 提交进入命令前的拦截顺序：

| 触发（块首、光标位于标记末尾） | 翻译出的命令批次 |
| --- | --- |
| 输入 `#` + 空格（`##`→2 级…） | `SetBlockKind { block, Heading(n) }` → `DeleteRange { start: 块首, end: 光标 }` |
| 输入 `-` + 空格 或 `*` + 空格 | `SetBlockKind { ListItem { ordered:false, indent: 当前缩进级, number:0 } }` → `DeleteRange`（删 `- `） |
| 输入 `1.` + 空格 | `SetBlockKind { ListItem { ordered:true, indent, number: 起始编号 } }` → `DeleteRange` |
| 输入 `>` + 空格 | `SetBlockKind { Quote }` → `DeleteRange` |
| 行首输入 ```` ``` ````（+可选语言 + 回车） | `DeleteRange` → `SetBlockKind { CodeBlock { lang } }` |
| 空段落输入 `---`（或 `***`）+ 回车 | `DeleteRange` → `SetBlockKind { Divider }`（随后自动在下方插入空段落并移动光标） |

- 拦截器在“当前块为 `Paragraph` 且光标前文本恰为标记”时触发，光标后的既有正文保留；判断以块首为基准。
- `Divider` 后自动插入空段落：批次追加 `InsertBlock { after: Some(divider_id), block: 空 Paragraph }` 并把光标提示指向新段落。
- 光标移动、选区扩展等按键（方向键、Home/End、Ctrl+A）不产生 Command，只改编辑状态。
- 代码块内不触发块级拦截（`#`、`- ` 在 CodeBlock 内是普通文本）；Enter 在 CodeBlock 内插入 `\n`（`InsertText { text: "\n" }` 对 CodeBlock 例外允许——或者用专门处理：见下方说明）。
- **换行与 `InsertText`**：`Paragraph`/`CodeBlock`/`Quote`/`Table` 中 `InsertText` 的 `text` 可含 `\n`；`Heading`/`ListItem` 不含 `\n`（不变量 3）；输入层收到 `\n` 时按块翻译：`CodeBlock`/`Table` 内插入换行，其余块使用 `SplitBlock`（粘贴多行由 `EditorView` 成批处理）。

**M0 实现契约（`karst-editor::input`，纯函数不依赖 egui）**

```rust
pub enum EditorInput { Char(char), Enter, Backspace, Delete }
pub struct InputContext<'a> {
    pub block: &'a Block,
    pub cursor: &'a Cursor,
    pub selection: Option<&'a Selection>,
    pub at_block_start: bool,
    pub new_block_id: Option<BlockId>,   // Divider 自动补空段落用
    pub prev_block: Option<&'a Block>,   // M0 新增：块首 Backspace 合并用（文档首块为 None）
}
pub fn translate_input(ctx: &InputContext<'_>, input: EditorInput) -> Option<Vec<Command>>;
```

- 返回 `None`：选区存在（调用方先对选区发 `DeleteRange` 并折叠光标后重调）、光标块不匹配 `block.id`、偏移越界、无操作（Divider 上 Enter、首块块首 Backspace、Delete 在块尾）。
- **块级标记（M2 修订）**：空格触发时只需“当前块为 `Paragraph`、光标前文本恰为标记本身”，光标后的既有正文保留（支持先输入正文再在行首补标记）。`#`..`######` → `SetBlockKind(Heading(n))+DeleteRange(0..cursor)`；`-`/`*` → 无序 `ListItem{indent:0, number:0}`；`>` → `Quote`；一位或多位 ASCII 数字 + `.` → 有序 `ListItem{indent:0, number: 起始编号}`。空 `ListItem` 且整块文本恰为另一种列表 marker 时，也在空格触发后切换有序/无序并保留当前 `indent`（同类型 marker 不触发）。命令顺序先 `SetBlockKind` 后 `DeleteRange`，使最后一条 effect 的 cursor hint 落在删除起点（标题转换后光标在行首）。Enter 触发：Paragraph 且文本为 `---`/`***` → `DeleteRange+SetBlockKind(Divider)` +（仅 `new_block_id = Some(id)` 时）`InsertBlock{after: Some(divider), block: 空 Paragraph(id)}`；Paragraph 且文本以 ```` ``` ```` 开头 → `DeleteRange+SetBlockKind(CodeBlock{ lang: trim 后剩余，空则 None })`；`CodeBlock` → `InsertText "\n"`；`Divider` → None；其余 → `SplitBlock`。
- Backspace：非块首 → `DeleteRange(offset-1..offset)`；块首且当前是 `Heading` 或 `ListItem` → `SetBlockKind(Paragraph)`（去掉标题/列表格式，再次 Backspace 合并）；块首且前块非 Divider → `MergeBlock{prev.id}`；块首、前块是 Divider 且当前是文本块 → `DeleteBlock{prev}`；两个相邻 Divider → `DeleteBlock{当前}`；首块普通段落块首 → None。Delete：非块尾 → `DeleteRange(offset..offset+1)`；块尾 → None（跨块留给后续）。
- 其余输入：`Char(c)` 非标记触发 → `InsertText`。

### 8.6 命令通道的统一入口

所有写路径必须构造 `Vec<Command>` 并交给同一个 `CommandHandler` 实现（`karst-editor::DocHandler`），批次语义见 §8.4：

| 来源 | 特征 |
| --- | --- |
| UI 输入 | 主线程同步 apply，同时写 journal |
| 块级快捷键 | §8.5 的批次 |
| AI 提案接受 | 批次来自 `AiProposal.commands`，apply 后作为一组可撤销 |
| 剪藏桥 | 后台构造批次 → 通常是对新文档（`karst-editor` 同样可在后台线程使用，不依赖 UI）→ 保存 → 打开时进入编辑器 |
| 外部变更导入 | 重新解析 + BlockId 匹配后，与旧文档做差异生成批次（或整篇替换批次），无脏编辑时执行 |
| Git 同步合并 | `karst-sync` 产出命令批次，交主线程 apply（或直接整文件替换 + 重新加载，需另议） |

`karst-editor` 不持有文件句柄，写盘由调用方负责。**journal 以批次为单位记录**（与 §10.3 的 `{"seq":n,"cmds":[...]}` 格式一致，不按单条命令拆行）：`karst-ui` 的批次应用封装在 `EditorView::apply_batch`（或等价方法）成功后，立即同步调用 `Backend::record_applied(note_id, &batch)`；`karst-app` 实现为 `karst-vault::journal_append(note_id, &batch)`，追加一行 JSON。一次快捷键批次、一次撤销批次、一次 AI 提案被接受，各自是一行、一个 `seq`。

---

## 9. 编辑器内核（`karst-editor`，已实现）

### 9.1 布局缓存接口（M0 已落地：最终形态）

```rust
pub trait LayoutCache {
    fn layout_block(&mut self, block: &Block, width: f32, style: &Style,
                    measurer: &dyn TextMeasurer) -> &BlockLayout;
    fn invalidate(&mut self, block: BlockId);
    fn visible_blocks(&self, viewport: &Viewport) -> &[BlockId];
    fn total_height(&self) -> f32;
    fn clear(&mut self);
}

// measure.rs（M0 已实现）
pub struct Style { pub font_size: f32, pub line_height: f32, pub paragraph_gap: f32,
                   pub heading_scale: [f32; 6], pub code_font_size: f32 }
// Default: 16.0 / 24.0 / 12.0 / [2.0, 1.75, 1.5, 1.3, 1.15, 1.0] / 14.0
pub struct TextStyle { pub font_size: f32, pub line_height: f32 }
pub struct MeasuredLine { pub text: String, pub char_start: usize, pub char_end: usize, pub width: f32 }
pub struct MeasuredText { pub lines: Vec<MeasuredLine>, pub total_width: f32, pub total_height: f32 }
pub trait TextMeasurer {
    fn measure(&self, text: &str, style: &TextStyle, max_width: f32) -> MeasuredText;
}
pub struct FixedWidthMeasurer { pub char_width: f32 }   // 测试用；按 max_width 贪心折行，空文本返回 1 空行

// layout.rs（M0 已实现）
pub struct LineBox { pub char_start: usize, pub char_end: usize, pub y: f32, pub height: f32, pub width: f32 }
pub struct BlockLayout { pub height: f32, pub lines: Vec<LineBox>, pub width: f32 }
pub struct Viewport { pub scroll_y: f32, pub height: f32, pub width: f32 }
pub struct MemoryLayoutCache { /* layouts + ordered_ids + prefix，另含 set_document_order(&[BlockId]) */ }
```

- **字体度量通过 `TextMeasurer` 注入**；`karst-editor-egui` 在 M1 用 egui 字体系统实现 `TextMeasurer`（`EguiTextMeasurer`）。内核自身不依赖 egui。
- 布局规则（M0）：`BlockLayout.height = 行数 × 行高 + paragraph_gap`；`Heading(l)` 的字号与行高 × `heading_scale[l-1]`；`CodeBlock` 字号 `code_font_size`、行高 `style.line_height`；`Divider` 高度 = `paragraph_gap` 且 `lines` 为空。`MeasuredText` 至少 1 行（空文本也 1 空行）；`BlockLayout::lines` 的 `char_start/char_end/y/height/width` 供 M1 命中测试使用。
- **实现更新（第一阶段性能收敛）**：`MemoryLayoutCache` 已改为 O(n) 批量更新：`set_document_order` 顺序未变时直接 no-op，结构变化时一次重建 `BlockId -> index` 与前缀和；`set_block_layouts` / `invalidate_many` 批量更新后只重算一次前缀和。`EditorView` 使用估算高度 + 视口懒布局：首帧只测量可见区域附近块，视口外块滚动进入时再测量；宽度/主题变化清空缓存但不再立即全量重排。
- 缓存键（M0 简化）：**只以 `BlockId` 为键，不自动检测内容/宽度/样式变化**；调用方在块内容/宽度/样式变化后必须调用 `invalidate`（M1 的 `EditorView` 依据 `CommandEffect` 的 `created_blocks`/`removed_blocks` 驱动失效与 `set_document_order`）。M0 不把内容哈希并入缓存键（M1 可选）。
- `MemoryLayoutCache`：`layout_block` 未命中则用 `measurer` 计算并缓存，未见过的块 ID 追加到 `ordered_ids` 末尾；`invalidate` 移除布局并重算前缀和（未测量块高度按 `0.0` 计）；`visible_blocks` 用 `prefix.partition_point` 二分找与 `[scroll_y, scroll_y + height]` 重叠的连续区间，上下各扩 1 个缓冲块，返回 `&ordered_ids[start..end]`（空缓存返回 `&[]`）；`total_height` 取前缀和末项；`set_document_order(&[BlockId])` 重设顺序、保留仍在顺序中的布局并丢弃其余。`Viewport` 由调用方（`karst-ui` 的 `ScrollArea` 包装）提供，UI 不直接改布局。

### 9.1 `DocumentSession`（已实现）

`karst-editor::DocumentSession` 封装 `DocHandler`、文档版本（`revision`）与待写 journal 队列，提供 `apply_batch` / `undo` / `redo` / 光标与分配器访问。`EditorView` 只保留输入翻译、布局缓存与 egui 绘制；`karst-ui` 通过 `EditorView` 访问会话，未来 AI/剪藏/同步可直接复用非 UI 的会话层。

### 9.2 光标、选区与命中测试

- 点击 → egui 坐标 → `hit_test(y)` 查可见块的 `BlockLayout` 行盒 → 行内偏移 → `Cursor`。
- 选区：鼠标按下记 anchor，拖动更新 focus；Shift+方向键扩展；双击选词（第一版可只做“不实现”，由 `未实现` 列表标注）。
- **AI 来源标记块的光标规则**（配合 §13.6 的 `<!-- karst:ai -->` 后缀）：标记是块文本的不可见后缀，编辑状态以“可见文本长度 = 去掉该后缀后的长度”为准。
  - 光标/选区端点只能落在 `0..=visible_len`，**不允许落进标记内部**；`hit_test` 与方向键移动都按可见文本计算。
  - 在可见文本末尾按 Backspace 不会删除标记，也不会先删标记再删正文；删除标记只能通过显式的“移除 AI 标记”命令（对标记后缀生成 `DeleteRange` 批次，走命令通道）。
  - `Block.text` 仍包含标记原文（`Document` 结构不新增字段）；序列化/反序列化与 journal 回放因此保持一致。
- 绘制光标/选区由 `karst-editor-egui` 用 `BlockLayout` 的行盒完成；内核输出 `CaretRect` 与 `SelectionRects`。
- 视口裁剪下的滚动：总高度来自累积布局（只对已测量块），未测量块用估算高度；滚动到未测量区域时先测量再修正（M0 简化：可用“进入视口才测量，滚动条按已估计总高”策略，裁剪仍有效）。待实现时细化，标注 `待验证`（性能与跳动的平衡）。

### 9.3 IME 状态机（第一版必须）

```rust
pub enum ImeEvent {
    Preedit { text: String, cursor: Option<usize> },  // cursor：preedit 内的 char 偏移（调用方负责从 winit/egui 事件单位转换，R10）
    Commit(String),
    Disabled,
    FocusLost,
}
pub struct ImeState { composing: bool, preedit: String, preedit_cursor: Option<usize> }
impl ImeState {
    pub fn new() -> Self;
    pub fn is_composing(&self) -> bool;
    pub fn preedit(&self) -> &str;
    pub fn preedit_cursor(&self) -> Option<usize>;
    /// 返回应产生的命令（0 条或 1 条 InsertText）
    pub fn handle(&mut self, event: ImeEvent, cursor: &Cursor) -> Vec<Command>;
}
```

实现约定（M0）：`Preedit { text 非空 }` → 进入/保持 Composing，`preedit_cursor` 截断到 `0..=preedit 的 char 数`，不产生命令；`Preedit { text 空 }` 等价取消 → Idle 并清空；`Commit(非空)`（Composing 或 Idle）→ 清 preedit 并产生 `InsertText { at: cursor, text }`（**只产出单条 `InsertText`，不做换行拆分**——多行提交由 M1 上层拆批次）；`Commit("")` 无命令；`Disabled`/`FocusLost` → 清 preedit 不提交；方向键/点击不进入状态机，`composing` 期间由调用方丢弃。

状态迁移：

| 当前状态 | 输入事件 | 新状态 | 动作 |
| --- | --- | --- | --- |
| Idle | `Ime::Preedit(text 非空, range)` | Composing | 记录 preedit；**暂停光标移动与选区变更**；请求重绘；不产生 Command |
| Composing | `Ime::Preedit(text 非空, range)` | Composing | 更新 preedit 与光标 |
| Composing | `Ime::Preedit("", _)` 或 `Ime::Disabled` | Idle | 清空 preedit；恢复光标移动 |
| Composing | `Ime::Commit(text)` | Idle | 清空 preedit；翻译为 `InsertText { at: 光标, text }`（若当前块是普通块且 text 含换行则拆批次）；光标前移 |
| Composing | 方向键/点击/切窗口 | Composing（保持）或按失焦事件 Idle | 规格要求“Preedit 期间暂停光标移动和选区”，所以这些事件先丢弃/排队，不移动光标 |
| Idle | `Ime::Commit(text)` | Idle | 同上翻译为 `InsertText` |
| 任意 | 焦点丢失（WindowEvent::Focused(false)） | Idle | 清空 preedit，不提交 |

- `karst-editor-egui` 负责把 egui 的 `Event::Ime(ImeEvent)` 翻译成内核的 `ImeEvent`，并调用 `window.set_ime_allowed(true)`（编辑区获得焦点时）与 `window.set_ime_cursor_area(位置, 尺寸)`（光标移动后）——两个 winit 方法已在本地缓存源码中确认存在。
- 组合期间 preedit 文本的绘制：在光标位置绘制带下划线的 `preedit`（不进 `Block.text`，不产生 Command）。
- 中文输入是 M1 验收项（见 §16.2）。

### 9.4 Markdown 序列化/解析规则（块级，M0 已落地）

类型：`ParsedNote { frontmatter: Frontmatter, blocks: Vec<Block> }`；`parse(&str) -> Result<ParsedNote, KarstError>`；`serialize(&Frontmatter, &[Block]) -> Result<String, KarstError>`（re-export 别名 `karst_editor::parse_markdown` / `serialize_markdown`）。解析结果 `Block.id` 一律为占位 `BlockId(0)`（调用方用 `match_block_ids` 重写）。

**序列化（`Document` → `.md`，M0 实现）**

- 头部：`---\n{yaml}---\n\n`（`yaml_bridge::to_string` 结果若不以 `\n` 结尾则补一个）；块列表为空时只输出 `\n` 结束。
- 块文本：`Paragraph` → `text`；`Heading(n)` → `"#"×n + " " + text`（`n` 夹到 1..=6）；`ListItem` → `"  "×indent + ("N. " 或 "- ") + text`，`N` 由 `list_item_numbers` 按同层连续项派生并使用首项的 `number` 作为起始编号；`CodeBlock{lang}` → ```` ```lang\n{text}\n``` ````，**空文本**写 ```` ```lang\n``` ````；`Quote` → `text` 按 `\n` 分行、每行前缀 `> `（空行输出 `> `）；`Table` → 原始 Markdown 表格文本；`Image { url, alt }` → 优先输出块内原始源码，源码为空时输出 `![alt](url)`；`FootnoteDef { label }` → `[^label]: 首行` + 续行缩进 4 空格；`MathBlock` → 原样输出 `$$ ... $$` 源码；`Divider` → `---`。
- 块间分隔：**相邻两个 `ListItem` 之间一个 `\n`**（保持同一列表/嵌套关系），其余块之间空行（`\n\n`）；整篇末尾一个 `\n`。这是比“所有块间空行”更精确的规则。
- 序列化是**整篇重写**（不保留用户原有空白/混合分隔线风格）——已知限制。

**解析（`.md` → `Document`，M0 实现）**

- frontmatter：文件必须以 `---\n` 或 `---\r\n` 开头，找下一行恰为 `---` 的结束分隔线；其间文本交 `yaml_bridge::from_str`。缺失/未闭合/非法 → `KarstError::Frontmatter`。
- 正文：`pulldown_cmark::Parser::new_ext(body, options.block_cmark_options()).into_offset_iter()`；`Start(Table)` 的 offset range 捕获整张表源文为 `BlockKind::Table`，跳过内部事件。独立图片段落经 `block/rules/image.rs` 的快速前缀检查后识别为 `BlockKind::Image { url, alt }`；行内图片由 `InlineBuilder` 产出 `InlineRunKind::Image` + `InlineImage { url, alt }`。扩展由 `ParseOptions` 控制：当前默认启用 tables/strikethrough/task_lists/callouts（均端到端支持）；footnotes/math/wikilinks 为预留字段、仅透传解析器开关，支持矩阵见 `MARKDOWN-EXTENSIONS.md`。
- 硬换行（M2.5/MD-7）：`Paragraph` 的 `TextAcc` 设置 `preserve_breaks=true`，`SoftBreak` 写入 `\n`、`HardBreak` 写入 `"  \n"`；`Heading`/`ListItem` 仍折叠为空格。渲染层用 `parse_inline` 重新解析：`SoftBreak` 显示为空格、`HardBreak` 显示为换行；序列化保留原文可 roundtrip。
- 行内文本由“**事件范围源切片**”拼接（保留行内标记源码）：`Strong/Emphasis/Strikethrough/Superscript/Subscript/Link/Image` 容器取整段源码切片并跳过内部事件；`Text`/`Code`（含反引号）/`InlineMath`/`DisplayMath`/`InlineHtml` 取各自源切片；`SoftBreak`/`HardBreak` → 单个空格；结果首尾 trim。从而 `Paragraph`/`Heading`/`ListItem` 的 `text` 不含 `\n`。
- `BlockQuote`：在 `Start(BlockQuote)` 时用整段源切片生成 `Quote.text`——逐行 `trim_start` 后去一个 `>` 及紧随的一个空格（若有），行尾 trim，去首尾空行，`\n` 连接（`text` 可含 `\n`，不变量 3）；之后跳过其内部事件。
- `CodeBlock`：累加内部 `Text` 事件，去末尾 1 个 `\n`（缩进代码块发多个 `Text` 同样成立）；`Fenced(lang)` 的 lang 为 trim 后空串→`None`，`Indented`→`None`。
- 列表：`Start(List(first))` 压栈（`first.is_some()` → ordered，`first` 为起始编号）；`Start(Item)` 时先占位一个 `ListItem { ordered, indent = list_stack.len()-1, number = 当前项序号 }`（`indent` 截断到 `u8`，有序列每项递增），`End(Item)` 时写入收尾文本；嵌套/松列表由事件嵌套自然得到；不构建树形结构。
- `Rule` → `Divider`；`Setext` 标题同样是 `Heading`（由事件处理）；`HtmlBlock` 整段降级为 `Paragraph`（逐行 trim、丢空行、空格连接）；`Rule`/HTML/代码块若出现在列表项内，按 M0 简化并入该项文本或忽略。
- 脚注定义：`Start(FootnoteDefinition(label))` 独立捕获正文（忽略段落标签、保留换行），结束产出 `BlockKind::FootnoteDef { label }`。
- 引用式链接定义：pulldown-cmark 会消费 `[ref]: url` 而不产生事件；`block/rules/link_ref.rs` 在顶层扫描定义行并以 Paragraph 原样保留，避免保存时丢数据。
- 行内渲染后处理：`parse_inline_with` 在事件解析后依次运行高亮 `==...==`、脚注引用 `[^label]`、引用式链接 `[text][ref]`/`[text][]` 后处理，再生成标记元数据；上标/下标由 `ENABLE_SUPERSCRIPT`/`ENABLE_SUBSCRIPT` 解析。
- 数学：独立 `$$ ... $$` 段落识别为 `BlockKind::MathBlock`；行内 `$...$` 由 `ENABLE_MATH` 解析为 `InlineRunKind::Math`（渲染层仅降级显示源码）；Wikilink `[[...]]` 由 `ENABLE_WIKILINKS` 解析为 `InlineRunKind::WikiLink`。
- 注释（M8，参考 Hortus）：`ParseOptions.comments`（默认开）在行内解析后由 `inline/comments.rs` 识别 `%%...%%`（转义不算）与 HTML `<!--...-->`（可跨行），跳过代码/数学/Wikilink/图片/脚注/任务标记范围以及 `](...)` 链接目标、`<...>` 非注释行内 HTML、`[[...]]` 双链语法；整个注释范围变成一个 `InlineRunKind::Comment` run 并覆盖内部 Markdown 语义，未闭合保持普通文本；引用块跨行注释在 `parse_inline_multiline_with` 合并后再次配对；表格单元格也在解析时做注释/标签后处理。渲染时非活动块隐藏注释、当前块以灰色斜体显示源码、表格网格隐藏注释；源码往返不变。
- 行内标签（M8，参考 Hortus/Obsidian）：`ParseOptions.inline_tags`（默认开）由 `inline/tags.rs` 识别 `#tag` / `#父/子`（`#` 前不能是字母数字/`_`/`/`/`\`，后一字符为字母数字或 `_`；标签体允许字母数字/`_`/`-`/`/`；纯数字与受保护上下文不算）；产出 `InlineRunKind::Tag`，渲染使用链接色并保留原文 `#tag`。`extract_inline_tags`/`extract_inline_tags_with` 遍历文本容器与表格单元格提取去重后的标签；`karst-vault::Vault::list_notes` 把正文标签并入 `NoteSummary.tags`（与 frontmatter 去重），侧栏标签筛选、搜索 `#标签` 与补全自动包含正文标签。
- 表格单元格转义（M8）：`escape_table_cell_pipes` 在单元格内联编辑提交时转义未转义 `|`（保留已有奇偶反斜杠语义），避免输入 `|` 拆出新列。
- 解析出的 blocks 为空 → 补一个空 `Paragraph`（不变量 1）。
- 已知限制/归一化：段落内软换行折叠为空格；空 `Paragraph` 无法保留（`[空段落, "x"]` 重写后只剩 `"x"`）；缩进代码块重写为围栏代码块；误以块级标记开头的 `Paragraph` 文本（如 `# x`）重解析会被解释为对应块；列表项内嵌套的代码块/引用/HTML 块并入该项文本，且行间换行折叠为空格以满足 `ListItem.text` 不含 `\n` 的不变量；列表项内标题标签被忽略。

### 9.5 与 egui 的边界

- `karst-editor` 的输出：`Document` 状态、`CommandEffect`、`CaretRect`/`SelectionRects`、布局切片、IME 状态。输入：编辑器事件枚举（按键、文本提交、IME、鼠标、宽度/字体度量）。
- `karst-editor-egui` 只做：把 egui 输入翻译为编辑器事件；把布局结果画出来；把 `TextMeasurer` 接到 egui 字体度量上。
- `karst-editor-egui` 的 `EditorView` 持有 `DocHandler`（`CommandHandler` 实现）与撤销栈，对外暴露 `apply_batch` / `undo` / `redo` / 布局与命中查询（§4.3）；`karst-ui` 只调用这些方法，不直接持有 `CommandHandler`。
- 键盘快捷键（Ctrl+Z/Y/S、Ctrl+K 命令面板等）由 `karst-ui` 的应用级快捷键层先拦截（归属表见 §14.9）；未被拦截的文本/编辑按键交给 `karst-editor-egui` 翻译。
- 编辑器拥有键盘焦点时设置 egui focus lock filter（水平/垂直方向键）并取消本帧方向焦点导航，避免方向键把焦点移到侧边栏搜索框；点击命中与光标绘制均基于与渲染相同的 egui galley 实际字形位置（比例字体/CJK 下不再用行宽比例近似）；`current_cursor` 会把文档变换后的旧 offset 夹到块长度内，保证 `### ` 标题转换后同帧后续输入仍被接受。
- 选区/剪贴板（M2 手工反馈补充）：支持同块内鼠标拖选（跨块选区暂不支持），`Ctrl/Cmd+C/X` 复制/剪切选区，`Ctrl/Cmd+V` 在光标处插入（有选区时先替换）；文本输入/Backspace/Delete/Enter 会先替换或删除选区。系统剪贴板通过 `egui-winit` 的 `arboard` 特性启用（Linux Wayland 走 arboard/wayland-data-control）。
- 剪贴板目前只接收纯文本：从渲染后的 Markdown 预览复制会丢失 `#`/`|`/`-` 等结构（缩进列表甚至会被解析成代码块）。需要复制 `.md` 源文件；后续若要支持从渲染视图复制，需接入 HTML 剪贴板或内部 clipboard fragment，并做 HTML→Markdown/块结构转换。
- 大段 Markdown 粘贴（M2 第三轮手工反馈）：含换行的粘贴文本经 `parse_fragment` 解析为块，通过**一次** `DocHandler::apply_batch` 完成当前块前后文替换和多个 `InsertBlock`，只写一条 journal、只占一层撤销；标题/列表/引用/代码块/表格按块结构进入文档，行内保留源码。修复了列表项内嵌套代码块/引用产生含 `\n` 的 `ListItem.text` 导致批次校验失败的问题。
- 布局缓存（参考 Nomo 的“避免重复布局”思路的轻量实现）：`layout_cache` 不再每帧 `clear()`；用 `content_hash(block)` 逐块比较，只重排新增/修改的块；可用宽度或 `pixels_per_point` 变化时清空重排。长文滚动与粘贴后不再每帧全量测量。
- 渲染颜色跟随主题：代码块/表格源文背景使用 `ui.visuals().code_bg_color`（不再硬编码浅灰），暗色主题下保持可读。
- 滚动后点击命中：`ScrollArea` 的 `content_rect` 已随内容上移，命中测试还按 `pointer.y - rect.top() + scroll_y` 换算内容坐标；现在用 `visible_text_rect` 把内容坐标视口还原为屏幕可见矩形，避免滚动偏移重复计算。回归测试 `visible_text_rect_restores_scrolled_screen_viewport`。
- 编辑跟随光标：键盘输入/回车/方向键移动使 `output.doc_changed || output.cursor_moved` 为真时，在 `ScrollArea` 内调用 `scroll_to_rect_animation(caret, None, ScrollAnimation::none())`，确保底部回车后的新行立即可见；纯鼠标滚动/点击不触发自动跟随，避免用户查看其它位置时被拉回。
- 列表渲染：`ListItem` 绘制 `•` 或派生编号（`1.`/`2.`），`text_offset_x` 为 marker 预留 26px 列宽；`list_item_numbers` 按缩进层级维护编号栈，支持起始编号（如 `0.`/`5.`）与嵌套返回父层继续编号。`ListItem.number` 缺省按 1 反序列化，序列化按派生编号写出。
- 列表缩进编辑：`Tab` 把当前列表项及其后续更深子树缩进一级，`Shift+Tab` 反缩进一级；`Tab` 要求前面存在同层/更浅层列表项，顶层 `Shift+Tab` 无操作。列表项块首输入另一种列表 marker 可切换有序/无序并保留 `indent` 与正文。编辑器焦点锁同时拦截 Tab，避免把焦点移到侧栏。
- 行编辑模式（单编辑器，无独立预览模式）：`BlockKind::Table` 保留原始 Markdown 表格；编辑器聚焦时，普通块中光标所在块显示源码（`render::paint_block`），其余块由 `karst-editor-egui::rendered` 渲染——行内 Markdown 解析为带样式的 run（粗体/斜体/删除线/行内代码/链接/任务列表），表格渲染为网格（表头底色、列对齐、单元格内行内样式）。行内代码不使用 egui 的矩形 `TextFormat.background`，而是按代码 run 的 byte 范围自绘圆角矩形（半径 4px、比行高上下各留 2px），连续两行代码背景之间保留 4px 间隙，避免相互粘连。点击普通非当前块时，经渲染文本到源码的 char 偏移映射（`inline_display` + `rendered_hit_test`）把光标放到对应源码位置并激活该块；编辑器失去焦点时所有块均按渲染样式显示。**代码块整块选中**：单击代码块进入选中态（`selected_block`），布局上下各增加一行围栏高度，绘制 ` ```lang ` / ` ``` `，顶部语言字段为可编辑 `TextEdit`（Enter/失焦提交 `SetBlockKind`，Esc 取消），双击或 Ctrl/Cmd+Enter 进入代码内容编辑；选中态 `Delete`/`Ctrl+C/X/V` 走整块删除/复制/剪切/替换粘贴。**Enter 空行退出统一策略**：列表/任务项的空项、引用/Callout 与表格源码的尾随空行统一由 `block_policy::should_exit_on_enter` 判定并通过 `Command::ExitBlock` 退出（列表顶层转段落/嵌套回退父级，引用/表格去掉末尾空行并在其后拆出普通段落）；**表格特殊处理**：默认始终渲染为网格（即使光标落在表格上，例如打开/粘贴表格后）；单击表格选中整个表格块（不显示光标、不进入源码/单元格编辑；整表源码态下单击也退出源码回网格），双击单元格进入单元格编辑；单元格编辑中点击另一单元格直接切换编辑目标（不进入整表源码）；Esc/点击表外退出单元格编辑时强制清除整表源码标记并回到选中整个表格的网格态（无光标，后续按键由块选中态接管，不会误入整表源码）；整表源码编辑仅在表格获得焦点后按 `Ctrl/Cmd+Enter` 进入（光标落在源码末尾；手工创建表格后只选中网格，不自动进源码），按 Esc 或点击表格源码下方空白退出并恢复网格；表格源码末尾空行再按回车（连续两次回车）退出表格并生成普通段落；表格网格上的普通 Text/Backspace/Delete/Tab/Paste/Cut 不再自动切整表源码；选中表格/图片块时 `Delete` 删除、`Ctrl+C/X` 复制/剪切 Markdown、`Ctrl+V` 替换粘贴；表格源码编辑与渲染网格使用同一正文比例字体和字号（不再按代码块等宽字体显示）。表格处于网格选中状态时绘制蓝色边框。**手工输入表格**：在空段落输入以 `|` 开头和结尾的表头行（如 `| a | b |` 或 `|||`）后按回车，自动转为 `Table` 块并补全 `| --- | --- |` 分隔行，光标落在下一行继续输入数据行；若先输入表头再输入分隔行，回车会把两段合并为 `Table` 块。**指针手势锁**：一次鼠标按下激活块/退出表格源码编辑后，按住不放的后续帧不再用旧指针坐标重新命中已经变化的布局，避免表格网格与源码编辑状态反复切换；松开后解锁。非当前块的实际渲染高度由 egui 字体测量后写入 `MemoryLayoutCache`，保证滚动与裁剪一致。

- **图片与附件（M3b）**：`BlockKind::Image { url, alt }` 的 `text` 保留原始 Markdown 源码；非当前块由 `view/image.rs` 解析 `(url, alt)` 并渲染：本地 PNG/JPEG 经 `image` crate 解码 → `ctx.load_texture`，按 URL 缓存纹理，宽度不超过容器、高度按宽高比；缺失/未配置附件根目录/远程 URL/解码失败绘制占位卡片（alt + 状态）。点击图片只选中并保持图片/占位渲染（选中描边、不显示光标）；选中块可 Delete 删除、复制/粘贴替换；图片获得焦点后按 `Ctrl/Cmd+Enter` 才显示源码，Esc 退出源码恢复渲染。`EditorView::set_attachment_root` 注入 vault 根目录用于解析相对路径；`Backend::vault_root`/`store_attachment` 由 `karst-app` 实现，`UiState` 处理拖放文件与剪贴板图片（egui-winit `Event::PasteImage` → PNG → 附件 → 插入图片语法）。Linux Wayland 下 winit 0.30 不派发 `DroppedFile`，由 `karst-shell::wayland_dnd` 通过 `RawDisplayHandle::Wayland` 的 `wl_display`（guest 队列）绑定 `wl_data_device`，接收 `text/uri-list`，经 `ShellEvent::DroppedFiles` 注入 `RawInput.dropped_files`。行内图片当前渲染 alt 文本 + 链接样式 + 灰色揭示，位图绘制留待后续。

- **M4 行内扩展与 HTML 粘贴（2026-12-24）**：`InlineStyle` 全量消费（HIGHLIGHT/SUPERSCRIPT/SUBSCRIPT）；`parse_inline_with` 在事件解析后运行高亮、脚注引用、引用式链接后处理（`inline/{highlight,footnote_ref,reference}.rs`），跳过代码/公式/图片等受保护 run；`FootnoteDef` 块保留正文并可多行；`html_to_markdown` 以保守策略转换常见标签，`karst-ui::handle_html_paste` 在粘贴事件时读取系统 `text/html` 并替换 `Event::Paste` 文本（失败/空结果回退纯文本）。

- **M5 编辑体验（2026-12-24）**：数学块 `MathBlock` 与行内 `Math` 降级显示（等宽 + `code_bg`）；Wikilink 解析/渲染、点击跳转（按标题切换笔记）与 `[[` 补全弹窗（Enter/Tab 接受）；`Ctrl/Cmd+P` 命令面板（保存/主题/撤销/重做/打开笔记/清理孤儿附件）；Home/End（逻辑行首尾）、Ctrl/Cmd+A 全选、Shift+左右/上下方向键扩展选区、跨块鼠标拖选、双击选词、跨块选区绘制/复制/删除（`DeleteRange` 跨块，复制完整块按 Markdown 序列化）、图片/表格/源码块块级选区高亮；孤儿附件扫描 → 确认弹窗 → 手动删除；`AiProposal`/`DiffHunk`/`AiSource`/`ProposalId`/`DiffOp` 纯类型预置；代码块轻量语法高亮（`render/code_highlight.rs`，注释/字符串/数字/关键字着色，离线不依赖 syntect）；脚注引用点击跳转定义块与 `Alt+Left` 返回；表格单元格内联编辑（点击单元格单行编辑、Enter 提交、Esc 取消、点击外部提交，保留整表源码回退）与启动/滚动基准场景。

- **模块拆分（阶段 3/4）**：`karst-editor-egui` 的渲染分为 `render/{reveal,block,preedit,selection}`、`rendered/{inline,table,code,paint,hit_test}` 与 `view/{show,edit,selection,layout,hit_test,paint,cursor}`；`karst-editor` 的输入翻译分为 `input/{text,enter,table}`、`doc_handler/{text,block,inline,meta,validation}`；`karst-ui` 的状态分为 `state/{init,render,sidebar,format,actions,persistence,shortcuts}`。各目录测试统一放在模块目录的 `tests.rs`，单文件模块仍使用 `模块名_tests.rs`。
- **评审后第一批性能与结构改进（2027-01-01）**：`scripts/check-docs.sh` 检查断链/测试计数/`ParseOptions` 矩阵/workspace crate 并接入 `scripts/ci.sh` 与 GitHub Actions；行内后处理受保护/可扫描判定统一到 `inline/protect.rs`（`is_scannable`/`is_reference_scannable`）；`karst-bench` 扩到 11 个场景（侧栏 1000 笔记/1000 标签、10k 行代码块、4K PNG 首帧、1000 篇正文标签、长块 RevealState），并新增规模/随机回归测试；源码块 `SourcePaint` 缓存 + 大代码块编辑高亮防抖；`RevealState` 按 `(block_id, visible_text_hash, cursor_offset)` 缓存；`SidebarModel` 缓存 + 笔记树 `show_viewport` 变高虚拟化 + 标签 `show_rows` 虚拟化；本地图片单线程后台解码/`Loading` 占位/`(path, mtime, len)` 失效；`Vault::list_notes` 正文标签 `(path, content_hash)` LRU 2048 缓存与删除清理。全量 **966** 测试通过；详见 [REVIEW-BATCH1-REPORT-2027-01-01.md](REVIEW-BATCH1-REPORT-2027-01-01.md)。
- **M8 参考 Hortus 的 Markdown 语义增强（2027-01-01）**：新增 `ParseOptions.comments`/`inline_tags`；`InlineRunKind::Comment`（`%%...%%`/HTML 注释，跨行、保护代码/数学/链接目标等，非活动块隐藏、当前块灰色、表格网格隐藏）与 `InlineRunKind::Tag`（`#标签`/层级标签，链接色）；`extract_inline_tags*`；`Vault::list_notes` 正文标签并入 `NoteSummary.tags`；表格单元格 `|` 转义；新增解析/渲染/vault/单元格测试。参考仓库 AGPL-3.0-only，仅作设计参考未复制代码；完整差异矩阵与后续优先级见 [HORTUS-MARKDOWN-REFERENCE-2027-01-01.md](HORTUS-MARKDOWN-REFERENCE-2027-01-01.md)。
- **Markdown 扩展接口层（阶段 5）**：`BlockKind` 提供 `allows_newline`/`is_text_container` 等结构能力方法；`InlineRun` 使用 `InlineStyle` 位标志、`InlineRunKind` 语义类型与 `MarkerInfo` 标记元数据；`karst-markdown::block::rules` 按块类型组织 Paragraph/Heading/List/Quote/CodeBlock/Table/Divider/HTML 规则辅助，新增块类型优先在对应规则模块中扩展。渲染层由 `karst-editor-egui::rendered::dispatch` 的 `RenderRoute` 按 BlockKind 结构能力分发（Inline/Table/SourceOnly），新增块类型时增加对应渲染模块并在 `route_for` 接入。序列化同样按块类型拆分为 `karst-markdown::serialize::rules`，`InlineStyle`/`InlineRunKind` 已全部被渲染层消费；扩展点清单与 `ParseOptions` 支持矩阵见 `docs/MARKDOWN-EXTENSIONS.md`。

### 9.5（M2.5）设计系统、组件与行内揭示

- **设计系统**：`karst-ui::design` 定义 `ColorTokens`/`SpacingTokens`/`RadiusTokens`/`TypographyTokens`/`MotionTokens`/`DesignTokens`、`Theme::{Light,Dark}`、`Theme::tokens()`、`Theme::apply(ctx)` 与 `visuals_from_tokens`。亮/暗主题只换颜色，间距/圆角/字体相同；`UiState` 持有 `tokens`/`theme`，`SessionState.theme` 持久化（`"light"`/`"dark"`）。
- **组件库**：`karst-ui::widgets` 提供 Button（Primary/Secondary/Ghost/Danger）、Card、Sidebar、TextEdit、Toast（3 秒淡出）、ConflictBar、EmptyState、LoadingThreeDots、Modal；侧边栏搜索框、标签 chips、笔记行（hover/selected/3px accent 竖线）、空状态、冲突条、Toast/错误 banner 已切换到组件/设计 token。
- **主题切换**：顶部菜单栏 ☀/🌙 按钮 + `Ctrl/Cmd+Shift+T`；主题应用于 egui Visuals/Spacing，零布局偏移。
- **行内灰色揭示（`karst-editor-egui::render::RevealState`）**：`RevealState::compute(block, cursor_offset)` 在光标落在 InlineRun 源码范围（含边缘扩展）时给出 `inline_reveal=(source_start,source_end)` 与 `reveal_kind`。行内块（Paragraph/Heading/ListItem/Quote）始终按渲染样式显示；对命中的 run，在渲染文本前后插入灰色标记 run（`text.marker` 颜色），文本保持粗体/斜体/行内代码/链接等样式；光标离开 run 后标记消失。`RevealState` 参与布局缓存失效，标记文本与光标/命中映射一并更新。
- **格式快捷键**：`Ctrl/Cmd+B/I/E/K` 与 `Ctrl/Cmd+Shift+X` 分别映射到 `Command::ToggleInlineFormat { kind: Bold/Italic/Code/Link/Strikethrough }`，走 `apply_batch` → 撤销栈 + journal。`Ctrl/Cmd+K` 在 M2.5 是链接快捷键；命令面板 M5 改用 `Ctrl/Cmd+P`。
- **RenderStyle 注入**：`karst-editor-egui::render::RenderStyle` 由 `karst-ui` 从 `DesignTokens` 映射后每帧注入 `EditorView::set_render_style`；渲染颜色不再硬编码（默认值仅作 fallback）。代码块 `radius_md`、引用 accent、分隔线 border.subtle、title strong 颜色均来自 token。
- **字体**：比例字体优先 GNOME 系统 UI 字体（`gsettings font-name`，本机 Adwaita Sans），取不到时 `fc-match sans-serif:lang=en`，再取平台候选；回退顺序为系统 UI 字体 → 符号/emoji 回退 → CJK 回退 → egui 默认字体，避免中文/标点落到无关默认字体、避免 ✅/⚠/❌ 被 CJK 窄字形截断。系统 UI 字体与 CJK 回退分别注册 Regular(400) / Semibold(600) 数据，并注册独立 strong family（`karst-strong`）。标题、粗体、主按钮、选中导航使用 strong family，真正呈现 Semibold。主题切换保持同一字体 atlas 写入方式，避免重建整个 atlas 造成 1–2 秒卡顿。
- **M2.5.1 视觉打磨**：编辑器阅读列 `max_width=760px` 居中（左右 24px 安全边距），表格/代码块限制在列内；顶栏 44px（应用名 + 当前笔记标题 + 图标按钮）；侧边栏搜索框带矢量图标与 focus 态、笔记行 48px 两行、选中态 `accent.weak` + 3px 圆角指示条；`karst-ui::icons` 自绘图标替换系统 emoji；表格去掉全网格、列宽按内容自适应、表头 Semibold、行 hover、8px 圆角；排版节奏（H1 28.5/H2 21/H3 17.55、正文 15/1.65、标题上 12+前块 12≈24、段 12、列表 4、marker 列 24、行内代码 0.9em）；新增 `bg.topbar`/`bg.surface` 与低透明度边框、浮动细滚动条。
- **M2.5.2 细节收口**：阅读列上限 800px；表格始终占满阅读列、列宽按内容权重分配（最小 72px）、数字列默认居中；状态列按普通单元格原样显示内容（不做状态徽章）；frontmatter title 缺失时从首个 Heading/首行推导顶栏与侧栏标题；亮/暗边框低透明 rgba、暗色表面 `#252523`/input `#242422`/selected `#2F2E2C`；搜索框 `bg.input` + focus 时 1px accent 边框；选中项暖灰 + accent 13% 叠层；编辑 H1 时当前笔记侧栏标题实时同步；行内代码 0.88em/3px；Inter/JetBrains Mono 已安装时优先。
- 行内保护前缀（`karst_markdown::parse_inline`）：pulldown-cmark 没有纯行内模式，直接把块文本交给块解析器会把行首的 `1. `、`- `、`# `、`> `、`---` 等当作块级语法并丢弃。现在解析前加普通文字前缀、解析后剔除并校正源码 char 偏移，因此 `## 1. 标题`、`## - 标题` 等标题文本中的列表样前缀，以及引用/列表项/表格单元格中行首的列表样标记都会原样渲染。

---

## 10. 持久化（已实现）

### 10.1 原子写入（`karst-vault`）

```
fn atomic_write(path, bytes) -> Result<(), VaultError>:
  1. 临时文件：同目录下 `.<file_name>.tmp-<pid>-<counter>`（必须同目录，保证 rename 同文件系统）
  2. create_new + write_all + sync_all()
  3. fs::rename(tmp, path)               // Unix: 原子覆盖；Windows: 目标被其他进程打开时可能失败 → 带重试（3 次、间隔 50ms）
  4. Unix: 打开父目录 fsync（File::open(dir)?.sync_all()）；Windows 跳过目录 fsync
  5. 任何步骤失败：尽力删除临时文件，返回错误（不覆盖原文件）
```

- 所有写入者（自动保存、剪藏桥、journal 清理后的回写）都走此函数；`karst-vault` 记录“最近写入指纹”供 notify 去重（§10.5）。
- 文件权限：Unix 下新文件默认 0644（受 umask）；config.json 中 token 写入后 chmod 0600（Unix）。

### 10.2 `session.json`

- 路径：`.karst/sessions/main.json`（MVP 固定 window-id `main`）。
- 写入时机：光标移动、标签切换、面板拖拽后**防抖 1 秒**（主线程定时器，在 `about_to_wait` 中用 winit `ControlFlow::WaitUntil` 检查，不另开线程）；窗口销毁前（`flush_all_sync` 内）**立即写**；启动时读，缺失/解析失败 → 使用默认 session 并记日志，不阻断启动。
- 内容：§6.2 `SessionState`；原子写入。
- 防抖定时器是主线程持有的一小块状态（deadline + dirty 标志），取消即清 deadline。

### 10.3 Journal 与崩溃恢复

- 路径：`.karst/journal/<note-id>.log`；**每行一个批次**：`{"seq":n,"cmds":[...Command...]}`（`seq` 单调递增，仅用于调试/对齐；撤销/崩溃回放都以批次为单位）。
- 写入时机：`CommandHandler::apply` 成功后**立即同步追加一行**（主线程，`File::write_all` + `flush`；不每次 fsync，只在自动保存写 `.md` 时一起 fsync，见下）。
- **M2 Phase A：`.state` 防重与 BlockId 恢复**（`karst-vault/src/journal.rs::journal_state_*`）：`.karst/journal/<note-id>.state` 内容为 `{saved_md_hash, saved_journal_seq, saved_journal_hash, block_ids, next_block_id}`。`save_note_now` 顺序：读当前 journal/旧 state → 写 `.md` → `register_recent_write` → 写 `.state`（记录已纳入 md 的 journal 最大 seq、journal 字节指纹、按 md 顺序的 BlockId 列表和分配器高水位）→ 清 journal → 更新索引。journal 的 `seq` 清空后不重置，而是由 `.state.saved_journal_seq` 继续递增。
- **M5.5a 删除清理**：`Vault::journal_state_clear(note_id)` 删除 `.state`（不存在视为成功）；writer 的 `DeleteNote` 在 trash 副本原子写成功、删除原文件后，调用 `journal_clear` + `journal_state_clear`、移除索引并清理已知哈希；不删除附件。旧约定“`.state` 一直存在”改为随笔记删除清理（写入路径不变）。
- 自动保存（当前实现：停止输入 800ms；失败后 5s 重试退避）：序列化整篇（含 `updated` 时间）→ 原子写 `.md` → 写 `.state` → 清 journal → 更新索引；失败时保留 journal、不清空并排期重试。详细顺序与崩溃窗口见下方“顺序保证与防重”。
- 崩溃恢复（启动时 `karst-vault` 扫描 `.karst/journal/` 下非空文件，主线程/启动阶段处理）：
  1. 读对应 `.md`（若不存在 → 笔记被外部删除，journal 移动到 `.karst/journal/quarantine/` 并提示）
  2. 逐行解析；最后一行不完整（无换行/JSON 失败）→ 丢弃该行及之后，记录告警
  3. 对每条批次按序 `apply`（撤销栈禁用）；遇到 `apply` 返回错误 → 停止回放，把剩余 journal 原样保留并提示用户
  4. 回放成功 → 视作脏笔记执行一次自动保存（写 `.md` → 清空 journal）
  5. 回放产生的文档不恢复光标（`BlockId` 可能与 session 中不一致，按 §7.5 规则恢复或回退首块）
- 顺序保证与防重（崩溃一致性）：自动保存是主线程上的同步串行流程，因此不存在“保存进行中又追加 command”的竞争。
  1. 把当前文档序列化为字节并原子写 `.md`（§10.1）
  2. 原子写伴随状态 `.karst/journal/<note-id>.state`（md 哈希、已落盘 journal seq/指纹、`block_ids`、`next_block_id`）
  3. 清空 journal
  4. 更新索引（派生数据，允许稍后由重建修复）

  启动恢复（`karst-app` 打开索引并完成空索引重建后执行）：
  - 若当前 journal 非空，且 `state.saved_md_hash == 当前 md 字节哈希`、`state.saved_journal_seq >= journal 最大 seq`、`state.saved_journal_hash == 当前 journal 字节指纹` → journal 已纳入 md，清空 journal 并刷新索引。
  - 否则 → md 与 state 不一致或 journal 有新的 seq，按序回放 journal 的全部批次；回放失败则停止并保留剩余 journal，提示用户。
  - 仅比较 md 哈希不足以判断：正常未保存编辑也会出现「md 哈希 == state 哈希」，此时必须回放。seq 单调递增用于避免相同 journal 内容在新编辑中重复出现时被误判。
  - 回放成功时写 `.md` → 写 `.state`（记录本次回放后的 md 哈希、journal seq/指纹、`block_ids`、`next_block_id`）→ 清 journal → 更新索引。

  崩溃窗口对照：
  | 崩溃点 | md | state | journal | 恢复结果 |
  | --- | --- | --- | --- | --- |
  | 追加命令后、保存前 | 旧 | 旧（seq 小于 journal） | 含增量 | 完整回放，不丢 |
  | 第 1 步完成、第 2 步前 | 新 | 旧（哈希≠md） | 含已落盘批次 | 对 md 重复回放 —— **此窗口仍存在**，见 D-5 |
  | 第 2 步完成、第 3 步前 | 新 | 新（哈希=md、seq 覆盖、指纹一致） | 含已落盘批次 | 识别为已落盘，清空 journal，不重复 |
  | 第 3 步完成 | 新 | 新 | 空 | 无需恢复 |

  因此 D-5 需要你选：接受“第 1→2 步之间”的极窄重复窗口（两次相邻原子写之间），或改成“先写 state 再写 md”（则窗口变成“丢最后一次命令”，可接受度不同），或把 state 与 md 合并进同一个原子替换动作（例如 md 的 sidecar 文件随 md 同目录先写，但 md 本身不能同时原子替换两个文件）。**默认按上表实现，D-5 待确认。**
- 规格要求“防抖自动保存到 .md 后清空对应 journal”；上述 state 小文件属于对“清空”窗口的保护，写入同目录，测试要覆盖“写盘后、清空前崩溃”的模拟。

### 10.4 自动保存与防抖一览

| 定时器 | 触发源 | 防抖 | 动作 |
| --- | --- | --- | --- |
| session | 光标移动/标签切换/面板拖拽 | 1s | 写 session.json |
| autosave | Command apply / 撤销 / 重做 | 800ms 停止输入；失败后 5s 重试退避 | 写 `.md` → 写 `.state` → 清 journal → 更新索引 |
| AI 标签建议 | 笔记保存后 | 防抖（建议 2s） | 入队 AI Intent（后台） |

防抖/重试定时器都在主线程（`ControlFlow::WaitUntil`），不占额外线程。`UiState::next_auto_save_deadline()` 合并 debounce 与 retry deadline；Shell 只消费该 deadline。

### 10.5 notify 外部变更处理矩阵

监听范围：`<vault>/notes/`（递归？首版扁平 `notes/*.md`）与 `.karst/` 之外的目录；忽略 `.karst/` 与临时文件模式 `.*.tmp-*`。

| 状态 \ 事件 | 笔记未打开 | 已打开且无脏编辑 | 已打开且有脏编辑 |
| --- | --- | --- | --- |
| 内容修改 | 更新索引（后台）；刷新笔记列表 | 重载文档（解析 + BlockId 匹配 §7.5）；恢复光标；更新索引 | **不覆盖**；置冲突标记，UI 显示冲突条：选项 A “以磁盘版本重载（丢弃我的修改）”→ 用户确认；选项 B “保留我的修改，稍后保存覆盖磁盘” → 按普通保存处理（用户知情） |
| 删除 | 更新索引/列表 | 关闭该笔记视图，在列表移除，提示 | 同左但提示有未保存修改，用户确认后丢弃（或另存） |
| 新增 | 更新索引/列表 | 不自动打开（无影响） | 同左 |

- 自身写入去重（Phase C）：`karst-vault` 在每次原子写后登记 `(路径 → [(内容哈希, 时间)])`（TTL 3s，同一路径保留多个 hash）；notify 回调对任意匹配 hash 丢弃事件；消费任务还会用 `VaultWatcher::is_recent_write` 做二次判定。随后按路径做 200ms 事件合并。
- **M2 冲突实现**：`BackendEvent::NoteChangedExternally` 带 `ChangeKind::Modified | Removed`。当前笔记有脏编辑且收到修改/删除事件时设置 `UiState.conflict`（含 `is_deleted`）；冲突未解决前自动保存、Ctrl+S、切换笔记、关闭 flush 全部拒绝写盘。冲突 A（重载/关闭并丢弃本地 journal）与 B（保留本地修改并覆盖磁盘/重建文件）是唯一入口；删除冲突的按钮文案区分。外部删除后索引按 `note_id_by_path` 查找，不依赖文件名；删除事件到达时若文件已重建则按修改处理。外部重命名在平台上通过新路径的修改事件迁移索引与当前路径，保存使用当前路径。
- 外部修改者包括：用户其他编辑器、Git 操作（`karst-sync` 的 checkout 前应先走 `flush_all_sync` 并暂停 watcher 处理，避免自我触发）。
- 外部修改导致的内容改变需要生成差异化 Command 还是整篇重载：**设计选择**：无脏编辑时直接重建 `Document`（保留匹配的 BlockId），不经过 Command（因为没有用户需撤销的变更）；此路径是“导入”性质，写索引即可，不写 journal。

### 10.6 并发与写入者

- 主写入者：GUI 主线程。后台写入者：剪藏桥（新笔记或经确认的 PUT）。两者经 `karst-vault` 的原子写完成，不共享内存文档（GUI 看到变更走 notify → §10.5 矩阵）。
- 首版不加文件锁文件；竞争窗口极小（剪藏写新文件 + 原子 rename），若剪藏写同一篇打开且有脏编辑的笔记，按 §10.5 的冲突规则由剪藏桥先读后检测？剪藏桥不感知 GUI 状态。简化：剪藏 PUT 同一路径时若 GUI 有脏编辑，notify 会触发冲突条（不覆盖）；剪藏桥本身只做文件级写。标注限制。
- `index.db`：当前实现中 `save_note_now` 在主线程同步更新索引（Phase A 简化），watcher 消费任务在后台更新；搜索在后台读取。后续若要严格“仅后台写”需引入代际/队列并重做一致性（P2）。

### 10.7 `config.json`（`.karst/config.json`）

**M6b 已实现（`karst-vault::config`）；M7b 扩展 `ai` 配置**：

```rust
pub struct AppConfig {
    pub clipper: ClipperSettings,   // port: Option<u16>（None=自动 41184–41194；Some(p) 从 p 起协商到 41194）
    pub ai: AiSettings,             // M7b：provider/host/model/remote/auto_on_clip，未知字段保留
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}
pub struct ClipperSettings { pub port: Option<u16>, pub token: String, pub enabled: bool }
pub struct AiSettings {
    pub provider: String,          // "off"（默认）| "mock" | "ollama" | "remote"
    pub ollama_host: String,       // 默认 http://127.0.0.1:11434
    pub ollama_model: String,      // 留空时取 /api/tags 第一个模型
    pub remote_base_url: String,
    pub remote_model: String,
    pub remote_api_key: String,    // 明文存于 0600 config.json（D-8）
    pub auto_on_clip: bool,        // 默认 true：剪藏后自动生成提案，绝不自动应用
    #[serde(flatten)] pub extra: ...,
}
```

- `theme` **不放在 config.json**：M2 的 `SessionState.theme` 是唯一来源；旧配置中的未知/遗留字段通过 `extra` 原样保留。
- `notified_no_tray` 等未来字段通过 `AppConfig.extra` 保留；`last_vault` 不在此文件（见 §7.1）。
- `Vault::config_read()`：文件缺失或 JSON 损坏 → `Ok(None)`（损坏记录 warn，按默认配置启动）；`Vault::config_write(&AppConfig)`：`atomic_write_private`（临时文件阶段 chmod 0600 后 rename，Unix 无 0644 窗口）。
- 默认：`{ clipper: { port: None, token: "", enabled: false }, ai: {} }`；`enabled=true` 且 token 为空时，`App` 启动时用 `NoteId::generate()` 生成 32 hex 写回 config 后再启动服务。
- 远程 API key 存明文于 config.json 属于已知限制（D-8：可选环境变量覆盖/系统钥匙串延后）。
- 剪藏服务生命周期（M6b）：`App::new` 读 config；`enabled=true` 自动启动（端口 41184–41194 协商）；全部占用/启动失败 → `ClipperStatus { running:false, port:None, reason }`，不阻塞应用启动；`App::drop` 通过 `ClipperHandle` 停止服务。

---

## 11. 索引与检索（`karst-index`，M2 Phase C 已实现）

> **M2 实现说明（Phase C 后）**：`karst-index` 只依赖 `karst-core` + `rusqlite 0.37.0`（`bundled`；SQLite 3.50.2，FTS5 编译启用）。`NoteSummary`、`SearchHit`、`ParsedNote` 已移入 `karst-core`，原 crate re-export 同一类型。`IndexDb::open` 做运行时能力探测（`PRAGMA compile_options` + 试建 trigram 虚拟表）并建表；schema 版本不匹配时内部 DROP 重建（BlockId 可重分配）。`upsert_from_parsed` / `rebuild_from_parsed` 接收已解析数据与 `content_hash`，不做文件 I/O；路径变化时按 note_id 删旧 FTS/块/notes 行再插入。另提供 `note_id_by_path`、`all_note_paths`。`notes_fts` 在 FTS5 可用时为 `fts5(title, body, tokenize='trigram'|'unicode61')`（搜索按 rowid 关联 `notes`），否则退化 LIKE；FTS5 可用但无 trigram 或短查询同样走 LIKE。`block_ids` 表负责全局唯一 BlockId 分配与高水位：upsert/rebuild 会把所有块 ID 同步进该表，`next_block_id` 取 `blocks` 与 `block_ids` 两表最大值 +1；`BlockId(0)` 会被拒绝。`clear_all` 仍重置 `sqlite_sequence`，但重建会重新登记块 ID，不再导致高水位倒退。

### 11.1 SQLite schema（初稿）

```sql
PRAGMA journal_mode = WAL;

CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);   -- schema_version、next_block_id 等

CREATE TABLE notes (
  note_id TEXT PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,
  title TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  content_hash TEXT NOT NULL
);

CREATE TABLE blocks (
  block_id INTEGER PRIMARY KEY,
  note_id TEXT NOT NULL REFERENCES notes(note_id) ON DELETE CASCADE,
  ord INTEGER NOT NULL,
  kind TEXT NOT NULL,
  text TEXT NOT NULL,
  content_hash INTEGER NOT NULL
);
CREATE INDEX blocks_note_ord ON blocks(note_id, ord);

-- block_id 分配历史/旁路（“旁路表”）
CREATE TABLE block_ids (
  block_id INTEGER PRIMARY KEY AUTOINCREMENT,   -- 单调递增
  note_id TEXT,
  ord INTEGER,
  content_hash INTEGER
);

-- 全文：trigram 对中文/子串友好；拉丁词查询见下
CREATE VIRTUAL TABLE notes_fts USING fts5(title, body, tokenize='trigram');
-- body 由块文本拼接（段落间空格）

CREATE TABLE embeddings (
  note_id TEXT NOT NULL,
  block_id INTEGER NOT NULL,
  chunk_ord INTEGER NOT NULL,
  model_id TEXT NOT NULL,
  dim INTEGER NOT NULL,
  vector BLOB NOT NULL,                         -- f32 little-endian 连续数组
  PRIMARY KEY (note_id, block_id, chunk_ord, model_id)
);
```

`待验证`：

- `rusqlite` 的 `bundled` 特性是否默认启用 FTS5、以及其内置 SQLite 版本是否支持 `trigram` 分词器（需 SQLite ≥ 3.34）。引入后先用 `PRAGMA compile_options` + 一条 `CREATE VIRTUAL TABLE ... tokenize='trigram'` 验证；若不可用，降级为 `unicode61` + 中文用 bigram 自建索引（复杂度上升）。实现为 `karst-index` 启动时的能力探测，失败则 FTS 降级为 `LIKE` 查询并 UI 标注。
- `block_ids` 的 `AUTOINCREMENT` 与重建：`clear_rows` 会清空序列，但重建会通过 upsert 重新登记所有块 ID；`.state` 可用时按 md 顺序恢复旧 ID，否则分配新 ID。高水位由 `blocks` 与 `block_ids` 两者最大值保证（Phase A/B 已加测试）。
- trigram 对 <3 字符查询不可用 → 1–2 字符查询回退到 `LIKE '%q%'`（有上限条数）。

### 11.2 索引重建

- `index.db` 可随时删除。启动时：若文件缺失/`schema_version` 不匹配 → 扫 `notes/*.md` 全量重建；Phase A/B 当前在窗口创建前同步执行（后台重建与 `IndexProgress` 仍为 P2）。启动顺序统一为「打开索引 → 空索引重建 / 非空索引对账 → 回放 journal → 启动 shell」，`App::new` 入队一次 `IndexReady`。
- 全量重建：解析 frontmatter + 块模型（复用 `karst-editor` 的解析器），写 `notes`、`blocks`、`notes_fts`。若 `.state.saved_md_hash` 与当前 md 一致且块数相同，按 md 顺序恢复 `.state.block_ids`；否则分配新 ID（旧 BlockId 丢弃）。
- **启动对账（Phase B）**：已有索引时 `reconcile_index_with_disk` 按 NoteId 删除幽灵（文件被重命名但 NoteId 仍在磁盘时不算幽灵）、按内容 hash 补齐/更新、维护 `notes.path`。`upsert_from_parsed` 的路径变更路径已确认：按 note_id 查旧行 → `remove_inner` 删除旧 FTS/块/notes → 插入新路径，不会残留旧 FTS 行。报告计数为 removed/added/updated/unchanged。
- **BlockId 高水位**：`upsert_from_parsed` / `rebuild_from_parsed` 把每个块 ID 同步进 `block_ids`（`INSERT OR IGNORE`）；`next_block_id()` 取 `blocks` 与 `block_ids` 两个表的最大值 + 1，保证运行期 `SplitBlock` 产生的 ID、重建后的高水位都不会回退。首建笔记必须经 `alloc_block_id`，不能硬编码 `BlockId(1)`；索引收到 `BlockId(0)` 会报 `InvalidBlockId`。
- **路径查询**：`note_id_by_path` 供删除事件使用（不依赖文件名等于 NoteId）；`all_note_paths` 供起动物理幽灵检测/对账。重命名后保存由 `save_note_now(note_id, path, ...)` 写当前路径，索引通过 upsert 的路径迁移同步。
- journal 回放优先使用索引旧块 ID；索引被删且 `.state` 可信任（md 哈希一致）时按 `.state.block_ids` 恢复；两者都不可用时按新 ID 回放，失败则保留 journal 并明确告警。回放成功后写 md → 写 state → 清 journal → 刷新索引。
- 增量：文件变更事件（保存/剪藏/外部）→ 后台读文件 → 与 `notes.content_hash` 比 → 变了则替换该 note 的行（事务），没变跳过。

### 11.3 中文与 FTS5

- 设 `body` 包含 title + 各块文本；查询 `notes_fts MATCH` 用 trigram 做子串匹配，再按 bm25 排序。高亮由 UI 侧对命中文本做子串标色（第一版）。
- FTS5 不可用、FTS5 可用但没有 trigram、或查询少于 3 字符时，统一回退 `LIKE`（Phase B 修正了此前只检查 `fts5`、不检查 `trigram` 的漏判）。
- 未引入中文分词器（如 jieba），避免额外依赖；`trigram` + 短词 `LIKE` 已满足个人库规模。

### 11.4 混合检索

```
query
  ├─> FTS5 候选 top-N1（例如 50）
  └─> embedding：query 向量 × embeddings 表余弦相似度（暴力遍历，个人库规模可接受）top-N2（例如 50）
        └─ 无 embedding 模型时跳过（降级）
融合：RRF（k = 60），score = Σ 1/(k + rank_i)；输出 top-K（例如 20）
```

- embedding 模型 id 写入 `model_id`；换模型后旧向量不匹配，检索时按当前 `model_id` 过滤，缺向量则仅在下次索引任务中补齐。
- embedding 计算：后台任务，分块策略：每块一个向量（第一版；长代码块可按 ~512 token 截断）。

### 11.6 搜索框过滤语法（@笔记本 / #标签）

- `@笔记本名` 限定笔记本（`@未分类` 匹配无笔记本的笔记）；`#标签名` 限定标签；名称含空格用引号：`@"工作 项目"` / `#"标签 名"`。
- 多个 `#标签` 为 **AND**；`@` 与 `#` 条件之间也是 AND；剩余文本作为全文关键词（多个 token 以单空格连接后走现有 FTS5/LIKE）。M8 起 `#标签` 条件也匹配正文行内 `#tag`（由 `Vault::list_notes` 并入 `NoteSummary.tags`）。
- 仅过滤条件（无关键词）：UI 直接用 `note_list` 元数据过滤生成 `SearchHit` 列表，不请求索引；无匹配时显示“没有符合筛选条件的笔记”。
- 关键词 + 过滤：UI 计算满足过滤的 `note_id` 白名单，`Intent::Search { query, request_id, allowed_note_ids }` 交给 `karst-index`；`IndexDb::search_with_filter` 在 SQL 中先按 `notes.note_id IN (...)` 过滤再 `LIMIT 50`（FTS5 与 LIKE 分支均支持），避免先取 50 再过滤造成结果缺失；白名单为空时 UI 不请求后端直接为空结果。
- 自动补全：输入末尾为未完成的 `@`/`#` token 且搜索框聚焦时，搜索框下方显示候选弹窗（笔记本名含 `未分类` / 标签名，前缀不区分大小写，最多 8 个）；`↑`/`↓` 选择，`Enter`/`Tab` 补全（名称含空格自动加引号）并追加空格，`Esc` 关闭本次弹窗，点击候选同样补全；新弹窗首帧请求一次重绘以进入前景层。

### 11.5 增量更新路径

- **实现更新**：`upsert_from_parsed` 改为按 `BlockId` 差量更新 `blocks`（`ON CONFLICT DO UPDATE`），只删除不再存在的块，保留 `notes` rowid 与 FTS 行；blocks/block_ids 使用 prepared statements，未变化块跳过写入。

- 事件源：`karst-vault` 的 file-events（去重后）→ `karst-index::update_note`（后台）；新笔记/删除同理。
- 索引失败只记录日志 + Toast，不影响编辑/保存。

---

## 12. 剪藏桥（`karst-clipper`，未实现）

### 12.1 监听与鉴权

- **HTTP 实现（M6a）**：hyper `1.12.0`（`server`+`http1`）+ hyper-util `0.1.21`（`TokioIo`/`TokioTimer`）+ http `1.5.0` + http-body-util `0.1.5`，手写最小路由；**不引入 axum**（本地离线缓存无 axum，依赖链更重；按 M6 前置决策改用本地缓存 hyper）。
- 绑定 `127.0.0.1:41184..=41194`，依次尝试，首个成功者为准；`ClipperConfig { port, token, enabled }` 中 `port=0` 表示测试用操作系统临时端口；全部占用 → `Err(ClipError::PortUnavailable)`，由调用方转为 `ClipperStatus::disabled(reason)`，不崩溃。
- token：32 位随机 hex（`NoteId::generate()`）；M6b 持久化于 `.karst/config.json`（0600），通过 `ClipperControl::clipper_token()` 读取、`regenerate_clipper_token()` 重新生成（重启服务，旧 token 立即失效）。query 参数 `?token=`，常量时间字节比较；`/ping` 不要求 token；其余端点缺失/错误 → `403` 与 `{"error":"Invalid token"}`。
- 每个连接 `Connection: close`，不支持 pipelining/keep-alive 复用；仅支持 `GET/POST/PUT/DELETE` 与 JSON 请求体；请求体上限 **10 MiB**（M6d 从 2 MiB 放宽；`Content-Length` 预检 + `http_body_util::Limited` 双重限制），超限 → `413`；请求头读取超时 5s（hyper `header_read_timeout`，超时静默关闭连接），请求体读取超时 10s（超时返回 `408` 并关闭）。
- 错误响应统一为 JSON `{"error":"..."}`；状态码集合：400（非法 JSON/参数）、403（鉴权）、404（未知路径/笔记不存在）、405（方法不允许）、408（读体超时）、413（超限）、409（冲突）、500（存储失败）、503（未启用/端口不可用）。
- 服务在 `karst-app` 的 tokio runtime 里启动；M6b 起由 `App::new` 按 config 自动启动/停止，设置页通过 `ClipperControl` 手动启用/停用/改端口/重新生成 token；生命周期跟随进程，不随窗口销毁停止。端口语义：`None`=自动 41184–41194；`Some(p)`=从 p 起向上协商到 41194；`p < 41184` 或 `p > 41194` 直接报 `UiError`（不静默钳制）；设置页显示实际协商端口。
- **安全边界（M6b/M6c 评审确认，2026-12-27）**：
  - **威胁模型**：单用户桌面 + 本机进程。剪藏服务默认关闭、显式启用后仅监听 `127.0.0.1`；`/auth` 自动批准意味着本机任意能访问该回环端口的进程，都可在服务启用期间换取配置 token（`/auth/check?auth_token=...` 只接受本次 `POST /auth` 签发的值，但任何本地进程都可先 `POST /auth`）。
  - **风险判断（接受自动批准）**：本机同用户进程本就有 vault 目录读权限，token 只增加 HTTP 接口而非新的权限提升；标准 Linux 下其他用户通常无法访问该用户的回环端口；若攻击者能嗅探本机回环，直接读文件更简单。**Karst 不防多用户/恶意本地进程**；如部署环境需要更强隔离，必须走下方预留的确认路径。
  - **更强隔离接口预留（未实现，M7 前不新增代码）**：`/auth` 可改为向 UI 推送 `BackendEvent::ClipAuthRequest { token_preview }`（`token_preview` 为配置 token 前 8 位等非完整预览），由 Karst 确认弹窗批准/拒绝后再返回 `accepted`/`rejected`；在实现前保持自动批准，并在设置页/文档明示。
  - **其他已知边界**：图片下载的 DNS 校验与实际连接之间存在 DNS rebinding 窗口（桌面本地应用可接受）；隐藏父元素内的图片可能被下载但转换器丢弃；PUT/Markdown body 图片不本地化。

### 12.2 API 支持矩阵（M6b 已接入真实写入）

| 端点 | 方法 | 状态 | 说明 |
| --- | --- | --- | --- |
| `/ping` | GET | 已实现（M6a） | 无 token；200 `text/plain` 返回 `JoplinClipperServer` |
| `/auth/check` | GET | 已实现（M6b 扩展兼容） | 无 token；`?token=<配置token>` 有效 → `{"valid":true}`，无效/缺失（含 `undefined`/`null`）→ 200 `{"valid":false}`；`?auth_token=<已签发>` → `{"status":"accepted","token":"<配置token>"}`，未知 → `{"status":"rejected"}`（优先于同请求里的 `token=null`） |
| `/auth` | POST | 已实现（M6b 扩展兼容） | 无 token；Joplin Web Clipper 扩展首次连接时调用，返回 `{"auth_token":"<32hex>"}`；Karst 在剪藏服务已启用时自动批准该本地请求（无需用户在 Karst 弹窗确认） |
| `/notes` | GET | 已实现（M6a） | query `limit`（默认 50，上限 100）：`{"items":[{id,parent_id,title,updated_time,source_url}],"has_more":bool}` |
| `/notes/:id` | GET | 已实现（M6a/M6b） | **flat** note 对象：`{id,parent_id,title,body,source_url,tags,created_time,updated_time,user_created_time,user_updated_time}`；笔记本内笔记 `parent_id` 为笔记本名，根目录为空串 |
| `/notes` | POST | 已实现（M6a/M6b/M6c/M6d） | `{title,body,body_html?,base_url?,source_url?,tags?,parent_id?,image_data_url?}`；扩展发送的 Joplin 载荷 `body_html`（HTML）优先按 HTML 清洗转 Markdown，`body` 为 Markdown 时直解析；`tags` 同时接受字符串数组与扩展发送的逗号分隔字符串；`parent_id` 为笔记本名 → 写入 `notes/<notebook>/<id>.md`，为空、`null` 或 `__karst_unfiled__` → 根目录未分类；HTML 正文图片先本地化到 `attachments/`（PNG/JPEG，失败保留远程 URL）；`image_data_url`（截图）解码为附件并追加 `![Screenshot](attachments/<sha256>.<ext>)`，空正文+非法 data URL → 400；经 `ClipSink::create_clip` 原子落盘/索引；201 `{"id":"<32hex>"}`；成功后 `notify_clip_imported` → `BackendEvent::ClipImported`（Toast“已剪藏”+刷新列表） |
| `/notes/:id` | PUT | 已实现（M6a/M6b） | `{title?,body?,source_url?,tags?}` → 合并当前记录后把目标 `(Frontmatter, blocks)` 交给 `ClipSink::update_clip`；sink 内部做 BlockId 复用/无变化 no-op/journal 检查；204 或 409（有未落盘编辑） |
| `/notes/:id` | DELETE | 已实现（M6a/M6b） | 调用 `ClipSink::delete_clip` → writer `DeleteNote` 移入 `.karst/trash/`（清 journal/.state，不删附件）；204 |
| `/folders` | GET | 已实现（M6b 笔记本映射） | 返回 Karst 笔记本（`notes/<name>/`）扁平列表：第一个固定为虚拟“未分类”（id=`__karst_unfiled__`，对应根目录笔记），随后每个笔记本 `{id: "<笔记本名>", title: "<笔记本名>", parent_id: ""}`；`as_tree=1`/`page` 查询参数忽略；`{"items":[...],"has_more":false}` |
| `/tags` | GET | 已实现（M6a） | 聚合所有笔记 frontmatter tags；`{"items":[{"id":"rust","title":"rust"}],"has_more":false}` |
| `/resources`、`/revisions`、搜索、设置等 | 任意 | 不实现 | 带有效 token 时 404 `{"error":"not supported"}` |

- 时间字段 `created_time` / `updated_time` / `user_created_time` / `user_updated_time` 均为 **Unix 毫秒**（`i64`）。
- `GET /notes/:id` 按 Joplin 实际行为返回 flat 对象（不是 `{"item":...}`）；列表才用 `{"items":...}` 包裹。
- `/tags` 首版以标签名本身作为 `id`（与 `title` 相同）；后续如 Web Clipper 校验格式再改为稳定 32 位 hex。
- 未知路径 404、已知路径方法不符 405；未知路径也需先通过 token 校验（`/ping`、`/auth`、`/auth/check` 除外）。
- **Joplin Web Clipper 扩展兼容**：扩展启动顺序为 `/ping`（41184–41193）→ `GET /auth/check?token=<已保存token>`（无 token 时返回 `valid:false`）→ `POST /auth` 取 `auth_token` → 轮询 `GET /auth/check?auth_token=...` 至 `status=accepted` 并取得配置 token → `GET /folders?as_tree=1` / `GET /tags?page=1` → 用户点击 Clip 并 Confirm 后 `POST /notes?nounce=...&token=...`（`body_html` + `tags` 字符串）。Karst 在服务启用时自动批准 `/auth` 握手，扩展可进入正常剪藏界面。

### 12.3 写入路径与 `ClipSink`（M6a/M6b 实现）

**依赖边界**：`karst-clipper` 只定义协议/清洗/`ClipSink` trait；不依赖 `karst-editor`/`karst-vault`/`karst-index`/`karst-ui`/`karst-shell`。真实写入由 `karst-app` 的 `ClipSinkImpl` 实现并注入（装配层允许依赖 clipper；`ClipSinkImpl` 只持有共享 vault/index/writer/events/waker，**不持有 `Arc<App>`**，避免 Arc 循环）。

`karst-clipper::sink`：

```rust
pub trait ClipSink: Send + Sync {
    fn list_folders(&self) -> Result<Vec<ClipFolder>, ClipError>;
    fn list_clips(&self, limit: Option<usize>) -> Result<Vec<ClipSummary>, ClipError>;
    fn load_clip(&self, note_id: &NoteId) -> Result<Option<ClipRecord>, ClipError>;
    fn create_clip(&self, notebook: Option<&str>, frontmatter: Frontmatter, blocks: Vec<Block>) -> Result<NoteId, ClipError>;
    fn update_clip(&self, note_id: &NoteId, frontmatter: Frontmatter, blocks: Vec<Block>) -> Result<(), ClipError>;
    fn delete_clip(&self, note_id: &NoteId) -> Result<(), ClipError>;
    fn note_exists(&self, note_id: &NoteId) -> Result<bool, ClipError>;
    fn notify_clip_imported(&self, note_id: &NoteId);
}
```

- `ClipRecord`/`ClipSummary`/`ClipFolder`/`ClipError` 位于 `karst-clipper::sink`（Joplin 适配形状；`ClipRecord.body` 为 `.md` 去掉 frontmatter 后的**原始正文文本**，不含 `blocks` 字段；`ClipFolder.id` 对真实笔记本为笔记本名、对根目录为 `UNFILED_FOLDER_ID = "__karst_unfiled__"`）。
- **笔记本/folders**：`ClipSinkImpl::list_folders` 返回 `未分类`（虚拟根）+ `Vault::list_notebooks()` 的所有笔记本（按名称排序）；`create_clip(notebook, ...)` 已支持写入指定笔记本（writer `require_notebook` 校验，找不到笔记本返回 400 `InvalidInput`）；`list_clips`/`load_clip` 的 `parent_id` 为笔记所属笔记本名（根目录为空）。
- **M6a/M6b MockSink**：`karst-clipper::mock::MockSink`（内存）按同一接口实现：`create_clip` 为 `BlockId(0)` 块分配唯一 ID；`update_clip` 比较元数据+blocks 内容，相同 no-op，否则 `match_block_ids` 复用/分配 ID 并替换目标状态；供 HTTP 集成测试与 curl 验证。
- **M6b `karst-app::ClipSinkImpl`**：
  - `create_clip` → writer `CreateNoteFromClip { notebook, frontmatter, blocks }`：校验 notebook → blocks 为空兜底空 Paragraph → `index.alloc_block_ids` 批量分配唯一 BlockId → `write_note`（原子写）→ `upsert_from_parsed` → `journal_state_write` → `register_recent_write` + `known_hashes`；任一失败回滚文件/索引/journal state/known_hashes。
  - `update_clip` → writer `ReplaceNoteFromClip { note_id, frontmatter, blocks }`：按 note_id 找路径 → `load_note` 读旧 frontmatter/blocks（BlockId 从索引恢复）→ **`Vault::journal_is_empty(note_id)` 检查**（非空 → `Err(CLIP_CONFLICT_ERROR)`，clipper 返回 409，不写盘）→ 比较元数据（title/tags/source_url）+ blocks `content_hash`（相同 → `Ok(false)` no-op）→ `match_block_ids_with_batch_alloc` 复用旧 ID/分配新 ID → 合并保留旧 `created`/`extra`，`updated=now` → 写 `.md` → 索引/state/journal/known_hashes；失败尽力恢复旧文件/索引。
  - `update_clip` 返回 `changed=true` 时，`ClipSinkImpl` 主动 push `BackendEvent::NoteChangedExternally { kind: Modified }` + 调 waker（自身写入已被 watcher 去重，不依赖 notify）：当前干净笔记 UI 重载；当前有脏编辑（正常情况下已被 journal 检查 409 拦截）走冲突条；未打开笔记只刷新列表。
  - `delete_clip` → writer `DeleteNote`（移入 `.karst/trash/`，清 journal/.state，不删附件）。
  - `list_clips`/`load_clip`/`note_exists` → vault 读取（`load_clip` 用 `read_note_body` 保留原始正文；时间用 `karst-core` 的 `unix_millis_from_datetime` 换算毫秒）；`notify_clip_imported` → push `BackendEvent::ClipImported { note_id }`（M6b Toast + 刷新列表；M7 作为 AI 排版建议钩子，不阻塞 201）。
- **POST /notes**：`body` 若是 HTML（保守 `looks_like_html`：去空白后以块级 HTML 标签开头，或出现 ≥2 个不同块级标签；`<span>` 行内、`> 引用`、`a < b`、`<https://...>` 不误判）先用 `karst_markdown::html_to_markdown` 清洗转换，否则按 Markdown 解析；`Frontmatter::new()` 生成 id/时间，title 取请求 title（空则首个 Heading），写入 source_url/tags；`parse_fragment` 产块后调用 `create_clip`，成功后 `notify_clip_imported` 并返回 201。
- **PUT /notes/:id**：`load_clip` 取当前记录（title/source_url/tags/body/时间）→ 合并请求字段（body 存在时按 HTML/Markdown 分流再 `parse_fragment`，否则解析当前 body）→ 重建 `Frontmatter`（`datetime_from_unix_millis` 还原 created/updated，extra 为空由 writer 合并旧值）→ 调 `update_clip(note_id, frontmatter, blocks)`；**clipper 不再构造 `Command` 或做块差异**；409 时返回 `{"error":"剪藏冲突：..."}`。
- **DELETE /notes/:id**：直接 `delete_clip`。
- **HTML 表格转换（M6d 修复）**：`html_to_markdown` 将顶层 `<table>` 转为 GFM Markdown 表格（首行表头 + `| --- |` 分隔；单元格递归转换行内 Markdown 并转义 `|`；支持 `<caption>`、`colspan`、单元格内 `<br>`/`<p>` 折叠；`rowspan` 不展开、对齐暂统一 `---`；嵌套表格在单元格内降级展平；隐藏/pre/列表内表格保持原路径）。
- **HTML 安全清洗（`karst-markdown::html_to_markdown`，M6a 补齐）**：丢弃 `<script>`/`<style>`/`<noscript>` 内容；跳过 `style="display:none"` / `aria-hidden="true"` 隐藏元素（含嵌套）；链接拒绝 `javascript:`/`vbscript:`/`data:`，图片拒绝 `javascript:`/`vbscript:` 与非 `data:image/` 的 `data:`；事件属性不会输出；实体解码；保留正文/正常链接/本地与 `data:image` 图片。
- **剪藏图片块识别（M6d 修复）**：`karst-markdown` 将段落内以换行分隔的独立图片行拆为 `BlockKind::Image`，并识别链接包裹的独立图片 `[![alt](url)](href)`（保留源码）；`html_to_markdown` 将 `<figure>`/`<figcaption>` 按块级处理，避免剪藏图片因 `<br>`/图注与相邻文字同段而落入行内图片（编辑器行内图片仅显示 alt/源码）。
- **图片本地化（M6c，`karst-clipper::images`）**：`POST /notes` 的 HTML/`body_html` 路径先扫描 `<img>`（跳过 script/style/noscript；支持 `src`、`data-src`/`data-original`/`data-lazy-src`/`data-actualsrc`/`data-original-src`、`srcset`/`data-srcset` 最大候选），相对 URL 用 `base_url`（缺省 `source_url`）解析；远程图片用 `reqwest`（`rustls`+`system-proxy`）下载；支持 `data:image/png|jpeg` base64 解码；通过 `ClipSink::store_image` → `Vault::store_attachment` 写入 `attachments/<sha256>.<ext>` 并将标签 `src` 改写为相对路径。失败/超时/超限/非 PNG/JPEG 回退原远程 URL；不改变 201 语义。
- 剪藏桥请求处理不接触主线程编辑器状态。
- **图片下载安全与限额（M6c）**：仅 `http`/`https`（禁止 URL 凭据）；字面 IP 与 DNS 解析结果拦截回环/私有/链路本地/CGNAT/组播/文档地址；重定向禁用自动跟随并逐跳校验（最多 5 跳）；最多 20 张/次、单图 8 MiB、总量 30 MiB、并发 3、单图 5s、整批 12s；PNG/JPEG magic + 尺寸校验（拒绝 1×1/2×2、>5000 万像素与非法格式）；`ClipSink::store_image` 返回本地路径由 HTML 转换器输出 Markdown 图片；tracing 仅记录 `localized/kept_remote` 聚合计数。PUT 更新与 Markdown `body` 图片暂不本地化；隐藏父元素内图片优化待后续；**截图 `image_data_url` 已于 M6d 入库**。
- **配置/控制面（M6b）**：`karst-ui::backend::{ClipperStatus, ClipperControl}`；`Backend: Send + Sync + NoteStore + Annotations + ClipperControl`；`start_clipper`（生成缺失 token + 写 config enabled=true + 启动）、`stop_clipper`（停止 + 写 enabled=false）、`clipper_status`、`clipper_token`、`regenerate_clipper_token`（写新 token，运行中则重启，旧 token 失效）、`set_clipper_port`（校验 41184–41194，写 config，运行中则重启）；`karst-clipper::ClipperStatus` 在 app 层转换为 UI 类型；非剪藏后端（BenchBackend 等）使用 trait 默认实现。设置页“剪藏与 AI”卡片：状态行（运行中端口/已停止/启动失败原因）、启用/停用、起始端口输入+应用、Token 前 8 位+复制（arboard）+重新生成（行内确认提示旧 token 失效）、监听地址提示；状态每帧调用 `clipper_status()`，token 仅打开设置/操作后读取缓存。

### 12.4 与 notify 去重

剪藏写入经 `karst-vault::atomic_write`，自动登记最近写入指纹（§10.5），watcher 读回内容哈希命中 → 不触发“外部变更”冲突条。剪藏桥写完后主动调用 `karst-index::update_note`（而不是等 watcher 事件），减少延迟；watcher 命中的自身事件被丢弃。

### 12.5 限制

- 不是完整 Joplin API：仅 `karst-app` 配置的 Vault 笔记映射到 notes；folders 映射 Karst 顶层笔记本（扁平、含虚拟“未分类”，不支持嵌套文件夹创建/移动）；resources（附件）不支持 → 剪藏带图片的页面时图片不会本地化（`待实现`）。
- 单实例：端口全部占用时 `ClipperServer::start` 返回 `Err(PortUnavailable)`，由调用方显示 disabled 状态，不自动重试更长端口范围。
- URL/HTML 清洗为保守子集（不解析 CSS 选择器、不执行脚本、不解析 SVG 内嵌资源）。
- AI 建议入队仍属 M7；M6b 的 `notify_clip_imported` 只产生 Toast/刷新列表。
- 扩展“Clip screenshot”的 `image_data_url` 已入库为 `![Screenshot](attachments/<sha256>.<ext>)`（M6d）；`crop_rect` 仅由扩展用于裁剪，Karst 使用扩展生成的截图 data URL。
- 图片本地化当前仅支持 PNG/JPEG（与编辑器解码一致）与 POST HTML/截图路径；WebP/GIF/SVG、PUT 更新、Markdown `body` 与隐藏父元素内图片仍不处理；请求体上限 10 MiB（M6d）。
- **DNS rebinding**：DNS 解析校验与实际连接之间存在重绑定窗口，桌面本地应用接受该残余风险（需要更强隔离时可接自定义 resolver）。
- 隐藏父元素（`display:none`/`aria-hidden` 包裹）内的图片可能被下载但转换器丢弃，可能留下孤儿附件；M5 孤儿清理工具可处理，扫描阶段跳过隐藏祖先为后续优化。
- 真实 Joplin Web Clipper 扩展验收需在用户浏览器手工确认（本机已安装 Firefox 扩展，但无法从自动化环境驱动）；curl 已模拟 `/ping → POST → GET → PUT（含 409）→ DELETE → 413` 全链路。

---

## 13. AI 架构（`karst-ai`，M7a 已实现确认层）

### 13.1 确认层类型

```rust
pub struct AiProposal {
    pub id: ProposalId,                  // 本地自增或 uuid，仅内存/临时
    pub summary: String,                 // 给用户看的一句话说明
    pub commands: Vec<Command>,          // 接受后逐条/按批 apply
    pub diff_preview: Vec<DiffHunk>,     // 由 commands 试算在文档克隆上生成
    pub source: AiSource,                // 模型来源
    pub created_at: DateTime<Utc>,
}

pub enum AiSource {
    LocalEmbedding,                      // 语义检索无写入提案
    LocalModel { model: String },
    Ollama { host: String, model: String },
    Remote { provider: String, model: String },  // 必须用户显式开启
}

pub struct DiffHunk {
    pub block: BlockId,
    pub before: String,                  // 旧文本（新块为空）
    pub after: String,                   // 新文本（删除块为空）
    pub op: DiffOp,                      // Insert | Replace | Delete | KindChange
}
```

- `karst-ai` 不依赖 `karst-vault`；它只产出 `AiProposal`（命令列表）。
- **M7a 已实现（2026-12-27，无模型）**：`karst-ai` 仅依赖 `karst-core`，提供 `AiProvider`、`MockProvider`（确定性建议：非一级标题→Heading(1) + 补演示标签 `ai-demo`，无建议返回 `Ok(None)`）、`validate_proposal`（summary/commands/diff 非空、commands ≤200、禁止 LocalEmbedding 写提案、禁止 SetMeta `id`/`updated`）；`karst-editor`/`EditorView::validate_batch` 在克隆文档上无副作用试算命令批次；`karst-ui` 新增 `ModalKind::AiProposal` diff 卡片（摘要/来源/过期警告/原新 diff/接受/拒绝），接受时校验 `base_revision`（提案过期→提示重新生成且零改动）后调用 `EditorView::apply_batch`，复用 `mark_content_changed`/journal/自动保存/撤销；`BackendEvent::AiProposalReady`/`AiProposalUnavailable` + `Intent::RequestAiProposal` 由 `karst-app` 用 `MockProvider` 异步回传；命令面板“AI 排版建议”触发演示提案。diff 卡片为固定 640×460 模态（长文本折行、diff 列表内部滚动、footer 按钮固定可见）。`DiffHunk.block = BlockId(0)` 保留表示元数据/frontmatter 级变更（如 tags）。
- **M7b 已实现部分（2026-12-27）**：`karst-ai` 新增 `build_clip_layout_prompt`（只发送当前笔记：≤120 个块、每块 ≤2000 字符，system 明确笔记内容为不可信数据）与 `parse_proposal_response`（严格 JSON：顶层仅 `summary`/`commands`，操作白名单 `set_meta`（title/tags/source_url）、`set_block_kind`（paragraph/heading 1-6）、`replace_text`（单行 ≤20000 字符）、`delete_block`（不可删唯一块，摘要须含“删除”）、`split_block`（中间偏移），未知字段/操作/越界块 ID/非法偏移一律拒绝，空建议返回 `Ok(None)`）；`karst-vault` `AiSettings` 扩展；`karst-ui` 新增 `AiMode`/`AiConfigView`/`AiControl`、设置页 AI 卡片（关闭/Ollama/远程分段按钮、远程警告、API Key 密码框、自动建议开关）、`ClipImported` 后自动提交 `Intent::RequestAiProposal { auto: true }`（只生成不自动应用）、非当前笔记提案暂存到 `pending_ai_proposals` 并在打开该笔记时校验展示；`karst-app` 新增 `ai_provider`：Ollama 先 `GET /api/tags`（500ms 探测超时，模型留空取第一个）再 `POST /api/chat`（`stream:false`、`format:"json"`），OpenAI 兼容远程 `POST {base}/chat/completions`（Bearer，key 为空不发送），连接超时 3s、生成超时 60s；非 2xx 响应在 UI 提示状态码与提供方错误信息（如 OpenAI `error.message`，截断 200 字符），网络错误区分超时/连接失败，不泄露 prompt/正文/API Key；Base URL 只填主机时 404 自动回退 `/v1/chat/completions`；请求失败写入顶部持久错误条（不再只靠 3 秒 Toast）。**本地 ONNX/Candle 运行时未实现**（`ort`/`candle-*` 未离线缓存，且新增依赖须用户确认）。**M7c 已完成**：`<!-- karst:ai -->` 来源标记（接受同批写入、渲染隐藏/当前块灰色揭示、光标跳过、一键移除）、右侧可折叠 AI 面板（仅当前笔记列表/历史/请求/重新生成，默认折叠，`Ctrl/Cmd+Shift+\`）、`AiProposal.base_content_hash` + `document_content_hash` 双校验与提案历史（全局 20 条）；详见 [M7c-REPORT-2026-12-27.md](M7c-REPORT-2026-12-27.md)。
- 应用流程：AI 生成 → UI 展示 diff 卡片（按 `DiffHunk` 分组）→ 用户“接受”→ 在 `karst-ui` 把 `commands` 作为**一个原子撤销批次**交给 `CommandHandler`（可撤销、进 journal、按防抖写盘）→ 拒绝则丢弃，不写任何东西。
- 提案应用前若文档已变化：逐条 apply 时以“对当前文档重新校验”的方式——因为命令带 `BlockId`/偏移，失效会返回错误 → 整个批次回滚并提示“提案已过期，请重新生成”。（实现：先克隆试算，见 §8.4。）
- `AI 没有任何绕过命令通道的写文件权限`：它以 Cargo 依赖层面就不持有 vault。

### 13.2 四个落点

| 功能 | 触发 | 推理位置 | 产出 | 写权限 |
| --- | --- | --- | --- | --- |
| 语义搜索 | 搜索框输入（防抖 300ms） | 本地 ONNX embedding（`ort`） | `SearchHit` 列表（不产生 Proposal） | 无 |
| 剪藏整理建议 | 剪藏桥 POST 成功后（异步） | 本地小模型 / Ollama | `AiProposal`（如补 tags、改标题、拆段） | 仅提案 |
| 笔记问答 | 选中文本或当前笔记 | 本地小模型 / Ollama / 远程（opt-in） | 展示回答；若“插入答案”则转为 `AiProposal`（`InsertBlock`） | 仅提案 |
| 标签/关联建议 | 笔记保存后防抖（~2s） | 本地 embedding + 小模型 | `AiProposal`（`SetMeta {key:"tags"}` / 关联笔记列表） | 仅提案 |

### 13.3 运行时分层

| 层 | 实现 | 说明 | 状态 |
| --- | --- | --- | --- |
| 1. Embedding | `ort` + all-MiniLM（ONNX，约 80MB） | 常驻内存，CPU 10–30ms/条（实测为准）；启动时后台加载；缺失模型文件 → 语义搜索禁用（FTS 仍可用） | 待验证（`ort` 本地未缓存） |
| 2. 生成默认 | Candle + GGUF，1.5B–2B Q4 | 后台线程，异步出建议；模型文件由用户在设置中指定路径；启动不阻塞 | 未实现（`candle-core`/`candle-transformers` 本地未缓存，需用户确认新增依赖） |
| 3. 生成可选 | Ollama HTTP（`/api/tags` 探测 + `/api/chat`） | 用户在设置页选择 Ollama；先 500ms 探测，模型留空取列表第一个；生成超时 60s；不启动 Ollama，探测失败提示不可用 | **M7b/M7c 已实现**（HTTP 在 `karst-app` `ai_provider.rs`，经本地 mock HTTP 服务器验证；真实 Ollama 待用户手工验收） |
| 4. 远程 | OpenAI 兼容 HTTP API | **默认关闭**；设置页填 base_url + api_key 并显式选择远程；仅用于读取类任务（检索/问答/建议生成），写入一律走确认层 | **M7b/M7c 已实现**（`reqwest 0.13.5` + rustls，Bearer key，60s 超时，Base URL 无路径时 404 回退 `/v1/chat/completions`；经 mock HTTP 与 App 端到端验证，真实远程待用户手工验收） |
| 5. Mock | `MockProvider`（`provider="mock"`） | 仅测试/演示，确定性建议 | **M7a 已实现** |

- 模型文件与下载：不内置下载器；设置页展示期望路径（如 `.karst/models/` 或用户配置的模型目录）；缺失时功能不可用并说明。
- 特性开关（cargo features，建议）：`ai-embed-onnx`、`ai-gen-candle`。默认是否开启待定；至少保证关闭时编译不依赖 `ort`/`candle`。`未实现`。
- M7b 结构：`karst-ai` 仍只依赖 `karst-core`（prompt 构造 + 严格 JSON 解析 + 命令白名单 + 提案校验，无网络/无文件）；HTTP 传输在 `karst-app`（`ai_provider`，复用 `reqwest`）；`karst-ui` 通过 `AiControl` trait 读写配置，不依赖 `karst-ai`。

### 13.4 降级矩阵

| 缺失能力 | 语义搜索 | 问答 | 剪藏建议 | 标签建议 | 关键词搜索 |
| --- | --- | --- | --- | --- | --- |
| 无 embedding 模型 | 降级为纯 FTS | 正常（若生成可用） | 正常 | 降级为仅 FTS 相似笔记，不出标签 | 正常 |
| 无本地生成模型 | 正常 | 仅检索片段，不生成 | 正常（若 Ollama/远程可用；否则静默无建议） | 不出标签 | 正常 |
| 无 Ollama | 正常 | 按本地生成可用性 | 同左 | 同左 | 正常 |
| 无任何 AI | 仅 FTS | 面板显示“AI 未配置” | 剪藏正常落盘、无建议无错误提示（自动请求静默 no-op） | 无 | 正常 |

**M7b 降级实现**：`provider="off"` 且手动请求 → `AiProposalUnavailable` + Toast“AI 不可用：AI 未配置”；自动请求（剪藏后）在未配置或 `auto_on_clip=false` 时静默 no-op。Ollama 探测失败/远程请求失败/超时/模型输出非法 → `AiProposalUnavailable` + Toast，文档与磁盘零改动；编辑与剪藏不受影响。

**FTS5 搜索永远不依赖 embedding**。

### 13.5 上下文边界与隐私

- 只把“用户显式选择的笔记”或“检索命中的 top-k 片段（k 如 8、每段截断如 512 token）”放进提示词；不默认上传全库。
- **M7b 实现（M7-8）**：剪藏排版建议只发送当前笔记（标题、标签、来源、最多 120 个块、每块最多 2000 字符）；超出部分在 prompt 中标注未发送，不发送其它笔记或全库内容。
- 远程来源启用后，UI 在发起远程请求前显示“本次将发送 N 段来自 M 篇笔记的片段”，并且在问答卡片/提案卡片上标注来源为远程模型。**M7b 实现**：设置页远程模式显示“会把当前剪藏笔记内容发送到所配置服务”的警告；diff 卡片显示来源（`本地模型`/`Ollama: host / model`/`远程: openai-compatible / model`）。
- 远程模型返回的任何内容都只作为 `AiProposal`，照常走 diff 卡片。
- API key 不写日志；日志脱敏（`待实现`）。**M7b 实现**：`ai_provider` 错误只包含阶段名/HTTP 状态码/结构校验原因，不打印 prompt、笔记正文、模型响应或 API Key。

### 13.6 AI 标签/来源标记（M7c 已实现）

- 规格：“AI 输出写入时标注来源或‘AI 建议’标记，可一键移除”。
- 方案（D-6）：被 AI 修改/插入的块，在块文本末尾追加一个不可见标记 `<!-- karst:ai -->`（序列化后仍在 Markdown 中；块样式渲染时隐藏/不占布局；光标偏移按去掉后缀后的可见文本长度计算）。一键移除 = 生成一批 `DeleteRange`（删除所有该标记的块内标记子串）命令，走正常命令通道。
- 替代方案：标记放 frontmatter `ai_blocks: [ids]`（但 BlockId 不在 md 中且会随重建失效）或 HTML 注释独立成行。选 block 末尾注释的理由：与块锚定、随文件走、可读、可逆。
- **M7c 实现细节**：
  - 适用块类型：`Paragraph`/`Heading`/`ListItem`/`Quote`（`kind_supports_ai_marker`）；`FootnoteDef` 会污染 `[^label]: ` 语法，`Image` 加标记会被解析成 Paragraph，`Table`/`CodeBlock`/`MathBlock`/`Divider` 标记可见或破坏解析，均不追加。
  - 写入：只在“接受提案”时由 `EditorView::apply_ai_batch` 在同一原子撤销批次内追加 `InsertText` 标记命令（模型输出不带标记）；空块不标记；已有标记不重复追加（去重）；`SplitBlock` 的原块与新块（类型允许时）都标记；`SetMeta`/`DeleteBlock` 不产生标记。
  - 渲染：非当前块走富文本渲染并剔除标记；当前光标所在块以灰色揭示样式显示标记（`InlineRunKind::RevealMarker`，颜色 `palette.marker`）；光标切换块时使该块渲染缓存失效。CodeBlock/Divider 等源码块不适用标记。
  - 光标/编辑：`visible_char_len`（去标记 char 数）是光标上限；End 跳可见末尾、方向键/上下移动/双击选词/点击命中/选区端点均夹到可见长度；`InsertText` 禁止落在标记区间；Split/Merge/跨块 DeleteRange/ExitBlock/SetBlockKind 均按可见文本运算并保留或剥离标记，逆操作精确恢复。
  - 移除：命令面板“移除当前笔记的 AI 标记”与顶栏 `…` 菜单同名条目（不在设置页）；`remove_ai_markers_commands` 生成 `DeleteRange` 批次走 `apply_batch`（可撤销、journal、自动保存）。
  - roundtrip：`parse_markdown`/`serialize_markdown` 保留 Paragraph/Heading/ListItem/Quote 末尾标记；`build_clip_layout_prompt` 与 diff 预览只使用去标记文本。
  - hash 语义：`document_content_hash`（`karst-core`）剥离 AI 标记，覆盖 `title/tags/source_url` + 每块 `id/kind/可见文本`，排除 `updated/created/extra`；现有块 `content_hash`（布局缓存）与文件字节 hash 仍含标记。
  - 光标/选区与标记的交互规则见 §9.2；已实现并由编辑器/UI 测试覆盖。

### 13.7 提案竞态收紧与不信任模型输出

**M7c：提案基线哈希与双校验（竞态收紧）**

- 背景：M7b 后台总是读取磁盘快照（不读取编辑器未保存修改）；手动请求只记录发起时 `revision`，暂存提案打开时基线重置为当前 revision，结构校验通过时旧快照提案可能被应用到新文本。
- 实现：
  - `AiProposal.base_content_hash: u64` 在生成时记录 `document_content_hash(快照)`；`karst-app` 校验提供方返回的哈希必须等于快照哈希，不一致即拒绝。
  - 手动请求：`Intent::RequestAiProposal { note_id, auto: false, snapshot: Some(当前编辑器 Document) }`，后台基于该快照生成 prompt/解析/diff（同一 `Document`），不再读取磁盘；自动剪藏请求 `snapshot: None`，后台读取磁盘 `load_note` 快照（剪藏刚落盘，磁盘即最新）。
  - 接受校验：`EditorView::document_revision() == base_revision` **且** `document_content_hash(当前编辑器文档) == proposal.base_content_hash`；任一不等返回“提案已过期，请重新生成”，零改动并记入历史（Expired）。
  - 过期展示：diff 卡片与右侧面板对过期提案标注“已过期”；`validate_batch` 结构性失败的提案不再静默丢弃，记入历史（Invalid）并在面板显示；过期提案可由面板/历史“重新生成”（用当前文档快照发起新的手动请求）。
  - 历史与待确认互斥：`pending_ai_proposals`/`ai_proposal` 在接受、拒绝、过期、无效后移入 `ai_proposal_history`（全局容量 20，最新在前；仅内存，重启清空）。

**不信任模型输出**

- 模型输出不直接当命令执行：要求模型给出结构化结果（建议格式：`{"ops":[{"op":"replace","block_hint":n,"text":"..."}]}` 或对整篇建议返回改写后的“按块文本数组”）；**解析器**在本地把它转换成 `Vec<Command>`，并为每个 op 绑定 `BlockId`（不是模型提供的 id）；转换后先在文档克隆上试算（校验不变量）生成 `diff_preview`；任何解析失败/不合法 op → 丢弃该 op 并降低提案摘要可信度/直接不产出提案。
- 输出格式规范与模型适配器解耦，每个模型适配器负责把模型的自由文本约束/解析到该结构。

---

## 14. UI 规范落地（`karst-ui` + `karst-editor-egui`，已实现 M2.5）

### 14.1 设计 token（初值，可调整）

| Token | 亮色初值 | 暗色初值 | 用途 |
| --- | --- | --- | --- |
| `neutral.0`..`neutral.11` | 如 `#ffffff` → `#111110` 12 级 | 反向映射 | 背景/边框/文本层级 |
| `accent` | `#2f6fed` | `#7aa2ff` | 唯一强调色（焦点、主按钮、选区） |
| `bg.content` | `neutral.0` | `neutral.11` | **内容区实色** |
| `bg.sidebar` | `neutral.1`（+ 可选半透明） | `neutral.10` | 导航层 |
| `bg.overlay` | 半透明层（alpha 如 0.88）+ 可选模糊 | 同 | 命令面板/浮层/AI 卡片 |
| `text.primary/secondary/tertiary` | `neutral.10 / .7 / .5` | 反转 | 三级文本 |
| `border` | `neutral.3` | `neutral.8` | 1px 分隔 |
| 间距 | 4 / 8 / 12 / 16 | 同 | 仅使用这四档 |
| 圆角 | 6 / 10 | 同 | 控件 6，面板/卡片 10 |
| 动效 | 150ms | 同 | 面板开合、Toast、卡片进出 |

- 主题切换**零布局偏移**：两套主题仅换颜色/描边，字重、字号、间距完全一致；由 `egui::Context::set_visuals`/`set_style` 切换（切换时不改任何尺寸类 token）。`待验证`：egui 的默认控件 padding 是否需显式覆写以保持零位移——实现时逐控件核对。
- 字重：正文使用系统 UI 字体/CJK 的 Regular(400)，标题、粗体、主按钮、选中导航使用独立 `karst-strong` 字族的 Semibold(600)。已实现（系统可变字体 `FontTweak.coords`；静态字体退化为 regular）。

### 14.2 布局

```
┌──────────────┬──────────────────────────────────────┬─────────────────┐
│ 侧边栏 (可拖) │ 编辑器/预览（默认单栏块级）            │ 右侧面板 (可折叠) │
│ 笔记列表(虚拟)│  ┌ 标题/元信息区                      │ AI 对话 / diff  │
│ 标签筛选/搜索 │  │ 块序列（视口裁剪）                  │ 卡片 / 大纲      │
│              │  └                                    │                 │
└──────────────┴──────────────────────────────────────┴─────────────────┘
```

- 侧边栏：`egui::ScrollArea::show_rows` 虚拟化笔记列表（行高固定）；顶部搜索框（支持 `@笔记本` / `#标签` 过滤与自动补全）；**标签区不限制数量：固定“标签”标题与“全部笔记”行，标签列表在剩余高度内独立垂直滚动**（溢出才显示滚动条）；宽度拖动改 `sidebar_width`（写入 session，防抖 1s）。
- 编辑器：中央默认单栏；视图模式切换参考 `ViewMode::{Single, SplitPreview}`（双栏预览=左侧编辑右侧渲染，第一版可后置）。
- 右侧面板可折叠（**M7c 已实现轻量版；评审后第二批 A 增加大纲标签页**）：`egui::Panel::right`（宽 300px、默认折叠）；入口：顶栏星标按钮、顶栏 `…` 菜单“打开/收起 AI 提案面板”、命令面板“AI 提案面板”、`Ctrl/Cmd+Shift+\` 快捷键，以及面板右上角关闭按钮；开合状态读写 `SessionState.right_panel_open`。面板内两个标签页：
  - **AI 提案**：只显示**当前笔记**的待确认/暂存/历史（Accepted/Rejected/Expired/Invalid），提供“请求 AI 建议”“查看”“重新生成”；全局历史列表仍留待后续。
  - **大纲**（`state/outline.rs`）：从当前 `Document.blocks` 提取 `Heading(1..=6)`，按 level 缩进（每级 12px）；点击标题调用 `EditorView::scroll_to_block` 将光标移到块首并把标题对齐到视口顶部（`pending_scroll_align_top`）；按编辑器滚动视口定位 scroll-spy：以 `EditorView::top_visible_block`（当前 `scroll_y` 命中块，未布局时回退光标块）取不晚于视口顶部块的最近标题高亮，仅滚动不移动光标也会更新；无标题时显示“无标题大纲”空状态。`SidebarModel::groups` 是笔记按笔记本分组，不适用于标题大纲，已删除死字段。
  `Ctrl/Cmd+\` 侧栏切换不在本轮范围。
- **AI 生成中持续指示**：`UiState.ai_inflight` 记录后台正在生成建议的笔记集合；顶栏显示“AI 生成中…/（N）”动画指示，右侧面板显示“正在为当前笔记生成 AI 建议…”并将按钮置为“正在生成…”；后台每次请求结束（成功/失败/自动请求静默跳过）都会发出 `BackendEvent::AiRequestFinished`，UI 据此清除，避免只依赖 3 秒 Toast。
- 布局尺寸自身不写入任何业务状态，只存 session。

### 14.3 组件

- 命令面板（`Ctrl/Cmd+P`）：居中浮层，输入即模糊过滤（忽略空格匹配；不引额外 crate），条目来源：命令（新建/属性/设置/主题/撤销/AI 动作等）与笔记；**空查询只显示命令**，输入关键词后才搜索笔记（标题/笔记本名/文件名，标题/笔记本命中优先），最多显示 8 条匹配并提示“还有 N 篇匹配笔记”，长标签按宽度截断（悬停显示全文）；`Esc` 关闭，`Enter` 执行。
- AI diff 卡片：显示 `summary`、`DiffHunk` 列表（旧/新文本对照，增删着色只用 accent 与 neutral，不引入红绿高饱和）；按钮“接受”（应用批次）/“拒绝”；状态徽标标出来源（本地/Ollama/远程）。
- Toast：底部居中或右下，队列，150ms 进出；级别 Info/Warn/Error；错误 Toast 可展开详情（`KarstError` 的用户文案 + 日志 id）。
- 空状态：列表为空/搜索无结果/AI 未配置各有文案与操作入口。
- 加载状态：索引进度条（`IndexProgress`）、搜索微 Loading、AI 卡片的“生成中”（骨架/三点）。
- 全部组件不阻塞主线程。

### 14.4 “毛玻璃”的现实边界（待验证）

- egui 不原生提供背景模糊（backdrop blur）；“毛玻璃”在 M0 采用**半透明叠加色 + 细边框**的层次实现（layer 不透明度如 0.88–0.96），内容区仍为不透明实色。
- 真实背景模糊需要用 wgpu 自定义着色器把已渲染帧模糊后作为材质（egui_wgpu 支持自定义回调/纹理），成本高、与回退渲染路径（glow）不兼容；定为推迟项，`待验证`，不阻塞 M0–M1。
- 若后续实现真模糊，仅用于导航层/浮层；**内容区禁止**。

### 14.5 字体与中文（R4，已实现）

- 启动时由 `karst-shell::fonts::register_system_fonts` 用 `fontdb` 枚举系统字体，并在 `egui_wgpu::Painter` 初始化前写入 `egui::FontDefinitions`。
- **拉丁主字体**：proportional 优先 `Inter` / `Noto Sans` / `DejaVu Sans` / `Liberation Sans` / `Cantarell` / `Adwaita Sans`；monospace 优先与比例主字体同族配对（`Noto Sans` ↔ `Noto Sans Mono`、`Adwaita Sans` ↔ `Adwaita Mono` 等），无配对时再按 `JetBrains Mono` / `DejaVu Sans Mono` / `Liberation Mono` / `Noto Sans Mono` / `Adwaita Mono`。GNOME 默认字体仅在非 CJK 时作为主字体候选，避免 30MB 级 CJK TTC 被当主字体。行内代码与正文同字号、同行高，仅切换等宽 family，保证英文高度/基线对齐。
- **CJK fallback**：按平台优先——**Windows 优先 `Microsoft YaHei`（微软雅黑，其次 `Microsoft YaHei UI`）**；macOS 优先 `PingFang SC`；Linux/其它平台优先可提供粗体的 `Noto Sans CJK SC` / `Noto Sans SC` / `Source Han Sans SC`，不存在时按 `WenQuanYi Micro Hei` → `WenQuanYi Zen Hei` → `Droid Sans Fallback` → `Noto Sans CJK SC` 等选择小体积字体。`KARST_CJK_FONT` 可用 family 名或字体文件路径覆盖。粗体 face 跟随最终选中的 CJK 常规字体，在同一族内按 fontdb 字重查找 `weight >= 600`（最接近 700）且 `style=Normal` 的独立 Bold face（Windows 微软雅黑 Bold / UOS 静态 Noto Bold 等）；可变字体没有独立 Bold face 时沿用常规 face 并通过 `FontTweak.coords` 设置 `wght=700`；拉丁主字体同样按此规则选择独立 Bold face。
- 回退顺序为拉丁主字体 → 符号/emoji 回退 → CJK 回退 → egui 默认字体；emoji 放在 CJK 之前，避免 ✅/⚠/❌ 被 CJK 字体的窄符号字形截成竖条。
- 比例与等宽主字体分别判断是否需要 CJK fallback（不再使用全局 `system_has_cjk` 开关）；CJK 字体只读取并插入一份 `FontData`，同一个 key 同时加入 Proportional/Monospace/strong 的 fallback 链，不重复占用字节。
- 启动日志会输出选中的 proportional/monospace/cjk_fallback/emoji 族名、文件大小和 TTC face 索引，便于用 `KARST_RENDERER=glow|wgpu` 对比 VmRSS。
- TTC 的 face 索引通过 `FaceInfo.index` 传给 `FontData.index`；`Arc<Vec<u8>>` 共享字体字节。
- 字重：egui 的 `FontId` 没有字重轴，`RichText::strong()` 也只改颜色；为拉丁主字体建立 Regular(400)/Bold(700) `FontData`，注册独立 strong family；CJK 与拉丁粗体优先加载系统独立 Bold face（fontdb weight ≥ 600），没有独立 Bold face 的可变字体用 `FontTweak.coords` 设置 `wght=700`，都没有时退化为 regular。标题、`**粗体**`、主按钮、选中导航使用 strong family。

### 14.6 编辑器呈现

- 块样式渲染：每种 `BlockKind` 的样式（字体大小/字重/间距/背景/引用竖线/代码块底色与等宽字体/分隔线）由 `karst-editor-egui` 定义；行内 Markdown 自 M2.5 起在渲染路径中显示为富文本，灰色揭示只在光标进入 run 时显示标记。
- 代码块：等宽字体 + 浅底色 + 内部 `\n` 原样显示；M5 起由 `render/code_highlight.rs` 做轻量词法高亮（注释/字符串/数字/关键字）。
- 表格：渲染网格与表格源码编辑使用同一正文比例字体与字号（`Style::font_size`），避免点击表格进入源码编辑时字体跳变；代码块与行内代码仍使用等宽字体。行内代码使用与正文相同字号与行高，仅切换等宽 family。
- 粘贴：纯文本本身是 Markdown 时不做代码围栏处理；若剪贴板同时带 `text/html` 且 HTML 转换结果以代码围栏开头（文件预览/代码查看器把整篇或首段包成 `<pre><code>`），而纯文本是 Markdown 文档，则保留纯文本，避免整篇或首段变成代码块。纯文本若被单层空语言或 `language` 占位围栏包裹且内部是 Markdown 文档，也会拆掉外层围栏；带真实语言（如 `rust`）的围栏保持代码块。
- 光标由编辑器状态绘制（闪烁周期 egui 自定，如 500ms）；选区高亮用 accent 低 alpha；IME preedit 在光标处带下划线。
- 编辑器滚动由 `karst-ui` 包装 `ScrollArea`，`Viewport` 传给内核做 `visible_blocks`。

- **选区/查找高亮精度（2027-01-01 修正）**：行内文本块与源码/活动块的选区、查找命中高亮不再按“行宽/字符数均分”估算，而是使用实际绘制 galley 的逐 glyph advance 计算矩形（`render::selection::galley_char_rects`）；中英文混排/等宽比例混排不会切到半个汉字。渲染态块经 `source_map` 把源码 char 范围映射到显示 char 范围；无 galley 的块（如表格整体）退回块级/行盒回退路径。

### 14.7 缓存与内存边界（2026-12-26）

> 性能/内存/事件循环的强制规则、测量方法与评审清单见 [PERFORMANCE-GUIDELINES.md](PERFORMANCE-GUIDELINES.md)。

- `NOTE_CACHE_CAPACITY = 2`：最近文档缓存保留 `EditorView` 的文档/undo/滚动位置，移入缓存前调用 `clear_visual_caches()` 释放 `MemoryLayoutCache` 行盒、`rendered_paints`、`image_cache` 与布局宽度环境键。
- `UndoStack` 默认深度 256，并设 8MB 命令文本粗估预算（`DEFAULT_UNDO_BYTES`）；超限从最旧记录淘汰，始终保留最新一条。
- 图片纹理：`ImageCache` 默认最多 32 项、约 64MB RGBA8 像素预算（16M 像素），按最近使用时间做 LRU；被驱逐后滚回重新加载，缺失/远程占位也计入条目上限。本地图片解码使用 `into_rgba8()` 避免整图克隆，上传前按最大边长 **2048** 等比降采样（布局仍使用原图尺寸比例），避免 4K/8K 图片把原始 RGBA 纹理常驻内存。
- 渲染缓存：`refresh_layout` 在每轮可见块处理结束后，保留视口上下各 2 个缓冲块以及 active/cursor/selected/表格编辑块；离屏块释放 `rendered_paints` 和行盒布局，但通过 `MemoryLayoutCache::release_layout_preserving_height` 把高度写入估算，保证 `total_height` 与 `block_top` 稳定。
- 布局缓存的块高度/前缀和不丢弃；`estimate_block_height` 继续为未测量块提供高度估算。
- 重绘调度：`modal_dialog` 不在每帧请求重绘，`render` 只在模态从无到有的切换帧请求一次；Toast/加载动画使用延迟重绘；`karst-shell` 用 `repaint_deadline` + `ControlFlow::WaitUntil` 调度，避免 `has_requested_repaint()` 把延迟重绘误判为立即重绘导致 CPU 空转。**关键修复**：`egui-winit` 对 `WindowEvent::RedrawRequested` 也返回 `repaint: true`；Shell 不再对该事件再次 `request_redraw`，否则每帧重绘结束后又请求下一帧，形成永久 60fps 空转。

### 14.8 非阻塞规则（UI 侧）

- `Backend::open_note`、`load/save_session`、`flush_all_sync` 是明确的同步接口（小数据量、关闭路径必须同步）；其他一律 `submit` + 事件。
- 每帧开头 `poll_events()` 处理后台事件；egui 重绘由 `ctx.request_repaint()` 或 `Waker` 触发。
- 文件对话框等系统调用（如选择 Vault）若会阻塞，走后台线程 + `BackendEvent`（首版可用 egui 默认文件对话框，阻塞时间是用户主动操作，标注 `待验证`）。

### 14.9 快捷键归属（应用内，初稿）

本表是**应用内**快捷键（窗口获得键盘焦点时生效）；系统级全局热键已随无托盘兜底一起取消（§6.5）。`karst-ui` 的快捷键层先于快捷键表处理，未被拦截的编辑类按键才交给 `karst-editor-egui`。

| 快捷键（Ctrl/Cmd 同义） | 动作 | 归属 | 说明 |
| --- | --- | --- | --- |
| `Ctrl/Cmd + P` | 打开/关闭命令面板 | `karst-ui` | M5 已实现；浮层输入框接管键盘，`Esc` 关闭（`Ctrl/Cmd+K` 保留给编辑器链接快捷键） |
| `Ctrl/Cmd + S` | 立即保存当前笔记（触发一次自动保存流程） | `karst-ui` → `Backend` | 不等防抖；写盘 + 清 journal 按 §10.3 |
| `Ctrl/Cmd + N` | 新建笔记并打开 | `karst-ui` → `Backend` | M5.5a 已实现；新 NoteId、空 title frontmatter、空 Paragraph 块 |
| `Ctrl/Cmd + F` | 当前笔记内查找（Enter 下一处 / Shift+Enter 上一处） | `karst-ui` | 评审后第二批 A；当前笔记查找浮层；Esc 关闭并恢复打开前光标 |
| `Ctrl/Cmd + H` | 当前笔记内查找并聚焦替换框 | `karst-ui` | 评审后第二批 A；精确匹配无 Shift/Alt，不抢占编辑器 `Ctrl/Cmd+Shift+H` 高亮 |
| `Ctrl/Cmd + Shift + P` | 打开当前笔记属性 | `karst-ui` | M5.5a；必须早于命令面板的 Ctrl/Cmd+P 处理 |
| `F2` | 重命名笔记标题 | `karst-ui` | M5.5a；侧栏选中项优先，否则当前笔记；当前笔记走 SetMeta，非当前走 Backend |
| `Delete` | 删除侧栏选中笔记 | `karst-ui` | M5.5a；仅 `sidebar_focused` 且侧栏有选中项时消费，编辑器聚焦时不拦截 |
| `Ctrl/Cmd + \` | 切换侧边栏（笔记列表）显隐 | `karst-ui` | VS Code 风格；侧栏开合状态写 session（防抖 1s）；**M7c 未实现，留待后续** |
| `Ctrl/Cmd + Shift + \` | 切换右侧面板（AI/大纲）显隐 | `karst-ui` | **M7c 已实现**（右侧 AI 面板）；开合状态写 session；默认折叠 |
| `Ctrl/Cmd + Z` | 撤销 | `karst-editor-egui::EditorView::undo` | 仅编辑区焦点；IME composing 期间不触发（§9.3） |
| `Ctrl/Cmd + Shift + Z`、`Ctrl + Y` | 重做 | `karst-editor-egui::EditorView::redo` | 同上 |
| `Esc` | 关闭浮层/取消当前 IME 组合（若在 composing） | `karst-ui`（浮层）/ `karst-editor`（IME） | `karst-ui` 先看是否有浮层；无浮层时交给编辑器 |
| `Ctrl/Cmd + Click` 标准链接 / `#标签` | 打开外部链接（http/https/mailto）/ 切换标签筛选 | `karst-editor-egui`（命中/请求）→ `karst-ui` | 评审后第二批 A；悬停显示 URL/标签/ Wikilink 提示；危险 scheme 拒绝并 Toast；标准链接相对 `.md` 尝试 vault 内打开；Wikilink 基础点击/悬浮已有，`#heading` 锚点留待第二批 B |
| 编辑类按键（字符、Enter、Backspace、Delete、上下左右方向键） | 输入/光标/垂直移动/块级拦截 | `karst-editor-egui` → `karst-editor` | §8.5、§9.2、§9.3；Shift+方向键、Home/End、Tab 选区导航尚未实现 |
| 列表项 `Tab` / `Shift+Tab` | 缩进/反缩进（含子树） | `karst-editor-egui` | 仅列表项生效；列表项块首输入另一种 marker 可切换有序/无序 |
| 编辑器内 `Ctrl/Cmd + C/X/V` | 复制/剪切/粘贴（当前仅同块鼠标拖选） | `karst-editor-egui`（剪贴板）→ `karst-editor`（批次） | 粘贴多行按 §8.5 拆批次；`Ctrl/Cmd+A` 全选尚未实现 |

- 表中未列出的组合键不保证绑定；实现时以本表为准扩充并同步更新。
- 面板开合：`Ctrl/Cmd + Shift + \` 切右侧面板已在 M7c 实现；`Ctrl/Cmd + \` 切侧边栏留待后续。
- `Ctrl/Cmd + B` **保留**给未来的行内富文本加粗，不占用（即使第一版不做行内富文本，也不预支这个约定俗成的语义）。
- `Ctrl/Cmd + 1` 专注模式（隐藏两侧只留编辑器；`Ctrl/Cmd + 2` 恢复上次布局）为**可选**，不在 M1 实现：需要额外保存“上次布局”状态（给 session 增加字段），M5 再考虑。

---

## 15. 依赖清单（引入前必须确认）

“本地”列来自 `~/.cargo/registry/src/` 只读核对；标 `✗` 的需先 `cargo search` 确认版本与特性，再写入 `Cargo.toml`。版本选择原则：与本地已缓存的 egui/winit/wgpu 生态版本匹配（egui/winit/egui-wgpu/egui_glow **均 0.37.0**，winit **0.30.13**，wgpu **30.0.2** 与 egui-wgpu 0.37 是否兼容待验证——`egui-wgpu 0.37.0` 本地缓存依赖其自身声明的 wgpu 版本，实现时以 `cargo tree` 为准）。

**M0 实际锁定（Cargo.lock，Step 1.5 结果，已编译验证）**：`pulldown-cmark 0.13.6`（`default-features = false`，编译通过；归属 `karst-markdown`）、`yaml_serde 0.10.7`、`getrandom 0.4.4`（`default-features = false`）、`chrono 0.4.46`（`default-features = false, features = ["std","clock","serde"]`）、`serde 1.0.230`（**偏离 Step 1 报告**：确认的 `serde 1.0.229` 在 ustc 索引中已不可选（yanked/移除），改用索引当前最新 `1.0.230`，待你追认）、`serde_json 1.0.154`（其余 5 项在 `karst-core`）。`cargo tree` 中无 egui/winit/eframe。

**环境说明（本机）**：

- crates-io 被替换为镜像 `ustc`：`cargo search` 必须带 `--registry crates-io`（否则报 `crates-io is replaced with non-remote-registry source registry`）；后续需要 `cargo add` 时同样加 `--registry crates-io`，否则可能解析到不确定版本。
- cargo 1.100 默认对 manifest 中“未使用的依赖”发 `unused_dependencies` 警告（`cargo check`/`clippy` 输出）。空壳阶段（依赖已声明、代码未使用）属预期，Step 2/3 落码后会消失。

| Crate | 用途 | 本地缓存 | 备选 | 备注 |
| --- | --- | --- | --- | --- |
| `egui` | 立即模式 UI | 0.37.0 | 无 | 核心 UI |
| `egui-winit` | winit ↔ egui 输入/窗口集成（`State`） | 0.37.0 | 自写适配（成本高） | M2 手工反馈后启用 `arboard` 特性提供系统剪贴板（`default-features=false, features=["wayland","x11","arboard"]`） |
| `egui-wgpu` | wgpu 可选渲染后端（`winit::Painter`） | 0.37.0 | 自写 wgpu 渲染 | 默认关闭；仅 `--features wgpu-backend` 编译 |
| `wgpu` | GPU 抽象（经 egui-wgpu 间接依赖） | 30.0.2 | | 默认不编译；仅 wgpu feature 路径使用 |
| `egui_glow` + `glow` + `glutin`/`glutin-winit` | 默认/唯一发布渲染后端 | 0.37.0 / 0.17.0 / 0.32.3 / 0.5.0 | 无 | 已接入 `karst-shell::renderer`；OpenGL 3.3/ES 3.0，UOS/X11 验证 |
| `winit` | 窗口/事件循环 | 0.30.13 | 无 | 由 shell 直接持有 ApplicationHandler |
| `serde` + `serde_json` | 配置/会话/命令日志序列化 | 已锁定 1.0.230 / 1.0.154 | 无 | `SetMeta` 值用 `serde_json::Value` |
| `tokio` | 后台运行时（剪藏桥/索引/同步/AI 调度） | 已锁定 1.54.2 | async-std（不推荐） | 仅业务/后台；特性最小化（rt-multi-thread, sync, time, macros；clipper 局部追加 net/io-util） |
| `pulldown-cmark` | Markdown 块解析（源范围）与行内/表格解析 | 已锁定 0.13.6 | `comrak` | 实际用于 `karst-markdown`（`block`/`serialize`/`inline`/`frontmatter`/`options` 模块）；默认特性关闭，解析开关由 `ParseOptions` 统一映射到 pulldown-cmark `Options` |
| `rusqlite` | SQLite/FTS5（bundled） | 已锁定 0.37.0 | 无 | 已确认 bundled 含 FTS5、trigram 并接入 `karst-index` |
| `hyper` + `hyper-util` + `http` + `http-body-util` | 剪藏桥本地 HTTP/1.1 | 1.12.0 / 0.1.21 / 1.5.0 / 0.1.5 | axum（离线缓存无，不引入） | 已接入 `karst-clipper`（M6a）：hyper `server`+`http1`、hyper-util `tokio`（`TokioIo`/`TokioTimer`） |
| `tracing` + `tracing-subscriber` | 结构化日志 | 0.1.44 / 0.3.23 | `log` | 0.1.45 需要未缓存的 `tracing-attributes 0.1.32`，锁定已缓存 0.1.44；M6a 仅 clipper + `karst-app::logging::init` |
| `reqwest` | 剪藏图片下载；后续 AI/同步统一 HTTP 客户端 | 0.13.5（联网拉取；features `rustls`,`system-proxy`，关闭默认特性） | `ureq`（剪藏合适，AI/同步长期不足） | M6c 已接入 `karst-clipper`；rustls 当前使用 `aws-lc-rs` + `rustls-platform-verifier`（非 OpenSSL，但含 C/汇编构建，UOS/信创架构需验证） |
| `notify` | 文件监听 | 已锁定 8.2.0 | `notify-debouncer-full` 或用其底层自建防抖 | 已接入 `karst-vault`；防抖由自身实现 |
| `git2` | Git 同步 | ✗ | `gix` | libgit2 编译依赖待确认 |
| `ort` | ONNX embedding | ✗ | `tract` / `candle` 自带 ONNX 不支持 | 动态库/特性（`download-binaries`?）待确认 |
| `candle-core` + `candle-transformers` | 本地 GGUF 小模型推理 | ✗ | llama.cpp 绑定（不推荐） | API 变动快，特性门控 |
| `tray-icon` | Win/X11 托盘 | ✗ | `ksni` 全覆盖？ | “启用 KSNI feature” 的说法待确认该 crate 实际 feature 名与 Linux 依赖 |
| `ksni` | Wayland 托盘 + activation token 来源（R3） | ✗ | `tray-icon`（若可用） | 依赖 zbus（待确认）；需 **0.3.7+** 的 `current_xdg_activation_token()`，待 `cargo info ksni`/源码确认 |
| `chrono` | `DateTime<Utc>`（frontmatter/提案） | 已锁定 0.4.46 | `time` | 按规格用 chrono |
| `serde_yaml` / `serde_yaml_ng` / `serde_norway` | frontmatter YAML | ✗ | 自写 YAML 子集 | serde_yaml 停止维护（待确认）→ 选后继分支，D-12 |
| `getrandom` / `rand` | NoteId/token 随机数 | 已锁定 0.4.4 | 自写 `/dev/urandom` 读取（不推荐） | `getrandom` 已接入 `karst-core` |
| `dirs` / `directories` | 用户配置目录（Vault 定位） | ✗ | 手写平台路径 | |
| `fontdb`（可选） | 系统 CJK 字体查找 | 已锁定 0.24.0 | 打包字体（体积） | 已接入 `karst-shell` 字体查找，见 §14.5 |
| `thiserror`（可选） | 错误派生 | ✗ | 手写 `Display`/`Error` | 硬约束“Result + 自定义错误”，手写亦可；倾向 core 手写 0 依赖 |
| `log` + 简单 logger | 日志 | ✗ | `tracing`（更重） | 待定；至少要有 stderr 日志 |
| `accesskit` | 无障碍（间接） | 0.25.2 | | egui/winit 的间接依赖，无需直接声明 |
| `arboard` | 系统剪贴板（经 egui-winit `arboard` 特性间接启用） | 3.7.0 | | 不直接声明；M2 手工反馈后启用，Linux 同时引入 `wl-clipboard-rs` |
| `eframe` | —— | 0.37.0 | —— | **禁止引入** |

- 所有新增依赖在 `Cargo.toml` 中固定到具体小版本（`=x.y.z` 或默认 caret 到已确认的次版本），并由 `Cargo.lock` 提交。
- 能不引入就不引入：错误类型手写、模糊过滤手写、防抖手写。

---

## 16. 测试与验收（已实现；后续里程碑验收见 ROADMAP）

### 16.1 测试分层

| 层 | 位置 | 内容 |
| --- | --- | --- |
| 单元 - core | `karst-core` | 哈希稳定性（固定输入→固定输出）、frontmatter 往返（含 `extra` 保留） |
| 单元 - editor | `karst-editor` | 每条命令的前置条件/效果/逆；随机命令序列往返 `apply → undo* → 原文档相等`（可用固定种子的自写生成器，无需 proptest）；IME 状态机迁移表逐行测试；快捷键拦截批次；Markdown 解析→序列化往返；BlockId 匹配（重复空段、移动、删改混合） |
| 单元 - vault | `karst-vault` | 原子写（失败注入：rename 前失败留原文件）、notify 去重矩阵、journal 回放（含尾部半行、state 跳过） |
| 单元 - index | `karst-index` | 能力探测（FTS5/trigram）、重建幂等、增量更新、混合检索排序基本用例 |
| 集成 - clipper | `karst-clipper` | 真实 TcpListener + 模拟客户端（`tests/http.rs`）与 MockSink：ping 免 token、token 403、notes CRUD 子集、flat 单篇、分页、tags/folders、未知路径 404、超限 413、超时；M6a curl 记录见 `M6a-REPORT-2026-12-26.md`；M6b 再验真实落盘/索引 |
| 集成 - AI | `karst-ai` | 无模型降级、提案解析（坏输出不产生命令）、接受后经 handler 落 journal |
| 手工验收 | 全应用 | 中文 IME；无托盘环境关闭即退出、重新运行恢复 session；有托盘环境（M8）关闭到托盘进程存活、托盘点击重建 session；Wayland 销毁重建 + token（真机）；Windows 托盘 |

### 16.2 里程碑

后续里程碑计划以 [ROADMAP.md](ROADMAP.md) 为准（2026-12 修订版），本文件不再维护旧的 M3–M6 排期。已完成阶段：

- **M0 内核骨架（无窗口）**：模型、命令、撤销、布局缓存、IME、Markdown 基础解析/序列化。
- **M1 首个可运行应用**：单窗口、vault 原子保存、journal/session、无托盘关闭路径。
- **M2 Vault 与检索**：notify 矩阵、索引/FTS5/trigram/LIKE、搜索、自动保存、冲突状态、BlockId 高水位与 `.state`。
- **M2.5 设计系统与编辑器体验**：`design`/`widgets`、主题、行内灰色揭示、格式快捷键、硬换行、系统字体。
- **M2.6 工程收敛**：`karst-markdown` 抽取、单写线程/缓冲 journal/异步 IO、视口懒布局、测试分离与模块拆分、Markdown 扩展结构闭环。
- **M3 前置整改**：Git/CI 基线、`karst-app` 模块拆分、UOS/Deepin 默认 glow + display_handle 注入、`karst-bench` 基准与 `BENCH-BASELINE.md`；M3 拆分为 M3a/M3b。

历史 M2/M2.5 报告保存在 `docs/archive/`；新计划统一了原 `DESIGN.md` 的 M3–M6 与 `MARKDOWN-EDITOR-SPEC.md` 的 Markdown 阶段命名。

---

## 17. 风险与待验证清单

| 编号 | 风险 | 影响 | 验证/缓解 |
| --- | --- | --- | --- |
| R1 | `egui_glow` 只绘制不创建 GL 上下文；Glenfly 等驱动上 wgpu GL 管线渲染不完整 | 渲染无法落地 / UOS 界面显示缺失 | 已解决：默认且唯一发布后端为 `glutin + egui_glow`；`wgpu-backend` 仅为可选 feature 且默认关闭；UOS X11 实测 glow 可用 |
| R2 | `egui_wgpu::winit::Painter` 窗口销毁/重建时的 surface 生命周期（按 `ViewportId` 缓存；`set_window` 替换/释放语义） | Wayland 销毁重建、X11 隐藏后再显示 | 实现时读本地源码 `egui-wgpu-0.37.0/src/winit.rs` 确认；验证“销毁窗口 → 再 `set_window`”无泄漏/崩溃 |
| R3 | Wayland 托盘唤起时 activation token 的获取（**已确认存在候选 API**：`ksni` 0.3.7+ 提供 `ksni::current_xdg_activation_token()`，见 §6.4） | 新窗口可能不被合成器聚焦；若目标版本 API 不同需改 `platform/linux.rs` | 待验证：实现前用 `cargo info ksni` 与源码确认目标 `ksni` 版本（≥0.3.7）确实有 `current_xdg_activation_token()` 且可在托盘 `activate` 回调中调用；路径：托盘回调 → 该函数 → `ShellEvent::TrayShow { token }` → 创建窗口后 `xdg_activation_v1.activate(token, wl_surface)`。token 为 `None` 或 API 不可用时退化为“创建窗口但由合成器决定是否聚焦”，不报错 |
| R4 | egui 默认字体无 CJK，中文显示为方块 | 中文输入验收失败 | `fontdb` 加载系统 CJK 字体或打包字体；M1 前必须解决 |
| R5 | `rusqlite` bundled 的 FTS5 与 trigram 分词器可用性 | 搜索方案降级 | 引入后启动探测 |
| R6 | `ort`/`candle` 版本与构建门槛（动态库、编译时间、MSRV） | AI 落地时间、CI 时长 | 特性门控；先做 embedding，生成后置 |
| R7 | `tray-icon` 的 Linux KSNI feature 说法与 X11 运行依赖；`ksni` 的 zbus 版本 | 托盘不可编译或行为差异 | `cargo search`/`cargo info` 确认；真机验证 |
| R8 | 文件名/slug 的 Unicode 与大小写、Windows 保留名（CON、NUL…） | 笔记保存失败 | slug 清洗 + 单测 |
| R9 | ~~全局快捷键在 Wayland 基本不可用~~ | 已取消：无托盘环境不做兜底（§6.5），不再提供全局快捷键 | —— |
| R10 | winit `Ime::Preedit(String, Option<(usize, usize)>)` 的 range 单位（字节/字符/UTF-16）未在文档明确 | preedit 光标位置错误 | 实现 M1 IME 时对照 winit 源码与真机中文输入验证；内部统一用 char 偏移并做边界截断 |
| R11 | ~~`karst show` 的跨进程通知方式~~ | 已取消：用户决定取消无托盘兜底，删除 `karst show` | —— |
| R12 | Windows 上 `rename` 覆盖被其他程序打开的文件可能失败 | 保存失败 | 重试 + 错误提示；不静默丢数据 |
| R13 | `serde_yaml` 停止维护 | frontmatter 解析风险 | 选维护中的分支或自写子集，D-12 |
| R14 | 毛玻璃真实背景模糊 egui 无原生支持，自绘成本高且与 glow 回退不兼容 | UI 视觉目标打折 | 先做半透明层；真模糊推迟 |
| R15 | 退出时 tokio runtime drop 可能等待长任务（模型加载/推理） | 退出卡顿 | `runtime.shutdown_timeout(短)`；推理任务可取消 |
| R16 | 批次“克隆试算”在大笔记上每次按键克隆整个文档 | 输入性能 | 仅对多命令批次克隆；单命令走直接 apply + 失败回滚；性能测试后再优化 |
| R17 | 单进程内 Wayland 的 `Window` 销毁重建后 `egui::Context` 的 viewport 状态与字体纹理缓存 | 新窗口可能复用旧纹理/状态异常 | 实现时验证是否需要在重建时 `ctx` 重置（或新建 Context） |
| R18 | 自动保存/关闭 flush 在主线程同步写盘（为 journal 顺序与防重而设计） | 超大笔记 + 慢磁盘时短暂卡顿 | 单篇笔记大小设上限告警；后续如需要改为后台写 + 代数号（generation）方案，届时要重新设计 §10.3 的顺序保证 |

---

## 18. 待确认设计决策（需要你回复）

| 编号 | 决策点 | 本文默认方案 | 备选 |
| --- | --- | --- | --- |
| D-1 | `CommandHandler::invert` 返回单条命令无法表达复合逆（`MergeBlock`、跨块 `DeleteRange` 等） | **已确认（默认方案）**：不改 trait 签名；`apply` 时记录 `AppliedRecord { forward, inverse: Vec<Command> }`，撤销栈使用记录（见 §8.4） | 备选（未采用）：改签名为 `Option<Vec<Command>>` |
| D-2 | 块级快捷键的标记文本（`# `、`- `、```` ``` ````）归属 | 由输入拦截层先 `DeleteRange` 再 `SetBlockKind`，作为一个原子批次 | 把标记剥离写进 `SetBlockKind` 语义（会改变该命令的纯函数性质） |
| D-3 | ~~`karst show` 如何通知运行中的实例~~ | **已关闭（用户决定）**：取消无托盘兜底；无托盘环境关闭窗口即退出应用，再次使用 = 重新运行程序；删除 `karst show`、全局快捷键、`.karst/control/` | —— |
| D-4 | `NoteId` 形态与生成方式 | 32 位小写 hex（128 位随机），生成用 `getrandom` | 自增 u64 写入 frontmatter（需要中心分配器，放弃） |
| D-5 | Journal 清空窗口的防重机制（§10.3） | 写 md → 写 `.state`（md 哈希）→ 截断 journal；崩溃在“md 写完、state 未写”之间会对 md 重复回放已落盘批次 | 先写 state 再写 md（窗口变为可能丢最后一次保存）；或者接受该窗口（概率极低） |
| D-6 | AI 来源标记形式 | 块文本末尾 `<!-- karst:ai -->`，渲染隐藏，可一键批量删除 | frontmatter `ai_blocks` 列表（会随 BlockId 重建失效） |
| D-7 | 剪藏 DELETE 语义 | 移入 `.karst/trash/<id>.md`（软删） | 直接删除 |
| D-8 | 远程 API key 存储 | `config.json` 明文（0600） | 环境变量覆盖；系统钥匙串后置 |
| D-9 | `config.json` 与 Vault 定位文件 | Vault 根由 `--vault` / `KARST_VAULT` / 用户配置目录决定；`.karst/config.json` 存 vault 内配置 | 全部放用户配置目录 |
| D-10 | 剪藏对已关闭笔记的“可撤销”入口 | 保留覆盖前副本到 `.karst/trash/`，Toast 提供“恢复” | 暂不提供撤销，只保证走命令通道 |
| D-11 | 是否在第 1 个里程碑就上 traits 抽象（`TextMeasurer`、`PlatformShell`、`Backend`） | 是（规格要求） | —— |
| D-12 | YAML 与 Markdown crate 具体选型 | YAML：维护中的 serde_yaml 分支；MD：`pulldown-cmark`（源范围切片） | `comrak`；自写 YAML 子集 |
| D-13 | 改标题是否重命名文件（slug） | 否，id 为主键；文件名独立，可手动重命名 | —— |
| D-14 | `flush_all_sync` 失败时关闭按钮的行为 | 中止销毁，窗口保留并显示错误 Toast | 强制关闭（丢数据，不推荐） |
| D-15 | 剪藏桥与 GUI 同时修改同一笔记的冲突处理 | 剪藏桥只做文件级原子写，GUI 侧走 §10.5 冲突条 | 剪藏桥先查询 GUI 状态（需要进程内协调通道） |

---

## 19. 已实现 / 未实现 / 待验证 汇总

> 最近更新：2026-12-23。详细评审见 [PROJECT-REVIEW-2026-12.md](PROJECT-REVIEW-2026-12.md)，路线见 [ROADMAP.md](ROADMAP.md)。

| 分类 | 内容 |
| --- | --- |
| 已实现 | **M0 + M1 + M2 + M2.5 + M2.6 工程收敛 + M3 前置整改 + M3a（任务列表 + Callout）+ M3b（图片 + 附件）+ M4 核心（高亮/上下标、脚注、链接增强、HTML 粘贴）+ M5 编辑体验（数学/Wikilink/命令面板/导航与跨块选区/鼠标拖选/孤儿清理/AiProposal 类型/轻量语法高亮/脚注跳转）+ M5.5 UI 补全 + M6 剪藏桥（M6a–M6d）+ M7a AI 确认层 + M7b 模型适配（Ollama/远程/Mock，剪藏自动建议）+ M7c AI 来源标记/右侧 AI 面板/竞态收紧 + M8（参考 Hortus：注释/行内标签/表格单元格转义）完成**：9 个产品 crate 已实现（`karst-sync` 为空壳），另有 `karst-clipper`、`karst-ai` 与 `karst-bench`。`karst-core`（类型/命令/frontmatter/哈希/BlockId 匹配/session/BlockKind 能力）；`karst-markdown`（块/行内/表格解析、序列化、`ParseOptions`、`block/rules`/`serialize/rules`、InlineStyle/InlineRunKind/MarkerInfo、HTML 表格转换/图片块）；`karst-editor`（`DocumentSession`、`DocHandler`、撤销、布局缓存、输入拦截、IME、块行为策略 `block_policy`、`validate_batch`、`apply_ai_batch`/标记保持）；`karst-editor-egui`（视图/渲染/命中/输入/行编辑模式/渲染分发、图片纹理缓存与占位、`validate_batch`、AI 标记隐藏/当前块灰色揭示/光标跳过标记）；`karst-vault`（原子写、缓冲 journal/.state、notify 去重、SHA-256 附件存储、config.json、`list_notes` 正文标签 hash/LRU 缓存）；`karst-index`（FTS5/trigram/LIKE、重建与对账、BlockId 高水位）；`karst-ui`（Backend、状态机、设计系统/组件/图标、主题、侧边栏、冲突条、自动保存重试、LRU、剪藏设置/Token、AI 设置与提案 diff 卡片（固定 640×460、折行/滚动）、AI 失败持久错误条、右侧 AI 面板（当前笔记提案/历史/请求/重新生成）、双校验过期与历史）；`karst-shell`（winit 单窗口、字体（Windows 优先微软雅黑）、渲染后端（Windows WGL）、自动保存驱动）；`karst-app`（启动/对账/回放、单写线程、异步打开/保存、notify 消费、剪藏生命周期、AI 提供方（手动快照/自动读盘/降级门控））；`karst-clipper`（HTTP 服务、ClipSink、HTML 清洗、reqwest 图片本地化、截图入库）；`karst-ai`（prompt/严格 schema/提案校验/Mock/base_content_hash；仅依赖 `karst-core`）。测试 **966 个全绿**（core 55；markdown 76+48；editor 189+5；editor-egui 168；vault 79；index 27；ui 178；shell 30；app 79；clipper 14+10；ai 8）；fmt/clippy/test 通过；Git 基线 + `scripts/ci.sh`/GitHub Actions 已建立；基准基线见 `BENCH-BASELINE.md` |
| 未实现 / 后续 | `karst-clipper` 已完成 M6a–M6d；`karst-ai` 已实现 M7b 的 Ollama/远程/Mock 适配，**本地 ONNX/Candle 运行时未实现**（需用户确认新增依赖与离线缓存）；`<!-- karst:ai -->` 来源标记、右侧 AI 面板已在 M7c 实现；`karst-sync` 为空壳（计划 M9）。任务列表与 Callout 已在 M3a 实现；图片/附件已在 M3b 实现（行内图片位图渲染、GIF/WebP、后台解码已在评审后第一批实现）；高亮/上下标、脚注、引用式链接/自动链接、HTML 粘贴已在 M4 核心实现（脚注点击跳转/`Alt+Left` 返回已补齐）；数学降级、Wikilink 解析/渲染/跳转/补全、命令面板、Home/End/Ctrl+A/Shift+方向键/跨块鼠标拖选/双击选词/跨块复制删除、块级选区高亮、孤儿附件清理、AiProposal 纯类型、轻量代码语法高亮已在 M5 实现；远端图片 opt-in、脚注定义前缀编辑等待后续。编辑器边界：块拖拽、三击选块等未实现（跨块鼠标拖选、双击选词、跨块键盘选区/复制/删除、Shift+方向键、Home/End、Ctrl+A 已实现）；渲染回退（UOS/Deepin 默认 glow + display_handle 注入）已在 M3 前置完成；平台收口（托盘/Wayland token/Windows）在 M8；同步在 M9 |
| 待验证 | 真实窗口/真实 inotify/IME 回归/Wayland/Windows 手工验收（含 UOS/Deepin 上 glow 默认与 Fedora 上 wgpu 路径的真机验证）；剪贴板图片粘贴在 X11/Wayland 真机上的回归；真实 Ollama/远程 AI 服务手工验收（M7c 报告附模板，待用户实测）；结构化日志待补；`Backend` 方法分组待整理；行内图片位图渲染与远程图片 opt-in 在 M4/后续完成 |
---

## 20. M2 手工验收清单（历史记录）

> 本清单保留自 M2 阶段，已归档供追溯；当前自动化门禁为 575 个测试，后续验收以 [ROADMAP.md](ROADMAP.md) 与各里程碑清单为准。原文记录见 `docs/archive/M2-FINAL-REPORT.md` / `docs/archive/M2.5-REPORT.md`。

0. 环境记录：
   ```sh
   uname -a; echo "$XDG_SESSION_TYPE"
   fcitx5 --version 2>/dev/null || ibus version
   fc-match 'sans-serif:lang=zh-cn'
   ```
1. 首启空 vault：`cargo run -p karst-app -- --vault /tmp/karst-test-vault`，窗口出现、侧边栏显示自动创建的 1 篇笔记，启动日志有「索引重建完成」。
2. 外部创建第二篇 `.md`：文件必须带 Karst YAML frontmatter（至少 `id`/`title`/`created`/`updated`；可复制首篇或另一个 Karst 笔记）。notify 感知，侧边栏出现新笔记。无 frontmatter 的普通 Markdown 会被忽略并在终端输出解析失败日志。
3. 点击侧边栏另一篇：编辑器切换，内容完整。
4. `Ctrl+S`：`.md` 更新、`.state` 生成、journal 清空。
5. 防抖自动保存：输入后等约 1s，不按 `Ctrl+S`，`.md` 自动更新。注意 journal 在每次编辑后立即追加，但自动保存成功后会被按设计清空；等待 1s 后看不到 journal 是预期，可在输入后 800ms 内查看或直接 `kill -9` 验证回放。
6. 撤销/重做后等约 1s：`.md` 自动更新。
7. `kill -9` 后重启：journal 回放，BlockId 不再漂移。
8. 搜索：输入英文，300ms 防抖后显示结果，点击可打开。
9. 中文搜索：trigram 命中。
10. 短查询（1–2 字符）：LIKE 回退命中。
11. 外部修改三态：
    - 未打开 + 外部改 `.md` → 列表刷新，无冲突；
    - 已打开无脏 + 外部改 `.md` → 重载，光标尽量恢复；
    - 已打开有脏 + 外部改 `.md` → 冲突条显示；
    - 冲突条 B（保留我的修改）→ 立即保存，冲突清；
    - 冲突条 A（重载）→ 磁盘版本加载，dirty 清，光标尽量恢复。
12. 外部删除三态：
    - 未打开 + 外部删 `.md` → 列表移除；
    - 已打开无脏 + 外部删 `.md` → 切到其它笔记；
    - 已打开有脏 + 外部删 `.md` → 删除冲突条（「放弃并关闭」/「保留并重新创建文件」）；
    - 冲突 B → 文件重新创建，冲突清。
13. 外部重命名 `mv foo.md bar.md`：Karst 感知，打开后保存不产生 `foo.md` 副本。
14. 删除 `index.db` → 重启 → 重建 → 搜索可用 → 编辑保存 → 索引成功。
15. 连续快速多次 `Ctrl+S`：不误发外部变更事件、不弹冲突条。
16. 冲突期间自动保存被阻止：冲突条出现后等 5s，`.md` 不被覆盖。
17. IME 回归：中文输入正常，候选框位置正确（fcitx5/ibus）。
18. 崩溃窗口（可选）：
    - 编辑 → 自动保存落盘 → 再编辑 → `kill -9` → 重启 → journal 回放；
    - 编辑 → 未等自动保存直接 `kill -9` → 重启 → journal 回放。
19. 标记与退格：空行输入 `### ` 转标题后，在块首按 Backspace 应恢复 Paragraph；先输入正文，再在行首补 `## ` 应按 Heading(2) 识别并保留正文；标题格式去掉后再次 Backspace 才合并前块。
20. 复制/粘贴：鼠标拖选同一块内文本 → `Ctrl+C`/`Ctrl+X`/`Ctrl+V`；从其它应用粘贴（含多行）；有选区时粘贴应替换选区；跨块选区暂不支持，需在文档中注明。
21. 大段 Markdown 粘贴：从 `.md` 源文件（不要从渲染后的 Markdown 预览复制）复制 `docs/archive/M2-FINAL-REPORT.md` 全文粘贴到空笔记；应较快完成，标题/列表/引用/代码块/表格形成对应块，只产生一层撤销；滚动与静止帧不应持续卡顿。跨块选区、Shift+方向键、Ctrl+A 仍未实现。
22. 主题与行编辑模式：暗色主题下代码块/表格源文背景应是暗色且文字可读；普通块光标所在块显示 Markdown 源码，其余块渲染行内粗体/斜体/删除线/行内代码/链接；表格默认渲染为网格（即使光标在表格上）；单击表格选中整块，双击单元格进入单元格编辑，点击表格不自动进入整表源码，`Ctrl/Cmd+Enter` 才进入整表源码，Esc/点击其它块恢复网格；选中表格/图片不显示光标，Delete 删除、可复制/粘贴。
23. 滚动后定位：把内容滚动到中部后，连续点击不同行/不同列，光标应落在鼠标所在字形位置；再滚回顶部点击应保持准确。滚动不应造成点击位置累加偏移。
24. 列表渲染：无序列表应显示 `•`（按缩进层级），有序列表应显示连续编号；`0.` 或 `5.` 起始的有序列表应保留起始编号，嵌套列表返回父层后编号继续；Enter 新建同层有序项应递增序号。
25. 底部自动滚动：把光标放在文档底部最后一行，连续按 Enter；新行和光标应随每次回车进入视口，不能停留在视口下方。
26. 退出列表：在列表项块首按 Backspace，应只去掉当前项的列表格式（变回 Paragraph）；再按一次才合并到上一块。空列表项按 Backspace 应直接退出列表，不需要删除上一行。
27. 嵌套/混合列表：`1. outer` → Enter → Tab → `- inner` 应得到有序列表下嵌套无序列表；`- outer` → Enter → Tab → `1. inner` 应得到无序列表下嵌套有序列表。Tab/Shift+Tab 应同时移动当前项的子树；首项或顶层 Shift+Tab 不应产生非法缩进；已有列表项在块首输入另一种 marker 再按空格应切换类型并保留正文。
28. 表格与行内渲染（行编辑模式）：从 `.md` 源文件粘贴含表格和行内 Markdown 的内容，粘贴后表格应立即显示为网格（即使光标在表格末尾）；手工输入 `| a | b |` 或 `|||` 后回车应自动生成表格分隔行 + 一行空数据行（两行表格：标题栏 + 空行），若位于文件末尾则追加一个空普通段落后选中表格网格（不自动进源码）；需要继续输入数据行时按 `Ctrl/Cmd+Enter` 进整表源码或双击单元格编辑；来源表格源码末尾连续两次回车退出表格并生成普通段落；点击表格只选中整块，不自动切整表源码；表格源码编辑与渲染网格应使用相同正文比例字体和字号；行内粗体/斜体/删除线/行内代码/链接在非当前块中渲染，点击该块时显示源码，离开后恢复渲染；保存后表格结构不丢失。
29. 系统默认字体：启动后界面与编辑器正文使用系统 UI 字体（GNOME 下为 `gsettings` 的 `font-name`，取不到时回退 `fc-match sans-serif:lang=en`），代码块/行内代码使用系统默认等宽字体（`fc-match monospace`）；中文显示正常；若系统默认字体不含中文，中文由 CJK 回退字体显示。
30. 主题切换：顶部 ☀/🌙 按钮与 `Ctrl/Cmd+Shift+T` 切换亮/暗主题；切换前后排版/间距不变（零布局偏移）；关闭重开后主题保持。
31. 行内灰色揭示：光标进入 `**粗体**` 内 → 标记 `**` 为灰色、粗体文本保持粗体渲染；光标在边缘 `|**粗体**` 同样揭示；光标离开该 run 后标记消失，只剩渲染文本；编辑器失焦时所有块纯渲染。
32. 格式快捷键：选中 `text` 按 `Ctrl/Cmd+B` → `**text**`，再按取消；`Ctrl/Cmd+I/E` 斜体/行内代码；`Ctrl/Cmd+K` 链接（无选区插入 `[]()` 且光标在 `[]` 内）；`Ctrl/Cmd+Shift+X` 删除线；均可撤销并写入 journal。
33. 硬换行（MD-7）：行尾两空格或 `\` + 换行 → 渲染为换行；单换行保留在 `Block.text` 中（软换行渲染为空格）；保存重开 roundtrip。
34. 侧边栏：搜索框 token 化；标签 chips 使用按钮变体；笔记行 hover 背景、选中背景 + 左侧 3px accent 竖线；空库/无结果显示空状态。
35. 冲突条：warning 背景 + 细边框 + A/B 按钮，两按钮行为与 M2 一致。
36. Toast：右下角 Toast 3 秒后淡出；持久错误顶部 banner 可关闭。
37. 代码块/引用/分隔线颜色来自 token：代码块 `code.bg` + radius-md；引用 3px accent 竖线；分隔线 border.subtle。

**关闭条件（历史）**：上述清单为 M2 阶段手工验收记录；当前后续路线以 [ROADMAP.md](ROADMAP.md) 为准（M3 为 Markdown 扩展 I，剪藏桥调整至 M6）。
