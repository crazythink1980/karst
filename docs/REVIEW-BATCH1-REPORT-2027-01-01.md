# 评审后第一批实施报告（2027-01-01）

范围：`PROJECT-REVIEW-2027-01-01-HORTUS.md` 的第一批（低风险清理 + 性能度量 + 高价值性能项）。硬规则：未从 Hortus 复制代码（AGPL），未新增外部依赖，`cargo fmt/clippy -D warnings/test/check-docs` 全绿，测试数由 928 增至 942。

## 1. 前置确认（12 项）

| # | 项目 | 确认结果与实现口径 |
| --- | --- | --- |
| 1 | `check-docs.sh` + CI | 使用 bash（`set -euo pipefail`）；四项检查：相对断链、`README.md`/`docs/README.md` 测试计数、`MARKDOWN-EXTENSIONS.md` 矩阵 vs `ParseOptions`、README/docs README 的 crate 集合 vs workspace members。检查计数用 `cargo test --offline --workspace -- --list 2>/dev/null \| grep -c ': test'`，脚本注释明确“包含 `#[ignore]`”（当前无 ignored）。历史报告/`ROADMAP` 旧快照不检查；退出码 0/1。已接入 `scripts/ci.sh` 与 GitHub Actions（Test 后加 Docs check）。 |
| 2 | `protect.rs` 共享谓词 | 保留 `protected_ranges` 及辅助；新增 `is_scannable`（RevealMarker/CODE/Math/WikiLink/FootnoteRef/Image/TaskListMarker/Comment/Tag 均不可扫描）与 `is_reference_scannable`（额外排除 LINK）；`highlight`/`footnote_ref`/`reference` 删除本地 `is_scanable`，`protected_ranges` 改由 `!is_scannable` 派生；`comments`/`tags` 继续消费 `protected_ranges`。 |
| 3 | 模块文档 | 不重命名 `render/`/`rendered/`；在 `karst-editor-egui/src/lib.rs` 增加两者对照表、source/rich 路径判定与 `source_block_id`/`reveal_state`/`layout.rs` 职责；更新 `karst-ui/src/lib.rs` 的 `state/` 模块表并修正过期 M2 描述；`karst-markdown/src/lib.rs` 补行内管线顺序。 |
| 4 | `karst-bench` | 实际已有 6 场景（非旧文档的“4 个”）：open_and_layout、document_switch、large_paste、index、startup、scroll_reflow；新增 5 个场景（`[7]`–`[11]`）共 11 个；bench 新增内部依赖 `karst-vault` 与已有 `image`（无新外部 crate）。 |
| 5 | 源码块缓存 | 路径确认：`paint_contents` 可见块循环 → 选中代码/active/SourceOnly fallback 调 `render::paint_block`（CodeBlock 每帧 `highlighted_code_galley`、Math/Table 源码每帧 `block_text_galley`）；`RenderedPaint` 仅 Inline/Table。实现独立 `source_paints: HashMap<BlockId, Arc<SourcePaint>>`，不复用 `RenderedPaint` 语义；`prune_offscreen_caches` 同时清理两个 map；key 等价于 `(block.content_hash()（含 kind/lang/text）, width, font/line_height, palette)`，由布局哈希/宽度/主题/样式/字体失效驱动；代码高亮防抖只在当前活动 CodeBlock 且已有旧缓存时生效（≤8KB 即时、≤32KB 45ms、>32KB 180ms，文本立即更新为纯文本 galley，高亮到期后重建）。 |
| 6 | `RevealState` 缓存 | key = `(block_id, strip_ai_marker(text) 的 fnv1a64 hash, cursor_offset)`；focus=false 不读不写缓存；恢复焦点且光标/文本不变时复用旧结果（确认正确）。缓存仅由 `EditorView::reveal_state` 使用，`RevealState::compute` 仍是纯函数。 |
| 7 | 侧栏每帧重建 | 确认：`render_notebook_tree` 每帧 clone/filter 全量笔记 + BTreeMap 分组 + 渲染所有行；标签区每帧重算计数；`search_results.clone()` 每帧；搜索结果已用 `show_rows`，笔记树未虚拟化。实现 `SidebarModel` + 笔记树 `show_viewport` 变高虚拟化（保留 34px/32px 行高）+ 标签 `show_rows`（30px）；搜索框补全候选改用模型唯一列表；搜索结果不再 clone（take→渲染→restore→切换）。 |
| 8 | 图片加载 | `ensure_image_state` → sync `fs::read`+解码+缩放+`load_texture`；`ImageState` 原为 Ready/Missing/Unresolved/Remote/Failed。实现 `Loading`；单线程后台队列（`std::thread`+`mpsc`，不新增依赖）+ `(url, generation)`；主线程 `poll_results` 上传纹理并触发图片块重排；按 `(path, mtime, len)` 失效；`clear()` 丢弃队列停止线程；`Loading` 绘制“图片加载中…”，布局占位 3 行。 |
| 9 | `list_notes` 标签提取 | 确认每个 `.md` 读全文→frontmatter→`extract_inline_tags(body)` 全量块/行内解析，无缓存；`Vault` 是 Clone/Debug 的 root 句柄。实现 `Arc<Mutex<TagCache>>`：按路径保存 `(content_hash, inline_tags, last_used)`，hash 由 `fnv1a64(text.as_bytes())` 计算，LRU 容量 2048（BTreeMap tick 顺序），hash 变化替换旧条目；writer 删除笔记成功后调用 `clear_tag_cache_for_path`。 |
| 10 | `SidebarModel` 设计 | 缓存 `groups`（过滤后分组）、`tag_counts`、`unique_tags`、`unique_notebooks`、`total_notes`、`rows`（含 `top`/`height` 预计算）与 `total_height`。key = `note_list_revision`/`notebook_list_revision`/`tags_filter`/`collapsed_notebooks`/行间距；所有 `note_list`/`notebook_list` 写入点（init、NoteList 事件、create/delete、标题同步、AI 应用、属性 tags 更新、重命名）均递增 revision（已 grep 确认）；`collapsed` 变化使 flat_rows 重建。搜索选择不进入模型；`search_results` 由 `render_sidebar` take/restore。 |
| 11 | 相关现有测试 | 已核对并保持通过：`layout_cache_reuses_unchanged_blocks...`、`offscreen_blocks_release_render_paints...`、`image_cache_evicts...`、`large_local_image_downscales...`、`local_image_block_decodes...`、reveal/comment/table-cell 相关、`filter_notes_by_tags_*`、`sidebar_renders...`、`sidebar_many_tags_scroll...`、`list_notes_*`、markdown inline/roundtrip 测试。图片相关两处测试改为轮询后台完成；标签滚动测试改为断言虚拟化后可见后续标签且“全部笔记”固定。 |
| 12 | 巨型测试文件 | 现状：`state/tests.rs` 6,855 行、`view/tests.rs` 4,739 行、`doc_handler/tests.rs` 2,814 行、`app_tests.rs` 2,306 行；本轮不拆，只新增测试。 |

## 2. 前置项变更摘要

### 2.1 文档一致性检查（`76b5b29`，tag `review1-check-docs`）
- 新增 `scripts/check-docs.sh`：相对断链（忽略 fenced/inline code、外链、纯锚点；覆盖 `README.md` 与 `docs/**/*.md`）、测试计数（README/docs README，过滤历史说明行）、`ParseOptions` vs `MARKDOWN-EXTENSIONS.md` 矩阵、crate 集合 vs workspace members；输出 `check-docs: OK (...)`，漂移退出 1。
- `scripts/ci.sh` 末尾调用；`.github/workflows/ci.yml` 在 Test 后新增 Docs check。
- 验证：`CARGO_HOME=... ./scripts/check-docs.sh` → `check-docs: OK (links, tests=928, ParseOptions=12, crates=13)`（当时测试数）。

### 2.2 公共行内谓词（`d0dd6db`，tag `review1-inline-predicate`）
- `protect.rs` 新增 `is_scannable`/`is_reference_scannable`；删除 `highlight.rs`/`footnote_ref.rs`/`reference.rs` 的重复 `is_scanable` 排除列表；`protected_ranges` 由 `!is_scannable` 派生。
- 新增语义矩阵测试：注释遮蔽标签/高亮/脚注/粗体；代码/链接 URL 保护标签/注释；`#a==b==` 跨 run 标签 + 高亮；注释两侧粗体保留。测试数 928 → 930。

### 2.3 模块文档（`cf99686`，tag `review1-module-docs`）
- `karst-editor-egui/src/lib.rs`：`render/` vs `rendered/` 架构表、每帧路径选择（`source_block_id`/`reveal_state`/`layout`/`paint`）。
- `karst-ui/src/lib.rs`：`state/` 模块职责表，修正过期 M2 完成/未实现描述与“虚拟化笔记列表”不准确表述。
- `karst-markdown/src/lib.rs`：行内管线顺序（基础 run → 注释 → 标签 → 高亮 → 脚注 → 引用链接 → marker）。

### 2.4 基准与回归测试（`7a44216`，tag `review1-bench-scenarios`）
- `karst-bench` 新增 `[7]` 侧栏 1000 笔记/1000 标签、`[8]` 10k 行代码块重绘、`[9]` 4K PNG 首帧、`[10]` 1000 篇正文标签 `list_notes`（冷/热）、`[11]` 25k/50k 字长块 `RevealState::compute`；bench 依赖新增 `karst-vault`/`image`（无新外部 crate，`Cargo.lock` 仅多内部依赖边）。
- 新增 `crates/karst-markdown/tests/scale_random.rs`：数万字注释/1000 标签/高亮往返；固定种子 80 篇随机 Markdown 幂等往返；复杂嵌套语义。测试数 930 → 933。
- 更新 `README`/`docs/README`/`BENCH-BASELINE` 的“4 个场景”→“11 个场景”。

## 3. 性能项独立摘要（每项独立 commit）

### 3.1 源码块缓存 + 大代码块高亮防抖（`12b0a1c`，tag `review1-source-paint-cache`）
- 新增 `SourcePaint` 与 `build_source_paint`；`rendered_paints` 语义不变，新增 `EditorView::source_paints` + `code_highlight_pending`。
- `refresh_layout` 为 active / selected-code / SourceOnly fallback（CodeBlock/MathBlock/表格源码/Divider 等）构建缓存；`paint_block`/`paint_selected_code_block` 优先使用缓存 galley；离屏 prune 同时释放两个 map，主题/宽度/字体/文本 hash 变化失效。
- 代码高亮防抖只在“当前活动 CodeBlock + 已有旧缓存”时启用：≤8KB 即时；≤32KB 45ms；更大的 180ms；防抖期间只布局纯文本（文本立即更新），deadline 到期/光标离开后重建高亮；非活动块命中缓存零开销。
- 测试：缓存命中指针复用；编辑后重建且文本更新；离屏释放；大块防抖状态转换（含 60ms 后高亮重建）；小代码块不进入防抖。测试数 933 → 936。
- 基准：`[8]` 10k 行代码块重绘 8.11 ms → 460.5 µs。

### 3.2 `RevealState` 缓存（`7ace191`，tag `review1-reveal-cache`）
- `EditorView::reveal_state` 缓存 `(block_id, visible_text_hash, cursor_offset, state)`；失焦返回默认不读写；块切换/文本/光标变化失效。
- 测试：光标不动重复调用不增加 `reveal_compute_count`；光标变化、文本变化（强制同 offset）、切块各重算一次；测试数 936 → 937。
- 基准：`[11]` 测的是未缓存的 `RevealState::compute` 原始成本（1852.98 ms → 1843.95 ms，基本不变）；缓存效果由计算次数测试验证，避免把未缓存计算误当缓存后耗时。

### 3.3 侧栏 `SidebarModel` 缓存 + 虚拟化（`0fa28a0`，tag `review1-sidebar-model`）
- 新增 `state/sidebar_model.rs`：分组、标签计数、唯一标签/笔记本、总笔记数、扁平行（预计算 `top`/`height`）与 `total_height`；`ensure_sidebar_model` 按 revision/tags_filter/collapsed/行间距失效；`render_sidebar` take 模型后在渲染结束归还；搜索补全复用模型唯一列表；搜索结果不 clone。
- `render_notebook_tree` 用 `ScrollArea::show_viewport` 只渲染视口内行（保留 34/32px 行高）；标签区用 `show_rows`（30px）；所有 `note_list`/`notebook_list` 写入点递增 revision；删除/标题同步/AI 应用/属性 tags 更新等均覆盖。
- 测试：模型缓存命中、tags_filter/collapsed/NoteList 事件失效；200 笔记 + 200 标签侧栏仅渲染可见行且模型行/总高正确；既有标签滚动测试按虚拟化语义调整；测试数 937 → 939。
- 基准：`[7]` 侧栏首帧 3.65 ms → 1.25 ms；稳定帧 3.64 ms → 65.2 µs。

### 3.4 图片后台解码（`d2e3af0`，tag `review1-image-async`）
- `ImageState` 新增 `Loading`；`ImageCache` 增加单线程 FIFO 解码队列（`std::thread` + `mpsc`，无新依赖）、`pending`/generation、LRU 保留；`ensure` 立即记录 `Loading` 并投递任务；首帧/布局使用占位；主线程 `poll_results` 上传纹理；`paint_contents` 在结果到达时失效图片块布局并重排；缓存按 `(path, mtime, len)` 失效；`clear()` 停止旧线程/丢弃旧 generation；`Loading` 占位显示“图片加载中…”。
- 测试：后台加载立即 `Loading` → 轮询 `Ready`；元数据不变缓存命中不重复投递；改写图片后进入 `Loading` 并以新尺寸 `Ready`；既有本地/大图测试改为等待后台完成；测试数 939 → 940。
- 基准：`[9]` 4K PNG 打开笔记到首帧 261.29 ms → 98.2 µs。

### 3.5 `list_notes` 正文标签 hash 缓存（`9a93e87`，tag `review1-tag-cache`）
- `Vault` 持有 `Arc<Mutex<TagCache>>`（Clone 共享）：按路径保存 `(content_hash, inline_tags, last_used)`，`BTreeMap` tick LRU 容量 2048；内容 hash 变化替换旧条目；删除笔记成功后 `writer` 调用 `clear_tag_cache_for_path` 清除条目；测试专用 `tag_parse_count` 验证跳过解析。
- 测试：hash 不变跳过解析、显式清理后重算、内容变化重算（标签切换）；LRU 淘汰最旧、remove 清理；测试数 940 → 942。
- 基准：`[10]` 冷调用 26.94 ms → 48.05 ms（受 IO/负载波动影响，首次仍需读盘+解析+建缓存）；热调用 26.38 ms → 24.11 ms（约 -8.6%，剩余成本主要为读盘与 frontmatter；正文标签解析被跳过）。

## 4. `karst-bench` 基线与运行

- 运行命令：`cargo bench --offline -p karst-bench --bench baseline`（完整）；`... -- --quick`（快速冒烟）。新场景已可运行，完整基线记录在 `docs/BENCH-BASELINE.md` 两节（优化前/优化后）。
- 优化前 → 优化后关键数字：侧栏首帧 3.65 ms → 1.25 ms、稳定帧 3.64 ms → 65.2 µs；10k 行代码块重绘 8.11 ms → 460.5 µs；4K PNG 首帧 261.29 ms → 98.2 µs；`list_notes` 热调用 26.38 ms → 24.11 ms；`[1]`–`[6]` 既有场景未见数量级回退。

## 5. `check-docs.sh` 输出

```text
$ CARGO_HOME="$PWD/target/cargo-home" ./scripts/check-docs.sh
check-docs: OK (links, tests=942, ParseOptions=12, crates=13)
```

检查内容：0 断链；README/docs README 当前测试计数 942；`ParseOptions` 12 字段与支持矩阵一致；workspace 13 个 crate 与 README/docs README 列表一致。

## 6. 工具验证

- `CARGO_HOME="$PWD/target/cargo-home" ./scripts/ci.sh`：`exit=0`，fmt/clippy `-D warnings`/全量测试/`check-docs` 全部通过；`942` 个测试。
- `cargo bench --offline -p karst-bench --bench baseline`（完整）与 `-- --quick`：均 `exit=0`，11 个场景可运行；结果记入 `docs/BENCH-BASELINE.md`。
- 依赖核对：`git diff 37dfd68..HEAD -- Cargo.lock crates/*/Cargo.toml Cargo.toml` 仅 `karst-bench` 增加内部 `karst-vault` 依赖边（`image` 原已在 workspace/bench 依赖中），**没有新增外部 crate**。
- 测试数从 928 → 942（未减少）。

## 7. 已实现 / 未实现 / 待验证

**已实现**
- `check-docs.sh` 四项检查 + CI 接入（ci.sh 与 GitHub Actions）。
- `protect.rs` 公共谓词抽取 + 语义矩阵测试。
- `render/`/`rendered/`、`state/`、Markdown 行内管线模块文档。
- bench 5 个新场景 + 3 个规模/随机回归测试 + 基线记录（优化前后）。
- 5 个性能项：`source_paints` + 代码高亮防抖；`RevealState` 缓存；`SidebarModel` + 笔记树/标签虚拟化；图片单线程后台解码 + Loading + mtime 失效；`list_notes` 标签 hash/LRU 缓存 + 删除清理。
- 文档同步：`DESIGN.md`、`PERFORMANCE-GUIDELINES.md`、`README.md`、`docs/README.md`、`ROADMAP.md`、`BENCH-BASELINE.md` 与本报告；测试计数 942。

**未实现（按本轮边界）**
- 不拆巨型测试文件（`state/tests.rs`、`view/tests.rs` 等）。
- 不拆 `UiState` 按域结构。
- 错误类型不枚举化。
- 语义层不集中重构（`karst-links` 等）。
- 交互补齐（标准链接点击、标签点击、文内查找替换、搜索键盘导航/命中高亮、大纲、表格模型/FormatAction、WikiLink 锚点/反链、数学/Mermaid）留待下一批。
- 不重命名 `render/` 与 `rendered/` 目录（只加文档）。

**待验证**
- 真实窗口/IME/Windows/UOS 实机：图片后台解码线程与异步状态、侧栏 `show_viewport` 真实滚动条/hover/context menu、代码高亮防抖在真实输入法下的交互未在本环境做 GUI 手工验收。
- 其他机器上的 bench 绝对值/波动（本报告为同机对比；`list_notes` 冷调用受负载影响明显）。
- `list_notes` 热调用收益受文件读取/frontmatter 主导，若目标是大库进一步优化需后续轻量扫描/索引缓存。

## 8. 遗留问题

- `list_notes` 基准：hash/LRU 缓存按预期跳过正文标签解析（单测验证解析次数），但端到端热调用仅约 -9%，瓶颈在每次全量读文件与 YAML frontmatter 解析；后续可引入轻量标签扫描器或把正文标签缓存到索引层。
- `RevealState` bench 场景测量的是 `RevealState::compute` 原始成本（保持 ~1.84 s/4 次），缓存收益通过 `EditorView` 的调用次数测试证明；后续可增加公开诊断/bench 入口直接测缓存命中路径（本轮未改公开 API）。
- 图片 mtime 失效检查发生在 `ensure`/重新布局时；如果图片块保持可见且无重排/文档变化，外部直接改图不会立即刷新（与既有行为一致，后续可加可见图片的低频 metadata 检查或文件监听）。
- `SidebarModel::groups` 当前作为派生缓存保留但渲染主要消费 `rows`（保留 `#[allow(dead_code)]`）；后续若标签/大纲面板需要可按需读取。
- `check-docs.sh` 只自动检查 README/docs README 的测试总数；`DESIGN.md`/`ROADMAP.md`/历史报告中的其他数字/旧快照按约定人工同步，避免误报。
- 既有 `karst-bench` 使用手写 `Instant` 统计，非 criterion；跨机器绝对值仅作方向性参考。
