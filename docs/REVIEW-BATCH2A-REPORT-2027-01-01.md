# 评审后第二批 A 实施报告（2027-01-01）

范围：评审阶段 C 的“日常编辑体验”核心交互。硬规则：未从 Hortus 复制代码（AGPL），无新增外部依赖，`cargo fmt/clippy -D warnings/test/check-docs` 全绿，测试数由 942 增至 956。

## 1. 前置确认（10 项）

| # | 确认项 | 现状与实现口径 |
| --- | --- | --- |
| 1 | `Ctrl/Cmd+F` 占用 | 快捷键层/编辑器均未占用 `Ctrl/Cmd+F`；`Ctrl/Cmd+Shift+H` 是编辑器高亮快捷键，因此 `Ctrl/Cmd+H` 用精确 Cmd/Ctrl（排除 Shift/Alt）消费，避免抢占高亮。侧栏搜索是全局笔记搜索，查找浮层只查当前笔记；两者共享 UI 但不共用状态。 |
| 2 | 查找跨块选区 | M5 已实现同块/跨块选区（鼠标拖选、Shift+方向键、Home/End、Ctrl+A、跨块复制删除），但查找替换不需要构造选区即可按块/偏移替换；本轮采用 `FindMatch { block, start, end }`（字符偏移，不跨块）。 |
| 3 | 链接点击当前行为 | 标准 Markdown 链接点击此前只是光标落点；`hit_test` 已有 `wikilink_target_at`/`footnote_label_at`，无标准链接目标提取、无悬停/打开请求。新增 `link_target_at`（`[text](url)` 含嵌套括号/转义 + `<https://...>` 自动链接）、`pending_click_link`/`link_request`；UI 层 `open_link_request` 做 scheme 白名单（http/https/mailto）并处理相对 `.md`；危险 scheme 拒绝 + Toast。`open_wikilink` 仍按标题匹配打开笔记。 |
| 4 | 标签点击 | 渲染路径已有 `InlineRunKind::Tag`（链接色），无 hit_test/点击动作；新增 `tag_at`（offset 命中 Tag run），`Ctrl/Cmd+Click` 生成 `tag_request`；悬停显示“Ctrl/Cmd+Click 筛选标签：#tag”。非 Ctrl/Cmd 点击保持普通编辑光标行为。 |
| 5 | 大纲面板 | 右侧面板当前为 `ai_panel.rs` 的单标签“AI 提案”页（`egui::Panel::right` 宽 300px，默认折叠）；扩展为“AI 提案 / 大纲”两个 chip 标签页。`SidebarModel::groups` 是笔记按 notebook 分组，与标题大纲无关，不可复用；已删除 `groups` 字段与 `#[allow(dead_code)]`，消除死代码。 |
| 6 | 搜索键盘导航 | `render_search_results` 已用 `show_rows`（48px），但无选中状态/键盘动作；在 `search_focused` 且无 `@`/`#` 补全弹窗时消费 `↑/↓/Enter/Esc`，选中行高亮并滚动；`Enter` 打开；`Esc` 关闭搜索并清空。搜索框内方向键在补全弹窗存在时仍归补全弹窗（原有逻辑）。 |
| 7 | 查找替换语义 | 替换当前匹配 / 全部替换；均走 `EditorView::apply_batch`（`DeleteRange` + `InsertText`），全部替换逆序生成命令、一个批次一次撤销；沿用 `mark_content_changed`、journal 与自动保存。空查找词禁用替换按钮；查找不跨块（块内可跨行）。 |
| 8 | 大纲标题提取 | `karst-markdown` 无现有 heading 提取 helper；`state/outline.rs` 直接遍历 `Document.blocks` 的 `BlockKind::Heading(1..=6)`，`strip_ai_marker` 后取标题文本；按文档顺序生成 `OutlineEntry { block, level, text }`；scroll-spy 以当前光标块在文档中的位置取“不晚于光标的最近标题”。 |
| 9 | 外部打开路径 | `WindowHost` 只有 IME/窗口尺寸，无 `open_url`；应用已有 `xdg-open` 用于打开目录。新增 `NoteStore::open_url` 默认实现（不支持）+ `App` 实现：Linux `xdg-open`、Windows `cmd /C start`、macOS `open`。UI 只允许 http/https/mailto；`javascript:`/`data:`/`file:` 等非白名单 scheme 拒绝并 Toast；相对 `.md` 先按当前笔记父目录再按路径后缀在 `note_list` 匹配后 `switch_note`。 |
| 10 | 标签点击筛选语义 | 采用多选：点击标签加入 `tags_filter`，再次点击同一标签移除（与侧栏标签/chips 同步），并 Toast“已筛选/已取消筛选 #tag”；`#` 前缀与空白归一化后匹配。 |

## 2. 每个交互独立 commit + 测试

### 2.1 搜索结果键盘导航 + 命中高亮 + 过滤 chip（`bd768f5`，tag `review2-search-nav`）
- `UiState` 新增 `search_result_selected`、`search_result_scroll_to`；`render_search_results` 选中行高亮、`↑/↓` 移动并滚动到选中项、`Enter` 经 `search_open_path` 延迟调用 `switch_note`、`Esc` 关闭并清空。
- `note_row` 支持 `highlight_terms`：标题与摘要用 `highlight_bg` + `LayoutJob` 分段绘制命中词（大小写不敏感、重叠合并）。
- 新增 `render_search_filter_chips`：显示“笔记本: X × / 标签: X ×”，点击调用 `SearchQuery::remove_filter` 重建查询并清空选中。
- 测试：命中区间大小写/合并/空白词；搜索结果键盘上下/Enter 打开/Esc 关闭；过滤 chip 渲染与点击移除；`remove_filter` 保留引号过滤器（+4，942→946）。

### 2.2 标准 Markdown 链接与 `#标签` Ctrl/Cmd+Click（`5059bf9`，tag `review2-links-tags`）
- 编辑器 `hit_test.rs` 新增 `link_target_at`、`tag_at`；`EditorView` 新增 `pending_click_link/tag`、`link_request/tag_request`、`take_*_request`；指针按下捕获目标，`Ctrl/Cmd+Click` 生成请求（非修饰点击保持原光标行为）；悬停通过 `hit_test_pointer` 显示链接 URL / 标签 / Wikilink 目标提示。
- UI 层 `open_link_request`：安全 scheme 白名单打开外部 URL、危险 scheme 拒绝 + Toast、相对 `.md` 打开 vault 内笔记；`toggle_tag_filter` 多选切换筛选；`render.rs` 接入 `take_link_request`/`take_tag_request`。
- 后端：`NoteStore::open_url` 默认不支持，`App` 实现 Linux/Windows/macOS 系统打开；测试 `MockBackend` 记录 `opened_urls`。
- 测试：`link_target_at`/`tag_at` 行内链接、嵌套括号、自动链接、标签；编辑器 Ctrl/Cmd+Click 生成 link/tag 请求；危险 scheme 拒绝且不调用 `open_url`；多标签切换（+4，946→950）。

### 2.3 当前笔记查找替换（`e7cc5e6`，tag `review2-find-replace`）
- 新增 `state/find.rs`：`find_matches_in_document`（逐块可见正文、大小写、块内跨行、不跨块）；`open_find`/`close_find`（保存并恢复原光标、清空状态）；`find_next` 循环导航；`replace_find_current`/`replace_find_all`（`EditorView::apply_batch` 单批次，全部替换逆序，可一次撤销）；`prepare_find_highlights`。
- `EditorView` 新增 `find_highlights`/`find_current` 与 `set_find_highlights`、`set_cursor_and_scroll`；渲染时对文本块/代码块/数学块绘制匹配范围（当前匹配 `highlight_bg`，其它 `accent_weak`），选区/光标仍在其上。
- UI：`Ctrl/Cmd+F` 打开并聚焦查找框，`Ctrl/Cmd+H` 打开并聚焦替换框；`Esc` 关闭并恢复光标；顶部居中查找浮层（查找/替换输入、`Aa` 大小写 chip、匹配数/无结果、上一处/下一处、替换/全部替换、关闭）；Enter/Shift+Enter 在查找/替换框聚焦时导航；IME 允许状态包含 `find_focused`。
- 测试：跨块/大小写/不跨块/块内跨行匹配；打开导航循环与关闭恢复光标；替换当前 + 全部替换（一次撤销恢复全部）; Ctrl/Cmd+F 打开浮层渲染、Ctrl/Cmd+H、Esc 关闭（+4，950→954）。

### 2.4 右侧“大纲”标签页（`1fcaea8`，tag `review2-outline`）
- 新增 `state/outline.rs`：`extract_outline`（Heading 1..=6）、`current_outline_index`（scroll-spy）、`render_outline_panel`（28px 行、按 level 12px 缩进、点击行、空状态“无标题大纲”）。
- `UiState` 新增 `RightPanelTab { Ai, Outline }` 与 `right_panel_tab`（默认 Ai）；`ai_panel.rs` 头部改为“AI 提案 / 大纲” chips + 关闭按钮，按标签页分发；`Ctrl/Cmd+Shift+\` 开关保持。
- `EditorView::scroll_to_block(block_id)`：把光标移到块首并请求滚动；找不到块返回 false。
- `SidebarModel::groups` 死字段删除（本地 `groups` 仍用于构建 rows）。
- 测试：标题树/层级/scroll-spy（标题前无高亮、正文归属最近标题）；面板渲染 tabs/标题、点击大纲跳转块、点击切回 AI、无标题空状态（+2，954→956）。

### 2.5 清理：`RevealState` 缓存命中 bench + hash 记忆（本 commit，tag `review2-cleanup`）
- `EditorView::reveal_state` 改为公开（bench/诊断入口）；新增 `reveal_hash_cache: (block_id, document_revision, visible_text_hash)`，缓存命中时不重复哈希长文本、不执行 `parse_inline`；文档修订变化即失效，现有缓存正确性测试保持通过。
- `karst-bench` `[11]` 保留 `RevealState::compute` 原始成本（完整模式 1866.48 ms / 4 偏移），新增 `EditorView::reveal_state` 缓存命中路径：完整模式 median **3.2 µs**（min 2.3 µs，n=5000），`--quick` median **0.5 µs**（n=200）。
- `SidebarModel::groups` 清理随 2.4 完成；文档同步见下。

## 3. 手工验收记录

环境探测（当前会话）：`XDG_SESSION_TYPE=wayland`、`WAYLAND_DISPLAY=wayland-0`、`DISPLAY=:0`；可用输入/截图工具仅有 `/usr/bin/xdotool`（X11），未安装 `ydotool`/`wtype`/`grim`/`gnome-screenshot`。

**记录**：本会话未能完成 Fedora Wayland 上的真实窗口交互式手工验收（缺少可靠的 Wayland 键鼠注入与截图验证手段；未对用户桌面启动/操作窗口）。已用无头 egui 输入事件覆盖对应交互路径：

- 查找替换：`find_shortcuts_open_bar_and_escape_closes`（Ctrl/Cmd+F 打开浮层渲染、Ctrl/Cmd+H、Esc 关闭）、`find_open_navigation_wraps_and_close_restores_cursor`、`find_replace_current_and_all_are_single_batches_and_undoable`、`find_matches_scan_blocks_respect_case_and_do_not_cross_blocks`。
- 链接/标签：`ctrl_click_standard_link_and_tag_emit_editor_requests`、`link_and_tag_targets_detect_markdown_source_ranges`、`open_link_request_allows_safe_schemes_and_rejects_dangerous_ones`、`toggle_tag_filter_adds_and_removes_tag_multiselect`。
- 大纲：`outline_extracts_heading_tree_and_scroll_spy`、`outline_panel_renders_tabs_empty_state_and_click_jumps`。
- 搜索导航：`search_result_keyboard_navigation_opens_selected_and_escape_closes`、`search_filter_chips_render_and_click_removes_filter`、`search_highlight_ranges_are_case_insensitive_and_merged`。

**待用户实机手工验收步骤**（Fedora Wayland）：打开含标题/链接/`#标签`/多块文本的笔记；`Ctrl+F` 输入词观察高亮与“当前/总数”，Enter/Shift+Enter 跳转，Esc 恢复光标；`Ctrl+H` 输入替换词执行替换/全部替换并 Ctrl+Z 一次撤销；Ctrl/Cmd+Click 链接（http 与 `javascript:` 拒绝提示）、Ctrl/Cmd+Click `#标签` 观察侧栏标签筛选 Toast；打开右侧面板“大纲”，点击标题滚动/光标跳转并观察高亮随光标变化；侧栏搜索输入关键词，用 ↑/↓/Enter/Esc 导航结果，点击 `#标签` chip 清除过滤。

## 4. 工具验证

- `CARGO_HOME="$PWD/target/cargo-home" ./scripts/ci.sh`：`exit=0`；fmt / clippy `-D warnings` / 全量测试 / `check-docs` 全绿；**956 个测试**（942 → 956，+14）。
- `./scripts/check-docs.sh`：`check-docs: OK (links, tests=956, ParseOptions=12, crates=13)`。
- `cargo bench --offline -p karst-bench --bench baseline`（完整）与 `-- --quick`：均成功；`[11]` 新增缓存命中指标（见上）。
- 依赖核对：本批未修改 `Cargo.toml`/`Cargo.lock` 外部依赖（仅既有内部 crate 使用；无新增 crate）。
- 新增/改动文档：`DESIGN-UI.md` §9 快捷键（`Ctrl/Cmd+F`/`Ctrl/Cmd+H`）、`DESIGN.md` §14 右侧面板/大纲/快捷键、`README.md`、`docs/README.md`、`ROADMAP.md` 测试计数 956、`BENCH-BASELINE.md`。

## 5. 已实现 / 未实现 / 待验证

**已实现**
- 文内查找替换：Ctrl/Cmd+F 打开查找浮层（输入、`Aa` 大小写、匹配数/无结果、上一处/下一处、Enter/Shift+Enter、Esc 关闭恢复光标）；Ctrl/Cmd+H 聚焦替换框；跨块逐块查找（块内可跨行、不跨块）；当前匹配强调背景 + 其它匹配弱高亮；替换当前/全部替换走命令批次、一次撤销、自动保存/journal；空查询禁用替换。
- 标准 Markdown 链接与自动链接：Ctrl/Cmd+Click 打开外部链接（http/https/mailto）、悬停 tooltip、危险 scheme 拒绝 + Toast、相对 `.md` 尝试打开 vault 内笔记；Wikilink 点击/悬停基础增强（`#heading` 锚点仍未做）。
- `#标签` Ctrl/Cmd+Click 切换多选 `tags_filter` + Toast + 悬停提示。
- 右侧面板“大纲”标签页：标题提取/层级缩进/点击跳转/光标 scroll-spy/空状态；面板 tabs 与关闭按钮；`Ctrl/Cmd+Shift+\` 开关沿用。
- 搜索结果键盘导航（↑/↓/Enter/Esc）、标题/摘要命中高亮、`@笔记本`/`#标签` 过滤 chip 可清除。
- `RevealState` bench 缓存命中路径；`SidebarModel::groups` 死字段清理。

**未实现（按第二批 A 边界）**
- 表格无损模型与行列/对齐动作、`FormatAction` 统一动作（→ 第二批 B）。
- WikiLink `#heading`/`#L42` 完整锚点语义、反链、标签图谱、重命名改链。
- 数学、Mermaid、阅读/源码/实时预览三态。
- `list_notes` 大库轻量标签扫描/索引缓存（backlog）；图片 mtime 外部改图检测（backlog）。
- 巨型测试文件拆分、`UiState` 按域拆。
- 查找替换不支持跨块匹配、正则/全词（本轮只要大小写）；替换文本含换行时未做跨块拆分（依赖命令校验失败提示）；引用式链接 `[text][ref]` 暂不识别为可点击目标。

**待验证**
- Fedora Wayland 真实窗口手工验收（见 §3 记录与步骤）；悬停 tooltip 的视觉/延迟、查找浮层布局与 IME、右键/弹出菜单下层交互。
- Windows/UOS 上 `open_url` 平台分支（`cmd /C start`/`xdg-open`）与真实系统打开行为；Linux 上 `xdg-open` 失败提示路径。
- 大纲面板长标题截断、极长文档滚动定位与右侧面板窄宽度表现。

## 6. 遗留问题

- 查找替换只做块内匹配（明确边界），跨块短语不匹配；替换文本含换行可能被命令模型拒绝，后续可复用粘贴拆块逻辑。
- 引用式链接（`[text][ref]`）与 Wikilink 锚点未纳入点击；标准链接只识别行内链接与自动链接。
- 大纲标题直接使用块文本（保留行内 Markdown 标记如 `**`），未做富文本清洗；后续可复用 `parse_inline` 取可见文本。
- 搜索命中高亮由 UI 用查询关键词对标题/摘要计算，不依赖后端偏移；摘要被截断/省略号时只高亮可见部分。
- 查找浮层为顶部居中 Area，未做可拖拽/底部切换；`Ctrl/Cmd+F` 与侧栏搜索可同时存在（互不共享状态），若后续需要统一焦点优先级可再抽象。
- `RevealState` 缓存命中 bench 完整模式 median 3.2 µs（`--quick` 0.5 µs），受环境负载影响；已避免每帧 50k 文本哈希与 `parse_inline`，相对原始计算仍是数量级改善。
- 手工 Fedora Wayland 验收尚未由本会话完成（环境限制），需用户按 §3 步骤确认后再视为 UI 交互完全验收。
