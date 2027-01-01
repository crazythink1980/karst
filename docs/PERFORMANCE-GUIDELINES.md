# 内存、CPU 与空闲开销工程规约

本文件是 Karst 的性能工程参考规约，适用于 `karst-shell`（事件循环/渲染/字体/IME）、`karst-ui`（缓存/重绘/状态）、`karst-editor-egui`（布局/渲染/图片）、`karst-vault`（文件监听）和 `karst-app`（后台任务）。

目标不是“把应用压到最小”，而是保证：

1. **空闲时不做无意义工作**：后台或无输入时 CPU 接近 0；
2. **所有常驻缓存有明确上限**：长时间滚动、切笔记、打开大图不会持续增长；
3. **字体、图片等大对象只加载必要份数**；
4. **事件循环、IME、notify 不产生自激循环**；
5. **每个优化都有可复现的测试或测量证据**。

---

## 1. 强制规则（MUST）

### 1.1 字体

- 比例主字体和等宽主字体必须优先选择小体积拉丁字体，**不得**把 CJK 字体作为 proportional/monospace 主字体。
- 等宽主字体优先与比例主字体同族的 mono 配对（`Noto Sans` ↔ `Noto Sans Mono`、`Adwaita Sans` ↔ `Adwaita Mono`、`Liberation Sans` ↔ `Liberation Mono`、`DejaVu Sans` ↔ `DejaVu Sans Mono`）；同族字体的 ascent/descent 一致，行内代码与正文基线才能对齐。无配对时再按拉丁等宽候选（JetBrains Mono、DejaVu Sans Mono、Liberation Mono、Noto Sans Mono）查找。
- 行内代码使用与正文相同的字号与 `line_height`，仅切换等宽 family；不得通过缩小字号（如 0.95×）导致英文高度/基线与正文不齐。
- CJK 优先选择 `Noto Sans CJK SC` / `Noto Sans SC` / `Source Han Sans SC` 同一族：常规用 Regular face，strong 优先加载该族独立 Bold face（fontdb weight ≥ 600）。同类实现有两种系统形态：可变字体（如 Fedora 的 `NotoSansCJK-VF.ttc`）同一份字节分别生成 400/700 `FontData`；静态字体（如 UOS 的 Regular/Bold 分文件）则分别加载两个 face，内存约为两份字体大小。没有独立 Bold face 时沿用常规 face 并通过 `wght=700` 可变轴加粗。只有系统没有这些字体时，才退回文泉驿/Droid 常规候选（strong 复用同一份）。拉丁主字体同样优先使用独立 Bold face。
- CJK fallback 选择顺序必须小体积优先：
  `WenQuanYi Micro Hei` → `WenQuanYi Zen Hei` → `Droid Sans Fallback` → `Noto Sans CJK SC` → `Noto Sans SC` → `Source Han Sans SC` → `Microsoft YaHei` → `PingFang SC`。
- 不得依赖 `NotoSansMonoCJK-VF.ttc` 这类 30MB 级等宽 CJK TTC 作为常规路径；`KARST_CJK_FONT` 可显式覆盖 family 名或字体文件路径。
- TTC 必须传递 `FaceInfo.index` 到 `FontData.index`；同一字体文件必须用 `Arc` 共享字节。
- 启动时必须输出实际选中的字体日志，至少包含：`proportional`、`monospace`、`cjk_fallback`、`emoji` 的族名与文件大小。格式参考：

```text
karst-shell: proportional=Noto Sans (wght 400, 0.68MB, index=0), monospace=Noto Sans Mono (wght 400, 0.54MB, index=0), cjk_fallback=Noto Sans CJK SC (wght 100, 31.17MB, index=2), cjk_bold=reuse-cjk_fallback, emoji=Noto Emoji (wght 400, 0.85MB, index=0)
```

- 字体选择逻辑必须与真实 `fontdb` 解耦，允许通过 mock `FontSource` 测试候选顺序、覆盖、复用与去重，不依赖机器上实际安装了哪些字体。

禁止的写法：

- 在 `select_fonts` 里用“任一字体含 CJK”来决定是否需要 CJK fallback；必须按 proportional/monospace 分别决定。
- 在每一帧或每个笔记切换时重新读取/注册字体。
- 把整个 CJK TTC 同时当 proportional 和 monospace 主字体加载。

### 1.2 缓存

任何新增的 `HashMap` / `Vec` / `VecDeque` 常驻缓存，必须在代码注释或设计文档中写清：

- 缓存 key 与 owner；
- 最大条目数或字节/像素预算；
- 淘汰策略（LRU/视口裁剪/清空时机）；
- 裁剪后如何保持 UI 不跳变（尤其是滚动高度）。

当前强制默认值：

| 缓存 | 上限/策略 | 位置 |
| --- | --- | --- |
| 最近文档 `note_cache` | 2 个完整 `EditorView`；移入缓存时调用 `clear_visual_caches()` 释放布局/渲染/图片缓存，保留 Document、undo、滚动位置 | `karst-ui/src/state/actions.rs` |
| `UndoStack` | 最大深度 256；命令文本粗估 8MB 预算；超限从最旧记录淘汰，始终保留最新一条 | `karst-editor/src/undo.rs` |
| 图片纹理 `ImageCache` | 最多 32 项；约 64MB RGBA8 像素预算（16M 像素）；按 LRU 淘汰；滚回可重新加载；单张纹理上传前最大边长 2048；本地图片由**单线程后台队列**解码（generation 取消），按 `(path, mtime, len)` 失效 | `karst-editor-egui/src/view/image.rs` |
| `rendered_paints` | 只保留视口上下各 2 个缓冲块 + active/cursor/selected/表格编辑块 | `karst-editor-egui/src/view/layout.rs` |
| `source_paints` | 源码/活动块（CodeBlock 高亮、MathBlock/Table 源码等）galley 缓存，与 `rendered_paints` 同视口裁剪；内容 hash/宽度/字体/主题/块类型变化失效 | `karst-editor-egui/src/view/layout.rs` |
| 代码高亮防抖 | 仅当前光标 `CodeBlock`：≤8KB 即时；≤32KB 45ms；>32KB 180ms；非活动块与缓存命中零开销；文本立即更新，高亮延后 | `karst-editor-egui/src/view/layout.rs` |
| `RevealState` | 单条缓存 `(block_id, visible_text_hash, cursor_offset)`；失焦不写缓存，切块/文本/光标变化失效 | `karst-editor-egui/src/view/mod.rs` |
| `SidebarModel` | 按 `note_list_revision`/`notebook_list_revision`/`tags_filter`/`collapsed_notebooks` 失效；缓存过滤分组、标签计数、唯一标签/笔记本、扁平行与总高；笔记树/标签列表仅构造视口内行 | `karst-ui/src/state/sidebar_model.rs` |
| 正文标签缓存 | 每个笔记路径保存 `(content_hash, inline_tags, last_used)`；LRU 容量 2048；内容 hash 变化/删除笔记显式清理 | `karst-vault/src/vault.rs` |
| 布局高度 | 离屏释放行盒，但通过 `MemoryLayoutCache::release_layout_preserving_height` 写入高度估算；`total_height`/`block_top` 必须稳定 | `karst-editor/src/layout.rs` |

额外规则：

- **不得**把 `MemoryLayoutCache` 的高度/前缀和简单丢弃：滚动条依赖总高，离屏只能释放“行盒细节/渲染 galley”，不能释放高度。
- 图片纹理缓存淘汰后不能导致“图永远变占位”：被绘制时通过 `get()` 刷新 LRU；可见图片不能因为一次插入被驱逐到消失。
- 图片解码禁止在 UI 线程同步读盘/解码（首帧只投递后台队列并返回 `Loading` 占位）；后台线程只做解码/降采样，纹理上传必须在主线程；同一 URL 的旧 generation 结果必须丢弃；源文件删除/改写后按 `(path, mtime, len)` 失效。
- 图片解码禁止同时保留 `DynamicImage` + `to_rgba8()` 副本 + `ColorImage` 三份完整 RGBA；先按源通道格式（RGB/RGBA）降采样，再在超过 2048 最大边长时生成小尺寸 `ColorImage`；上传前释放中间缓冲，布局/显示使用原图尺寸比例，纹理像素预算按实际上传纹理统计。
- Linux glibc 会在堆中保留已释放的中等大小块；大纹理（≥256KB）上传完成后在 shell 调用一次 `malloc_trim(0)` 归还空闲堆页，避免图片解码峰值把 VmRSS 长期抬高。其它平台/分配器为空操作，不随每帧调用。
- 撤销栈不得无限增长；不得在每次 push 时做完整序列化，只做命令文本/结构的粗估字节数。
- 缓存容量或预算变更必须更新本文件、相关测试和 README/DESIGN 的基线说明。

### 1.3 事件循环与重绘

- `RedrawRequested` 事件**只能**由本次帧的 `repaint_delay` 决定下一次重绘；不得根据 `egui-winit` 对 `RedrawRequested` 返回的 `response.repaint == true` 再次 `request_redraw()`。
- 延迟重绘必须使用 `ControlFlow::WaitUntil(deadline)` 调度；**不得**使用 `egui_ctx.has_requested_repaint()` 来决定立即 `request_redraw`（该 API 对延迟重绘也返回 true，会造成忙循环）。
- 模态框、Toast、loading 等不得无条件每帧 `request_repaint()`：
  - 新模态只在“无模态 → 有模态”的切换帧请求一次，依赖 egui 自身的淡入动画完成后停止；
  - Toast 前 3 秒只调度一次 `request_repaint_after(3s)`，淡出阶段 16ms；
  - loading 动画 33ms 调度，不逐帧立即重绘。
- `Shell` 必须把 `repaint_delay`（0、有限值、`Duration::MAX`）明确转换为“立即重绘 / WaitUntil / Wait”三态，且延迟超过阈值（当前 1 小时）按无需定时处理。
- 重绘调度逻辑必须有纯函数测试，至少覆盖 `Duration::ZERO`、有限小延迟、`Duration::MAX` 和 `RedrawRequested` 响应。

### 1.4 IME

- `WindowHostImpl::set_ime_cursor_area()` 必须缓存上一次发送的区域（量化到整数逻辑像素），只有区域实际变化才调用 winit。
- 不允许每帧无条件调用 `set_ime_cursor_area()`；Wayland 的 IME 可能在每次 `set_cursor_rectangle` 后回发 `Ime::Preedit("")`，进而触发 egui 立即重绘。
- `set_ime_allowed()` 同样应避免无变化时反复调用 winit（winit 内部虽会去重，但应用层保持幂等更安全）。
- IME 区域的量化/去重逻辑必须有单元测试（相同区域不转发、真实变化才转发）。

### 1.5 文件监听（notify）

- 在 notify 回调中，**必须先按事件类型过滤，再读取文件内容计算 hash**。
- `Access(_)`、`Modify(Metadata(_))`、`Any`、`Other` 必须在任何 `std::fs::read` 之前返回 `None`。
- 只有 `Create` 和内容变化的 `Modify` 才允许读取文件做自身写入去重；`Remove` 不读取文件。
- 路径过滤必须使用共享的 `is_valid_note_path`（扁平笔记本模型：`notes/*.md` 与 `notes/<notebook>/*.md`，隐藏组件/深层目录忽略）；watcher 与 `list_notes` 必须使用同一规则。
- 任何“回调里读取文件/触发文件系统”的行为，都要检查是否可能通过 inotify/notify 再次触发自身，形成自激循环；必要时在测试中显式覆盖 Access/Open 事件。
- 后台消费任务（200ms 防抖）不得对单个事件重复做全量扫描；文件内容 hash 只在需要的变更事件上计算。

---

## 2. 建议规则（SHOULD）

- 性能优化优先选择“减少加载/唤醒次数”而不是“压缩业务数据”；
- 新增图片解码路径要限制显示尺寸或至少记录像素预算；大图峰值内存（解码后 RGBA + ColorImage + 纹理）必须纳入估算；
- `note_cache`、图片缓存和撤销栈的容量修改应附带一次 release 二进制 VmRSS 对比；
- 缓存/事件的调试日志必须通过环境变量控制（例如 `KARST_DEBUG_REPAINT`），不得在默认路径刷屏；
- 诊断 CPU 问题时先看线程名与 `/proc/<pid>/task/*/stat`，再判断渲染器/字体/notify/IME；
- 渲染后端 `wgpu`/`glow` 的切换是独立决策：先用同一 release 二进制对比 VmRSS 与 CPU，再决定默认值，不要混入缓存或模型重构。

---

## 3. 测量方法

### 3.1 内存（VmRSS）

使用 release 二进制，记录空 vault、打开一篇普通笔记、打开含图片笔记三个场景：

```bash
cargo build --release -p karst-app
target/release/karst --vault <vault>
ps -o pid,rss,vsz,comm -p $(pgrep -n karst)
```

注意：

- `ps` 的 `RSS` 是当前常驻页；字体、纹理和 allocator 峰值看采样，不要只看一次；
- 字体日志中的 `MB` 是字体文件字节数，不等同于 RSS（还有 egui 字体 atlas、wgpu 缓冲等）；
- debug 二进制体积和 RSS 都明显更大，只用于功能验证，不要拿 debug 数据作为发布基线。

### 3.2 CPU（瞬时占用）

`ps %CPU` 是进程启动以来的平均值，启动阶段的 wgpu/索引初始化会污染前几秒的读数。空 vault 场景下等 4 秒后，用 `/proc/<pid>/stat` 的 `utime+stime` 差值计算瞬时占用：

```bash
pid=$(pgrep -n karst)
hz=$(getconf CLK_TCK)
read u1 s1 < <(awk '{print $14,$15}' /proc/$pid/stat)
sleep 2
read u2 s2 < <(awk '{print $14,$15}' /proc/$pid/stat)
echo "cpu_percent=$(( (u2+s2-u1-s1) * 100 / (2 * hz) ))%"
```

正常空闲结果应为 0–2%。线程级排查：

```bash
ps -L -p "$pid" -o tid,pcpu,stat,comm | sort -k2 -nr | head -10
```

典型线程名：

- `notify-rs inoti`：文件监听线程；异常高占用优先检查 Access 自激；
- `llvmpipe-*`：软件 GPU 渲染线程；仅在持续重绘/交互时出现高占用；
- `karst`：主事件循环；反复 tessellate/paint 说明存在持续重绘。

### 3.3 判断“是否仍在持续重绘”

临时使用 `KARST_DEBUG_REPAINT` 调试日志时，重点观察：

1. `repaint_delay` 是否长期为 `0ns`；
2. `raw_input.events` 中是否每帧出现重复事件（尤其是 `Ime(Preedit { text: "" })`）；
3. `egui_ctx.repaint_causes()`（egui 0.37 可用）给出请求重绘的文件/行号；
4. 没有输入后渲染帧数是否停止增长。

该调试环境变量只允许作为本地诊断，不应保留默认输出。

---

## 4. 回归测试要求

任何内存/CPU 优化至少满足以下一条：

- **纯逻辑测试**：如字体候选顺序、CJK fallback 唯一性、undo 字节预算、IME 区域去重、delayed repaint deadline；
- **headless egui 测试**：构造 `Context`，`run_pass` 2–5 帧并推进 `RawInput.time`，断言稳定帧的 `viewport.repaint_delay` 不为 0；模态淡入需要先预热 2–3 帧再断言稳定；
- **缓存行为测试**：LRU 条目/像素预算、离屏 `rendered_paints` 清理但 `total_height`/`block_top` 不变；
- **notify 测试**：构造 Access/Open 事件，断言在任何 hash 读取前返回 `None`；路径规则测试必须覆盖隐藏组件、深层目录和顶层笔记本。

推荐的最小测试集：

```text
idle_editor_does_not_request_continuous_repaint
stable_modal_does_not_request_continuous_repaint
redraw_requested_does_not_trigger_another_redraw_from_egui_response
delayed_repaint_deadline_schedules_finite_delays_only
access_open_events_are_ignored_before_hash_read
ime_area_cache_only_reports_real_changes
image_cache_evicts_by_entry_and_pixel_budget_lru
offscreen_blocks_release_render_paints_but_keep_total_height
default_depth_is_bounded_and_undo_respects_byte_budget
```

测试中涉及时间的逻辑必须显式推进 `RawInput.time`；否则 egui 的 `Area` 淡入/动画可能永远停在第一帧，导致 `repaint_delay` 断言误判。

---

## 5. 反模式对照表

| 反模式 | 现象 | 正确做法 |
| --- | --- | --- |
| 把 CJK TTC 同时作为 proportional 与 monospace 主字体 | 常驻 RSS 增加 30–60MB | 拉丁主字体 + 单一 CJK fallback，`Arc` 复用 |
| 全局 `system_has_cjk` 任一主字体为 CJK 就跳过 fallback | 另一 family 中文缺字 | 按 family 分别注入 CJK fallback |
| 无上限 `HashMap` 缓存纹理/galley | 滚动/切笔记后 RSS 持续上升 | 明确数量/像素/视口预算与淘汰 |
| 离屏直接 `layout_cache.remove` | 总高变化、滚动条跳动 | `release_layout_preserving_height` 保留高度估算 |
| `RedrawRequested` 后再 `request_redraw` | 永久 60fps，后台 CPU 10%+ | 重绘只由 `repaint_delay` 决定 |
| 在 `WindowEvent` 里对 `RedrawRequested` 使用 `response.repaint` | 同上 | 跳过该事件，见 `should_request_redraw_for_event` |
| 用 `has_requested_repaint()` 判断延迟重绘 | 延迟请求被当成立即请求，忙循环 | `repaint_deadline` + `ControlFlow::WaitUntil` |
| 每帧无条件 `set_ime_cursor_area` | Wayland 回发 `Ime::Preedit("")`，持续重绘 | 整数像素量化 + 变化才转发 |
| notify 回调先读文件算 hash | `notify-rs inoti` 线程 80–100%，空 vault 也高 CPU | 先过滤 `Access`/`Metadata`，再按需 hash |
| modal 每帧 `request_repaint` | 模态打开时空闲 CPU 高 | 只在模态从无到有的切换帧请求一次 |
| 把 `ps %CPU` 启动平均值当空闲占用 | 误判仍高 | 启动 4 秒后用 `/proc/<pid>/stat` 差分采样 |

---

## 6. 评审检查清单（PR Checklist）

提交涉及性能的改动前逐项确认：

- [ ] 新增缓存有容量/预算/淘汰策略，且测试覆盖超额行为；
- [ ] 字体选择不把 CJK 当主字体；CJK fallback 只加载一份且能被 mock 测试；
- [ ] 事件循环没有对 `RedrawRequested` 二次请求重绘；
- [ ] 延迟重绘通过 `repaint_deadline`/`WaitUntil`，没有用 `has_requested_repaint()` 代替立即重绘；
- [ ] 模态/Toast/loading 不在每帧无条件 `request_repaint`；
- [ ] IME 候选框只在区域变化时转发；
- [ ] notify 事件在读取文件前完成事件类型过滤；
- [ ] 已有 headless 重绘测试或新增对应回归测试；
- [ ] 文档中的默认数值、测试计数和 `DESIGN.md`/`DESIGN-UI.md` 同步；
- [ ] 如果改了默认缓存/字体/渲染后端，附上 release 二进制的 VmRSS 与空闲 CPU 对比（或明确标注待用户实测）。

---

## 7. 当前默认值与历史案例

### 7.1 当前默认值（2026-12-26）

- 字体：拉丁 proportional 优先 `Inter / Noto Sans / DejaVu Sans / Liberation Sans / Cantarell / Adwaita Sans`；拉丁 monospace 优先 `JetBrains Mono / DejaVu Sans Mono / Liberation Mono / Noto Sans Mono / Adwaita Mono`；CJK fallback 文泉驿优先，其次 Droid，再次 Noto。
- 本机实测日志（Fedora 可变字体）：`proportional=Noto Sans (wght 400, 0.68MB)`、`monospace=Noto Sans Mono (wght 400, 0.54MB)`（与正文同族配对，行内代码/正文基线一致）、`cjk_fallback=Noto Sans CJK SC (wght 100, 31.17MB)`、`cjk_bold=reuse-cjk-fallback`、`emoji=Noto Emoji (wght 400, 0.85MB)`。可变字体一份字节同时生成常规/粗体两个 `FontData`。静态字体系统（如 UOS）会显示 `cjk_bold=Noto Sans CJK SC (wght 700, ...)`，约多一份 Bold 字体常驻，这是中文真实粗体的必要开销；日志里的 `wght` 字段可用于确认是否误用了常规 face。
- note cache：2；undo：256 条 / 8MB；图片缓存：32 项 / 约 64MB RGBA8 像素预算（后台单线程解码、`Loading` 占位、`(path, mtime, len)` 失效）；离屏渲染缓存：视口 ±2 块（`rendered_paints` + `source_paints`）；源码块高亮防抖：8KB/32KB/180ms；`RevealState` 单条缓存；`SidebarModel` 按 revision/过滤/折叠失效；正文标签缓存 2048 条 LRU。

### 7.2 2026-12-26 空闲 CPU 事件复盘

本次用户报告“内存降到约 48.8MB，但后台/前台 CPU 仍为 12–15%”。排查中发现并依次修复了三类独立问题：

1. **notify 自激循环**：`translate_event` 先读文件再过滤事件；inotify 监听 `OPEN`/`CLOSE_NOWRITE`，读取触发 Access 事件，再次读取，形成死循环。`notify-rs inoti` 线程在 debug 下 80–99% CPU。修复为先按事件类型过滤，只有 Create/Modify 才读。
2. **IME 候选框重复上报**：编辑器每帧调用 `set_ime_cursor_area`，Wayland IME 回发 `Ime::Preedit("")`，egui 因此每帧要求重绘。修复为候选框区域整数像素量化 + 变化才发送。
3. **RedrawRequested 重绘链**：`egui-winit` 对 `RedrawRequested` 返回 `repaint: true`，Shell 又 request_redraw，导致永久重绘。修复为 `should_request_redraw_for_event` 忽略该事件。

此外，早先还修复了模态 `modal_dialog` 每帧无条件 `request_repaint`、Toast/loading 逐帧请求，以及 `about_to_wait` 将延迟重绘误判为立即重绘的调度问题。

本地验证结果（空 vault、wgpu、debug 二进制）：修复后空闲 4 秒起连续 2 秒 `/proc/<pid>/stat` 的 CPU tick 增量为 0，渲染帧数停止增长；notify 线程不再进入高 CPU 列表。release 的 VmRSS/CPU 最终数值仍需在目标 Fedora/UOS 环境实测确认。

---

## 8. Release 构建体积

根 `Cargo.toml` 已配置 release profile：

```toml
[profile.release]
strip = true
lto = "thin"
codegen-units = 1
panic = "abort"
```

2026-12-26 实测（Fedora x86_64，当前依赖集）：

| 构建 | 文件大小 | `size` text | 说明 |
| --- | ---: | ---: | --- |
| 默认 release（未 strip） | 25MB | 18.95MB | `.symtab` + `.strtab` 约 5.9MB；未启用 LTO/单 codegen unit |
| 仅手工 `strip` | 19MB | 约 18.95MB | 仅去掉符号表/字符串表 |
| 当前 release profile（wgpu+glow 双后端） | 16.7MB（16,727,944 bytes） | 16.17MB | `strip=true + lto=thin + codegen-units=1 + panic=abort` |
| 当前 release profile（默认 glow-only） | **12.2MB**（12,193,536 bytes） | 11.78MB | 默认关闭 `wgpu-backend`；默认且唯一发布后端为 glow |

规则：

- 发布构建必须启用 `strip = true`；需要调试符号时使用单独的 `release-with-debug` profile，不要关闭默认 release 的 strip。
- 更改 release profile 后，必须重新执行 `cargo build --offline --release -p karst-app` 并记录文件大小与 `size`。
- 当前默认发布构建只链接 glow（OpenGL）渲染后端；`egui-wgpu`、`wgpu`、`naga` 与 `pollster` 归入默认关闭的 Cargo feature `wgpu-backend`。默认 `cargo build --release -p karst-app` 约为 **12.2MB**（2026-12-26 实测，`size` text 11.78MB）；需要 wgpu 时使用 `cargo build --release -p karst-app --features wgpu-backend`，体积会显著增加（约多 5–6MB）。
- `rusqlite` 的 bundled SQLite、字体整形（harfrust/skrifa）和 PNG/JPEG 解码仍有压缩空间，但更换系统 SQLite 或删除格式会引入运行时版本/功能兼容问题，不作为默认优化。
- 不使用 `opt-level = "z"` 作为默认，避免用编辑/渲染性能换取少量体积。

---

## 9. 变更控制

- 修改本文件中的默认阈值（缓存容量、undo 预算、图片像素预算、字体候选）必须同时更新：
  1. 实现代码中的常量与测试；
  2. `DESIGN.md` / `DESIGN-UI.md` 中对应描述；
  3. `README.md` 与 `docs/README.md` 的测试计数/基线；
  4. 若涉及内存/CPU 数值，补充测量记录。
- 如果发现新的空闲唤醒源，先在 `PERFORMANCE-GUIDELINES.md` 增加反模式与回归测试，再修复实现，避免同类问题在其他模块复现。
