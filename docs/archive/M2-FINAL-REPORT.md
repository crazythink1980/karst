# Karst M2 最终报告（Phase A + B + C + 手工反馈修复）

> **历史归档（2026-12-23）**：本文记录 M2/M2.5 阶段的历史状态与验收过程，当前状态与后续计划以 [../PROJECT-REVIEW-2026-12.md](../PROJECT-REVIEW-2026-12.md)、[../ROADMAP.md](../ROADMAP.md) 与 [../DESIGN.md](../DESIGN.md) 为准。

> M2.5（设计系统 + 行内灰色揭示 + 格式快捷键 + 硬换行 + UI 重构）在此之后完成；当前门禁与新增测试以 [M2.5-REPORT.md](M2.5-REPORT.md) 为准（543 测试）。本文件保留 M2 阶段记录。

| 项 | 内容 |
| --- | --- |
| 日期 | 2026-12-20 |
| 阶段 | M2 实现完成，**等待用户手工验收** |
| 范围 | M2 P0（4 项）、P1（5 项）、P2-1/2/3/4 + 文档收口 |
| 最终门禁 | `cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全部通过 |
| 测试总数 | **503 个**（Phase A 前 397 → A 416 → B 434 → C 439 → 手工反馈修复 466 → 表格/行内渲染 469 → 行编辑模式 494 → 系统字体 496 → 行内块标记保留 501 → 表格字体统一 503） |
| 依赖 | 无新增外部 crate；`karst-editor` 使用已在工作区中的 `pulldown-cmark` 做块/行内/表格解析；启用 `egui-winit` 的 `arboard` 特性提供系统剪贴板（激活 `arboard`/`wl-clipboard-rs`），未使用 `eframe` |
| M2 状态 | 实现与自动化验收完成；**等待 §5 手工验收通过后正式关闭**，之后进入 M3 |

---

## 1. 修复汇总

| 阶段 | 修复内容 | 结果 |
| --- | --- | --- |
| Phase A | P0-1 BlockId 高水位；P0-2 `.state` 接入回放；P0-3 运行时/回放 ID 空间统一；P0-4 外部冲突状态与自动保存互斥 | 4 条数据安全 P0 关闭，测试 397 → 416 |
| Phase B | P1-1 删除/重命名事件与三态；P1-2 启动对账 + `IndexReady`；P1-3 撤销/重做排期；P1-4 外部重载光标；P1-5 保存路径；P2-4 trigram 降级 | 5 条 P1 + 1 条 P2 关闭，测试 416 → 434 |
| Phase C | P2-1 自身写入去重竞态；P2-2 搜索请求竞态/错误提示；P2-3 自动保存失败重试；M2 最终收口 | 439 测试通过，文档同步完成 |
| 手工反馈修复（首轮） | 方向键焦点跳转、标题转换后无法输入、galley 精确命中/光标、外部 md 解析日志 | 444 测试通过 |
| 手工反馈修复（二轮） | `###` 标题退格降级、已有正文时行首补标记、同块选区 + 复制/粘贴/剪切、系统剪贴板特性 | 449 测试通过 |
| 手工反馈修复（三轮） | 大段 Markdown 粘贴解析 + 单批次写入、列表项内嵌套结构换行修复、逐块布局缓存 | 453 测试通过 |
| 手工反馈修复（四轮） | 截图排查（渲染文本丢失源结构、表格/行内格式边界）、暗色主题代码块背景、滚动后鼠标点击命中坐标 | 454 测试通过 |
| 手工反馈修复（五轮） | 列表（有序/无序）项目符号与编号渲染、有序列表起始编号/嵌套/重置 | 457 测试通过 |
| 手工反馈修复（六轮） | 底部回车后光标自动滚入视口、列表块首 Backspace 先去列表格式而不是合并前块 | 459 测试通过 |
| 手工反馈修复（七轮） | 列表 Tab/Shift+Tab 缩进/反缩进（含子树）、列表项输入另一种 marker 切换有序/无序并保留正文、键盘创建混合嵌套列表 | 466 测试通过 |
| 系统默认字体 | 启动时优先使用系统默认比例/等宽字体（fontconfig `fc-match` / 平台候选），CJK 回退保留；系统字体放在 egui family 最前 | 496 测试通过 |
| 表格源码/渲染字体统一 | 表格源码编辑改用正文比例字体（与渲染网格一致），布局测量与光标/命中同步；代码块/行内代码保持等宽 | 503 测试通过 |
| 行内块标记保留 | `parse_inline` 加保护前缀并在解析后剔除，标题/列表项/引用/表格单元格行首的 `1. `、`- `、`# `、`> `、`---` 不再被当作块语法吞掉（如 `## 1. 标题` 保留 `1.`） | 503 测试通过 |
| 表格/行内渲染（行编辑模式） | `BlockKind::Table` 保留 Markdown 表格源码、解析/序列化往返；单编辑器内普通块当前块显示源码、其余块渲染行内 Markdown；表格默认渲染为网格并支持手工输入表头/分隔行识别，点击/Enter/输入进入源码编辑，Esc/点击外部恢复网格；点击非当前块映射回源码光标并激活该块 | 503 测试通过 |

### Phase C 具体变更

**P2-1：自身写入去重**
- `VaultWatcher` 的 `recent_writes` 改为 `HashMap<PathBuf, Vec<(u64, Instant)>>`，同一路径可保留多次保存的多个 hash。
- `register_recent_write` 清理过期条目、更新/追加 hash；notify 回调匹配任意 hash 即丢弃事件。
- 新增 `VaultWatcher::is_recent_write(path, hash)`；`karst-app` 消费任务把 watcher 传入 `process_file_event`，在 `Changed`/`Created` 分支读盘算 hash 后做二次判定，命中自身写入直接丢弃。
- 修复两类竞态：事件早于登记、连续保存导致回调读到最新文件但与旧登记不匹配。

**P2-2：搜索请求竞态与错误提示**
- `Intent::Search { query, request_id }`；`BackendEvent::SearchResults { request_id, result: Result<Vec<SearchHit>, String> }`。
- `UiState` 增加 `next_search_request_id`、`pending_search_request_id`。
- 搜索防抖到期分配单调 request_id；文本变化或空查询使旧在途请求失效；`handle_backend_events` 只接受与 pending 匹配的结果，旧结果丢弃。
- 索引搜索错误不再 `unwrap_or_default()` 变成空列表，而是通过 `Err` 回传，UI 设置「搜索失败」错误提示。

**P2-3：自动保存失败重试**
- `UiState` 增加 `auto_save_retry_at`；`auto_save` 失败设置 5s 重试 deadline，`last_doc_changed` 清空；成功/非 dirty/冲突时清空两个 deadline。
- `AUTO_SAVE_DEBOUNCE` 与 `AUTO_SAVE_RETRY_DELAY` 移到 `karst-ui`；`UiState::next_auto_save_deadline()` 合并防抖与重试 deadline（取较早者）。
- `karst-shell` 删除旧 `should_auto_save`/`next_auto_save_deadline` 纯函数，`about_to_wait` 直接消费 UI deadline；移除 2 个已迁移到 UI 的旧 shell 计时测试。
- 新编辑到达时通过 `mark_content_changed` 清空旧重试 deadline，避免陈旧的立即重试。

---

## 2. 测试清单

### 测试数量分布（503）

| crate | 数量 | 最后变化 |
| --- | --- | --- |
| core | 43 | 手工反馈 +1 |
| editor | 193 单测 + 5 集成 | 手工反馈 +9；行内/表格解析 +5；手工表格输入 +5；行内块标记保留 +4；表格字体统一 +1 |
| editor-egui | 84 | 手工反馈 +11；行编辑渲染与点击 +13；手工表格输入 +2；行内代码圆角背景 +2；指针手势锁 +1；行内块标记保留 +1；表格字体统一 +1 |
| vault | 60 | Phase C +2 |
| index | 25 | — |
| ui | 42 | 手工反馈 +5（Phase C +4） |
| shell | 10 | Phase C -2（旧 timer 测试迁移到 UI）；系统字体 +2 |
| app | 41 | 手工反馈 +1（Phase C +1） |

### Phase C 新增/更新测试

**vault（+2）**
- `translate_event_checks_all_recent_hashes_for_path`
- `is_recent_write_handles_multiple_hashes_and_expiry`
- 既有 `recent_write_*`、`watcher_new_success_and_register` 更新为多 hash 语义。

**app（+1）**
- `consumer_second_check_drops_self_write`
- 既有搜索测试更新为 `request_id` + `Result` 结构。

**ui（+4）**
- `search_results_drop_stale_requests_and_report_errors`
- `clearing_search_invalidates_inflight_request`
- `search_debounce_assigns_monotonic_request_ids`
- `next_auto_save_deadline_uses_earliest_of_debounce_and_retry`
- 既有 `auto_save_failure_keeps_dirty` 更新为重试 deadline + 成功清除断言。

**shell（-2）**
- 移除 `auto_save_timer_none_means_no_trigger`、`auto_save_timer_triggers_after_debounce`（deadline 计算逻辑已迁移并由 `UiState` 测试覆盖）。

### 手工测试反馈修复（累计 +27）

**首轮（+5）**

**editor-egui（+2）**
- `galley_hit_test_matches_real_cursor_positions`
- `caret_x_uses_galley_positions`

**ui（+2）**
- `arrow_keys_do_not_move_focus_from_editor`
- `heading_marker_sequence_keeps_focus_and_accepts_followup_input`

**app（+1）**
- `created_note_with_frontmatter_is_indexed_and_reported`

**二轮（+5）**

**editor（+2）**
- `space_after_marker_at_block_start_converts_existing_tail_text`
- `backspace_at_heading_start_demotes_to_paragraph`

**ui（+3）**
- `marker_at_line_start_with_existing_text_and_heading_demote`
- `copy_selection_emits_clipboard_text`
- `paste_inserts_at_cursor_and_replaces_selection`

**三轮（+4）**

**editor（+1）**
- `list_item_nested_code_and_quote_are_collapsed_to_one_line`

**editor-egui（+3）**
- `markdown_paste_parses_blocks_in_one_journal_batch`
- `markdown_paste_preserves_prefix_and_suffix`
- `layout_cache_reuses_unchanged_blocks_and_invalidates_changed_ones`

**四轮（+1）**

**editor-egui（+1）**
- `visible_text_rect_restores_scrolled_screen_viewport`

**五轮（+3）**

**core（+1）**
- `old_list_item_without_number_deserializes_as_start_one`

**editor（+1）**
- `ordered_list_numbers_preserve_start_and_nesting`

**editor-egui（+1）**
- `list_items_paint_bullets_and_derived_ordered_numbers`

**六轮（+2）**

**editor（+1）**
- `backspace_at_list_item_start_demotes_to_paragraph`

**editor-egui（+1）**
- `enter_at_bottom_scrolls_new_caret_into_view`

**七轮（+7）**

**editor（+4）**
- `empty_ordered_list_item_switches_to_unordered_preserving_indent`
- `empty_unordered_list_item_switches_to_ordered_with_start_number`
- `same_list_type_marker_is_not_converted`
- `list_item_type_switch_preserves_existing_text`

**editor-egui（+3）**
- `tab_indents_list_subtree_and_shift_tab_outdents`
- `tab_and_shift_tab_key_events_change_list_indent`
- `keyboard_creates_ordered_list_with_nested_unordered_list`

### 行编辑模式（+28）

**editor（+10）**
- `inline::tests::inline_runs_strip_markers_and_keep_styles`
- `inline::tests::inline_display_maps_render_offsets_back_to_source`
- `inline::tests::table_parse_keeps_header_rows_and_inline_cells`
- `inline::tests::plain_text_without_markup_is_single_run`
- `markdown::tests::table_variants_are_parsed_as_table`
- `input::tests::enter_on_pipe_header_row_converts_to_table_with_delimiter`
- `input::tests::enter_on_three_pipes_creates_two_column_table`
- `input::tests::enter_on_separator_row_after_header_merges_into_table`
- `input::tests::enter_on_pipe_text_without_outer_pipes_does_not_auto_convert`
- `input::tests::enter_on_separator_without_header_does_not_merge`

**editor-egui（+15）**
- `rendered::tests::inline_rendered_layout_hides_markers_and_maps_offsets`
- `rendered::tests::table_rendered_layout_has_grid_and_cell_galley`
- `rendered::tests::rendered_hit_test_maps_click_to_source_offset`
- `rendered::tests::rendered_plain_text_layout_matches_raw_height`
- `rendered::tests::table_hit_test_maps_to_cell_source_offset`
- `rendered::tests::multiline_quote_keeps_line_breaks_in_rendered_galley`
- `rendered::tests::inline_code_records_ranges_and_draws_chip_not_egui_background`
- `rendered::tests::consecutive_code_lines_have_gap_between_rounded_chips`
- `view::tests::inactive_blocks_render_inline_markdown_active_block_shows_source`
- `view::tests::clicking_inactive_block_activates_it_and_shows_source`
- `view::tests::inactive_table_renders_grid_and_click_activates_source`
- `view::tests::parsed_markdown_table_renders_when_cursor_on_paragraph`
- `view::tests::table_renders_by_default_when_cursor_is_on_table`
- `view::tests::pasting_table_into_empty_note_renders_grid`
- `view::tests::escape_leaves_table_source_editing_and_restores_grid`
- `view::tests::typing_pipe_header_and_enter_converts_to_table_and_enters_source_editing`
- `view::tests::manual_header_then_separator_row_on_enter_merges_to_table`
- `view::tests::holding_mouse_on_tall_table_grid_does_not_toggle_between_grid_and_source`

### 系统默认字体（+2）

**shell（+2）**
- `fonts::tests::fontconfig_returns_a_family_for_sans_serif`
- `fonts::tests::system_font_is_primary_when_available`

### 行内块标记保留（+5）

**editor（+4）**
- `inline::tests::inline_keeps_leading_list_and_block_like_markers`
- `inline::tests::inline_guard_still_parses_inline_styles`
- `inline::tests::table_cells_keep_list_like_prefixes`
- `markdown::tests::heading_followed_by_ordered_and_unordered_lists_parses_all_blocks`

**editor-egui（+1）**
- `view::tests::rendered_headings_keep_list_like_prefixes_and_following_lists_render`

### 表格字体统一（+2）

**editor（+1）**
- `layout::tests::table_source_layout_uses_body_font_not_code_font`

**editor-egui（+1）**
- `rendered::tests::table_source_editing_and_rendered_cells_use_same_font`

---

## 3. 最终工具验证

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过，0 警告 |
| `cargo test --workspace` | 通过，503 个测试全绿 |

> 说明：Phase C 相对 Phase B 净增 5 个测试（新增 7 个、移除 2 个已迁移的 shell 旧测试）；七轮手工反馈修复累计增加 27 个测试，行编辑模式再增加 28 个（`editor` +10、`editor-egui` +18），系统字体再增加 2 个（`shell` +2），行内块标记保留再增加 5 个（`editor` +4、`editor-egui` +1），表格字体统一再增加 2 个（`editor` +1、`editor-egui` +1）；临时预览模式的 3 个 `ui` 测试已随预览模式移除，不计入当前 503。此前各阶段报告中的 416、434、439、444、449、453、454、457、459、465、466、469、494 是历史门禁快照。

---

## 4. 已实现 / 未实现 / 待验证（M2 整体视角）

### 已实现

- **Vault/持久化**：原子写、journal（单调 seq + next hint）、`.state`（md 哈希 + journal seq/指纹 + block_ids + next_block_id）、崩溃恢复、notify 监听、自写多 hash 去重与消费二次判定。
- **索引/检索**：可删除重建的 SQLite 索引、FTS5/trigram/LIKE、短查询与 trigram 缺失回退、启动重建/对账、路径迁移、`note_id_by_path`、`IndexReady`、search request_id + 错误回传。
- **UI**：侧边栏虚拟化列表、标签筛选、多笔记切换、搜索防抖与结果竞态处理、修改/删除三态、冲突条 A/B（含删除语义）、外部重载光标恢复、撤销/重做排期自动保存、保存路径、自动保存失败重试。
- **编辑器交互（手工反馈修复）**：编辑器持焦时锁定方向键焦点导航（不再跳到搜索框）；`current_cursor` 在文档变换后夹紧 offset（标题转换后同帧后续输入不再丢失）；点击命中与光标绘制改用 egui galley 实际字形位置（比例字体/CJK 下光标不再落到字符上）。
- **应用编排**：`--vault`、启动顺序、`Backend` 实现、notify 删除/修改消费、`IndexReady`、waker。
- **Shell**：winit/wgpu 单窗口、CJK 字体、关闭 flush、UI deadline 自动保存驱动。

### 未实现（明确不属于 M2 或已延后）

- `karst-clipper`（M3）、`karst-ai`（M4）、`karst-sync`（M6）、M5 平台收口（托盘/Wayland token/glow 回退/主题切换/命令面板）。
- P2-5 的 `IndexProgress` 与后台索引重建（M5 打磨；登记构建/对账目前仍同步）。
- 新建笔记 UI。
- 已接受边界：D-5「md 已写、state 未写」重复回放窗口；另一 NoteId 占用新 path 时的 `upsert` 失败（M5 防御）。
- 行内富文本 run、表格、图片内联、拖选、剪贴板等长期项。

### 待验证（用户手工验收）

- §5 清单全部项目，尤其是真实 GUI 交互、真实 inotify 连续保存/删除/重命名时序、IME 回归、Windows/macOS 差异。

---

## 5. M2 手工验收清单（用户执行）

> 自动化门禁已通过；手工验收通过后 M2 正式关闭，进入 M3。

0. 环境记录：
   ```sh
   uname -a; echo "$XDG_SESSION_TYPE"
   fcitx5 --version 2>/dev/null || ibus version
   fc-match 'sans-serif:lang=zh-cn'
   ```
1. 首启空 vault：`cargo run -p karst-app -- --vault /tmp/karst-test-vault`。预期：窗口出现，侧边栏有自动创建的 1 篇笔记，日志有「索引重建完成」。
2. 外部创建第二篇 `.md`（文件必须带 Karst YAML frontmatter，至少 `id`/`title`/`created`/`updated`；可复制首篇或另一个 Karst 笔记）。预期：notify 感知，侧边栏出现新笔记。无 frontmatter 的普通 Markdown 会被忽略，终端输出解析失败日志。
3. 点击侧边栏另一篇。预期：切换笔记，内容完整。
4. `Ctrl+S`。预期：`.md` 更新、`.state` 生成、journal 清空。
5. 输入后等约 1s 不按 `Ctrl+S`。预期：自动保存更新 `.md`。注意 journal 在每次编辑后立即追加，但自动保存成功后会被清空；等待 1s 后看不到 journal 是预期，可在 800ms 内查看或直接用 `kill -9` 验证回放。
6. 撤销/重做后等约 1s。预期：`.md` 自动更新。
7. `kill -9` 后重启。预期：journal 回放，BlockId 从 index 恢复，不漂移。
8. 搜索英文。预期：300ms 防抖，结果出现，点击可打开。
9. 中文搜索。预期：trigram 命中。
10. 短查询（1–2 字符）。预期：LIKE 回退命中。
11. 外部修改三态：
    - 未打开 + 外部改 `.md` → 列表刷新，无冲突；
    - 已打开无脏 + 外部改 `.md` → 重载 + 光标尽量恢复；
    - 已打开有脏 + 外部改 `.md` → 冲突条；
    - 冲突 B → 立即保存，冲突清；
    - 冲突 A → 磁盘版本加载，dirty 清，光标尽量恢复。
12. 外部删除三态：
    - 未打开 + 外部删 `.md` → 列表移除；
    - 已打开无脏 + 外部删 `.md` → 切到其它笔记；
    - 已打开有脏 + 外部删 `.md` → 删除冲突条（「放弃并关闭」/「保留并重新创建文件」）；
    - 冲突 B → 文件重新创建，冲突清。
13. 外部重命名 `mv foo.md bar.md`。预期：Karst 感知，保存不产生 `foo.md` 副本。
14. 删除 `index.db` → 重启 → 重建 → 搜索可用 → 编辑保存 → 索引成功。
15. 连续快速多次 `Ctrl+S`。预期：不误发外部变更事件、不弹冲突条。
16. 冲突期间等待 5s。预期：自动保存被阻止，`.md` 不被覆盖。
17. IME 回归：中文输入正常、候选框位置正确（fcitx5/ibus）。
18. 崩溃窗口（可选）：
    - 编辑 → 自动保存落盘 → 再编辑 → `kill -9` → 重启 → journal 回放；
    - 编辑 → 未等自动保存直接 `kill -9` → 重启 → journal 回放。
19. 标记与退格：空行输入 `### ` 转标题后，在块首按 Backspace 应恢复 Paragraph；先输入正文，再在行首补 `## ` 应按 Heading(2) 识别并保留正文；标题格式去掉后再次 Backspace 才合并前块。
20. 复制/粘贴：鼠标拖选同一块内文本 → `Ctrl+C`/`Ctrl+X`/`Ctrl+V`；从其它应用粘贴（含多行）；有选区时粘贴应替换选区。跨块选区、Shift+方向键选区和 Ctrl+A 当前未实现，需在验收记录中注明。
21. 大段 Markdown 粘贴：从 `.md` 源文件（不要从渲染后的 Markdown 预览复制）复制 `docs/M2-FINAL-REPORT.md` 全文粘贴到空笔记；应较快完成，标题/列表/引用/代码块/表格形成对应块，只产生一层撤销；滚动与静止帧不应持续卡顿。
22. 主题与行编辑模式：暗色主题下代码块/表格源文背景应是暗色且文字可读；普通块光标所在块显示 Markdown 源码，其余块渲染行内粗体/斜体/删除线/行内代码/链接；表格默认渲染为网格（即使光标在表格上）；点击表格/按 Enter/输入后进入表格源码编辑，Esc/点击其它块恢复网格。
23. 滚动后定位：把内容滚动到中部后，连续点击不同行/不同列，光标应落在鼠标所在字形位置；再滚回顶部点击应保持准确。滚动不应造成点击位置累加偏移。
24. 列表渲染：无序列表应显示 `•`（按缩进层级），有序列表应显示连续编号；`0.` 或 `5.` 起始的有序列表应保留起始编号，嵌套列表返回父层后编号继续；Enter 新建同层有序项应递增序号。
25. 底部自动滚动：把光标放在文档底部最后一行，连续按 Enter；新行和光标应随每次回车进入视口，不能停留在视口下方。
26. 退出列表：在列表项块首按 Backspace，应只去掉当前项的列表格式（变回 Paragraph）；再按一次才合并到上一块。空列表项按 Backspace 应直接退出列表，不需要删除上一行。
27. 嵌套/混合列表：`1. outer` → Enter → Tab → `- inner` 应得到有序列表下嵌套无序列表；`- outer` → Enter → Tab → `1. inner` 应得到无序列表下嵌套有序列表。Tab/Shift+Tab 应同时移动当前项的子树；首项或顶层 Shift+Tab 不应产生非法缩进；已有列表项在块首输入另一种 marker 再按空格应切换类型并保留正文。
28. 表格与行内渲染（行编辑模式）：从 `.md` 源文件粘贴含表格和行内 Markdown 的内容，粘贴后表格应立即显示为网格（即使光标在表格末尾）；点击表格进入源码编辑（显示整张表源码），按 Esc 或点击其他块恢复网格；表格源码编辑与渲染网格应使用相同正文比例字体和字号；行内粗体/斜体/删除线/行内代码/链接在非当前块中渲染，点击该块时显示源码，离开后恢复渲染；保存后表格结构不丢失。
29. 系统默认字体：启动后界面与编辑器正文使用系统默认比例字体（Linux 下为 `fc-match sans-serif` 的结果），代码块/行内代码使用系统默认等宽字体（`fc-match monospace`）；中文显示正常；若系统默认字体不含中文，中文由 CJK 回退字体显示。

**关闭条件**：以上手工验收通过后，M2 正式关闭；下一步进入 M3（剪藏桥）。

---

## 6. DESIGN.md 最终增补确认

M2 期间已同步的设计文档内容：

- 文档版本、适用阶段：M2 实现完成，等待手工验收；M3 待开始。
- §1 当前状态表：8 个 crate 已实现及最终测试计数。
- §4.3 `Backend` 接口：`save_note_now(note_id, path, ...)`、`discard_unsaved`、`NoteChangedExternally.kind`、`Search` request_id、`SearchResults` 错误通道。
- §10.3 `.state` 完整字段、保存/回放协议、journal 单调 seq、崩溃窗口。
- §10.4 自动保存防抖 800ms + 失败 5s 重试。
- §10.5 自身写入多 hash 去重、消费二次判定、删除/重命名三态、冲突条 A/B（含删除）。
- §10.6 主线程同步更新索引的当前实现偏差说明。
- §11.2 启动顺序、启动对账、按 NoteId 幽灵检测、路径 upsert、`IndexReady`。
- §11.3 trigram 缺失回退 LIKE。
- §15 `egui-winit` 的 `arboard` 剪贴板特性与依赖说明。
- §19 已实现/未实现/待验证最终汇总。
- §20 M2 手工验收清单（含标记退格、复制/粘贴、大段 Markdown 粘贴项）。
- §9.5/§19 同步了七轮手工反馈修复（焦点/光标/标题/选区/剪贴板、大段粘贴解析与布局缓存、主题与滚动点击、列表编号与 marker、底部回车自动滚动与列表退格、嵌套/混合列表编辑）以及行编辑模式（当前块源码、其余块行内/表格渲染）。
- 参考实现调研：[EDITOR-REFERENCE-NOTES.md](../EDITOR-REFERENCE-NOTES.md)。

---

## 7. 手工测试反馈修复（两轮）

用户首轮手工验收反馈中，3 个编辑器代码问题已修复；journal 与外部普通 Markdown 两项为设计行为说明：

首轮结果：首启（1）通过；笔记切换（3）通过；外部复制的普通 Markdown（2）不出现；修改后 journal 被自动保存清空（行为说明）；左方向键焦点/光标/`###` 标题输入（4）为编辑器缺陷，已修复并加回归测试。

1. **左方向键两次后焦点跳到搜索框**：egui 会把未被聚焦控件 event filter 锁定的方向键解释为焦点导航。`EditorView::show` 现在在持焦时设置 `EventFilter { horizontal_arrows: true, vertical_arrows: true, .. }`，并对本帧方向键显式 `move_focus(FocusDirection::None)`，取消方向键焦点导航。回归测试 `arrow_keys_do_not_move_focus_from_editor`。
2. **`### ` 标题转换后无法继续输入**：标记删除后 `DocHandler` 的光标可能暂时保留旧 offset（超过新文本长度），后续 `InsertText` 因越界被静默拒绝。`EditorView::current_cursor` 现将 offset 夹到当前块 char 长度内。回归测试 `heading_marker_sequence_keeps_focus_and_accepts_followup_input`。
3. **光标/点击定位有时落到字符上**：原实现用“行宽 × 字符比例”估算，比例字体与 CJK 下不准确。现在：
   - 光标绘制使用与渲染相同的 egui galley `pos_from_cursor` 实际位置；
   - 点击命中新增 `hit_test_galley`，用 `galley.cursor_from_pos` 返回真实 char offset。回归测试 `caret_x_uses_galley_positions`、`galley_hit_test_matches_real_cursor_positions`。
4. **修改后看不到 journal**：这是预期行为。journal 在命令 apply 后立即追加，但自动保存（800ms 成功后）按设计清空 journal。要观察回放，应在输入后 800ms 内查看，或编辑后立即 `kill -9`。
5. **从外部复制普通 `.md` 不出现**：Karst 笔记必须带 YAML frontmatter（`id`/`title`/`created`/`updated`）。无 frontmatter 的普通 Markdown 被 `read_note` 拒绝并被列表/索引跳过；现在会在终端输出“忽略无法解析的笔记文件”日志。复制带 Karst frontmatter 的笔记应正常出现。如需要“纯 Markdown 自动导入并生成 frontmatter”，属于新的产品需求，需要单独确认是否改写源文件。

二轮手工反馈：

6. **首行 `### ` 转标题后无法删除标题格式**：标题不再保存字面 `###`，而是块类型。现在标题块首按 Backspace 先降级为 Paragraph（去掉标题格式），再次 Backspace 才与上一块合并。回归测试 `backspace_at_heading_start_demotes_to_paragraph`。
7. **先有正文，再在行首补 `## ` 不识别**：标记转换不再要求整块文本就是标记；空格触发时只检查光标前文本是否为合法标记，保留光标后的既有正文。命令顺序调整为 `SetBlockKind` 后 `DeleteRange`，使转换后光标位于正文开头。回归测试 `space_after_marker_at_block_start_converts_existing_tail_text`、`marker_at_line_start_with_existing_text_and_heading_demote`。
8. **无法复制/粘贴**：新增同块鼠标拖选、`Ctrl/Cmd+C/X/V`、粘贴替换选区和输入覆盖选区；启用 `egui-winit` 的 `arboard` 特性以接入系统剪贴板（Linux Wayland 使用 wl-clipboard-rs）。回归测试 `copy_selection_emits_clipboard_text`、`paste_inserts_at_cursor_and_replaces_selection`。**当前限制**：选区仅支持同一块内；跨块选区、Shift+方向键选区和 Ctrl+A 尚未实现。

三轮手工反馈：

9. **粘贴 `M2-FINAL-REPORT.md` 很慢且不格式化**：原实现逐行执行 `SplitBlock`/`InsertText`，产生数百个批次、撤销记录和 journal 追加；每行一次 `apply_batch` 克隆 + fsync，长文明显卡顿。现在多行 Markdown 粘贴先经 `parse_fragment` 解析为块，再用**一次** `apply_batch` 替换当前块前后文并插入所有块；只写一条 journal、只占一层撤销。回归测试 `markdown_paste_parses_blocks_in_one_journal_batch`、`markdown_paste_preserves_prefix_and_suffix`。本地 debug 探针完整粘贴当前报告（约 1.2 万字符）得到 164 个块、1 条 journal，粘贴计算约 6.7 ms（不含渲染）。标题/列表/引用/代码块会形成块；表格、任务列表等未支持结构仍降级，行内 Markdown 仍保留源码。
10. **列表项内嵌套代码块导致粘贴失败**：解析器把嵌套代码块/引用并入列表项时保留了换行，违反 `ListItem.text` 不含 `\n` 的不变量，整批 `InsertBlock` 校验失败。现在嵌套文本折叠为空格；回归测试 `list_item_nested_code_and_quote_are_collapsed_to_one_line`。
11. **长文滚动/粘贴后重复布局**：`EditorView` 不再每帧清空布局缓存，而是按 `content_hash(block)` 与宽度/DPI 环境逐块失效，只重排新增/修改块。回归测试 `layout_cache_reuses_unchanged_blocks_and_invalidates_changed_ones`。这是对 Nomo 的可见优先/缓存策略的轻量借鉴；完整渐进视口尚未实现。

四轮手工反馈：

12. **暗色主题下代码块白底**：截图反馈中代码块在暗色界面是亮白底色。`render::paint_block` 现使用 `ui.visuals().code_bg_color`，不再硬编码浅灰 245。截图中的 Markdown 表格仍会降级为段落、行内 Markdown 仍保留源码，这是当前未支持的格式范围，不是粘贴批次性能问题。
13. **截图排版排查（源文丢失）**：当前 `M2-FINAL-REPORT.md` 原始源码被 `parse_fragment` 解析时，首块是 `Heading(1)`，表格行保留 `|`，P2-1 是 4 个 `ListItem`。但截图中 `#`、`|`、`-` 都消失，P2-1 的四条列表变成缩进代码块（白底框），说明剪贴板拿到的是渲染后的文本而不是 Markdown 源文。当前粘贴链路只接收纯文本，无法从渲染文本恢复结构；需要从 `.md` 源文件复制，或后续支持 HTML 剪贴板/内部 clipboard fragment（参考 Nomo/Vellora）。即使复制源文，当前表格与行内富文本渲染仍不完整——“基本排版”确实还不达标。
14. **滚动后鼠标点击定位不准**：`ScrollArea` 的 `content_rect.top()` 已随内容一起上移，旧实现又把 `viewport.min.y` 作为 `scroll_y` 交给命中测试，导致内容 y 被加了两次滚动偏移。现在先由 `visible_text_rect` 将内容坐标视口还原为屏幕可见区域，再配合 `scroll_y` 换算；回归测试 `visible_text_rect_restores_scrolled_screen_viewport`。

五轮手工反馈：

15. **列表（有序/无序）未正确渲染**：`ListItem` 之前只用于缩进文本列，没有绘制项目符号/编号。现在：
   - 渲染层绘制 `•` 或 `"1."/"2."`，并在 `text_offset_x` 中为 marker 预留 26px 列宽（布局、命中与选区共用）；
   - `ListItem` 新增 `number` 字段，解析时保留原始起始编号（如 `0.`、`5.`）与嵌套序号；旧数据缺字段时按 1 反序列化；
   - `list_item_numbers` 按同层连续项派生编号，进入子层不打断父层编号，遇到非列表块/类型切换时重置；
   - 序列化使用派生编号，有序列表不再全部写 `1.`；`SplitBlock` 新有序列表项序号加一。
   - 回归测试 `old_list_item_without_number_deserializes_as_start_one`、`ordered_list_numbers_preserve_start_and_nesting`、`list_items_paint_bullets_and_derived_ordered_numbers`。

六轮手工反馈：

16. **文档底部回车后光标行不可见**：编辑器之前只负责绘制，没有把光标位置反馈给 `ScrollArea`；回车产生的新行落在视口外，光标不可见。现在当键盘/编辑导致 `doc_changed || cursor_moved` 时，在 `ScrollArea` 内对 `caret` 调用 `scroll_to_rect_animation(..., ScrollAnimation::none())` 立即跟随；纯鼠标滚动/点击不自动跟随。回归测试 `enter_at_bottom_scrolls_new_caret_into_view`。
17. **列表项块首 Backspace 直接合并前一行**：用户无法退出继续列表。现在 `Heading` 与 `ListItem` 在块首第一次 Backspace 都只执行 `SetBlockKind(Paragraph)` 去掉块格式（列表 marker 消失），第二次 Backspace 才合并前块；空列表项回车后按 Backspace 可直接退出列表。回归测试 `backspace_at_list_item_start_demotes_to_paragraph`。

七轮手工反馈：

18. **嵌套列表与混合列表编辑**：嵌套由解析事件栈识别，扁平模型保存每项的 `ordered/indent/number`；`list_item_numbers` 按缩进维护编号栈，因此 `1.` 下嵌 `-`、`-` 下嵌 `1.` 都可正确保存、渲染和序列化。编辑上新增：
    - `Tab` 将当前列表项及后续更深子树缩进一级（前面必须有同层或更浅层列表项，首项不能凭空缩进）；
    - `Shift+Tab` 将当前项及子树反缩进一级，顶层无操作；
    - 列表项在块首输入另一种 marker 再按空格（如有序项输入 `- `、无序项输入 `1. `）可切换有序/无序，并保留当前 `indent` 与已有正文；同类型 marker 不会转换；
    - 键盘创建示例：`1. outer` → Enter → Tab → `- inner`，得到有序列表嵌套无序列表。
    - 回归测试 `empty_ordered_list_item_switches_to_unordered_preserving_indent`、`empty_unordered_list_item_switches_to_ordered_with_start_number`、`same_list_type_marker_is_not_converted`、`list_item_type_switch_preserves_existing_text`、`tab_indents_list_subtree_and_shift_tab_outdents`、`tab_and_shift_tab_key_events_change_list_indent`、`keyboard_creates_ordered_list_with_nested_unordered_list`。

表格与行内渲染（行编辑模式）：

19. **单编辑器行编辑模式（当前行源码、其余行渲染）**：
    - `BlockKind` 新增 `Table`；解析启用 `Options::ENABLE_TABLES`，表格保留原始 Markdown 源码，序列化往返不丢表格；
    - 取消独立预览模式，中央面板只保留一个编辑器。编辑器聚焦时，普通块中光标所在块显示 Markdown 源码（粗体标记等可见、可编辑），其余块按渲染样式显示；编辑器失去焦点时所有块均按渲染样式显示；
    - 非当前块的行内 Markdown 解析为带样式 run（粗体用 strong 色、斜体、删除线、链接下划线、任务列表标记），表格渲染为网格（表头底色、列对齐、单元格内行内样式）；行内代码按代码 run 的 byte 范围自绘圆角矩形背景（半径 4px、比行高上下各留 2px），连续两行代码背景之间保留 4px 间隙，不再使用会互相粘连的 egui 矩形背景；
    - 点击普通非当前块时，通过渲染文本到源码的 char 偏移映射把光标放到对应源码位置，并激活该块显示源码；离开后恢复渲染；
    - **表格特殊处理**：表格默认渲染为网格（即使光标落在表格上，例如打开或粘贴表格后），只有点击表格、按 Enter 或开始输入才进入表格源码编辑（显示整张表源码）；按 Esc、点击其他块或点击表格源码下方空白退出源码编辑并恢复网格；表格处于网格选中状态时绘制蓝色边框；
    - **手工输入表格**：在空段落输入以 `|` 开头和结尾的表头行（如 `| a | b |` 或 `|||`）后按回车，自动转为 `Table` 块并补全 `| --- | --- |` 分隔行，光标落在下一行继续输入数据行；若先输入表头再输入分隔行，回车会把两段合并为 `Table` 块；
    - **指针手势锁**：一次鼠标按下激活块或退出表格源码编辑后，按住不放的后续帧不再用旧指针坐标重新命中已经变化的布局，避免表格网格与源码编辑状态反复切换；松开后解锁；
    - **表格字体统一**：表格源码编辑使用正文比例字体（`Style::font_size`），与渲染网格的单元格字体一致；布局测量、光标与命中同步，避免点击表格进入编辑时字体跳变；代码块与行内代码仍使用等宽字体；
    - **行内保护前缀**：`parse_inline` 解析前加普通文字前缀、解析后剔除并校正源码偏移，避免 pulldown-cmark 把行首的 `1. `、`- `、`# `、`> `、`---` 等当作块级语法吞掉；标题 `## 1. 标题` / `## - 标题` 与列表项/引用/表格单元格中的列表样前缀都会原样渲染；
    - 非当前块的实际渲染高度由 egui 字体测量后写入 `MemoryLayoutCache`，滚动与可见块裁剪与渲染结果一致；
    - **边界**：当前是“行/块级”编辑模式，不是编辑区内所见即所得的行内富文本或表格单元格编辑；点击表格会显示整张表的源码，单元格编辑需后续升级。
    - 回归测试 `inline::tests::*`（4 个）+ `markdown::tests::table_variants_are_parsed_as_table`、`rendered::tests::*`（8 个）、`view::tests::inactive_blocks_render_inline_markdown_active_block_shows_source`、`clicking_inactive_block_activates_it_and_shows_source`、`inactive_table_renders_grid_and_click_activates_source`、`parsed_markdown_table_renders_when_cursor_on_paragraph`、`table_renders_by_default_when_cursor_is_on_table`、`pasting_table_into_empty_note_renders_grid`、`escape_leaves_table_source_editing_and_restores_grid`。

---

## 8. 编辑器格式支持与 Rust 生态改造建议

### 8.1 当前编辑器支持的格式

| 类型 | 输入/触发 | 当前行为 |
| --- | --- | --- |
| Paragraph | 默认 | 普通文本块 |
| Heading 1–6 | 块首输入 `# `..`###### `（或先有正文后在行首补标记再按空格） | Heading(n)，Enter 后新块回到 Paragraph；块首 Backspace 先降级为 Paragraph |
| 无序列表 | `- ` 或 `* ` | `ListItem{ordered:false, indent, number:0}`；渲染 `•`，Enter 继续同类型，Tab/Shift+Tab 缩进/反缩进，块首输入 `1. ` 可切换为有序 |
| 有序列表 | `1. `、`12. ` 等 + 空格 | `ListItem{ordered:true, indent, number}`；保留起始编号（`0.`/`5.` 等），按同层连续项派生编号并渲染 `1.`/`2.`；Enter 新项序号加一，Tab/Shift+Tab 缩进/反缩进，块首输入 `- ` 可切换为无序 |
| 引用 | `> ` | Quote 块；多行文本可含 `\n`（IME/粘贴） |
| 代码块 | ```` ``` ```` 或 ```` ```lang ```` + Enter | CodeBlock（可选 lang）；块内 Enter 插入换行；背景色跟随 egui 主题 `code_bg_color` |
| 分隔线 | `---` 或 `***` + Enter | Divider，并在其后自动补一个空 Paragraph |
| 表格 | 粘贴/解析 Markdown 表格；手工输入 `| a | b |` + Enter 或表头 + 分隔行 + Enter | 保留为 `Table` 块；默认渲染为表格网格，点击/Enter/输入后进入源码编辑，Esc/点击外部恢复网格；手工输入自动补分隔行/合并为表格 |
| 行内 Markdown | `**粗体**`、`*斜体*`、`` `code` ``、链接、删除线、任务列表 | 当前行编辑时显示原始 Markdown 源码，其余块渲染为富文本 run |

暂不支持：编辑区内所见即所得的行内富文本编辑、表格单元格编辑、图片内联、脚注、数学公式、HTML 富文本渲染；跨块选区、Shift+方向键选区、Home/End/PageUp/PageDown、Ctrl+A、跨块拖选、光标闪烁。

剪贴板：支持同块鼠标拖选后的 `Ctrl/Cmd+C`、`Ctrl/Cmd+X`、`Ctrl/Cmd+V`，以及输入覆盖选区；系统剪贴板通过 `egui-winit` 的 `arboard` 特性启用。粘贴多行 Markdown 时会解析为块（标题/列表/引用/代码块/表格等），整段粘贴作为一个批次写入；表格保留源文，行内 Markdown 保留源码。

### 8.2 参考 Rust 生态的改造建议

- 现有编辑器是「块模型 + 自绘 egui 视图」，选择、命令、撤销、IME、journal 都与 `karst-editor` 深度绑定。直接换成另一个 Markdown 编辑器通常意味着重写 shell/输入/主题/保存链路。
- [egui_commonmark](https://github.com/emilk/egui_commonmark) 与 [egui_markdown](https://github.com/membrane-io/egui_markdown) 是 egui 的 Markdown **查看器/渲染器**，不是块编辑器；可借鉴其行内渲染与缓存方式，但不能直接替换当前编辑器。
- [iced-markdown-editor](https://lib.rs/crates/iced-markdown-editor) 是 iced 的 WYSIWYG CommonMark 组件（工具栏、撤销、剪贴板、表格等），功能更完整，但采用它需要把 UI 栈从 egui/winit 换到 iced，和当前 M2 架构不兼容。
- [COSMIC Text Editor](https://rustutils.com/tools/cosmic-text-editor) 基于 iced + cosmic-text，说明 cosmic-text 适合做高质量文本 shaping/选区/多语言；它不是 egui 的即插即用编辑器控件。Zed/GPUI 也不是面向第三方 egui 应用的可嵌入通用编辑器。

建议分两步：
1. **短期（M2/M3）**：保留当前块编辑器和 egui，补齐跨块选区、Shift+方向键、Home/End、Ctrl+A；当前行编辑模式已提供非当前块的行内/表格渲染，编辑区内所见即所得的行内富文本与表格单元格编辑需要进一步升级布局/光标映射。
2. **长期（独立 ADR）**：若目标是完整 WYSIWYG（表格、图片、任务列表、工具栏），再做一次 `iced-markdown-editor`/`cosmic-text` 技术验证，决定是否替换 UI 栈；不要在 M2 内直接重写。

### 8.3 本轮参考实现调研（Vellora / Nomo）

- [Vellora](https://github.com/mirad-tech/vellora)：MIT；C++/Qt 6 + Rust 核心。其 [`md/src/model.rs`](https://github.com/mirad-tech/vellora/blob/main/md/src/model.rs) 用 `Segment::source` 保留每个顶层块的原始字节，[`md/src/edit.rs`](https://github.com/mirad-tech/vellora/blob/main/md/src/edit.rs) 的 `splice_markdown` 只重写变更块并带 8 MiB 有界解析缓存；Qt 侧粘贴是一次 `insertText` + 撤销组。可借鉴“保留源文、局部重写、粘贴单事务”，但完整引入需要独立模型升级。
- [Nomo](https://github.com/nomo-md/nomo)：AGPL-3.0-or-later；Rust + GPUI。其 `clipboard_content.rs` 会把外部剪贴板 Markdown 解析为结构，并用 clipboard fragment 保留源文本；`markdown-loading.md` 描述了可见区优先、渐进挂载、4 ms 预算和布局缓存；源码/WYSIWYG/双栏共享同一文档与撤销历史。可借鉴“剪贴板解析、缓存按内容/环境失效、共享历史”；**代码不直接复制**。
- 本轮已落地：多行 Markdown 粘贴解析成块并单批次写入（一次 journal/一层撤销）、列表项嵌套结构换行折叠、布局按内容哈希 + 宽度/DPI 失效、表格源码保留，以及行编辑模式（当前块源码、其余块行内/表格渲染、点击映射回源码光标）。未落地：Vellora 的 source-preserving segments、Nomo 的完整渐进视口/布局 LRU/内部 clipboard fragment、编辑区内所见即所得的行内/表格单元格编辑。
- 详细记录与许可证结论见 [EDITOR-REFERENCE-NOTES.md](../EDITOR-REFERENCE-NOTES.md)。

---

## 9. 结论

M2 的代码实现、自动化测试与设计文档收口已完成。三个 P0 级数据安全项、五个 P1 行为项、四个 P2（含 trigram 降级）、七轮手工反馈中的编辑器问题以及行编辑模式下的表格/行内渲染均已处理。当前唯一未完成的是 **§5 用户手工验收重新执行**；通过后即可关闭 M2 并进入 M3。
