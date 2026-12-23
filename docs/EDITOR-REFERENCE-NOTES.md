# 编辑器参考实现调研（Vellora / Nomo）

日期：2026-12-20
目的：参考 Rust/原生 Markdown 编辑器的**实现方式**，不是迁移 GUI；评估可借鉴的架构、性能与剪贴板策略，以及可直接复用代码的许可证边界。

## 1. Vellora

- 仓库：[mirad-tech/vellora](https://github.com/mirad-tech/vellora)
- 许可证：MIT
- 技术栈：C++ / Qt 6 界面 + Rust 核心（`md/`、`core/`、`bridge/`）
- 定位：Typora 风格原生所见即所得 Markdown 编辑器，`F6` 切换源码。

### 相关实现

- [`md/src/model.rs`](https://github.com/mirad-tech/vellora/blob/main/md/src/model.rs)
  - 文档是 `Vec<Segment>`；每个 `Segment` 同时保存结构化 `Block` 和该顶层块**精确的原始源码字节**（包括块后的空行）。
  - 拼接所有 `Segment::source` 可逐字节还原原文件。
  - 模型支持 `RawSource(String)`，无法表达的 Markdown 构造保留原文，不静默丢数据。
- [`md/src/edit.rs`](https://github.com/mirad-tech/vellora/blob/main/md/src/edit.rs)
  - `splice_markdown` 只替换被编辑的 segment，未改动的块保持源字节不变。
  - 使用有界全局解析结果缓存（源码上限 8 MiB、range 上限 8 MiB），完整源码匹配才复用。
  - 有 `segment_edit`、`no_silent_loss` 等针对性测试。
- [`qt-app/src/document_view_edit.cpp`](https://github.com/mirad-tech/vellora/blob/main/qt-app/src/document_view_edit.cpp)
  - 粘贴走 `insertTyped`，批量插入一次并纳入 `beginEditBlock`/`endEditBlock` 撤销组，而不是按行创建大量撤销步骤。
  - 选中文本、链接、图片、格式化块各有局部处理；目录/文件操作与编辑运行态通过 Rust bridge 协调。

### 可借鉴

1. **源文保留 + 仅重写变更块**：适合 Karst 后续替换“整篇重写”的 frontmatter+Markdown 序列化；尤其能减少大文档自动保存/粘贴后的重写成本。
2. **有界解析缓存**：缓存键必须包含完整输入或内容哈希，不能只靠路径/修订号授权复用。
3. **粘贴是一次事务**：这直接对应本轮修复的“大段粘贴按一个批次写入”。
4. **RawSource 逃生口**：不支持的结构保留原始 Markdown，避免破坏用户内容。

### 注意

Vellora 的 `md` 模型（`Inline`、`Mark`、表格、列表树、RawSource）比 Karst 当前的扁平 `Block` 模型大得多。若要引入，应作为独立数据结构升级（ADR），不要在 M2 内直接照搬。

## 2. Nomo

- 仓库：[nomo-md/nomo](https://github.com/nomo-md/nomo)
- 许可证：AGPL-3.0-or-later（**不能直接把代码复制进非 AGPL 项目**，除非整体采用兼容许可证；只适合学习设计）
- 技术栈：Rust + GPUI
- 定位：Typora 风格 WYSIWYG，源码/双栏/所见即所得共享文档与撤销历史。

### 相关实现/文档

- [`src-gpui/src/nomo_mark/clipboard_content.rs`](https://github.com/nomo-md/nomo/blob/master/src-gpui/src/nomo_mark/clipboard_content.rs)
  - 外部剪贴板文本会按 Markdown 解析（`pulldown-cmark`，含 offset iterator），而不是简单当纯文本。
  - 内部复制使用带注释标记的 clipboard fragment 保留源文本，接收侧优先恢复，避免富文本往返丢失 Markdown 源。
  - 对无样式/空行内包装做清理；支持 Markdown-only 与富文本剪贴板写出。
- [`docs/archive/markdown-loading.md`](https://github.com/nomo-md/nomo/blob/master/docs/archive/markdown-loading.md)
  - 长文按可见区域优先挂载，后续按视口缓冲渐进准备；有界批次（4 ms）和回收滞回。
  - 布局缓存有内容/宽度/字体/缩放等环境键与容量预算，避免滚动时重复测量。
  - 同一会话恢复模式、选区和阅读位置；源码/语义视图共享历史。
- [`src-gpui/src/nomo_mark/viewport_model.rs`](https://github.com/nomo-md/nomo/blob/master/src-gpui/src/nomo_mark/viewport_model.rs)
  - 以块边界、行范围和高度估算构造可增长/可回收的视口组。
- [`CLASSMAP.md`](https://github.com/nomo-md/nomo/blob/master/CLASSMAP.md)
  - 把会话、结构索引、剪贴板、渲染/布局、恢复等职责明确分开。

### 可借鉴

1. **剪贴板解析为 Markdown**：外部粘贴直接解析成结构化块（本轮已实现，见下）。
2. **复制保留源文本**：后续若要“复制格式化内容再粘回仍保持 Markdown”，需要内部 clipboard fragment/自定义 MIME；不能只依赖纯文本。
3. **渐进/可见优先布局**：长文档不应每帧全量布局；Karst 本轮先做了更小粒度的“逐块内容指纹 + 布局缓存”，渐进视口是后续工作。
4. **共享文档/撤销历史**：如果将来加入源码/预览双视图，应继续使用同一个 `DocHandler`，不要复制文档状态。
5. **容量预算与缓存键**：缓存必须按内容与布局环境失效，并限制驻留，防止长文内存膨胀。

### 注意

Nomo 代码是 AGPL-3.0-or-later，**只做思路参考，不复制代码**。本轮没有从 Nomo 复制任何源码。

## 3. 本轮已落地的可借鉴改动

1. **大段 Markdown 粘贴变成一次事务**
   - 粘贴含换行的 Markdown 时，用 `parse_fragment` 解析为块。
   - 通过一次 `DocHandler::apply_batch` 完成当前块前后文替换 + 多个 `InsertBlock`，只写一条 journal、只占一层撤销。
   - 修复前：逐行 `SplitBlock`/`InsertText`，数百个批次/undo 记录/journal 追加，明显卡顿。
2. **粘贴 Markdown 会按块格式化**
   - 标题、列表、引用、代码块、表格等按 `parse_body` 结构进入文档；行内 Markdown 仍按当前策略保留源码。
   - 表格保留原始 Markdown 为 `BlockKind::Table`（解析器启用 `Options::ENABLE_TABLES`）。
3. **解析结果满足块不变量**
   - 修复列表项内嵌套代码块/引用时把 `\n` 写进 `ListItem.text` 的问题；折叠为空格，避免批量粘贴因块形状校验失败。
4. **增量布局缓存**
   - 以 `content_hash(block) + layout_width + pixels_per_point` 作为失效键，只重排新增/修改块。
   - 滚动与静止帧不再每帧重排全部块；宽度/DPI 变化仍全量重排。
   - 这是对 Nomo“避免重复布局、缓存按环境失效”的轻量实现，不是完整的可见区按需挂载。
5. **单编辑器行编辑模式（当前行源码、其余行渲染）**
   - 不提供独立预览模式：普通块中光标所在块显示 Markdown 源码，其余块用 `pulldown-cmark` 解析行内 run 与表格并自绘（行内样式 + 表格网格）。
   - 点击普通非当前块时通过渲染文本到源码的 char 偏移映射把光标放回源码位置；编辑器失去焦点时所有块均按渲染样式显示。
   - 表格默认始终渲染为网格（即使光标在表格上，例如打开/粘贴后）；点击表格、按 Enter 或开始输入才进入表格源码编辑，Esc、点击其它块或点击表格源码下方空白恢复网格。
   - 手工输入表格：输入以 `|` 开头和结尾的表头行（如 `| a | b |` 或 `|||`）后按回车自动转为 Table 并补全分隔行；先输入表头再输入分隔行后回车则合并两段为 Table。
   - 非当前块的渲染高度用 egui 字体实际测量后写入布局缓存，保证滚动/裁剪一致。

## 4. 尚未采用

- Vellora 的 source-preserving segment model / `splice_markdown`（会改变当前文档与序列化契约，适合单独 ADR）。
- Nomo 的渐进视口、块组挂载/回收、4 ms 协作预算、布局 LRU 容量预算。
- 内部剪贴板 fragment：目前复制仍是选区纯文本；复制 Markdown 结构后粘贴不会保留原块类型。
- HTML 剪贴板：当前只接收纯文本；从渲染后的 Markdown 预览复制会丢失 `#`/`|`/`-` 等结构。Nomo 的 `clipboard_content.rs` 与 Vellora 的 Qt MIME 处理都说明需要读取/写出 HTML 或自定义 fragment，才能支持“从渲染视图复制后仍保留结构”。
- 编辑区内所见即所得的行内富文本编辑、表格单元格编辑、图片内联；当前只有块级行编辑模式（点击表格会显示整张表源码）。

## 5. 许可证结论

- **Vellora（MIT）**：如后续直接复用代码，需要保留 MIT 版权与许可声明；当前仅借鉴设计，未复制。
- **Nomo（AGPL-3.0-or-later）**：除非项目整体采用兼容许可证，否则不得直接复制代码；当前仅阅读公开实现并独立实现等价思路。

参考入口：
- [Vellora](https://github.com/mirad-tech/vellora)
- [Nomo](https://github.com/nomo-md/nomo)
