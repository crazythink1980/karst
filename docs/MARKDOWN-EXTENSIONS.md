# Markdown 扩展清单

本文档记录在 Karst 中接入一种新 Markdown 语法时需要修改的位置，作为扩展结构的验收清单。

具体扩展的接入顺序见 [ROADMAP.md](ROADMAP.md) 的 M3a/M3b–M5；每次接入后请更新本文支持矩阵。M3a 已完成：`task_lists` 与 `callouts` 已移入 `FULLY_SUPPORTED`（同步更新 `options.rs` 与 `options_tests.rs`）。M3b 已完成：标准 Markdown 图片（块级 + 行内 run）与内容寻址附件已接入；图片是 CommonMark 基础语法，不需要 `ParseOptions` 开关。M4 核心已完成：`footnotes`、`highlight`、`superscript`、`subscript` 已接入并移入 `FULLY_SUPPORTED`。M5：`math`（降级显示源码）与 `wikilinks`（解析/渲染）已移入 `FULLY_SUPPORTED`。M8（参考 Hortus，2027-01-01）：`comments` 与 `inline_tags` 已移入 `FULLY_SUPPORTED`，当前无预留扩展。

## 当前支持矩阵（`ParseOptions`）

| 字段 | 状态 | 说明 |
|---|---|---|
| `tables` | 完整支持 | 块级解析为 `BlockKind::Table`（保留原始源码），序列化原样保留 |
| `strikethrough` | 完整支持 | 行内解析为 `InlineStyle::STRIKE`，渲染为删除线 |
| `task_lists` | 完整支持 | `ListItem.checked` + 解析/序列化 + checkbox 渲染/点击 + `SetListItemChecked`（M3a 已实现） |
| `footnotes` | 完整支持 | `BlockKind::FootnoteDef` + 行内 `FootnoteRef` 后处理；解析/序列化/渲染/定义行保留（M4） |
| `highlight` | 完整支持 | `==text==` 行内后处理 + `InlineStyle::HIGHLIGHT` + `Ctrl/Cmd+Shift+H`（M4） |
| `superscript` | 完整支持 | `^text^` 解析 + `InlineStyle::SUPERSCRIPT` 渲染（M4） |
| `subscript` | 完整支持 | `~text~` 解析 + `InlineStyle::SUBSCRIPT` 渲染（M4；`~~` 仍为删除线） |
| `math` | 完整支持 | 行内 `$...$` → `InlineRunKind::Math` 降级显示；块级 `$$...$$` → `BlockKind::MathBlock`；解析/序列化/渲染（M5 不做公式排版） |
| `wikilinks` | 完整支持 | `[[页面]]` / `[[页面|显示]]` → `InlineRunKind::WikiLink`（LINK 样式 + 标记元数据）；M5 已实现 `[[` 自动补全与点击跳转（按标题切换笔记） |
| `callouts` | 完整支持 | `Quote { callout }` 5 种核心类型 + 解析/序列化 + 类型色背景/边框/图标（M3a 已实现） |
| `comments` | 完整支持 | `%%...%%` 与 HTML `<!--...-->`（可跨行、不进入代码/数学/链接目标等）；源码保留，非活动块隐藏、当前块灰色显示、表格网格隐藏；`InlineRunKind::Comment`（M8，参考 Hortus） |
| `inline_tags` | 完整支持 | `#tag` / `#父/子` 解析为 `InlineRunKind::Tag` + 链接色渲染；`extract_inline_tags` 提取正文标签；`Vault::list_notes` 并入 `NoteSummary.tags`（侧栏标签与搜索 `#标签` 可用）（M8，参考 Hortus） |
| 引用式链接/自动链接/多反引号（标准 Markdown，非 `ParseOptions` 开关） | 渲染已支持 | 引用式 `[text][ref]`/`[text][]` 后处理为 LINK run，引用定义行保留为 Paragraph；`<https://...>` 与多反引号行内代码由 pulldown-cmark 解析并渲染（M4） |
| 图片（标准 Markdown，非 `ParseOptions` 开关） | 块级完整 / 行内降级 | 独立图片（整段、换行分隔的独立图片行、`[![alt](url)](href)` 链接包裹）→ `BlockKind::Image { url, alt }` + 本地 PNG/JPEG 纹理/占位；混排 → `InlineRunKind::Image` + `InlineImage { url, alt }`（当前渲染 alt 文本 + 灰色揭示）；附件 SHA-256 内容寻址（M3b 已实现） |
| 表格单元格 `|` 转义（标准 Markdown，非 `ParseOptions` 开关） | 完整支持 | 单元格内联编辑提交时 `escape_table_cell_pipes` 转义未转义 `|`，避免拆列（M8） |

## 新增块类型检查清单

1. `karst-core`：`BlockKind` 新变体、`kind_tag`/`encode_kind_prefix`/`content_hash`、对应结构能力方法（`allows_newline` 等）。
2. `karst-markdown`：
   - `block/rules/<kind>.rs`：开始/结束/文本捕获辅助；
   - `block/parser.rs`：事件调度；
   - `block/state.rs`：如需新的捕获状态；
   - `serialize/rules/<kind>.rs` + `serialize/rules/mod.rs`：序列化；
   - `options.rs`：需要开关时增加 `ParseOptions` 字段并加入支持矩阵。
3. `karst-editor`：`layout.rs` 的字号/行高/间距/文本偏移，`doc_handler` 的结构校验与命令约束，`input` 的快捷输入（如有）。
4. `karst-editor-egui`：
   - `rendered/dispatch.rs` 的分发路由与对应渲染模块；
   - `rendered/paint.rs` 的 `RenderedPaint` 绘制分支；
   - `rendered/hit_test.rs` 的命中映射；
   - `render/block.rs` 的源码模式绘制；
   - 如为行内语法：`rendered/inline.rs` 的 `format_for`、`inline/markers.rs` 的标记范围。
5. 测试：解析单元测试、往返集成测试（`karst-markdown/tests/roundtrip.rs`）、渲染/命中测试、`ParseOptions` 开关测试。
6. 文档：更新本文件的支持矩阵，以及 `DESIGN.md` 相关章节。

## 新增行内语法检查清单

1. `karst-markdown`：
   - `InlineStyle` 增加样式位标志，或 `InlineRunKind` 增加语义类型；
   - `inline/run.rs` 的 `InlineBuilder` 产出对应 style/kind；
   - `inline/markers.rs` 增加标记范围识别（如需要灰色揭示）。
2. `karst-editor-egui`：
   - `rendered/inline.rs::format_for` 消费新样式/类型；
   - `render/reveal.rs` 映射到可揭示类型（如适用）。
3. `options.rs`：增加解析开关并更新支持矩阵。
4. 测试：行内解析、标记元数据、渲染格式与揭示行为。

## 当前扩展接口位置

- 结构能力：`karst-core/src/block.rs`（`BlockKind` 方法）
- 解析配置：`karst-markdown/src/options.rs`
- 行内模型：`karst-markdown/src/inline/run.rs`
- 解析规则：`karst-markdown/src/block/rules/`
- 序列化规则：`karst-markdown/src/serialize/rules/`
- 渲染分发：`karst-editor-egui/src/rendered/dispatch.rs`
- 图片块渲染/缓存：`karst-editor-egui/src/view/image.rs`
- HTML 粘贴转换：`karst-markdown/src/html.rs`（`html_to_markdown`）
- 行内后处理：`karst-markdown/src/inline/{highlight,footnote_ref,reference}.rs`
- 块规则：`karst-markdown/src/block/rules/{footnote,link_ref}.rs`
- 附件存储：`karst-vault/src/vault.rs::store_attachment`（SHA-256）
- 扩展测试入口：`karst-markdown/tests/roundtrip.rs` 及各模块 `tests.rs`
