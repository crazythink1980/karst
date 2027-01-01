# 项目评审（2027-01-01）：结合 Hortus 的结构、扩展性、可读性、Markdown 与编辑体验

## 0. 评审范围与基准

- **Karst**：当前 `main`（提交 `1163a5d`，tag `markdown-hortus-syntax`），全工作区 **928 个测试**通过；13 个 crate（9 个产品 crate + `karst-clipper` / `karst-ai` / 空壳 `karst-sync` + 基准 `karst-bench`），约 6.7 万行 Rust（含测试）。最大模块：`karst-ui`（约 1.58 万行）、`karst-editor-egui`（约 1.39 万行）、`karst-editor`（约 0.92 万行）、`karst-app`（约 0.70 万行）、`karst-markdown`（约 0.62 万行）。文档（`docs/` + `README.md`）约 5,400 行。
- **Hortus**：<https://github.com/groundgrounder/Hortus>，本地参考克隆 `target/refs/Hortus`，提交 `b9c6414`（v1.7.0 之后，2026-12-31）。12 个 Rust crate 约 15 万行（`hortus-document`、`hortus-links`、`hortus-search`、`hortus-history`、`hortus-math`、`hortus-diagram`、`hortus-vault`、`hortus-config`、`hortus-agent`、`hortus-cli`、`hortus-tui`、`hortus-ffi`），另有 macOS/Apple、Linux GTK4、Android Compose 原生前端。
- **方式**：阅读两边的架构文档、核心模块与关键交互实现，做设计层面的对比；**Hortus 为 AGPL-3.0-only，仅参考行为与设计，不复制代码**。本评审不包含代码改动。

## 1. 总体结论

**Karst 做得好的地方：**

1. **分层清晰**：`karst-core`（纯类型/命令/哈希/session）→ `karst-markdown`（解析/序列化）→ `karst-editor`（块级编辑/撤销/校验）→ `karst-editor-egui`（egui 视图/渲染/输入）→ `karst-ui`（状态机/设计系统/Backend 抽象）→ `karst-shell`（窗口/渲染后端/字体）→ `karst-app`（编排/异步/剪藏/AI 提供方）；`karst-clipper`、`karst-ai` 有明确依赖边界（`karst-ai` 仅依赖 `karst-core`，`karst-ui` 不依赖剪藏/AI 实现）。这是非常扎实的可扩展基础。
2. **编辑内核的可测试性高**：命令白名单、`validate_batch` 克隆试算、命令撤销/journal/AI 标记批处理、`DocumentSession`、随机 roundtrip 测试，以及 928 个测试/CI fmt+clippy 门禁，使新语法可以“解析→模型→编辑→渲染→往返”闭环验证。
3. **产品闭环完整度有差异化优势**：剪藏桥（HTTP 服务/HTML 清洗/图片本地化/WebExtension 兼容）、AI 提案确认层/右侧面板/提供方与降级门控、块级选区/复制、表格内联编辑、命令面板、系统字体/Windows WGL 修复，这些是 Hortus 也没有完全对位的 Karst 优势。
4. **文档与阶段报告详尽**：`DESIGN.md`、`MARKDOWN-EXTENSIONS.md`、`ROADMAP.md`、各里程碑报告和参考分析保留了决策背景，便于接手和审计。

**相对 Hortus 的主要差距：**

1. **语义/准备层边界还不够“纯”**：Karst 的 Markdown 语义分散在 `karst-markdown`（解析/后处理）、`karst-editor-egui`（揭示/注释可见性/表格交互）和 `karst-ui`（搜索语法/过滤）中；Hortus 把源码语义、阅读投影、源码映射、表格模型、格式化变换和链接解析集中在独立的纯 Rust 层，再由原生前端消费。
2. **交互面少于 Hortus**：文内查找替换、格式工具栏、表格行列/对齐工具栏、标准链接/锚点点击、标签点击筛选、大纲/反链面板、代码块原位编辑器等，Karst 尚未提供或只做了最小版本。
3. **渲染/性能上还有明显的“每帧重复工作”**：SourceOnly 块每帧重新高亮/排版、侧栏每帧重建数据且未虚拟化、图片同步解码、`RevealState` 每帧重新解析、`list_notes` 为正文标签全量重解析；Hortus 对这些分别有后台准备、原生虚拟化/缓存和分级防抖设计。
4. **可读性/维护性热点**：超大测试文件、巨型状态/UI 文件、`render/` 与 `rendered/` 命名易混、多个行内后处理器重复维护排除列表、文档体量大且有计数/状态漂移风险。

Hortus 的 **多端（macOS/GTK/Android/TUI）、标签页/分屏/工具 dock、Vim 模式、RaTeX 数学排版、22 类 Mermaid 布局引擎** 属于产品体量与依赖投入层面的不同选择，不建议直接追赶；应优先吸收其“纯语义层 + 后台准备 + 交互完整度 + 可验证的增量/性能设计”。

## 2. 代码结构与架构评审

### 2.1 当前结构快照

| crate | 行数（src，约） | 主要职责 | 观察 |
|---|---:|---|---|
| `karst-core` | 2,606 | 类型、命令、块能力、哈希、session、AI 类型 | 边界干净，适合继续作为共享类型层 |
| `karst-markdown` | 6,222 | 块/行内/表格解析、序列化、HTML 转换、占位规则 | 纯函数库，扩展点集中；后处理管线开始变复杂 |
| `karst-editor` | 9,218 | `DocHandler`、命令执行/校验、撤销、布局缓存、IME | 命令模型清晰；`doc_handler` 测试体量大 |
| `karst-editor-egui` | 13,940 | `EditorView`、布局/命中/输入/渲染/源块与渲染块 | 功能密度最高，`render/` 与 `rendered/` 两套绘制概念需更清晰的命名/边界 |
| `karst-ui` | 15,803 | `UiState`、设计系统、侧栏/弹窗/命令面板/AI 面板/Backend | 全局状态与渲染耦合最重，`state/` 需继续按域拆 |
| `karst-vault` | 3,350 | 原子写、journal、session、附件、配置 | 文件层边界好；`list_notes` 现在承担正文标签解析 |
| `karst-index` | 1,616 | SQLite/FTS5/LIKE/搜索过滤 | 小而聚焦；索引不存 notebook/tags，过滤依赖 UI 白名单 |
| `karst-shell` | 2,730 | winit、字体、glow/wgpu、拖放、自动保存驱动 | 平台差异集中在 shell，方向正确 |
| `karst-app` | 6,961 | 启动/对账、后台任务、剪藏/AI 提供方、writer | 异步边界清晰；`Intent` 分发集中在一个大 match |
| `karst-clipper` | 3,104 | HTTP 服务、ClipSink、HTML 清洗、图片本地化 | 边界/安全约束明确 |
| `karst-ai` | 995 | prompt、严格 JSON、提案校验、Mock | 依赖最小化做得好 |

### 2.2 架构优点

- 依赖方向严格单向，平台/剪藏/AI 不污染核心类型；Cargo feature（`glow` 默认、`wgpu-backend` 可选）和“无未确认新依赖”约束清晰。
- **命令 + 事件 + 状态机**的结构让 AI 提案、撤销、journal、自动保存、外部修改冲突可以共用同一条写入路径；Hortus 的文档事务/文件快照也说明“单一写入通道 + 可回放操作”是正确方向。
- 扩展点有文档（`MARKDOWN-EXTENSIONS.md`）和拆分的 `block/rules`、`serialize/rules`、`rendered/*`，新增语法有明确检查清单。

### 2.3 结构性问题与改进方案

**问题 A：Markdown 语义分散在 4 个 crate**

- 现状：`karst-markdown` 负责解析/注释/标签运行；`karst-editor-egui` 决定注释在活动/非活动块的可见性、标签颜色、表格单元格隐藏；`karst-ui` 负责 `@笔记本`/`#标签` 搜索语法和过滤；`karst-vault` 负责把正文标签合并进 `NoteSummary.tags`。
- 影响：新增语义（如 heading/line anchor、嵌入、反链、标签重命名）会同时触碰 UI、vault、index、editor-egui；同一规则可能在多处实现（例如“哪些上下文不算标签”在解析器和搜索过滤里各有一套假设）；测试难以覆盖完整行为。
- 建议：
  - 在 `karst-markdown`（或独立 `karst-links` 纯模块，不引外部依赖）集中实现**纯语义查询**：行内标签提取、链接目标+锚点解析、标题/大纲提取、链接/反链关系、表格模型；`karst-vault` 只负责 IO/缓存，`karst-ui` 只负责展示和动作编排。
  - 搜索过滤条件与 `note_id` 白名单的计算下沉到共享纯函数（或直接让 index 存储 notebook/tags，做 SQL 过滤），避免 UI 维持“索引与 note_list 一致”的隐式假设。

**问题 B：两套渲染概念命名和职责容易混淆**

- `karst-editor-egui/src/render/`（源码/围栏/块绘制）与 `rendered/`（渲染态行内/表格/代码/命中/绘制）语义相近、目录名只差 `d`，新人阅读时容易混淆；“active/source block”与“inline rendered block”的切换条件散在 `source_block_id`、`reveal_state`、`layout.rs`。
- 建议：重命名概念并加模块文档，例如 `source_view/`（源码/活动块绘制）与 `rich_view/`（渲染态块绘制），或统一为 `paint/source.rs`、`paint/rich.rs`；同时把“块何时进入 source/rich 模式”的判定集中为一个纯函数 `presentation_for(block, cursor, selection, flags)`，并用表格测试覆盖。

**问题 C：`UiState` / 视图渲染文件过大，状态与渲染耦合**

- 体量：`state/tests.rs` 6,855 行、`view/tests.rs` 4,739 行、`state/actions.rs` 1,121 行、`notes_ui.rs` 1,164 行、`widgets.rs` 1,032 行。
- 影响：导航、审阅、合并冲突和编译迭代成本高；`UiState` 大量 `pub(crate)` 字段让模块可互相写状态，长期容易形成隐式不变量。
- 建议：
  - 把 `state/notes_ui.rs` 按弹窗拆分（属性/删除/设置），`actions.rs` 按域拆（notes/search/clip/ai/settings），`sidebar.rs` 拆成 `sidebar/{notes,tags,search,completion}.rs`。
  - 为派生数据建立只读选择器（例如 `SidebarModel::build(&note_list, &tags_filter, &collapsed)`），渲染函数只接受模型和回调，不在 UI 内做过滤/统计；这同时解决侧栏每帧重复计算问题。
  - 把 `state/tests.rs` / `view/tests.rs` 拆为 `tests/` 子模块（search、ai、notes、sidebar、table、comment/tag 等），共享 fixture 放到 `test_support`，降低单文件体量。

**问题 D：错误类型偏字符串化**

- `UiError::new(String)`、`ShellError::RendererInit { wgpu: String, glow: String }` 等以字符串承载错误，调用方无法区分可重试/用户输入/平台能力/IO；日志虽遵守脱敏规则，但诊断字段不结构化。
- 建议：在边界 crate 使用枚举错误（如 `SearchError`、`VaultError`、`RendererError`），保留 `Display` 中文消息；`UiState.error_message` 可以继续是展示字符串，但日志和重试判定使用结构化错误。

**问题 E：文档/阶段报告体量与漂移**

- 现状：Karst 文档约 5,400 行（Hortus 的 README+docs 约 600 行，另有精简 AGENTS.md），好处是决策可追溯，但本次评审已发现多处过期信息（crate 单测计数、M7c 报告中的旧总数、个别“已完成/未实现”描述需要同步）。
- 建议：`DESIGN.md` 作为唯一权威设计文档；把历史阶段报告移入 `docs/archive/` 或标“历史快照”；对易漂移的事实（测试数、crate 表、扩展矩阵）用脚本生成/校验，或在 CI 增加 `scripts/check-docs.sh`（检查断链、计数、`MARKDOWN-EXTENSIONS` 与 `ParseOptions` 字段一致性）。

## 3. 可扩展性评审

### 3.1 行内语法扩展

- 当前模型：`InlineStyle`（位标志）+ `InlineRunKind`（枚举）+ `MarkerInfo` + 各后处理器；`comments.rs`/`tags.rs`/`highlight.rs`/`footnote_ref.rs`/`reference.rs` 各自维护排除列表（例如是否跳过 Code/Math/WikiLink/Image/FootnoteRef/TaskListMarker/Comment/Tag）。
- 风险：新增一种语义 run 时，需要同步修改所有后处理器的排除集、`is_revealable`、renderer 的 `match`、`hit_test`/选区逻辑；任何一处遗漏都会导致“注释里的标签被识别”“标签里的 `==` 被高亮”等隐蔽错误。Hortus 用 `Kind::mask` 统一表达可叠加语义，并在 `reading` 层统一处理优先级，每个新语法只在少数位置登记。
- 建议：
  1. 抽出共享的 `inline::scan` 上下文：`fn protected_ranges(runs, source) -> Vec<Range<usize>>` 已存在（`protect.rs`），进一步把 `is_scannable`/优先级统一到 `scan` 层；所有后处理器只声明“我处理哪些 kind / 我保护哪些 kind”。
  2. 定义固定的后处理管线顺序（例如：代码/数学/图片/WikiLink 基础 → 注释遮蔽 → 标签 → 高亮 → 脚注 → 引用链接 → marker 元数据），写在模块文档并用测试验证组合顺序（注释覆盖标签、标签覆盖高亮等）。
  3. 增加“语义矩阵”测试：对每一对可嵌套语法（注释/标签/高亮/脚注/链接/代码/数学/WikiLink/图片）验证嵌套、跨 run、转义、未闭合场景；Hortus 有 `comments.rs`、`comments_scaling.rs`、`markdown.rs` 等专门回归集可参考测试维度（不复制代码）。

### 3.2 块类型与渲染扩展

- 当前新增块类型需修改：`BlockKind`、能力方法、`block/rules`、`parser`、`serialize/rules`、`layout`、`rendered/dispatch`、`paint`、`hit_test`、`render/block` 等，清单记录在 `MARKDOWN-EXTENSIONS.md`，但很多是手工 match。
- 建议：
  - 在 `karst-core` 用 `BlockCapabilities` 结构（是否文本容器/可换行/可检查/渲染路由/可编辑模式）集中描述块能力，`layout`、`input`、`rendered` 读取能力而非散落 `matches!`；新增块类型先补能力表，再实现渲染器。
  - 增加“扩展合规测试”：遍历 `BlockKind::ALL`（若补充 `ALL` 常量）验证每个 kind 的 `kind_tag`/`encode_kind_prefix`/序列化/解析/能力方法/路由有覆盖，避免未来新增块漏掉 serialize 或 hit test。
  - 渲染路由（`RenderRoute`）已存在，进一步把“块呈现模式（Source/Rich/Table/Image）”做成纯函数，减少 `EditorView` 内分支。

### 3.3 表格模型

- 当前表格是 `BlockKind::Table` 原始源码 + `parse_table` 行内 run + `rendered/table.rs` 网格布局 + `view/table_edit.rs` 单元格编辑；`escape_table_cell_pipes` 已放入 `karst-markdown`，但转义/反转义、对齐保留、CJK 宽度、行列操作仍分散。
- Hortus 参考：`table_model` 明确提供 `TableEditorModel`（无损解析、保留前缀/行尾/对齐/源码）、`TableAction`（插入/删除行/列、对齐、编辑源码）、单元格源码/显示映射、CJK 双宽对齐序列化，UI 只负责画网格和发 action。
- 建议：在 `karst-markdown` 建 `table_model`（纯函数、无 UI），至少覆盖：`parse`/`serialize`、单元格编辑转义/反转义、对齐行保留、`insert/delete row/col`、`set alignment`、CJK 显示宽度对齐；`karst-editor-egui` 只保留网格布局/命中/编辑器 overlay，通过命令批次提交到 `DocHandler`。这样表格动作可被命令面板、AI 提案（白名单扩展后）、测试复用。

### 3.4 格式化动作与命令体系

- 当前只有 `InlineKind`（Bold/Italic/Code/Link/Strikethrough/Highlight）与输入拦截（`# `、`- `、`1. ` 等）；没有统一块级格式化动作。
- Hortus 的 `FormatAction`/`FormatContext`/`FormatEdit` 把“当前选区/上下文 → 替换范围/新选区”做成纯函数，并驱动格式工具栏。
- 建议：在 `karst-markdown` 或 `karst-editor` 增加纯 `FormatAction`/`FormatContext`（标题 1–6、段落、粗/斜/删除/高亮/行内代码/行内公式/链接/Wikilink/列表/任务/引用/Callout/代码块/数学块/表格/分隔线），映射到 `karst_core::Command` 批次；`karst-ui` 命令面板/快捷键/未来工具栏只负责触发动作。这样保持单一撤销/journal 语义，也避免在 UI 重复拼 Markdown 文本。

### 3.5 链接与知识层

- 当前 `open_wikilink` 在 `karst-ui` 按 note title/id 匹配，点击标准 Markdown 链接无动作，无标题/行号锚点、无嵌入 `![[...]]`、无反链/大纲；正文标签虽已并入 `NoteSummary.tags`，但无层级导航/点击筛选。
- Hortus 将 `hortus-links` 独立为纯文本知识图谱：链接/反链/层级标签/重命名改链/源链接（`#L42` 行号、heading fragment、percent-decoding、`file://`）；UI 只接收 `on_open_link(target, heading)`/`on_open_uri` 回调。
- 建议：先做纯 `links` 模块（解析 WikiLink/Markdown link/autolink/file link 的 target+anchor、标题大纲、标签层级），再做 UI 回调与点击；后续再加反链/重命名改链（需要改变文件写入事务，谨慎分阶段）。

### 3.6 搜索与索引

- 当前 `Intent::Search { query, request_id, allowed_note_ids }` + `IndexDb::search_with_filter` 先过滤再 LIMIT 50 的设计正确；UI 侧 `SearchQuery` 解析 `@笔记本`/`#标签` 逻辑集中在一个新模块，可继续复用。
- 风险：白名单来自 UI 的 `note_list`（与 index 可能短暂不一致）；没有取消任务（只有 request_id 丢弃旧结果）；没有 snippet 命中高亮；搜索每帧 clone 结果；正文标签提取在 `list_notes` 中全量重解析。
- 建议：
  - 将搜索查询解析/匹配下沉到共享纯模块；在 index 中增加 tags/notebook 或通过稳定 note 元数据表做过滤，避免大库白名单 IN 参数量问题。
  - 引入 `SearchCancellation`/generation（Hortus 的 `SearchCancellation` 设计），允许后台搜索取消；snippet 返回高亮区间（起始/长度）而不是只给纯文本。
  - 正文标签改为轻量扫描器或按文件 hash 缓存，避免每次列表刷新全量解析。

## 4. 可读性评审

### 4.1 做得好的地方

- 模块顶部基本都有中文 `//!` 说明设计约束/边界（例如 `inline/mod.rs`、`view/mod.rs`、`renderer.rs`、`search_query.rs`），命名总体清晰；`BlockKind`/`InlineStyle`/`ParseOptions` 等类型带文档注释。
- 测试与实现分离在多数模块已做到（`*_tests.rs` 或 `tests.rs`）；核心不变量（AI 标记、命令校验、字符偏移、输入拦截）都有针对性测试。
- 文档解释了大量“为什么”，不是只写“做什么”。

### 4.2 可读性问题与建议

1. **`render/` vs `rendered/` 命名**（见 §2.3 B）：建议重命名或至少在 `lib.rs` 顶部加架构图/表格说明两个目录的职责，避免新读者混淆。
2. **坐标系统一**：全仓库混用 char offset（大多数编辑器/hit test）与 byte offset（部分 markdown 内部/html 转换）；最近 `protect.rs`、`comments.rs`、`tags.rs` 都使用 char 偏移并依赖“源码 char 索引”，需要在模块文档中明确约定，并尽可能提供 `SourceOffset` 类型或辅助函数，避免新增代码时混用导致中文/emoji 边界 bug。
3. **重复布尔/排除列表**：`highlight.rs`、`footnote_ref.rs`、`reference.rs` 的 `is_scanable` 几乎逐字重复；`markers.rs`、`tags.rs`、`comments.rs` 还各自判断受保护 kind。建议抽到 `inline/protect.rs` 的 `is_scannable(run)` 或 `protected_ranges` 复用，减少新增语法漏改。
4. **巨型测试文件**（见 §2.3 C）：按功能拆目录模块，测试名保持“行为 + 预期”，减少测试间共享大 helper；避免一个 fixture 改动导致上千行测试一起重编译/审阅。Hortus 的测试按行为域拆成 `tests/markdown.rs`、`tests/comments.rs`、`tests/reading_randomized.rs`、`tests/format.rs` 等，可参考其组织方式而非代码。
5. **文档体量与漂移**：见 §2.3 E；建议把 `DESIGN.md` 的易变数字（测试计数、crate 行数/单测数）改为脚本生成或移除，把历史报告归档；给 docs 增加断链和关键计数检查。
6. **魔法字符串/用户文案**：Toast/错误/标签过滤提示多为内联中文字符串；短期可保留，但若要支持测试稳定/未来 i18n，建议用户文案集中到 `messages`/常量（Hortus 有 i18n 表可参考思路，不强求当前引入）。
7. **函数长度**：`render_sidebar`/`render_tags_section`/`render_notebook_tree`、`render/paint` 路径和 `state/render.rs` 主渲染函数较长，建议抽取 `render_*` 子函数与 view-model 结构，降低单函数分支数和借用冲突。

## 5. Markdown 编辑器功能对比与建议

| 功能 | Karst | Hortus | 建议 |
|---|---|---|---|
| 基础 Markdown/块编辑 | 完整块模型 + 行内渲染 + 源码块回退 | 同类更完整 | 保持，继续补边界测试 |
| 注释 `%%` / HTML | 已实现隐藏/活动块灰色/源码保留 | 阅读隐藏、跨行/保护/callout 头部处理更细 | 补 callout 头部注释、注释占位提示 |
| 正文 `#标签`/层级标签 | 已实现解析/渲染/并入笔记标签 | 层级标签图谱、标签面板、重命名改链 | 下一步做标签点击筛选、层级树/只读展示、后续图谱 |
| 表格 | 网格/单元格编辑/`|` 转义 | 无损模型 + 行列/对齐工具栏 + CJK 对齐 | 抽 `table_model`，补 action/对齐/源码对齐 |
| 链接/锚点/嵌入 | `[[Page|Alias]]` 点击/补全 | 标准链接、`[[note#heading]]`、`![[embed]]`、`#L42` 行锚、反链 | 先做标准链接+标签点击+锚点解析；嵌入/反链 P2 |
| 数学 | 源码降级 | RaTeX 原生排版 | 需单独依赖决策；先改善源码显示/预览 |
| Mermaid/图表 | 无 | 22 类原生布局 + 缩放/导出 | 独立大 milestone，不跟随本轮 |
| 代码高亮/代码块编辑 | 轻量词法高亮 + 围栏编辑入口 | 多语言 lexer、原位编辑器、分级防抖 | 先缓存/防抖；后续补语言与围栏无损模型 |
| Callout | 5 种 GFM alert | 类型/标题/注释头部等 | 后续支持标题/折叠，保持 GFM 兼容 |
| 脚注/引用/Wikilink 补全 | 已实现点击跳转/Alt+Left/`[[` 补全 | 同类 + 知识图谱 | 保持，补大纲/链接提示 |
| 格式动作 | 行内快捷键 6 种 | 全量 `FormatAction` + 工具栏/上下文 | 抽纯 FormatAction；命令面板/快捷键优先 |
| 文内查找替换 | 无 | 单编辑器/阅读跨段查找替换、高亮上限 | **高价值补齐** |
| 大纲/反链/标签面板 | 无（右侧仅 AI 面板） | 大纲/反链/标签/搜索面板 | 大纲优先（右侧面板加 tab），反链后续 |
| 阅读/源码/实时预览模式 | 单 WYSIWYG + 源码回退块 | 阅读/实时预览/源码三态、分栏 | 暂不照搬；若长文阅读需求上来再做只读模式 |
| 剪藏/AI 提案/冲突处理 | 有完整闭环 | 有 Agent/快照，但与 Karst 场景不同 | 保持 Karst 差异化优势 |

### 5.1 优先功能补齐顺序

- **P0（编辑体验直接痛点）**：
  1. 标准 Markdown 链接可点击 + 悬停目标提示；`#标签` 可点击筛选；
  2. 文内查找替换（`Ctrl/Cmd+F`，高亮/下一处/替换全部；与现有搜索框区分）；
  3. 搜索结果键盘导航 + 命中高亮 + `@/#` 过滤 chip；
  4. 源码块渲染缓存、侧栏缓存/虚拟化、图片后台解码。
- **P1（Markdown/编辑器完整度）**：
  1. 表格无损模型 + 行列/对齐动作/对齐序列化；
  2. 统一 `FormatAction` + 命令面板/可选底部格式栏；
  3. 大纲面板（标题导航/scroll-spy）；
  4. WikiLink 锚点/嵌入（先只读预览/跳转）、代码块复制/语言入口。
- **P2（Hortus 级大项）**：
  1. 反链/标签图谱/重命名改链；
  2. 数学排版（依赖/字体/体积决策）；
  3. Mermaid 图表（独立 crate/引擎/导出，工作量最大）；
  4. 阅读/实时预览/Source 三态与分栏（产品体验定位决定）。

## 6. 编辑体验与渲染交互评审

### 6.1 渲染性能：与 Hortus 对照

- **源码块每帧重排**：Hortus 通过 `ParsedDoc` 按 revision/mode 缓存、阅读模型后台准备、原生控件绘制降低每帧成本；Karst 的 `rendered_paints` 只覆盖 Inline/Table，CodeBlock/MathBlock 等 SourceOnly 块在 `paint_block` 中每帧重建 galley、代码块每帧重新词法高亮。
  - 建议：缓存 key = 块内容 hash + lang + 宽度 + 字体/行高 + 调色板；把 `RenderedPaint` 扩展或增加 `SourcePaint` 缓存；代码高亮可参考 Hortus 的分级防抖（≤8KB 即时、≤32KB 45ms、≤128KB 180ms，仅编辑态需要防抖）——Karst 编辑代码块时可按体积防抖，缓存命中时零开销。
- **侧栏每帧重建**：Hortus 用原生虚拟化列表 + 异步面板查询；Karst 在 `render_sidebar` 中每帧 clone/过滤/分组全部笔记并创建所有行控件，标签计数每帧重算。
  - 建议：按 `note_list` revision/`tags_filter` 缓存 `SidebarModel`（分组、计数、唯一标签/笔记本）；笔记树扁平化后 `show_rows` 虚拟化；搜索补全候选缓存；搜索结果避免每帧 clone。
- **图片同步解码**：Hortus 在 `prepare_reading_note_bg` 等工作线程准备媒体/公式/图表；Karst `load_image` 在布局/绘制路径同步读文件+解码+缩放+上传纹理。
  - 建议：`ImageState::Loading` + 后台线程解码/缩放，完成事件回主线程上传纹理并请求重绘；内存/缓存按路径+mtime 失效；行内图片后续补缩略图。
- **Reveal 每帧重解析**：Hortus 的实时预览按行 tag 对称差量更新（`live_preview.rs`），不重建整块；Karst `RevealState::compute` 每帧对光标块 `parse_inline`。
  - 建议：缓存 `(block_id, text_hash, cursor_offset)` 的 reveal 结果，或复用布局阶段的 run 列表；只在文本/光标/焦点变化时重算。
- **代码块/表格/数学源码布局**：长代码块滚动或光标闪烁时，应采用缓存/防抖；表格单元格列宽测量可缓存（按表文本 hash），避免重复 `layout_no_wrap`。

### 6.2 交互缺口

1. **链接/标签**：标准 Markdown 链接不可点击、无 hover 目标提示；`#tag` 不可点击筛选；属性弹窗不展示正文标签（只读）。
2. **搜索**：无结果键盘导航/命中高亮/过滤 chip；取消任务缺失；搜索关闭/清空路径不明确；无搜索历史（可选）。
3. **表格**：末格 Tab 直接退出而不是追加行；无行列增删/对齐入口；单元格单行编辑；可参考 Hortus `TableAction` 工具栏做成右键菜单/快捷键/命令面板。
4. **代码块**：无复制按钮/更明显语言选择/折叠；无原生围栏无损编辑模型（Hortus `FencedCodeModel` 保留反引号数量、缩进、info string、CRLF，并在正文出现冲突围栏时自动扩容）；Karst 可先做缓存/复制/语言入口，围栏模型按需做。
5. **数学/Callout**：数学仅源码显示；Callout 仅 5 类固定类型、无折叠/自定义标题。
6. **复制语义**：当前整块复制输出 Markdown 源码（会包含隐藏注释/标记），部分选区复制源码切片；建议明确“复制 Markdown”与“复制纯文本”两种语义或至少在帮助中说明。
7. **大纲/导航**：长文档无目录/标题跳转；右侧面板目前仅 AI 标签页，建议先加“大纲”页。
8. **注释可见性**：非活动块隐藏注释导致纯注释段落显示空白；建议加淡色占位/点击揭示（同时保留源码复制语义）。
9. **行内图片**：仍只显示 alt 文本；块图片缺少点击查看/打开文件/复制图片（至少块级图片选中可复制 Markdown 源码）。
10. **焦点/键盘可达性**：搜索补全有 ↑↓/Enter/Tab/Esc，但搜索结果、标签列表、命令面板以外区域缺少统一键盘导航；建议按“列表型控件统一 Up/Down/Enter”补齐。

## 7. 测试与工程流程评审

- **优势**：928 个测试、fmt/clippy `-D warnings`、离线约束、随机 roundtrip、基准基线、报告模板；涉及 AI 确认/剪藏安全/字符边界/撤销等高风险边界均有测试。Hortus 的 `comments.rs`、`comments_scaling.rs`、`reading_randomized.rs`、`format.rs`、`linux_adapter_contract.rs` 展示了“语义组合/规模/跨端契约”测试的组织方式，值得借鉴维度。
- **建议**：
  1. **性能回归**：为侧栏 1000 篇笔记/1000 标签、长文档滚动、可见长代码块重绘、大图片解码、`list_notes` 标签提取、注释/标签复杂组合增加基准或计时断言（现有 `karst-bench` 扩展场景）；至少记录基线，防止每帧重复工作回归。
  2. **语义矩阵测试**：注释/标签/高亮/脚注/链接/代码/数学/WikiLink/图片的嵌套、转义、未闭合、跨行、表格单元格组合；当前已有基础用例，可补 `comments_scaling` 式规模/随机测试。
  3. **跨端/适配契约测试**：Karst 的 `karst-app`/`karst-shell`/UI 已有很多测试，但 Windows/UOS/IME/真实窗口/真实剪藏仍是手工验收；可补“平台无关适配器契约测试”（如 Backend 事件/错误映射）并在 CI 增加 Windows 交叉编译检查（不运行窗口）。
  4. **文档 CI**：检查 `MARKDOWN-EXTENSIONS` 与 `ParseOptions` 字段一致、断链、过期测试计数；减少本次已发现的漂移。
  5. **测试拆分**：见 §4.2，按领域拆测试模块，缩短单文件长度和审阅成本。

## 8. 分阶段改进路线（建议）

### 阶段 A：低风险清理与度量（1–2 天量级）
- `render/`/`rendered/` 命名与模块文档整理；抽公共 `inline` 扫描/保护谓词，消除重复排除列表。
- 拆 `state/notes_ui.rs`、`state/actions.rs`、`sidebar.rs` 与三个超大测试文件；加文档计数/一致性检查。
- 补充性能基准场景与基线条目（代码块重绘、侧栏大列表、图片解码、`list_notes` 标签提取）。

### 阶段 B：渲染性能（直接可感知）
- 源码块（Code/Math/Table 源码等）galley/高亮缓存，代码块按体积防抖。
- `RevealState` 缓存；侧栏 `SidebarModel` 缓存 + 笔记树虚拟化；去掉每帧搜索结果 clone。
- 图片后台解码/缩放 + `Loading` 占位；正文标签提取改轻量扫描或按 hash 缓存。

### 阶段 C：Markdown/编辑体验补齐
- 标准链接点击/悬停目标、`#标签` 点击筛选、属性弹窗正文标签只读展示。
- 文内查找替换（跨块/选中高亮/替换全部，注意与全局搜索区分）。
- 表格无损模型与行列/对齐动作、CJK 对齐序列化；统一 `FormatAction` 接入命令面板/快捷键（可选格式工具栏）。
- 搜索结果键盘导航/命中高亮/取消与代际管理；大纲面板。
- WikiLink heading/行号锚点解析与跳转（先做点击，不做嵌入渲染）。

### 阶段 D：Hortus 级大项（需单独决策）
- `![[嵌入]]`/`[[note#heading]]` 完整语义、反链、层级标签图谱与重命名改链。
- 数学排版（RaTeX/等价方案；依赖、字体、体积、离线缓存需确认）。
- Mermaid 图表（独立 crate/引擎，22 类布局/缩放/导出，工作量与依赖最大）。
- 阅读/实时预览/源码三态与分栏；若目标仍是单窗口轻量编辑器，可只做只读预览与大纲，不引入多端/分屏/dock/Vim。

## 9. 不建议照搬的 Hortus 设计

- **多端原生前端 + FFI**：macOS AppKit/SwiftUI、GTK4、Android Compose、TUI 四端 + UniFFI；Karst 的 egui 单代码库在 UOS/信创/Windows 跨端上更经济，除非明确要做多端旗舰。
- **Mermaid/RaTeX/大量内置字体**：会显著增加依赖、体积、编译时间与离线构建约束；需用户确认后再立里程碑。
- **Tabs/分屏/dock/Vim 模式/完整知识图谱**：属于产品范围扩张，不是本轮质量优化的必要组成。
- **AGPL 代码**：只能参考设计与行为，不可直接复制。

## 10. 验收建议（可直接作为后续 PR/里程碑的检查表）

- **性能**：1000 笔记/1000 标签侧栏滚动无可感知卡顿；可见长代码块滚动/编辑时单帧无重复高亮（缓存命中）；大图首次出现不阻塞 UI 事件循环；输入/滚动帧时间不因条目数线性增长。
- **扩展性**：新增一种行内语法只需新增/修改解析规则与渲染样式，不需要改 5 个后处理器的排除列表；新增块类型有编译期能力表 + 扩展合规测试。
- **Markdown/交互**：标准链接可点击且不干扰光标编辑；`#标签` 可筛选；文内查找替换覆盖跨块选区；表格行列/对齐操作可撤销并走 journal；搜索支持取消、键盘导航和摘要高亮。
- **质量门禁**：`./scripts/ci.sh` 全绿；新增语义矩阵/性能基准；文档计数与索引校验通过；无未确认新依赖。

---

**一句话建议**：保留 Karst 现有的块模型、命令/撤销/AI/剪藏优势，把 Hortus 的“纯语义与准备层、后台工作、虚拟化/缓存、完整编辑交互面”逐层引入；先做阶段 A/B（结构与性能），再做阶段 C（查找替换、表格/格式动作、链接/标签交互、大纲），阶段 D 再谈公式/图表/嵌入/反链。
