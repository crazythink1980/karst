# 第二批 A 评审 P1 修复报告（2027-01-01）

范围：仅修复第二批 A 评审的 P1-1/P1-2/P1-3，不新增功能、不扩大范围。未复制 Hortus 代码，无新增外部依赖。

## 1. 前置确认

1. **报告与文件核对**：已阅读 `REVIEW-BATCH2A-REPORT-2027-01-01.md` 与本轮评审结论。P1-1 相关：`karst-ui/src/backend.rs`（`NoteStore::open_url`）、`karst-ui/src/state/actions.rs`（`open_link_request`）、`karst-app/src/backend.rs`（App 实现）、`karst-ui/src/state/tests.rs`（MockHost/MockBackend）；P1-2 相关：`karst-editor-egui/src/view/mod.rs`（`scroll_y`/`scroll_to_block`）、`karst-ui/src/state/outline.rs`、`karst-ui/src/state/tests.rs`（outline 测试）；P1-3 相关：上一轮报告 §3 验收步骤、`target/release/karst` 与测试截图。
2. **`WindowHost` / `NoteStore` 现状**：`WindowHost` 定义在 `karst-editor-egui/src/view/mod.rs`（`set_ime_allowed`/`set_ime_cursor_area`/`window_size`），由 `karst-shell::WindowHostImpl` 实现，shell 经 `karst_ui::WindowHost` re-export 注入 `UiState`；`NoteStore` 原先额外带 `open_url`，`UiState::open_link_request` 经 `Backend` 调用它，`App` 与测试 `MockBackend` 实现；`karst-shell` 已有 `WindowHostImpl` 平台窗口能力，适合承载系统打开 URL。
3. **大纲 scroll-spy 与编辑器滚动 API**：上一轮 `render_outline_panel` 按 `editor.cursor().cursor.block` 调 `current_outline_index`；编辑器公开 `scroll_y()`、`set_cursor_and_scroll()`、`scroll_to_block()`，内部 `layout_cache.block_at_y(y)` 可按内容 y 查块；新增 `EditorView::top_visible_block()`（`scroll_y + 1.0` 命中块）供大纲按视口顶部块定位，未布局时回退光标块；现有 outline 测试覆盖提取/点击/空状态，缺少仅滚动不移动光标测试。
4. **实机验收环境**：`XDG_SESSION_TYPE=wayland`、`WAYLAND_DISPLAY=wayland-0`、`DISPLAY=:0`；可用 X11 工具 `xdotool`、ImageMagick `import`（需 `-display :0 -window <id>`）、`ffmpeg x11grab`；无 `ydotool`/`wtype`/`grim`/`gnome-screenshot`。为避免依赖用户真实 vault，验收使用隔离目录 `target/manual-accept/vault` + `XDG_*` 临时目录，并强制以 X11 窗口（`env -u WAYLAND_DISPLAY DISPLAY=:0`）运行 release 二进制，通过 XWayland 做真实窗口键鼠/截图验收（原生 Wayland surface 无法用现有工具注入键鼠，记录为限制）。
5. **commit 拆分与测试计划**：
   - P1-1 `fix(platform): move open_url from NoteStore to WindowHost platform capability` + tag `review2-p1-window-host-open-url`：trait/impl/UI 调用/测试/文档；新增相对 `.md` 不调用 open_url 与 shell 空 URL 校验测试（+2）。
   - P1-2 `fix(outline): drive scroll-spy from editor viewport instead of cursor block` + tag `review2-p1-outline-viewport`：`top_visible_block`/`outline_active_index` + 仅滚动测试（+1）。
   - P1-3：按 §3 执行真实窗口验收；修复验收中发现的直接影响验收项的缺陷（最小 diff）+ 测试（+2）；报告/文档同步；tag `review2-p1-acceptance`。

## 2. 每个 commit 与测试

### 2.1 P1-1：`open_url` 迁移到 `WindowHost`（`6e28e1b`，tag `review2-p1-window-host-open-url`）
- **接口**：`WindowHost` 新增 `fn open_url(&self, url: &str) -> Result<(), String>`；`NoteStore` 删除 `open_url`，恢复笔记存储职责（创建/删除/重命名/笔记本/附件/回收站/文件管理器定位）。
- **实现**：`karst-shell::WindowHostImpl` 新增平台打开（Linux `xdg-open`、Windows `cmd /C start`、macOS `open`），并抽出 `open_url_with_system`（空 URL 拒绝）；测试 `MockHost`（editor-egui/UI 测试）与 `BenchHost` 补实现；UI 侧 `UiState::open_link_request` 改为 `self.window_host.open_url(target)`，危险 scheme 白名单逻辑保持不变（仅 http/https/mailto），相对 `.md` 仍走 `Backend`/`switch_note`。
- **测试**：`open_link_request_allows_safe_schemes_and_rejects_dangerous_ones` 改为断言 `MockHost.opened_urls`；新增 `open_link_request_relative_md_switches_note_without_opening_url`（相对 `.md` 切换笔记且不调用 open_url）、`open_url_with_system_rejects_empty_url`（shell）→ 958 测试（956→958）。
- **文档**：`DESIGN.md` 增加“平台能力归属”说明；`DESIGN-UI.md` 增加 `WindowHost::open_url` 归属说明；README/docs README/ROADMAP 计数同步 958。

### 2.2 P1-2：大纲 scroll-spy 基于滚动视口（`21514d4`，tag `review2-p1-outline-viewport`）
- **实现**：`EditorView::top_visible_block()` 按当前 `scroll_y` 命中布局块（不改变光标）；`UiState::outline_active_index()` 优先用 `top_visible_block()` 作为 anchor，未布局/无滚动信息时回退光标块；`render_outline_panel` 改用该接口。点击标题跳转（`scroll_to_block`）与空状态保持不变。
- **测试**：新增 `outline_scroll_spy_follows_viewport_without_moving_cursor`：构造“第一章 + 6 段 + 第二章 + 30 段”，初始高亮第一章；仅在编辑器区域发送滚轮事件 12 次（不点击/不移动光标），断言光标仍为 `BlockId(1)`、`top_visible_block` 变化、`outline_active_index` 变为第二章（+1 → 959 测试）。
- **文档**：`DESIGN.md` §14 右侧面板说明更新为视口 scroll-spy；计数同步 959。

### 2.3 P1-3：真实窗口验收 + 验收中发现的缺陷修复（本 commit，tag `review2-p1-acceptance`）
按上一轮报告 §3 在隔离 vault 上执行真实窗口验收，发现并最小修复 3 个直接影响验收步骤的缺陷（均非 P2 清单内项目）：
1. **查找跳转在编辑器失焦时不滚动**：`paint_contents` 原先只在 `self.focused` 时计算 caret 并执行 `scroll_to_cursor`；焦点在查找框时“下一处”只改光标不滚动。修复：`scroll_to_cursor` 时独立计算滚动目标并调用 `ui.scroll_to_rect_animation` 滚动；光标绘制仍仅在聚焦时进行。新增测试 `find_next_scrolls_to_match_even_when_editor_not_focused`（+1）。
2. **快速 Ctrl/Cmd+Click 丢失链接/标签请求**：真实鼠标 press+release 可能落在同一 egui 帧，按下帧未写入 `pending_click_*`，点击帧取到 `None` 退回普通落光标。修复：点击分支在 pending 为空时用当前命中游标兜底调用 `link_target_at`/`tag_at`/`wikilink_target_at`/`footnote_label_at`（保留 pending 优先）。新增测试 `ctrl_click_same_frame_press_release_still_emits_link_and_tag_requests`（+1）。
3. **当前查找匹配高亮底色遮住文字**：`find_highlights` 覆盖绘制在文字上方，使用不透明 `highlight_bg` 导致浅色主题下匹配文字不可见。修复：当前匹配使用 `highlight_bg` 的 140 alpha 半透明版本（仍由 token 颜色派生，不硬编码 RGB），其它匹配继续 `accent_weak`。
- 测试：上述 +2 → **961 测试**；文档计数更新为 961。

## 3. 手工验收记录（真实窗口）

**环境**：Fedora（本机 Wayland 会话），`XDG_SESSION_TYPE=wayland`、`WAYLAND_DISPLAY=wayland-0`、`DISPLAY=:0`；运行 `target/release/karst --vault <workspace>/target/manual-accept/vault`（隔离 vault，含 `accept.md` 与 `other.md`）；`env -u WAYLAND_DISPLAY DISPLAY=:0` 强制 X11（XWayland）窗口；通过 `xdotool` 注入键鼠、ImageMagick `import -display :0 -window <id>` 截图。**限制**：会话无 `ydotool`/`wtype`/`grim` 等原生 Wayland 输入/截图工具，故本次为 Fedora Wayland 会话上的 XWayland 真实窗口验收，**未覆盖原生 Wayland surface 的键鼠输入**；原生 Wayland 手工验收仍建议用户按下方清单确认（不伪称已完成原生 Wayland 验收）。

**操作与结果**（截图位于 `target/manual-accept/`，为本地验收产物）：
1. **查找**：点击正文（光标在 `Paragraph filler five`）→ `Ctrl+F` → 输入 `hello`：浮层出现，查找框聚焦，显示 `1/2`、`替换` 按钮禁用（空查询时）；截图 `acc-find-1.png`。按 `Enter`：计数变 `2/2`，视图滚动到 `Chapter Two` 的匹配处并高亮当前匹配（半透明黄底，文字可见）；截图 `acc-find-next.png`、`final-find-next-alpha.png`。按 `Esc`：浮层关闭，高亮清除，光标回到打开前位置。**失败项修复前**：`Enter` 后不滚动（仅计数变化），已由 §2.3-1 修复后复测通过。
2. **替换 + 撤销**：`Ctrl+F` 输入 `hello` → 点击替换框输入 `hi` → 点击“全部替换”：两处 `hello` 均替换为 `hi`（第一段与 `Chapter Two` 正文）；`Ctrl+S` 后读取 `accept.md` 确认内容；随后 `Esc` → `Ctrl+Z` → `Ctrl+S`：两处同时恢复 `hello`（单批次一次撤销）；截图 `shot-replace-ready.png`、`shot-replace-done.png`、`shot-after-undo.png`。
3. **悬停与标签 Ctrl+Click**：悬停首段 `#rust` 显示 `Ctrl/Cmd+Click 筛选标签：#rust`；按住 Ctrl 点击后 Toast `已筛选 #rust`，侧栏标签 `rust` 选中、笔记树过滤为 `Acceptance`（隐藏 `Other Note`）；截图 `acc-tag-click2.png`。**失败项修复前**：真实快速 Ctrl+Click 未触发筛选（落光标并揭示源码标记），已由 §2.3-2 修复后复测通过。
4. **链接 Ctrl+Click**：悬停 `other`/`external`/`bad` 显示目标 tooltip（如 `Ctrl/Cmd+Click 打开链接：javascript:alert(1)` / `other.md`）；Ctrl+Click `bad`（`javascript:alert(1)`）：被拒绝并 Toast `已拒绝不安全的链接：javascript:alert(1)`，未打开外部程序；截图 `acc-link-bad.png`。Ctrl+Click `other`（相对 `other.md`）：切换到 `Other Note`（标题栏/大纲均变为 `Other Note`/`Other Heading`），未调用外部浏览器；截图 `acc-link-internal.png`。未实际点击 `https://example.com`（避免在用户桌面拉起默认浏览器；`WindowHost::open_url` 调用由单元测试覆盖）。
5. **大纲**：打开右侧面板（顶栏星标）→ 点击“大纲”标签：显示 `Chapter One`、`Chapter Two`，当前 `Chapter One` 高亮；截图 `acc-outline-top.png`。仅滚动编辑器（滚轮多帧，不点击/不移动光标）：视口进入第二章区域后，大纲高亮切为 `Chapter Two`（截图 `final-outline-scrolled.png`，脚本检测选中行 y 范围由第一章变为第二章）。点击大纲 `Chapter One`：视图回到顶部且高亮切回 `Chapter One`（截图 `final-outline-click-top.png`）。空状态由单元测试与 `outline_panel_renders_tabs_empty_state_and_click_jumps` 覆盖（实机无第二篇空标题笔记，未单独截图）。
6. **搜索键盘导航与 chip**：点击侧栏搜索框（首次点击放大镜只展开未聚焦，随后点击输入框聚焦；见遗留问题）→ 输入 `hello`：结果两条（`Other Note`、`Acceptance`），显示标题/摘要命中高亮；`Down` + `Enter` 打开第二个结果 `Acceptance`（截图 `final-search-results2.png`、`final-search-down-crop.png`、`final-search-down-enter-crop.png`）。输入 `#rust hello`：出现 chip `标签: rust ×`，结果只剩 `Acceptance`；点击 chip 后查询变为 `hello`、chip 消失、结果恢复两条；截图 `final-search-chip.png`、`final-search-chip-cleared-crop.png`。`Esc` 关闭搜索由单元测试覆盖（实机已验证 Ctrl+F 查找的 Esc；sidebar 搜索 Esc 未单独实机截图）。
7. **观察到的范围外问题（未在本轮修改，列入 backlog）**：
   - 点击侧栏放大镜首次只打开搜索框、未自动聚焦输入框（需要再点输入框）；属于焦点细节 P2。
   - 结果列表中“当前笔记行”和“键盘选中行”同时使用相同选中底色，视觉上可能同时出现两条高亮；属于视觉/焦点 P2。
   - 验收准备期间误将 `hello` 输入编辑器标题（当时搜索框未聚焦），已用 Ctrl+Z 还原并保存确认 `# Chapter One` 恢复；无残留。

**用户待验收清单（原生 Fedora Wayland）**：在原生 Wayland 窗口（不强制 X11）重复上述 1–6 步，重点确认：Ctrl/Cmd+F/H 与中文 IME、Ctrl/Cmd+Click 链接/标签、大纲滚动高亮与点击跳转、搜索 ↑/↓/Enter/Esc 与 chip 清除；以及 `target/manual-accept` 截图未覆盖的空标题大纲。

## 4. 工具验证

- `CARGO_HOME="$PWD/target/cargo-home" ./scripts/ci.sh`：`exit=0`；fmt / clippy `-D warnings` / 全量测试 / `check-docs` 全绿；**961 个测试**（956 → 961，+5）。
- `./scripts/check-docs.sh`：`check-docs: OK (links, tests=961, ParseOptions=12, crates=13)`。
- 依赖：本轮未改动 `Cargo.toml`/`Cargo.lock`；无新增外部依赖。
- release 重新构建：`target/release/karst`（含 P1-1/P1-2/P1-3 修复），用于真实窗口验收。
- 文档同步：`DESIGN.md`、`DESIGN-UI.md`、`BENCH-BASELINE.md`（P1 不涉及 bench 变更，未改口径）、`README.md`、`docs/README.md`、`ROADMAP.md` 计数 961，索引本报告。

## 5. 已实现 / 未实现 / 待验证

**已实现**
- P1-1：`open_url` 从 `NoteStore` 迁至 `WindowHost` 平台能力；`karst-shell::WindowHostImpl` 平台实现；UI 经 `window_host.open_url` 调用；危险 scheme 白名单保持拒绝且不调用打开；相对 `.md` 仍走内部切换；测试/文档更新。
- P1-2：大纲 scroll-spy 改为基于编辑器滚动视口顶部块（`top_visible_block`），仅滚动不移动光标时高亮随可见区域变化；点击标题跳转与空状态保留；新增测试。
- P1-3：真实 XWayland 窗口验收完成并记录；验收中发现并修复 3 个直接影响验收的缺陷（查找失焦滚动、同帧 Ctrl+Click、高亮遮字）并补测试；原生 Wayland 输入限制已如实记录。

**未实现（按范围）**
- 不修 P2：引用式链接、替换含换行拆块、大纲标题 Markdown 清洗、搜索摘要截断高亮、查找浮层模态化/统一焦点、bench 口径调整（仅列 backlog）。
- 不新增：表格模型、FormatAction、WikiLink 锚点完整语义、数学/Mermaid、反链、三态、`list_notes` 大库优化、图片 mtime 检测。
- 未改无关代码/UI；未拆分巨型测试文件/`UiState`。

**待验证**
- 原生 Fedora Wayland surface（非 XWayland）键鼠输入与 IME 下的查找替换/链接标签/大纲/搜索交互（本会话无 Wayland 自动化工具，需用户按 §3 清单确认）。
- 外部 `https://` 链接点击后系统浏览器打开的实机效果（验收中为避免拉起用户桌面浏览器未点击；单元测试仅验证 host 调用与 scheme 白名单）。
- 搜索放大镜首次展开未聚焦、结果双高亮等观察项的体验影响（P2 backlog）。

## 6. 遗留问题

- **P2 backlog（不进入本轮）**：引用式链接 `[text][ref]` 识别；替换文本含换行拆分块；大纲标题行内 Markdown 清洗；搜索摘要截断处命中高亮；查找浮层模态化/焦点统一；bench `[11]` 口径进一步统一。
- **实机验收观察（P2/backlog）**：侧栏放大镜首次点击只展开搜索框不自动聚焦；结果列表当前笔记与键盘选中使用相同底色导致视觉双高亮；查找浮层覆盖首行匹配（顶部居中悬浮，未做避让/拖拽）。
- **原生 Wayland 验收限制**：本轮验收在 Fedora Wayland 会话内通过 XWayland 真实窗口完成，键鼠注入/截图均基于 X11；原生 Wayland surface 的输入验证仍需用户或具备 Wayland 自动化工具的环境补充。
- 未在验收中实机点击外部 `https://` 链接（避免打开浏览器），其平台打开行为依赖 shell `open_url_with_system` 与单元测试/用户实机确认。


## 7. 验收后修正（2027-01-01）

用户实机反馈两项后补充修正（新增 commit，仍限于既有交互的正确性，不扩展功能）：
- **选区/查找高亮按实际字形绘制**：原 `paint_selection` 用行宽 × 字符比例估算 x，对 CJK/中英文混排会切到半个汉字。新增 `render::selection::galley_char_rects` / `paint_galley_char_range`，使用实际绘制 galley 的逐 glyph `pos.x`/`advance_width` 计算每行矩形；行内渲染块通过 `source_map` 把源码 char 范围映射到显示 char 范围，源码/活动块使用 `SourcePaint` galley；无 galley 时保留行盒回退。查找命中与普通文字选区都走该路径；当前匹配仍使用半透明 `highlight_bg`（140 alpha）。
- **大纲点击标题滚动到视口顶部**：`EditorView::scroll_to_block` 设置 `pending_scroll_align_top`，`paint_contents` 用 `egui::Align::TOP` 调用 `scroll_to_rect_animation`，使点击的标题位于视口顶部，大纲视口 scroll-spy 高亮与点击项一致；查找跳转/脚注跳转仍保持默认“仅保证可见”滚动。
- 测试：`galley_char_rects_use_real_glyph_advances_and_source_map`（真实 glyph 边界/宽度、source_map 映射）、`outline_click_scrolls_clicked_heading_to_viewport_top`（点击第二章后视口顶部块=第二章且大纲高亮=第二章），测试数 961 → **963**。


## 8. 实机反馈后的体验修正（2027-01-01）

用户手工验收通过后反馈体验问题，补充修正（不新增依赖，不改无关 UI）：
- **查找/替换条紧凑化且不遮挡正文**：先由顶部悬浮 `Area` 改为顶部面板，随后按用户要求改为**编辑区上方居中紧凑卡片**（最大宽 560px，仅占正文区宽度、不横跨侧栏/右侧面板、不悬浮遮挡正文）：默认单行（搜索图标 + 输入框 + `Aa` 大小写 + 结果文本 + 关闭图标，所有按钮带 tooltip）；点击搜索图标（或 `Ctrl/Cmd+H`）展开下方替换行，替换/全部替换改为图标按钮（带 tooltip）；每输入/删除一个字符（或切换大小写）立即动态搜索并更新高亮/计数，结果显示 `当前/总数` 或“无结果”；结果数 >1 时在输入框后显示下一处/上一处图标；Enter 下一处 / Shift+Enter 上一处；替换/全部替换仍走单命令批次可撤销。测试 `find_shortcuts_open_bar_and_escape_closes` 断言查找卡占用编辑区高度（正文下移）、默认隐藏替换行、`Ctrl/Cmd+H` 展开；`find_dynamic_search_updates_on_input_and_navigates_with_enter` 覆盖逐字符输入/删除动态搜索与 Enter/Shift+Enter 导航；`find_replace_mode_toggles_replace_row_visibility` 覆盖替换行切换。
- **侧栏搜索结果打开笔记后高亮匹配**：新增 `search_highlight_query/key/matches` 与 `pending_search_highlight (path, keywords)`；`open_search_result` 在打开前捕获 `SearchQuery.keywords`，目标笔记安装（同步/缓存/异步加载）完成后计算不区分大小写的匹配、跳到第一处匹配并以黄色高亮所有匹配项（与查找面板的当前/其它匹配高亮共用编辑器高亮通道，查找面板打开时优先显示查找结果，关闭后恢复搜索高亮）；编辑变更按文档 revision 重新计算；清除侧栏搜索或切换普通笔记时清理。测试新增 `search_result_open_highlights_matches_and_jumps_to_first`（964 测试）。
- 已知边界：关键词匹配采用当前 `SearchQuery.keywords` 的整短语子串（与索引查询一致），仅 `@笔记本`/`#标签` 过滤结果无关键词高亮；搜索高亮保持到清除搜索/切换笔记，期间编辑会随文档内容更新。
