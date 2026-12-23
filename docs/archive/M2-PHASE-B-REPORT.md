# Karst M2 Phase B 修复报告（P1-1～P1-5 + P2-4）

> **历史归档（2026-12-23）**：本文记录 M2/M2.5 阶段的历史状态与验收过程，当前状态与后续计划以 [../PROJECT-REVIEW-2026-12.md](../PROJECT-REVIEW-2026-12.md)、[../ROADMAP.md](../ROADMAP.md) 与 [../DESIGN.md](../DESIGN.md) 为准。

| 项 | 内容 |
| --- | --- |
| 日期 | 2026-12-20 |
| 阶段 | M2 修复 Phase B |
| 范围 | P1-1 外部删除/重命名事件；P1-2 启动对账 + `IndexReady`；P1-3 撤销/重做排期；P1-4 外部重载光标；P1-5 保存路径；P2-4 trigram 降级 |
| 结果 | 全部完成；`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 通过（**434 个测试**） |
| 结论 | M2 的自动化功能验收项已具备判定条件；M2 最终关闭仍待 Phase C（P2-1/2/3 等）与真机手工验收 |

---

## 0. 开工第一项确认：`upsert_from_parsed` 的 path 变更处理

**确认结果：Step 2 已正确处理，Phase B 只需补测试，不需要改 upsert 核心逻辑。**

当前 `karst-index/src/indexer.rs::upsert_inner` 的实际流程是：

1. 按 `note_id` 查 `notes` 的旧 `(content_hash, path)`。
2. hash、path 都相同且块数 > 0 → `Unchanged`。
3. 否则调用 `remove_inner`：按旧 rowid 删除旧 `notes_fts` 行、删除 `blocks`、删除 `notes`。
4. 用新路径插入 `notes`，按新 rowid 插入 `notes_fts`，再插入块并同步 `block_ids`。

因此重命名场景（`foo.md → bar.md`，`note_id` 不变）不会残留旧 FTS 行，也不会触发 `notes.path` 唯一约束。Phase B 新增 `upsert_path_change_moves_rows_and_fts_without_residue` 覆盖：旧路径查不到、新路径可查、`all_note_paths` 只剩新路径、搜索只返回一条且 path 为新路径。

---

## 1. 变更摘要

### P1-1：外部删除/重命名事件区分与三态处理

- `karst-ui::backend` 新增 `ChangeKind { Modified, Removed }`；`BackendEvent::NoteChangedExternally` 增加 `kind`。
- `karst-app::process_file_event`：
  - `Created`/`Changed` → `ChangeKind::Modified`。
  - `Removed` → 先用 **索引 path → note_id 反查**（`IndexDb::note_id_by_path`），不再从文件名反推；删除成功后在索引中删除并推送 `Removed`。
  - 索引里查不到该 path（例如刚创建即删除）→ 推送 `NoteList` 刷新列表。
  - 删除事件被消费时若文件已重新存在 → 按 `Changed` 处理，避免误删刚重建的索引。
- `karst-ui`：
  - 修改事件：原有三态（未打开仅刷新 / 无脏重载 / 有脏冲突）。
  - 删除事件：当前笔记若脏 → `ConflictState { is_deleted: true }`；若无脏 → 关闭当前视图并切到其它笔记（若全删则通过 `first_or_create_note_path` 新建）；未打开 → 仅刷新列表。
  - 冲突按钮按 `is_deleted` 切换文案：修改冲突为“重载/覆盖磁盘”，删除冲突为“放弃并关闭/保留并重新创建文件”。
  - 冲突 B 写 **`conflict.disk_path`** 而不是旧的 `current_note_path`，因此外部重命名后选择保留本地修改会覆盖新路径，不重建旧路径副本。
  - 冲突 A（删除）调用 `discard_unsaved` 后关闭并切到其它笔记。
- 索引新增 `note_id_by_path`、`all_note_paths`。

### P1-5：保存路径不产生副本

- `Backend::save_note_now` 增加 `path: &Path`。
- `karst-app` 写盘、去重登记、索引更新全部使用传入的当前路径；journal/state 仍按 `note_id`。
- UI 的 `flush`、`auto_save`、`switch_note`、冲突 B 都传递当前路径；冲突 B 传冲突的 `disk_path`（覆盖外部重命名后的文件）。
- 建笔记仍使用 `vault.note_path(note_id)`（规范路径）；`open_note` 继续按传入 path 打开。
- 索引 upsert 的路径迁移能力见 §0，已补测试。

### P1-2：启动对账 + `IndexReady`

- 新增 `karst-app::startup::reconcile_index_with_disk`：
  - **幽灵检测按 NoteId**，不是按 path：文件重命名后旧 path 消失但 NoteId 仍存在，不作为幽灵删除，避免丢失稳定 BlockId。
  - 对磁盘笔记按内容 hash + path upsert；路径变化由 upsert 自动迁移。
  - 返回 `ReconcileReport { removed, added, updated, unchanged }`。
- 新增 `prepare_index`：空索引调用 `rebuild_index_if_empty`，非空索引调用 `reconcile_index_with_disk`，两者互斥。
- `karst-app::run` 启动顺序改为：
  ```text
  Vault::open → IndexDb::open → prepare_index → replay_journals → App::new → shell
  ```
- `App::new` 启动时入队一次 `BackendEvent::IndexReady`；UI 收到后提交 `RefreshNoteList`。不发射 `IndexProgress`（按 Phase B 约定）。

### P1-3：撤销/重做排期自动保存

- `Ctrl+Z`、`Ctrl+Shift+Z`、`Ctrl+Y` 成功改变内容后同时设置 `dirty = true` 与 `last_doc_changed = Some(Instant::now())`。
- 回退/重做若有 `content_changed = true` 的 effect 才排期，避免无内容变化的操作触发保存。

### P1-4：外部重载恢复光标

- 当前笔记无脏且收到外部修改时，先保存旧 `EditorSelectionSnapshot`，重载后调用 `EditorView::set_cursor`。
- `set_cursor` 已实现 sanitize：BlockId 仍存在则恢复原 offset；BlockId 消失则回退首块 offset 0。
- 冲突 A（修改冲突）重载时也尝试恢复旧光标。

### P2-4：trigram 降级判断

- 抽出 `should_use_like(caps, query)`：
  ```rust
  !caps.fts5 || !caps.trigram || query.chars().count() < 3
  ```
- FTS5 可用但 `trigram = false` 时，中文子串查询现在回退 `LIKE`，不会误走 `unicode61` 而漏结果。
- 以纯函数单测覆盖能力组合。

---

## 2. API / 行为变更点

| 变更 | 影响范围 |
| --- | --- |
| `BackendEvent::NoteChangedExternally` 增加 `kind: ChangeKind` | `karst-ui` / `karst-app` 匹配分支与全部测试构造已更新 |
| `Backend::save_note_now(note_id, path, fm, blocks)` | `karst-app` 实现、`karst-ui` 所有调用点、`MockBackend` 与测试已更新 |
| `ConflictState` 增加 `is_deleted` | 冲突条文案、冲突 A/B 语义、测试已更新 |
| `IndexDb::note_id_by_path` / `all_note_paths` | 删除事件、启动对账 |
| `App::new` 入队 `IndexReady` | 现有 app 测试 setup 已消费初始事件；新增事件测试 |
| `prepare_index` | `run` 的启动顺序；旧 `rebuild_index_if_empty` 仍供 `App::new` 空索引兜底 |

没有新增第三方依赖，`Cargo.toml` 未变。

---

## 3. 单测清单

本轮测试从 416 增加到 **434**（+18）。

### index（25，+3）

- `note_id_lookup_and_path_listing`
- `upsert_path_change_moves_rows_and_fts_without_residue`
- `capability_gate_falls_back_to_like_without_trigram`

### app / startup（39，+7）

- `save_note_now_uses_current_path_and_recreates_deleted_file`
- `app_new_queues_index_ready_once`
- `removed_event_uses_index_path_lookup_not_filename`
- `removed_event_unknown_path_still_refreshes_note_list`
- `reconcile_adds_updates_removes_and_reports_counts`
- `reconcile_treats_renamed_path_as_move_not_ghost`
- `prepare_index_rebuilds_empty_and_reconciles_nonempty`

### ui（33，+8）

- `removed_note_three_states`
- `removed_conflict_a_discards_and_switches`
- `removed_conflict_b_saves_local_to_recreate`
- `external_reload_restores_cursor_for_unchanged_block`
- `external_reload_falls_back_when_cursor_block_disappears`
- `autosave_uses_current_note_path`
- `undo_and_redo_schedule_autosave`
- `conflict_b_writes_renamed_disk_path`

### 与 Phase B 验收清单对应

| 需求 | 测试覆盖 |
| --- | --- |
| 删除三态 / 冲突 A/B | `removed_note_three_states`、两个 `removed_conflict_*`、app 的 `removed_event_*` |
| 按路径查 note_id | `note_id_lookup_and_path_listing`、`removed_event_uses_index_path_lookup_not_filename` |
| 重命名不产生副本 | `save_note_now_uses_current_path_and_recreates_deleted_file`、`conflict_b_writes_renamed_disk_path`、index path 迁移测试 |
| 启动对账 | `reconcile_adds_updates_removes_and_reports_counts`、`reconcile_treats_renamed_path_as_move_not_ghost`、`prepare_index_rebuilds_empty_and_reconciles_nonempty` |
| `IndexReady` | `app_new_queues_index_ready_once` |
| 撤销/重做排期 | `undo_and_redo_schedule_autosave` |
| 外部重载光标 | 两个 `external_reload_*` 测试 |
| trigram 降级 | `capability_gate_falls_back_to_like_without_trigram` |

---

## 4. 工具验证

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过，0 警告 |
| `cargo test --workspace` | 通过，434 个测试全绿 |
| 依赖检查 | 未修改 `Cargo.toml`，无新增依赖 |

测试分布：`core 42`、`editor 169 单测 + 5 集成`、`editor-egui 53`、`index 25`、`shell 10`、`ui 33`、`vault 58`、`app 39`。

---

## 5. 已实现 / 未实现 / 待验证

### 已实现（Phase B）

- 外部修改/删除事件区分；删除时按索引 path 查 note_id；删除三态与冲突 A/B 语义；删除后文件重建场景。
- 外部重命名后的保存路径、索引路径迁移、冲突 B 目标路径。
- 已有索引启动对账（按 NoteId 幽灵检测、hash/path upsert、报告计数）、空/非空索引分支、`IndexReady`。
- 撤销/重做排期自动保存。
- 外部无脏重载及冲突 A 后光标恢复（BlockId 存在时恢复，否则首块）。
- trigram 缺失回退 LIKE。

### 未实现（Phase B 范围外）

- P2-1 自身写入去重竞态。
- P2-2 搜索请求竞态、搜索错误提示。
- P2-3 自动保存失败重试。
- P2-5 后台重建与 `IndexProgress`（当前启动重建/对账仍是窗口创建前同步执行；`IndexReady` 仅一次）。
- 新建笔记 UI、冲突条样式打磨、主题切换。
- 真机手工验收与真实 OS notify 端到端。

### 待验证

- 真实窗口下冲突条 A/B 点击（删除/修改/重命名三种）与光标恢复效果。
- 真实 inotify 事件序列：连续保存、外部修改、删除、同目录重命名、移出目录（移出在平台事件上可能表现为旧路径 Modify，当前主要依赖新路径修改迁移，需真机确认）。
- 手工删除 `index.db` 后重启、离线改文件后重启的搜索结果与 ID。
- Windows/macOS 文件路径与事件差异。
- D-5「md 已写、state 未写」重复窗口仍按设计接受；未关闭。

---

## 6. `docs/DESIGN.md` 增补

- 顶部阶段/版本更新到 Phase B。
- §1 crate 状态与测试计数（434）。
- §4.3 `save_note_now` 加 path；`NoteChangedExternally.kind`；`IndexReady`。
- §10.5 删除/重命名三态、冲突 `is_deleted`、A/B 删除语义、路径查找实现说明。
- §11.2 启动顺序、启动对账（按 NoteId 幽灵检测）、路径 upsert 确认、路径查询、`IndexReady`。
- §11.3 trigram 缺失回退 LIKE。
- §19 已实现/未实现/待验证更新为 Phase B 后状态。

---

## 7. 结论与下一步

Phase B 的六项范围全部完成，自动化验收通过。M2 的两个原始硬验收项——外部修改三态矩阵、删除 `index.db` 后重启重建可搜——现在都有对应自动化测试与实际实现路径。

但 M2 仍不宣布最终关闭：

1. Phase C 还需处理 P2-1、P2-2、P2-3 与 P2-5 的后台/进度部分；
2. 真实 Fedora GNOME Wayland 手工验收尚未完成；
3. 真实 notify 的删除/重命名时序（尤其移出目录）需真机确认。

下一步建议进入 Phase C 后做 M2 最终收口与手工验收。
