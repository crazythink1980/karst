# Karst M2 Phase A 修复报告（P0 四项）

> **历史归档（2026-12-23）**：本文记录 M2/M2.5 阶段的历史状态与验收过程，当前状态与后续计划以 [../PROJECT-REVIEW-2026-12.md](../PROJECT-REVIEW-2026-12.md)、[../ROADMAP.md](../ROADMAP.md) 与 [../DESIGN.md](../DESIGN.md) 为准。

| 项 | 内容 |
| --- | --- |
| 日期 | 2026-12-20 |
| 阶段 | M2 修复 Phase A（P0-1～P0-4） |
| 设计决策 | P0-3 采用方案 A（`.state` 持久化 `block_ids`），并补充 journal 单调 seq 与内容指纹作为提交标记 |
| 结果 | 四条 P0 已修复；**M2 仍处于 No-Go**，剩余 P1/P2 见 §5 |
| 验证 | `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`（416 个测试）通过 |

---

## 1. 变更摘要

### P0-1：BlockId 高水位与索引用例

- `karst-index`
  - `upsert_from_parsed` 在事务内把每个块的 `(block_id, note_id, ord, content_hash)` 写入 `block_ids`（`INSERT OR IGNORE`），重建与增量保存都覆盖。
  - `next_block_id()` 改为取 `blocks` 与 `block_ids` 两表最大值的最大值 + 1，重建/保存后高水位不会倒退。
  - 索引拒绝 `BlockId(0)`，返回 `IndexError::InvalidBlockId`，避免占位 ID 污染索引。
- `karst-app`
  - 首建笔记不再硬编码 `BlockId(1)`，改为先向索引 `alloc_block_id`。
  - 所有 `alloc_block_id(...).unwrap_or(BlockId(0))` 分配路径已移除；统一用 `restore_blocks_with_index`，分配失败上抛。
  - `save_note_now` 保存前拒绝包含 `BlockId(0)` 的块。
- 启动重建逻辑移到 `karst-app::startup::rebuild_index_if_empty`，与 `App::new` 共用；重建时块 ID 同步回 `block_ids`。

### P0-2：`.state` 接入启动回放

`.state` 结构扩展为：

```json
{
  "saved_md_hash": 123,
  "saved_journal_seq": 7,
  "saved_journal_hash": 456,
  "block_ids": [1, 2, 5],
  "next_block_id": 6
}
```

- 保存顺序：读当前 journal 与旧 state → 写 `.md` → 注册自身写入 → 写 `.state` → 清 journal → 更新索引。
- 启动判定：仅当 `saved_md_hash == 当前 md`、`saved_journal_seq >= journal 最大 seq`、`saved_journal_hash == 当前 journal 原始字节指纹` 三者同时满足，才认为 journal 已落盘；否则回放。
- **评审修正**：初始评审探针把「md 与 state 哈希相同」直接当作「journal 已落盘」，这在正常未保存编辑时同样成立，会丢最后一次保存后的编辑。因此 Phase A 增加了 journal 的单调 `seq`（清空后继续递增）与指纹，二者必须同时匹配。相同 journal 命令在保存后再次出现时，seq 会变大，不会被误判。
- 回放成功后写 `.md` → 写新 `.state` → 清 journal → 刷新索引；旧版 `.state` 缺少新字段时按默认值回放，保守处理。
- `.state` 已落盘而 journal 尚未清零的分支会先清 journal，再刷新对应索引，避免「md 已新、索引仍旧」的残留。

### P0-3：统一运行时与回放的 BlockId 空间

- 启动顺序调整（`karst-app::run`）：

  ```text
  Vault::open
    → IndexDb::open
    → rebuild_index_if_empty（空索引时用 .state.block_ids 恢复）
    → replay_journals（索引旧块优先，.state 兜底）
    → App::new
    → karst_shell::run
  ```

- 索引为空时，`.state.saved_md_hash == 当前 md` 且块数一致的笔记按 md 顺序恢复 `block_ids`；否则分配新 ID。
- journal 回放：
  - 索引有旧块（索引存在时主路径）→ `match_block_ids` 保持 ID。
  - 索引无旧块但 `.state` 可信任（md 哈希一致）→ 直接按 `.state.block_ids` 恢复。
  - 两者都没有 → 新分配 ID 并回放；若命令引用旧 ID 失败，保留 journal 并明确告警，不静默写错位数据。
  - 分配器起始值取索引高水位、`.state.block_ids` 最大值 +1、`.state.next_block_id` 和旧块最大值的最大值。
- 删除 `index.db` 后：
  - 有 `.state` + journal → 恢复 ID 并回放（含 `SplitBlock` 用例）。
  - `.state` 也缺失 → 重新分配 ID，回放失败并保留 journal（明确降级）。

### P0-4：外部修改冲突状态

- `karst-ui` 新增 `ConflictState { note_id, disk_path, reason }` 与 `UiState.conflict`。
- 当前笔记有脏编辑时收到外部修改事件 → 进入冲突态（不再只是 `error_message`）。
- 冲突期间阻止所有非显式写入路径：
  - `auto_save` 返回 `Ok(false)` 且不调用 `save_note_now`；
  - Ctrl+S / `save_current_note` 返回错误；
  - `switch_note` 返回错误；
  - 关闭 `flush` 失败，窗口保留（沿用 D-14）；
  - 冲突条 A/B 是唯一放行入口。
- 冲突条（顶部面板）提供：
  - **A 以磁盘版本重载（丢弃我的修改）**：`open_note` + `Backend::discard_unsaved(note_id)` 清掉本地未落盘 journal + 重建 `EditorView`。
  - **B 保留我的修改（覆盖磁盘）**：立即 `save_note_now`，成功后清冲突与 dirty。
- `Backend` 新增 `discard_unsaved`；`karst-app` 实现为 `Vault::journal_clear`。
- `UiState::install_note` 统一替换编辑器并同步 `current_note_id`；外部无脏重载也会刷新笔记 ID。

---

## 2. 单测清单（新增/更新）

本轮测试从 397 增加到 **416**（+19）。新增或重做覆盖如下：

### index（22，+3）

- `rebuild_registers_every_block_id_and_high_water`
- `upsert_registers_runtime_allocated_ids_in_block_ids`
- `zero_block_id_is_rejected_instead_of_polluting_index`

### vault（58，+3）

- `legacy_state_without_new_fields_deserializes_with_defaults`
- `journal_fingerprint_tracks_bytes_and_missing_file`
- `journal_seq_continues_after_clear_when_state_records_high_water`
- `journal_state_write_read_roundtrip_various_hashes` 扩展为完整字段往返。

### app / startup（32，+9）

- `first_created_note_split_save_reopen_uses_unique_ids`
- `deleted_index_rebuild_restores_ids_and_keeps_editing_workable`
- `state_matching_md_and_journal_clears_journal_without_replay`
- `unsaved_edits_after_save_are_replayed_even_though_state_md_hash_matches`
- `identical_journal_command_after_save_is_replayed_not_skipped`
- `replay_uses_index_block_ids_when_runtime_id_is_not_one`
- `rebuild_and_replay_restore_ids_from_state_after_index_deleted`
- `missing_index_and_state_keeps_journal_when_ids_cannot_be_restored`
- `deleted_index_with_state_replays_split_using_recorded_high_water`

### ui（25，+4）

- `conflict_blocks_auto_save_flush_and_switch_note`
- `conflict_resolution_a_reloads_disk_and_discards_journal`
- `conflict_resolution_b_saves_local_and_clears_conflict`
- `render_with_conflict_draws_bar_without_writing`
- `note_changed_externally_three_states` 更新为冲突态语义。

### 与原始评审探针的对应

| 原始探针 | Phase A 回归覆盖 |
| --- | --- |
| 重建后 `next_block_id` 回退 | `rebuild_registers_every_block_id_and_high_water`；`deleted_index_rebuild_restores_ids_and_keeps_editing_workable` |
| 首建笔记分配器重发 ID1 | `first_created_note_split_save_reopen_uses_unique_ids` |
| `.state` 未被回放读取 | 两个回调分支：`state_matching_...`（跳过）与 `unsaved_edits_...`（回放）；另加 `identical_journal_command_...` 覆盖内容相同但 seq 递增 |
| 第二篇笔记 BlockId 非 1 回放失败 | `replay_uses_index_block_ids_when_runtime_id_is_not_one`；`deleted_index_with_state_replays_split_using_recorded_high_water` |

> 原始探针 3 的预期已在评审报告和本报告中更正：`md 哈希 == state 哈希` 不能单独作为跳过回放的条件。

---

## 3. 工具验证

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过，0 警告 |
| `cargo test --workspace` | 通过，416 个测试全绿 |
| 临时探针文件 | 无残留；新增测试均为正式回归测试 |

测试分布：`core 42`、`editor 169 单测 + 5 集成`、`editor-egui 53`、`index 22`、`shell 10`、`ui 25`、`vault 58`、`app 32`；`karst-clipper`/`karst-ai`/`karst-sync` 仍为 0。

---

## 4. 已实现 / 未实现 / 待验证

### 已实现（本轮）

- BlockId 分配高水位在 `upsert` / `rebuild` / `open_note` / 首建 / 回放五条路径一致；`BlockId(0)` 在索引与保存路径被拒绝。
- `.state` 的 md 哈希、journal 单调 seq、journal 指纹、`block_ids`、`next_block_id` 写入、读取与旧格式兼容。
- 启动顺序：索引 → 空索引重建 → 回放 → 更新索引 → shell。
- journal 回放使用索引旧块或 `.state.block_ids`，失败保留 journal。
- 外部冲突态与 A/B 处理；自动保存/Ctrl+S/切换/flush 不再越权写盘。
- UI 顶部冲突条；`Backend::discard_unsaved`。
- 删除索引后重建、含 `SplitBlock` 的 journal 恢复、`.state` 缺失降级均有自动化测试。

### 未实现（Phase A 范围外）

- P1-1 外部删除/重命名事件区分与三态处理；重命名后的保存路径。
- P1-2 已有索引启动时与磁盘对账（当前仅 `is_empty` 时重建）。
- P1-3 撤销/重做不排期自动保存；P1-4 外部重载恢复光标；P1-5 保存路径。
- P2-1 自身写入去重竞态；P2-2 搜索请求竞态/错误吞掉；P2-3 自动保存失败重试；P2-4 trigram 降级判断；P2-5 进度事件与后台重建。
- M3–M6（剪藏、AI、平台收口、同步）及行内富文本等长期项。

### 待验证

- 真实窗口下的冲突条 A/B 点击与键盘操作（当前只做 headless render 与状态机测试）。
- 真实 OS notify（inotify）端到端时序，包括连续保存、外部修改、删除、重命名。
- 手工验收：在 Fedora GNOME Wayland 上执行外部修改冲突、删除 `index.db` 重启、搜索与编辑。
- Windows/macOS 路径与文件锁行为。
- D-5：`md 已写、state 未写`（第 1→2 步之间）仍按设计接受重复回放窗口，Phase A 未关闭。

---

## 5. M2 状态与剩余项

Phase A 修复了四条 P0，但 **M2 仍不通过最终验收**：

1. 外部修改矩阵的「删除」列未区分事件，当前仍把删除当作修改事件；`P1-1` 未处理。
2. 已有索引启动时不做磁盘对账，离线外部变更可能让搜索结果过期；`P1-2` 未处理。
3. 自动保存、搜索、通知去重等 P2 缺陷仍在。

建议进入 Phase B 时按 `docs/M2-REVIEW.md` 的优先级处理 P1：先做外部删除/重命名与保存路径（P1-1/P1-5），再做启动对账（P1-2）、撤销/重做自动保存（P1-3）、外部重载光标恢复（P1-4）。

---

## 6. `docs/DESIGN.md` 增补

已同步更新：

- 文档版本与适用阶段：M2 Phase A 后状态。
- §1 当前状态表：索引/UI/SHELL/APP 状态与测试计数。
- §4.3 `Backend` 增加 `discard_unsaved`，补充冲突处理说明。
- §10.3 `.state` 完整字段、保存顺序、启动判定、journal 单调 seq、crash 窗口对照。
- §10.5 冲突显式状态与 A/B 实现说明。
- §10.6 索引同步写入的当前实现偏差说明。
- §11.2 启动顺序、空索引重建用 `.state.block_ids`、BlockId 高水位规则。
- §19 已实现/未实现/待验证汇总更新为 Phase A 后状态。
