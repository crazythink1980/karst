# Karst M2 阶段评审报告

> **历史归档（2026-12-23）**：本文记录 M2/M2.5 阶段的历史状态与验收过程，当前状态与后续计划以 [../PROJECT-REVIEW-2026-12.md](../PROJECT-REVIEW-2026-12.md)、[../ROADMAP.md](../ROADMAP.md) 与 [../DESIGN.md](../DESIGN.md) 为准。

| 项 | 内容 |
| --- | --- |
| 评审对象 | 当前 karst 工作区（M0/M1 + M2 实现快照） |
| 评审日期 | 2026-12-20 |
| 评审范围 | M2「Vault 与检索」：notify 矩阵、笔记列表、标签筛选、索引/重建、搜索、自动保存及与 M1 journal/session 的集成 |
| 基线说明 | 当前目录不是 Git 仓库，无法给出提交号/diff；本报告基于现有工作区文件 |
| 结论 | **M2 不通过（No-Go）**。功能面大部分已落地，但存在多项 P0 数据一致性/崩溃恢复问题，两项验收均不能判定通过 |

> 说明：`docs/DESIGN.md` 顶部仍写「M2 待开始」、§19 仍写「M2 Step 2/3 已完成/M2 剩余」，与实际代码不一致。本报告以工作区代码和实际运行结果为准。

> **Phase A 后续更新（2026-12-20）**：P0-1～P0-4 已在 Phase A 修复并加入回归测试，当前门禁为 416 个测试全绿；实现与验证见 [M2-PHASE-A-REPORT.md](M2-PHASE-A-REPORT.md)。本报告保留原始评审发现；其中 P0-2 的初始探针与修复规则已按下文和 Phase A 报告修正（仅 md 哈希不能判重，必须叠加 journal 单调 seq/指纹）。M2 仍待处理 P1/P2，尚不能标记完成。

> **Phase B 后续更新（2026-12-20）**：P1-1～P1-5 与 P2-4 已修复，当前门禁为 434 个测试全绿；实现与验证见 [M2-PHASE-B-REPORT.md](M2-PHASE-B-REPORT.md)。剩余项集中在 P2-1/2/3、P2-5 的后台进度与真机验收，M2 最终收口见 Phase C。

> **Phase C / M2 最终更新（2026-12-20）**：P2-1/P2-2/P2-3 已修复；七轮手工反馈中的编辑器问题（方向键焦点、标题转换后输入、galley 精确命中/光标、标题退格降级、行首补标记识别、同块选区与复制/粘贴、大段 Markdown 粘贴解析与布局缓存、主题色、滚动后点击坐标、列表 marker/编号、底部回车自动滚动、列表块首退格、嵌套/混合列表缩进与类型切换）以及单编辑器行编辑模式（普通块当前块显示源码、其余块渲染行内 Markdown；表格默认渲染为网格并支持手工输入表头/分隔行识别，点击/Enter/输入进入源码编辑，Esc/点击外部恢复网格）以及系统默认字体接入也已处理，最终门禁为 543 个测试全绿。M2 实现完成，等待用户重新执行手工验收。M2.5（设计系统 + 行内灰色揭示 + 格式快捷键 + 硬换行 + UI 重构）随后完成，当前门禁见 [M2.5-REPORT.md](M2.5-REPORT.md)。汇总见 [M2-FINAL-REPORT.md](M2-FINAL-REPORT.md)。剩余非阻塞项为 P2-5 的 `IndexProgress`/后台重建与真机手工验收。

---

## 1. 结论摘要

M2 已实现的主体功能包括：侧边栏搜索/标签筛选/虚拟化笔记列表、多笔记切换、SQLite 索引与 FTS5/trigram 搜索、notify 文件监听、tokio 后台任务与 waker、防抖自动保存、从索引恢复 BlockId、`.state` 文件写入。

工程门禁是干净的：`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 均通过，共 **397 个测试**（core 42、editor 169+5、editor-egui 53、index 19、shell 10、ui 21、vault 55、app 23）。但门禁没有覆盖关键 M2 验收路径，存在以下阻断项：

1. **全量重建或首启新建笔记后，BlockId 分配器会重新发出已存在的 ID**，随后写索引会触发唯一约束冲突。
2. **启动回放完全不使用 `.state`**，在「md 已写、journal 未清」的崩溃窗口会重复执行命令、污染正文。
3. **启动回放从 1 重新派生 BlockId，与运行时从索引恢复的 ID 空间不一致**，会导致正常笔记的 journal 回放失败；若 journal 存在时删除索引，则 ID 映射根本不可恢复。
4. **外部修改冲突没有真正的冲突状态**：仅显示错误文本，自动保存仍会按原 deadline 覆盖磁盘上的外部版本。

因此当前状态适合描述为「M2 功能已铺开，但数据安全与验收闭环未完成」，不建议关闭 M2 或进入 M3。

---

## 2. 验证记录

### 2.1 已执行的门禁

| 命令 | 结果 |
| --- | --- |
| `cargo fmt --all -- --check` | 通过 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 通过，0 警告 |
| `cargo test --workspace` | 通过，397 个测试全绿 |
| 依赖边界抽查 | `karst-index` 仅依赖 core + rusqlite；`karst-shell`/`karst-ui` 未依赖 vault/index；工作区未引入 `eframe` |

测试分布：`core 42`、`editor 169 单测 + 5 集成`、`editor-egui 53`、`index 19`、`shell 10`、`ui 21`、`vault 55`、`app 23`。`karst-clipper`/`karst-ai`/`karst-sync` 仍为 0 测试空壳（属 M3–M6 范围）。

### 2.2 评审期间临时探针（已删除，未改动产品代码）

针对测试未覆盖的路径添加了 4 个临时集成探针，结果如下：

| 探针意图 | 结果 |
| --- | --- |
| 全量重建后 `next_block_id()` 应大于已重建块的 ID | **失败**：期望 2，实际 1 |
| 首启新建笔记后分配器不得重新发出该笔记首块的 ID | **失败**：`alloc.alloc()` 与首块同为 `BlockId(1)` |
| `.state` 是否被回放消费（初始探针以 md 哈希匹配为判重依据） | **发现未接入**；该判重依据后续确认不充分，修正见 P0-2 |
| 第二篇笔记的 journal 引用运行时 BlockId 2 时应能回放 | **失败**：`回放失败：块不存在：2；保留 journal` |

这 4 个探针分别对应下文 P0-1（两个场景）、P0-2、P0-3。P0-2 的初始探针状态组合不能区分「正常未保存编辑」与「保存后未清 journal」，因此其预期在 Phase A 被修正；P0-2 本身（`.state` 未被回放消费）仍成立。

### 2.3 本次未能验证的部分

- 未启动真实窗口做 Fedora GNOME/Wayland 手工验收。
- 未对真实 OS notify（inotify）做端到端时序测试；现有测试主要验证纯函数和 watcher 创建。
- 未做 Windows/macOS 验证，也未做删除 `index.db` 后的完整手工重启验证。
- 未进行磁盘满/只读等写失败注入的端到端 UI 验收。

---

## 3. M2 范围盘点

| M2 能力 | 当前实现 | 判定 |
| --- | --- | --- |
| Vault notify 监听、临时文件过滤、自身写入去重 | `VaultWatcher` + 回调 → tokio channel；去重基于路径、内容哈希、3s TTL | 部分实现；去重存在时序窗口（P2-1） |
| 外部修改三态矩阵（未打开/已打开无脏/已打开有脏） | 未打开：刷新列表；无脏：重新打开并替换 `EditorView`；有脏：只显示错误文本 | **不通过**；无冲突条/无 A/B 操作、自动保存仍可覆盖（P0-4） |
| 外部删除处理 | `Removed` 与修改复用同一事件；UI 尝试 `open_note`，失败被静默忽略 | **不通过**（P1-1） |
| 侧边栏笔记列表 | `ScrollArea::show_rows` 虚拟化；点击切换并先保存当前笔记 | 已实现 |
| 标签筛选 | 聚合 frontmatter `tags`，支持多选（当前为 OR 语义） | 已实现；无指定 AND 语义的测试/说明 |
| 索引 schema / 能力探测 / FTS5 + trigram / LIKE 回退 | 已实现；FTS5、trigram、短查询 LIKE 有自动化测试 | 基本实现；trigram 缺失时的降级判断有误（P2-4） |
| 搜索异步任务 | 300ms 防抖，后台查询并通过事件返回 | 基本实现；存在旧查询覆盖新结果的竞态（P2-2） |
| 全量重建 / 启动自动重建 | 仅当 `notes` 表为空时重建；启动路径同步执行；不发送进度事件 | 部分实现；ID 生命周期断裂（P0-1），已有索引时不校验磁盘（P1-2） |
| BlockId 从索引恢复 | `open_note` 用旧块 + `match_block_ids`；索引分配全局 ID | 运行时可用；重建后序列丢失（P0-1），与 journal 回放 ID 空间冲突（P0-3） |
| 自动保存 | shell `about_to_wait` 800ms 防抖；保存经 Backend 走 md → state → clear journal → index | 基本实现；撤销/重做不排期（P1-3），失败不重试（P2-3） |
| 崩溃恢复 `.state` | `.state` 写入有了，但回放启动路径没有读取 | **未接入**（P0-2） |
| Backend 事件契约 | `IndexProgress`/`IndexReady`/`Conflict` 已定义 | 后台从未发出这三个事件（P2-5） |
| 搜索结果/列表刷新 | UI 处理 `SearchResults`/`NoteList` | 可用；搜索错误被吞掉（P2-2） |

### 验收项对照（DESIGN §16.2）

| M2 验收项 | 结果 | 说明 |
| --- | --- | --- |
| 外部修改三态矩阵行为符合 §10.5 | **未通过** | 有脏时只弹错误、没有冲突状态与 A/B 选项；自动保存可能覆盖外部修改；删除事件和修改事件无法区分；无真实 notify 端到端测试 |
| 删除 `index.db` 后重启自动重建可搜 | **无法判定通过** | 重建入口存在且搜索层有测试，但重建后 BlockId 序列丢失，后续编辑/保存/索引更新会冲突；缺少完整 E2E 验证 |

---

## 4. 阻断级问题（P0）

### P0-1：全量重建/首建笔记后 BlockId 分配器与已存块脱节

**位置**

- `crates/karst-app/src/app.rs:55-89`：App 启动重建时先把 `index.alloc_block_id` 分配出的 ID 放进块，再调用 `rebuild_from_parsed`。
- `crates/karst-app/src/app.rs:195-218`：空 vault 新建笔记时硬编码 `BlockId(1)`，没有向 `block_ids` 登记。
- `crates/karst-index/src/indexer.rs:58-78`：重建先 `clear_rows`，再插入块。
- `crates/karst-index/src/schema.rs:158-165`：`clear_rows` 删除 `block_ids` 并清空 `sqlite_sequence`。
- `crates/karst-index/src/indexer.rs:133-141`：`next_block_id` 只查 `block_ids`，不看 `blocks`。

**问题**

重建时先分配 ID，然后把 `block_ids`（ID 分配历史）全部清空；但 `blocks` 中保留了已分配的 ID。此后 `next_block_id()` 从 1 开始，与现存块 ID 重叠。首次启动且 vault 为空时，`first_or_create_note_path` 又硬编码 `BlockId(1)` 且不登记，导致同一问题。

**Phase A 补充**：运行期由 `EditorView` 的 `BlockIdAllocator::alloc()` 产生的新块 ID（例如 `SplitBlock`）也不会自动写入 `block_ids`，只在保存时进入 `blocks`。因此只修 rebuild/first_create 仍不够，必须覆盖所有 upsert 路径，或让 `next_block_id` 同时参考 `blocks`。

**影响**

- 新建笔记首次切块/插入块可能再次得到 `BlockId(1)`；保存到索引时两个块同 ID，触发 `blocks.block_id` 唯一约束，`save_note_now` 在 md 已写、journal 已清之后返回 Index 错误。
- 删除 `index.db` 后重启虽然能重建出可搜索数据，但下一次编辑、保存或增加新块会失败/索引停留在旧版本。
- 违反「index 可删除、可重建」和「文件系统是唯一真相源」的核心约束。

**必须修复**

- 重建后必须保持 `block_ids` 的高水位：`rebuild_from_parsed` / `upsert_from_parsed` 均把块 ID 写回 `block_ids`；`next_block_id` 同时取 `blocks` 与 `block_ids` 的最大值 + 1。
- `first_or_create_note_path` 必须通过索引分配块 ID，不能硬编码 1。
- 分配失败不要 `unwrap_or(BlockId(0))` 继续构造文档；应把错误上抛，避免 0 号重复 ID 污染索引。
- 增加「删除 index.db → 重启 → 编辑并保存」「首启新建笔记 → 切块 → 保存」，以及「保存 → 重新打开 → 再次切块 → 保存」的端到端测试（P0-1 修复时已覆盖）。

### P0-2：启动回放没有消费 `.state`，崩溃窗口会重复执行命令

**位置**

- `crates/karst-app/src/startup.rs:19-68`：回放直接读取 journal 并逐条 apply，从未调用 `journal_state_read`。
- `crates/karst-app/src/app.rs:258-263`：保存路径确实写了 `.state`，随后才清 journal。
- `crates/karst-vault/src/journal.rs:124-153`：`.state` 读写 API 已实现。

**问题**

启动路径没有消费 `.state`，在「md 已写、journal 未清」的崩溃窗口会重复执行命令。**但修复不能仅按 `saved_md_hash == 当前 md 哈希` 跳过回放**：正常未保存编辑时 md 仍是上次保存的版本，其哈希同样等于仍停留在上次保存的 `.state`，此时必须回放 journal。两者无法仅靠 md 哈希区分。

Phase A 复核后修正：`.state` 必须额外记录已纳入 md 的 journal 最大 seq（journal seq 清空后继续单调递增）与 journal 字节指纹；只有 md 哈希一致、seq 覆盖当前 journal、指纹也一致时才直接清 journal，否则回放。初始探针的「md 匹配就跳过」预期已在 Phase A 修正，P0-2 结论本身成立（实现前 `.state` 确实未被读取）。

**影响**

崩溃点在第 1 步（md 写成功）和第 3 步（清 journal）之间时，重启会对已落盘的修改重复回放，导致正文重复、块结构错误，甚至后续回放报错。该窗口虽窄，但正是 M2 Step 3 明确要消灭的窗口。

**必须修复**

- `.state` 保存 `saved_journal_seq`、`saved_journal_hash`；启动回放只有三者（md 哈希、seq 覆盖、指纹）都满足时才清 journal，否则回放。
- 回放成功后写回 md 时同样走「写 md → 写 `.state` 含 seq/指纹/block_ids → 清 journal」的完整协议，否则「回放写 md 后、清 journal 前」再次崩溃仍会重复。
- 至少覆盖：md+state 一致且 journal 已落盘（跳过）；md 哈希一致但 journal 是新编辑 / seq 更小（必须回放）；md 新 + state 缺失（应回放）。

### P0-3：运行时用索引恢复 ID，启动回放却从 1 重新派生，ID 空间不一致

**位置**

- `crates/karst-app/src/app.rs:176-187`：运行时 `open_note` 从 `index.note_old_blocks` 恢复旧 BlockId，并在全局 `block_ids` 分配器中取新 ID。
- `crates/karst-app/src/startup.rs:36-40`：启动回放使用 `BlockIdAllocator::new(1)` + `match_block_ids(&[], ...)`，完全忽略索引。
- `crates/karst-app/src/lib.rs:34-43`：启动顺序是先回放 journal，后打开索引。

**问题**

M1 的块 ID 由 md 顺序确定（1..N），所以回放不依赖索引。M2 改为从索引恢复稳定 ID 后，运行时命令（以及 journal 中记录的命令）可能引用更大的 ID，例如多篇笔记共享全局分配器时第二篇的首块是 `BlockId(2)`。重启时回放仍从 1 派生，命令引用的 ID 找不到，回放失败并保留 journal；临时探针实际输出 `回放失败：块不存在：2；保留 journal`。

更根本的冲突是：索引被声明为「可删除、可重建」，但 journal 的命令以索引分配的 BlockId 引用块。若 journal 尚存时索引被删，运行时 ID 空间已经完全丢失，无法用 md 推导出原 ID，此时回放不可能正确。这需要在设计层面定案，而不是局部补丁。

**影响**

- 正常使用下（多笔记、索引分配过非 1 起始 ID、后续切块等）崩溃后 journal 无法回放，用户的未保存修改无法恢复。
- 「删除 index.db」与「存在未清 journal」组合时会丢崩溃恢复能力。

**必须修复**

- 明确可供崩溃恢复的「块身份来源」：要么在 `.karst/` 中保存与索引分离的 note→block ID 映射/快照；要么改造 journal/恢复协议，使其不依赖可丢弃的索引 ID（例如记录初始块序与 ID 的映射）。
- 最小可行方向：启动顺序改为「打开/重建索引 → 用索引旧块 ID 回放 journal → 更新索引」；同时为「索引缺失但 journal 非空」定义可验证的降级/拒绝策略，并让用户知道无法恢复，不能静默重放错位命令。
- 增加测试：两篇笔记（第二篇 ID 非 1）产生 journal 后崩溃，重启内容与 journal 都能正确恢复；删除索引 + 残留 journal 的恢复路径有明确结果。

**Phase A 状态**：采用方案 A（`.state` 扩展 `block_ids` 与 `next_block_id`）；启动顺序改为「打开索引 → 空索引重建（用 `.state.block_ids` 恢复）→ 回放 journal（索引优先，`.state` fallback）→ 更新索引」。已覆盖索引删除 + journal、ID 非 1、含 `SplitBlock` 的回放，以及索引与 `.state` 均缺失时保留 journal。

### P0-4：外部修改冲突只显示错误，自动保存仍会覆盖外部版本

**位置**

- `crates/karst-ui/src/state.rs:530-541`：有脏且当前笔记被外部修改时，仅设置 `error_message`，没有独立冲突状态，也不暂停自动保存。
- `crates/karst-ui/src/state.rs:580-605`：`auto_save` 只看 `dirty` 和 `current_note_id`，不检查冲突。
- `crates/karst-shell/src/shell.rs:250-261`：只要 `last_doc_changed` 到期就调用 `auto_save`。
- `crates/karst-ui/src/state.rs:540-544`：`BackendEvent::Conflict` 也只变成错误文本；后端从未发出该事件。

**问题**

设计 §10.5 要求在「已打开且有脏编辑」时**不覆盖**，显示冲突条，由用户明确选择「以磁盘版本重载（丢弃我的修改）」或「保留我的修改，稍后保存覆盖磁盘」。当前实现没有冲突态，没有选项，也没有阻止自动保存。外部事件到达时若本地 `last_doc_changed` 还在 800ms 窗口内，下一次 `about_to_wait` 就会把本地内容写回磁盘，静默覆盖外部编辑。

**影响**

外部编辑器/Git 操作写入的版本可能被自动保存无声覆盖，属于数据丢失；冲突矩阵验收不通过。

**必须修复**

- 引入 `conflict: Option<...>` 状态；有冲突时 `auto_save` 直接返回，普通 Ctrl+S 也需先确认冲突处理策略。
- 冲突条提供两个明确动作：A 重新从磁盘加载并清除本地改动；B 标记用户知情后继续保存（并决定是否保留外部副本）。
- 冲突未解决前禁止定时保存。

**Phase A 状态**：已实现 `ConflictState` 与顶部冲突条 A/B 操作；冲突期间 `auto_save`、Ctrl+S、`switch_note`、关闭 `flush` 均不写盘；A 通过 `Backend::discard_unsaved` 清除本地 journal。外部删除区分与更完整的删除三态仍属 P1-1。
- 增加 UI 状态机测试：外部修改 + dirty 后到期的自动保存不得调用 `save_note_now`；选择 A/B 后状态正确。

---

## 5. 高优先级问题（P1）

### P1-1：外部删除与外部修改共用事件，删除处理不符合矩阵

**位置**：`crates/karst-ui/src/backend.rs:59-61`、`crates/karst-app/src/app.rs:396-412`、`crates/karst-ui/src/state.rs:530-541`。

`FileEvent::Removed` 最终发出与修改完全相同的 `NoteChangedExternally`，UI 无法区分：

- 当前笔记无脏且被删除：`open_note` 失败被静默忽略，旧 `EditorView` 继续显示；用户后续操作可能重新创建已删除文件。
- 当前笔记有脏且被删除：只显示「保存将覆盖外部修改」，自动保存还会重建文件；设计要求提示未保存修改并询问丢弃/另存。
- 索引删除通过文件名反推 `note_id`，如果用户按 D-13 手动重命名文件，删除事件将无法找到索引记录；同时 `save_note_now` 总是写回 `notes/<note-id>.md`，会在重命名场景下生成重复文件。

需要为事件增加变更类型（修改/删除/新建）或为删除提供独立事件；UI 实现删除三态；索引删除应通过路径/已有索引查找，不应强依赖文件名等于 NoteId。若维护「文件名可独立」的约束，保存也必须使用当前路径而不是固定按 ID 推导。

### P1-2：已有索引启动时不与磁盘对账

**位置**：`crates/karst-app/src/app.rs:55-89`。

只在 `notes` 表为空时重建。应用关闭期间发生的外部修改、新增、删除不会被发现，旧索引继续返回不存在或过期内容；搜索是 M2 的核心功能，用户对此类「离线变更」是合理预期。启动时应至少扫描 `notes/*.md` 并对账（按路径/哈希比较，移除幽灵行、补充缺失行），或在后台重建；同时通过 `IndexProgress`/`IndexReady` 通知 UI。目前这两个事件类型已定义但没有任何发送点。

### P1-3：撤销/重做不会排期自动保存

**位置**：`crates/karst-ui/src/state.rs:420-435`。

Ctrl+Z/Ctrl+Y/Ctrl+Shift+Z 成功改变内容后只设置 `dirty = false -> true`，没有设置 `last_doc_changed = Some(Instant::now())`。如果用户最后一次操作是撤销/重做，shell 没有 deadline，不会自动保存；崩溃时只能依赖 journal 恢复（而 journal 恢复当前受 P0-2/P0-3 影响），普通关闭 flush 才能保存。应在所有内容变更入口统一更新时间戳，或让 `dirty` 本身驱动定时器并使用独立的最后变更时间。

### P1-4：外部重载丢失光标/选区

**位置**：`crates/karst-ui/src/state.rs:530-538`。

无脏时外部修改后新建 `EditorView`，没有恢复光标/选区；设计 §10.5 要求「解析 + BlockId 匹配，恢复光标」。至少应在 BlockId 能匹配的情况下恢复游标，否则回退首块。该行为也可能被自身写入去重的时序误触发（见 P2-1）。

### P1-5：保存始终写规范路径，重命名笔记会产生副本

**位置**：`crates/karst-app/src/app.rs:244-255`；`crates/karst-vault/src/vault.rs:74-77`。

`save_note_now` 不接受当前路径，固定 `vault.note_path(note_id)`。D-13 明确文件名独立、允许手动重命名；若 `notes/` 下 `foo.md` 的 frontmatter `id` 指向某 NoteId，打开后保存会写到 `notes/<id>.md`，旧 `foo.md` 仍在，出现两份同 ID 文件。应让保存路径来自当前打开路径（或由 Vault 解析实际路径），并同步索引路径。

---

## 6. 中低优先级问题（P2）

### P2-1：自身写入去重依赖回调时刻的哈希，存在竞态

**位置**：`crates/karst-vault/src/notify.rs:116-127`、`crates/karst-app/src/app.rs:103-111`、`252-260`。

`register_recent_write` 在 `write_note` 成功之后才登记；OS 事件可能在此之前进入回调线程，回调读不到登记条目 → 发出 `Changed`。或者两次自身保存间隔短于通知投递时延，事件回调读到的是第二次写入后的文件，与第一次登记哈希不匹配，也会发出外部变更事件。消费端的 200ms 去重只按路径合并事件，没有再次检查自身写入登记。后果是误发 `NoteChangedExternally`：无脏时可能无谓重载并丢光标，有脏时可能误报冲突。

建议在消费任务中基于事件/文件内容与最近写入哈希再判定一次，或把自身写入登记与写文件做原子关联，并为「连续保存」增加测试。

### P2-2：搜索结果有覆盖竞态，查询错误被当作无结果

**位置**：`crates/karst-index/src/search.rs:22-28`、`crates/karst-app/src/app.rs:287-295`、`crates/karst-ui/src/state.rs:164-178,516-518`。

- 没有 query 标识/代数：用户输入 A 发起查询，随后输入 B；若 A 的结果后到，会覆盖 B 的结果。清空搜索框后，在途结果也能重新填上 `search_results`。
- `db.search(&query, 50).unwrap_or_default()` 把任何数据库错误都变成空列表，UI 显示「无搜索结果」，没有错误提示/重试。
- 搜索中无 loading 状态（设计 §14 有要求，不过不是本轮 M2 硬验收项）。

建议按查询序号匹配结果（结果中带 query 或 UI 记录 request id），搜索失败改为发错误事件/Toast。另可考虑把 FTS 的 `LIMIT` 与 snippet 生成合并，减少重复查询。

### P2-3：自动保存失败后不重试，直到下一次内容变更

**位置**：`crates/karst-ui/src/state.rs:601-605`。

设计 §10.3 要求失败时保留 journal 并等待下一次重试。当前失败也清 `last_doc_changed`，虽然 `dirty` 保留，但 shell 不再安排 deadline；没有新输入就不会再尝试自动保存，直到用户 Ctrl+S 或关闭 flush。写盘/索引短暂失败时，后续崩溃风险提高。建议保留重试退避 deadline，至少在窗口内重试，并避免无限快速重试。

### P2-4：trigram 不可用时仍用 unicode61 处理中文子串查询

**位置**：`crates/karst-index/src/search.rs:28`、`schema.rs:25-28,43-56`。

`use_like = !fts5 || query 字符数 < 3`，没有检查 `caps.trigram`。如果运行环境的 SQLite 启用了 FTS5 但不存在 trigram 分词器（能力探测已正确设置 `trigram=false`），中文查询会走 `unicode61` 的 FTS 而不会回退 LIKE，子串搜索会漏结果；同时注释声称 FTS5 不可用才退化。应使用 `!self.capabilities().trigram || ...`（或对非 trigram 的 FTS 采用等价降级策略），并加一个模拟能力组合的测试。当前 bundled SQLite 3.50.2 带 trigram，所以本机不触发。

### P2-5：索引进度/就绪事件和冲突事件是「只有类型，没有生产者」

**位置**：`crates/karst-ui/src/backend.rs:56-62`，全仓发送点只有 `NoteChangedExternally`、`NoteList`、`SearchResults`。`IndexProgress`/`IndexReady`/`Conflict` 从未被 `karst-app` 发出，UI 的进度忽略/就绪刷新/冲突处理分支因此是死代码。全量重建又是在窗口创建前同步执行，与设计中「后台重建、发进度」不符。应实现后台重建并发射事件，或删除未使用 API，避免契约假象。

### P2-6：文档与代码状态严重漂移

- `docs/DESIGN.md:6,16` 仍称「M2 待开始」/`karst-index` 等为空壳，但工作区已有 index/ui/app M2 实现。
- `docs/DESIGN.md:1329-1331` 仍列 385 个测试，实际为 397；仍把侧边栏/搜索/自动保存/索引接入列为「M2 剩余」，与代码不符。
- `crates/karst-app/src/lib.rs` 顶部仍声明不依赖 `tokio`/`index`，实际依赖两者；`crates/karst-ui/src/lib.rs` 仍称 M2 侧边栏未实现；`crates/karst-shell/src/shell.rs` 顶部仍写 M1 stub 行为。
- 状态不同步会让后续评审和依赖项判断失真。M2 收口时需统一更新 DESIGN 的总览、里程碑和 §19，并在各 crate 顶部更新阶段说明。

---

## 7. 测试缺口与建议补充

现有 397 个测试主要验证「组件内部 happy path」，以下 M2 关键路径没有覆盖，建议列为 M2 退出门禁：

1. **首启/重建 ID 生命周期**
   - 空 vault 启动 → 创建笔记 → 切块 → 保存 → 搜索；断言无重复 BlockId。
   - 构建多篇笔记 → 删除 `index.db` → 重启 → 搜索命中 → 编辑保存 → 索引仍成功。
   - 重建前存在 `block_ids` 历史时，重建后 `next_block_id` 不倒退。
2. **崩溃恢复协议**
   - journal 追加后崩溃（md 旧）：完整回放并清 journal。
   - md 已写、state 已写、journal 未清：直接清 journal，不重复。
   - md 已写、state 缺失：回放；验证不出现重复内容之外的数据丢失。
   - 多篇笔记、BlockId 非 1 起始时回放成功；索引被删 + journal 存在的明确行为。
3. **notify 三态矩阵端到端**
   - 真实临时目录 + watcher + 应用层消费任务，分别覆盖未打开/无脏/有脏。
   - 外部删除当前笔记（无脏/有脏）、删除未打开笔记。
   - 自身保存不触发外部事件（包括连续保存）。
4. **冲突态与自动保存**
   - 冲突后到达自动保存 deadline 不得写盘；选择 A/B 后的状态与文件内容。
   - 撤销/重做触发自动保存；保存失败后的重试策略。
5. **离线索引对账**
   - 应用关闭时外部修改、新增、删除笔记，重启后搜索与列表/索引一致。
6. **搜索竞态**
   - 连续查询 A/B，A 迟到结果不得覆盖 B；清空后旧结果不得回流。
7. **真实 UI 手工验收**
   - 在 Fedora GNOME Wayland 上复现 M2 验收动作并记录；当前没有本轮的 GUI 证据。

---

## 8. 建议的 M2 收口顺序

1. **先修 ID 与恢复协议（P0-1、P0-2、P0-3）**：这是数据正确性问题，应先统一 BlockId 的高水位与崩溃恢复的唯一 ID 来源，补齐对应自动化测试，再继续验收。
2. **实现真正的冲突状态与删除矩阵（P0-4、P1-1）**：为外部事件补类型，UI 增加冲突条与 A/B 动作，并禁止冲突期间自动保存。
3. **补齐索引生命周期（P1-2、P2-5）**：启动对账、后台重建、进度事件；必要时调整 `.state`/journal 与索引的启动顺序。
4. **收口自动保存与 UI 细节（P1-3、P1-4、P2-2、P2-3）**：统一所有内容变更入口、恢复光标、搜索请求序号、失败重试。
5. **修通知去重与路径语义（P2-1、P1-5）**：避免自身写入误报；支持重命名笔记不生成副本。
6. **完成端到端与真机验收，随后更新 DESIGN.md 与 crate 状态注释**。

完成上述 1–2 后建议再次跑全量门禁和新增的崩溃/notify 集成测试；当前不建议将 M2 标记为完成或进入 M3。

---

## 9. 评审结论

- **M2 主体功能已实现，但当前版本不满足 M2 验收定义**。
- 两个验收项（外部修改三态矩阵、删除 `index.db` 重建可搜）均存在直接阻断。
- 阻断问题集中在：BlockId 分配器/重建、journal 崩溃恢复与 `.state`、外部冲突处理；这些都属于数据安全边界，优先级高于 UI/性能优化。
- 修复 P0 后应重新评审；本报告中的临时探针可作为回归测试的直接来源（探针文件已删除，未改动产品代码）。
