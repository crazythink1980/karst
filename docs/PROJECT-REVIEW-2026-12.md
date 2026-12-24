# Karst 项目评审报告（2026-12）

| 项 | 内容 |
| --- | --- |
| 评审日期 | 2026-12-23 |
| 评审对象 | 当前工作区代码与文档（M0–M2.5 + 工程收敛 + Markdown 扩展结构） |
| 基线说明 | 当前目录不是 Git 仓库，无法给出提交号/diff；本报告基于当前文件与实测命令 |
| 验证结果 | 评审时 `cargo fmt --all -- --check`、`cargo clippy --offline --workspace --all-targets -- -D warnings` 通过，**573 个测试全绿**；前置整改后为 **575 个测试**（见 §9） |
| 总体结论 | 架构收敛、数据安全基线与扩展结构已达到可继续迭代的状态；无已知阻断级（P0）问题。下一阶段应优先把扩展结构落到具体 Markdown 语法；工程前置项已整改（见 §9） |

---

> **前置整改更新（2026-12-23）**：本报告发布后已立即执行 M3 前置整改：Git 基线 + CI 门禁、`karst-app` 模块拆分、UOS/Deepin 默认 glow + wgpu `OwnedDisplayHandle` 注入、`karst-bench` 基准骨架与 [BENCH-BASELINE.md](BENCH-BASELINE.md)；当前门禁为 **575 个测试**。M3 已拆分为 M3a（任务列表 + Callout）与 M3b（图片/附件），详见 [ROADMAP.md](ROADMAP.md)。本报告保留原始评审发现；§9 记录整改结果，历史问题表仍可作为背景阅读。
>
> **后续进展（2026-12-24）**：M3a（任务列表 + Callout）与 M3b（图片 + 附件，SHA-256 内容寻址附件、PNG/JPEG 纹理渲染、拖放/剪贴板图片）均已完成，当前门禁 **616 个测试**；基准对比见 [BENCH-BASELINE.md](BENCH-BASELINE.md)，完成记录见 [ROADMAP.md](ROADMAP.md)。


## 1. 执行摘要

Karst 已经从一个“能编辑和保存 Markdown 的桌面原型”收敛为分层清晰的多 crate 工作区：

- **9 个 crate 已实现**：`karst-core`、`karst-markdown`、`karst-editor`、`karst-editor-egui`、`karst-vault`、`karst-index`、`karst-ui`、`karst-shell`、`karst-app`。
- **3 个空壳**：`karst-clipper`、`karst-ai`、`karst-sync`，分别对应后续剪藏桥、AI 确认层与同步。
- **核心边界已成立**：`karst-editor` 不依赖 egui；`karst-markdown` 是纯函数库；`karst-vault`/`karst-index` 不反向依赖编辑器；UI 通过 `Backend` trait 访问应用层；`karst-app` 负责装配。
- **数据安全路径已完成收敛**：单写线程、缓冲 journal、保存/打开异步化、冲突检测、`StartupGate`、`.state` 回放与 BlockId 高水位已有自动化测试覆盖。
- **性能问题已有针对性收敛**：视口懒布局、O(n) 布局缓存更新、文档 revision 缓存、最近文档 LRU、异步打开/保存、索引批量分配与差量更新。
- **扩展结构已闭环**：`BlockKind` 能力方法、`ParseOptions` 支持矩阵、`block/rules`、`serialize/rules`、`InlineStyle`/`InlineRunKind`/`MarkerInfo`、`rendered::dispatch` 与扩展清单文档均已就位。
- **主要剩余风险不在“能不能跑”**，而在于：真实 GUI/IME/Wayland 验收覆盖不足、性能缺少回归基准、具体 Markdown 扩展尚未接入、`karst-app` 编排层继续增长，以及工程化项（CI、结构化日志、版本控制）未固化。

---

## 2. 验证基线

### 2.1 当前测试分布

| Crate / 测试目标 | 测试数 |
| --- | ---: |
| `karst-core` | 44 |
| `karst-markdown` 单元 | 18 |
| `karst-markdown` 集成（roundtrip） | 38 |
| `karst-editor` 单元 | 155 |
| `karst-editor` 集成（random roundtrip） | 5 |
| `karst-editor-egui` | 100 |
| `karst-vault` | 61 |
| `karst-index` | 26 |
| `karst-ui` | 68 |
| `karst-shell` | 15 |
| `karst-app` | 45 |
| `karst-ai` / `karst-clipper` / `karst-sync` | 0（空壳） |
| **合计** | **575**（评审时 573，前置整改新增 2 个 shell 测试） |

### 2.2 代码与文档规模

- Rust 源文件约 190 个，`crates/*/src` 约 3.1 万行（含测试）。
- 测试已从生产文件分离：单文件模块使用 `<module>_tests.rs`，多文件模块使用 `<module>/tests.rs`，公共集成测试位于 `crates/*/tests/`。
- 文档清理前共 11 个 Markdown 文件、约 4021 行；`DESIGN.md` 单文件约 1463 行，历史 M2/M2.5 报告与当前状态混放，部分计数与模块说明已过期。本轮已建立文档索引并归档历史报告。

---

## 3. 架构评审

### 3.1 实际依赖方向

依据各 crate 的 `Cargo.toml`：

```
karst-app
  ├─> karst-shell ──> karst-ui ──> karst-editor-egui ──> karst-editor ──> karst-markdown ──> karst-core
  │                         │                              └──────────────> karst-core
  │                         └─> karst-markdown / karst-editor / karst-core / egui / chrono
  ├─> karst-index ──> karst-core + rusqlite
  ├─> karst-vault ──> karst-core + karst-markdown + chrono + notify
  ├─> karst-ui / karst-editor / karst-core
  └─> tokio
karst-clipper / karst-ai / karst-sync：空壳，无依赖
```

关键结论：

- 严格单向依赖基本保持，`karst-index` 只依赖 `karst-core` + rusqlite，`karst-shell` 不接触业务 crate。
- `karst-ui` 直接依赖 `karst-editor`/`karst-markdown` 以满足编辑器宿主与显示需求；这是设计中的权衡，但意味着未来 `Backend`/API 边界若变化，需要评估是否抽出独立的应用 API crate。
- `karst-app` 是唯一同时依赖 vault/index/ui/shell 的装配层，边界正确；其体量是后续需要关注的点（见 §7）。

### 3.2 架构优点

| 方面 | 现状 |
| --- | --- |
| Markdown 纯函数化 | 解析/序列化/行内模型集中在 `karst-markdown`，`karst-vault` 与 `karst-editor` 共享同一套规则，避免存储层反向依赖编辑器 |
| 命令通道 | UI/编辑、journal、索引更新、冲突处理统一围绕 `Command`/`DocumentSession`，AI/剪藏/同步后续可复用 |
| IO 收敛 | `karst-app::writer` 单写线程串行处理保存/journal/discard/barrier；`BufferedJournal` 合并 fsync；保存/打开异步回传事件 |
| 启动与恢复 | `StartupGate`、索引对账、`.state`、journal 回放、BlockId 分配器高水位共同保证崩溃恢复路径 |
| UI/内核解耦 | `karst-editor` 不依赖 egui；`karst-editor-egui` 只做视图、布局测量与输入适配 |
| 测试结构 | 测试按模块约定分离，集成 roundtrip 与随机命令序列覆盖核心命令/序列化行为 |

### 3.3 架构风险与改进建议

| 优先级 | 发现 | 建议 |
| --- | --- | --- |
| P1 | `karst-app` 的 `app.rs`（约 611 行）、`startup.rs`（约 471 行）承担较多启动、Backend、事件消费逻辑 | **已处理（§9）**：拆分为 `app.rs`/`backend.rs`/`events.rs`/`startup/{mod,index,reconcile,replay}.rs`，公共 `App` 入口不变 |
| P1 | `karst-ui::Backend` 同时承载 UI、session、索引、文件写入等 API，后续剪藏/AI/同步会继续扩张 | 先梳理 `Backend` 分组；若方法数继续增长，再抽出 `karst-app-api` 或按能力拆 trait，不提前过度抽象 |
| P2 | 渲染扩展点 `RenderRoute` 目前只有 `Inline/Table/SourceOnly`，`RenderedPaint` 只有 `Inline/Table` | 新增块类型时按 `MARKDOWN-EXTENSIONS.md` 同步扩展路由与绘制枚举；等有第二个非行内/表格块再评估 block renderer trait |
| P2 | 仍有少量 `BlockKind` 的局部 `matches!`（渲染、输入、视图） | 新增能力时继续优先补 `BlockKind` 能力方法 |
| P2 | 当前工作目录不是 Git 仓库 | **已处理（§9）**：已建立 Git 基线、`scripts/ci.sh` 与 GitHub Actions CI |

---

## 4. 功能与代码质量评审

### 4.1 已实现功能

- **编辑内核**：块命令、撤销/重做、IME、输入翻译、列表/标题/表格快捷输入、布局缓存（O(n) 批量更新、视口懒布局）、`DocumentSession`。
- **Markdown**：块级解析/序列化、frontmatter、行内富文本、表格网格、灰色揭示标记、扩展配置与规则模块化。
- **编辑器 UI**：单编辑器行编辑模式、精确命中/光标、同块选区/剪贴板、Markdown 粘贴成批插入、主题切换、格式快捷键、800px 阅读列、系统字体。
- **持久化**：原子写、journal/.state、异步保存/打开、冲突检测、外部修改三态处理、最近文档 LRU。
- **索引与搜索**：SQLite/FTS5/trigram/LIKE、重建与对账、BlockId 高水位、启动后台化。
- **应用外壳**：winit 单窗口、wgpu/glow 相关依赖与字体加载、自动保存 deadline 驱动、关闭 flush。
- **UI 系统**：`design` token/主题、`widgets`、图标、侧边栏/搜索/标签、冲突条、Toast。

### 4.2 仍为边界或未实现

- 具体 Markdown 扩展：任务列表仅部分链路、Callout/图片/附件/脚注/高亮/数学/Wikilink/HTML 决策尚未接入；`ParseOptions` 的 `footnotes`/`math`/`wikilinks`/`callouts` 只透传开关。
- 编辑器交互：跨块选区、Shift+方向键、Home/End、Ctrl+A、表格单元格编辑、块拖拽等未实现。
- 产品模块：`karst-clipper`、`karst-ai`、`karst-sync` 为空壳。
- 平台：托盘、Wayland token、Windows 托盘、多窗口尚未完成；UOS/Deepin 默认 glow + wgpu `OwnedDisplayHandle` 已在 M3 前置实现（真机回归待验）。

### 4.3 可读性/可维护性

- 生产代码已按职责拆分为目录模块（`view/`、`state/`、`doc_handler/`、`rendered/`、`render/`、`input/`、`block/rules/`、`serialize/rules/`），单个生产文件大多在 200–600 行量级。
- 评审时较大的生产文件：`karst-app/src/app.rs`（611）、`karst-ui/src/state/actions.rs`（549）、`karst-app/src/startup.rs`（471）、`karst-editor-egui/src/view/mod.rs`（445）、`karst-editor/src/layout.rs`（442）。其中 `karst-app` 已按 §9 拆分（`app.rs`/`backend.rs`/`events.rs`/`startup/*`）；其余按职责保持；测试文件体积较大（如 `state/tests.rs` 2324 行）属于测试聚合，按约定可接受。
- 文档层面此前的主要问题是状态漂移：`DESIGN.md` 标题仍标注部分已实现模块为“未实现”，测试计数停留在 543，依赖缓存说明与当前依赖不符，历史报告与活跃文档混放。本轮已修正主要状态、计数、模块说明、文档索引与归档，并新增本评审与路线图。

---

## 5. 性能评审

### 5.1 已完成的优化

1. **布局**：`MemoryLayoutCache` 批量 O(n) 更新、索引映射、前缀和延迟计算；`EditorView` 只测量视口附近块，视口外用估算高度，滚动进入再测量。
2. **渲染路径**：删除 `show`/`paint_contents` 中的重复全量 `refresh_layout`；文档 revision 缓存 `BlockId -> index` 与列表 marker。
3. **打开/切换**：`Intent::OpenNote`/`OpenInitialNote` 异步加载；最近 4 篇 `EditorView` LRU；切换缓存命中的文档仍会同步当前主题 `RenderStyle`。
4. **IO/保存**：单写线程串行化；`BufferedJournal` 合并 fsync；自动保存异步提交、失败事件回传；关闭 flush 强制落盘。
5. **索引**：批量分配 BlockId、`upsert_from_parsed` 差量更新、预编译查询、搜索 snippet 批量查询。
6. **启动**：后台启动索引/回放 + `StartupGate`，避免启动阻塞首帧。

### 5.2 历史实测与风险

- 在之前的本地探针中（临时探针未保留在仓库），10k 块级文档切换从约 10ms–4.2s 降到约 3–17ms；该数据只能作为方向性证据，不是可复现基准。
- **当前缺少性能基准与回归门禁**：没有 `benches/`，也没有在 CI 中对“打开 10k 块文档、切换文档、粘贴大段 Markdown、首帧布局、索引重建/搜索、启动耗时”做阈值检查。
- 仍需关注的潜在热点：
  - 单篇超大文档首次打开时的全量解析与布局测量；
  - 大量块下布局缓存失效/文档结构变化后的批量重算；
  - 索引进度目前仍无完整后台进度事件（历史遗留项）；
  - 没有在真实窗口/真实 inotify 环境下测量滚动帧时间与自动保存延迟。

**建议**：在 M3 开始后优先补一个可重复运行的基准集（Criterion 或 `cargo bench` 包装），将“文档切换/粘贴/布局/索引/启动”纳入固定报告；不一定要在首期设硬 CI 阈值，但至少保留基线数字与回归对比。

---

## 6. 可扩展性评审

### 6.1 已完成的扩展接口

| 层 | 入口 | 状态 |
| --- | --- | --- |
| 块结构能力 | `karst-core/src/block.rs`：`allows_newline`、`is_text_container`、`is_heading`、`heading_level`、`is_list_item`、`is_table`、`is_divider`、`is_source_render` | 已实现 |
| 解析开关 | `karst-markdown/src/options.rs`：`ParseOptions` + `FULLY_SUPPORTED`/`PARTIAL`/`RESERVED` | 已实现，矩阵已测试 |
| 块解析规则 | `karst-markdown/src/block/rules/{paragraph,heading,list,quote,code_block,table,divider,html}.rs` | 已实现 |
| 块序列化规则 | `karst-markdown/src/serialize/rules/*.rs` | 已实现 |
| 行内模型 | `InlineStyle` 位标志、`InlineRunKind`、`MarkerInfo`/`MarkerSpan` | 已实现，渲染已消费 |
| 渲染分发 | `karst-editor-egui/src/rendered/dispatch.rs` 的 `RenderRoute` | 已实现（路由较粗） |
| 扩展清单 | `docs/MARKDOWN-EXTENSIONS.md` | 已实现 |

### 6.2 仍需完善

1. **新块类型仍要跨多处修改**：`BlockKind` 枚举/哈希、块状态、解析调度、序列化、布局/输入、`RenderedPaint`、绘制、命中测试和测试夹具。`block/rules`/`serialize/rules` 已把每类规则独立出来，但不是插件式注册。
2. **行内解析尚未产出全部预留语义**：`InlineStyle::{HIGHLIGHT, SUPERSCRIPT, SUBSCRIPT}` 与 `InlineRunKind::{Math, WikiLink, FootnoteRef, Image}` 已被渲染层消费，但解析器尚未对相应语法产出这些 run（目前 `ParseOptions` 对应字段为预留/部分支持）。
3. **`ParseOptions` 语义边界需持续维护**：当前 `task_lists` 只有部分链路，`footnotes`/`math`/`wikilinks`/`callouts` 仅透传；在接入具体扩展前，应继续保持默认关闭并同步矩阵，避免“开关存在但行为不完整”。
4. **渲染折叠**：新增非行内/表格块时，需要新增 `RenderRoute`/`RenderedPaint` 分支；在出现第二种此类块后，再评估 block renderer trait 或注册表，当前不提前引入。

---

## 7. 风险清单与优先级建议

| 优先级 | 风险/问题 | 影响 | 建议动作 |
| --- | --- | --- | --- |
| P0 | 无已知阻断项 | — | 保持当前 575 测试门禁；新功能必须先补测试 |
| P1 | 性能无基准与回归门禁 | 渲染/切换/粘贴类问题可能复发 | **已处理**：`karst-bench` + `BENCH-BASELINE.md` 已建立；M3a/M3b/M4 每接入一种语法后对比基线 |
| P1 | 具体 Markdown 扩展尚未落地 | 用户可见功能与规格仍有距离 | 按 ROADMAP M3a（任务列表/Callout）→ M3b（图片/附件）→ M4/M5 依次接入，验证扩展清单 |
| P1 | 真实环境验收缺口（GUI/IME/真实 inotify/Wayland/Windows） | 自动化测试无法覆盖平台行为 | 每个里程碑保留手工验收清单与记录；优先在目标环境跑通 smoke |
| P1 | `karst-app` 编排层增长 | 后续剪藏/AI 接入会使 `app.rs`/`startup.rs` 更难维护 | **已处理（§9）**：已拆分为 `app/backend/events/startup` 模块；保持 `App` 入口稳定 |
| P1 | 当前目录无 Git 版本控制 | 无法做可靠 diff/回滚/CI 基线 | **已处理（§9）**：Git 基线提交 + `scripts/ci.sh` + GitHub Actions CI 已建立 |
| P2 | `Backend` trait 继续膨胀 | UI 与 app API 耦合加重 | M6 前梳理方法分组；必要时抽 `karst-app-api` |
| P2 | 结构化日志缺失，仍以 `eprintln!` 为主 | 启动/保存/冲突/索引路径难诊断 | 引入轻量日志层（遵循依赖约束），保留关键事件字段 |
| P2 | 少量 `BlockKind` 重复判断与渲染路由粗糙 | 新块扩展成本略高 | 按 `MARKDOWN-EXTENSIONS.md` 逐步收敛；等第二个自定义块出现再抽象 |
| P2 | 任务列表仅部分链路 | 文档/实现认知不一致 | M3 首项补齐任务列表 E2E，并更新矩阵 |

---

## 8. 结论

Karst 当前的基础质量已经达到“可以稳定继续做功能”的水平：

- 架构边界清晰，数据安全路径和性能关键路径均有收敛；
- 测试门禁稳定（575 个测试、fmt/clippy 通过）；
- Markdown 扩展结构已经闭环，后续新增语法有明确清单；
- 评审时的最大缺口是具体扩展功能尚未接入、性能缺回归基准、真实环境验收与工程化基础未固化；其中 Git/CI、性能基准与 `karst-app` 拆分已在 M3 前置整改中处理（见 §9），剩余重点为具体 Markdown 扩展与真实环境验收。

建议按 [ROADMAP.md](ROADMAP.md) 执行：先做 M3 Markdown 扩展 I（任务列表、Callout、图片/附件），在实现过程中验证扩展清单并补齐基准；然后再推进 M4/M5，之后进入剪藏桥、AI 确认层、平台收口与同步。

---

## 9. 前置整改记录（2026-12-23）

| 整改项 | 状态 | 落地内容 |
| --- | --- | --- |
| Git 版本控制 + CI | 已完成 | `git init` + `.gitignore` + 基线提交；`scripts/ci.sh`（fmt/clippy/test）与 `.github/workflows/ci.yml`；每个里程碑可打 tag |
| `karst-app` 拆分 | 已完成 | `app.rs`（App 创建）/`backend.rs`（Backend 实现与笔记辅助）/`events.rs`（notify 消费与外部事件）/`startup/{mod,index,reconcile,replay}.rs`；行为与公开入口不变，45 测试通过 |
| UOS/Deepin 渲染回退前置 | 已完成（代码，真机回归待验） | `karst-shell::renderer` 读取 `/etc/os-release`，UOS/Deepin 默认 glow；`KARST_RENDERER=auto|wgpu|glow` 覆盖；wgpu 注入 `OwnedDisplayHandle`；新增 2 个纯函数单测（15 个 shell 测试） |
| 性能基准骨架 | 已完成 | `karst-bench`（无新外部依赖、`std::time::Instant`）：10k 块打开 + 首次布局、文档切换 LRU + 渲染帧、大段 Markdown 粘贴、索引重建/搜索；结果见 [BENCH-BASELINE.md](BENCH-BASELINE.md) |
| M3 拆分 | 已完成（文档） | M3a = 任务列表 + Callout；M3b = 图片 + 附件；各自验收并打 tag |
| 决策记录 | 已写入路线图 | `store_attachment` 摘要已确认 SHA-256（`sha2 0.10.9`，M3b 已实现）；`Ctrl/Cmd+P` 已确认未占用；`AiProposal` 纯类型可在 M5/M6 先补；M8 前探测 `ksni`/`tray-icon` |

**仍未关闭的评审项**：真实 GUI/IME/Wayland/Windows（以及 UOS/Deepin 真机）手工验收；结构化日志；`Backend` trait 方法分组；具体 Markdown 扩展实现。其余 P0/P1 工程项已按上表处理。

