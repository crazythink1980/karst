# Karst Markdown 编辑器设计规范

| 项 | 内容 |
| --- | --- |
| 文档版本 | v1.6（2026-12 M5 语法高亮/脚注跳转收尾） |
| 适用阶段 | M2.5、M3a、M3b、M4 核心与 M5 编辑体验已实现；远程图片 opt-in、脚注定义前缀编辑待后续 |
| 基线 | CommonMark + GFM；扩展语法必须可降级 |
| 真相源 | `.md` 文件；块模型与 `InlineRun` 是解析产物，不是独立格式 |

---

## 1. 设计原则

1. **标准优先**：CommonMark + GFM 是基线；扩展语法（Callout、高亮、数学）不被理解时按纯文本保留，不删数据。
2. **块级渲染、行内揭示**：块级元素渲染为视觉样式；行内元素在光标进入时以**灰色标记**揭示，文本保持渲染样式。
3. **单块源码编辑**：光标所在块显示源码（含块级标记）；其余块渲染。表格是块级例外（整块切换）。
4. **渐进增强**：M2.5 只做设计系统 + 灰色揭示 + 快捷键；图片/任务列表/Callout/脚注/数学按路线图分批。
5. **降级不丢数据**：不支持的语法保留在 `Block.text` 中，渲染时降级为最接近的视觉样式。
6. **附件本地优先**：图片和文件存 `attachments/`（内容寻址），Markdown 写相对路径；远程 URL 是 opt-in 增强。

---

## 2. 语法支持矩阵

| 语法 | 类别 | 输入示例 | 当前状态 | 目标阶段 |
|---|---|---|---|---|
| Paragraph | 块 | 普通文本 | ✅ 已实现 | — |
| Heading 1–6 | 块 | `# ` … `###### ` | ✅ 已实现 | — |
| Setext Heading | 块 | `===` / `---` 下划线 | ✅ 解析支持 | — |
| 无序列表 | 块 | `- ` / `* ` / `+ ` | ✅ 已实现 | — |
| 有序列表 | 块 | `1. ` … | ✅ 已实现（起始编号/嵌套） | — |
| 任务列表 | 块 | `- [ ] ` / `- [x] ` | ✅ 已实现（M3a：解析/序列化/checkbox/点击/快捷键） | — |
| 代码块（fenced） | 块 | ```` ```lang ```` | ✅ 已实现（无高亮） | 高亮 M5 |
| 缩进代码块 | 块 | 4 空格缩进 | ✅ 解析支持（重写为 fenced） | — |
| 引用 | 块 | `> ` | ✅ 已实现（多行） | — |
| Callout | 块 | `> [!NOTE]` | ✅ 已实现（M3a：5 种类型） | — |
| 分隔线 | 块 | `---` / `***` | ✅ 已实现 | — |
| 表格（GFM） | 块 | `\| a \| b \|` | ✅ 已实现（网格 + 源码编辑） | 单元格编辑 M5 |
| 数学块 | 块 | `$$ ... $$` | ✅ 已实现（M5：`BlockKind::MathBlock` 降级显示源码，不做公式排版） | — |
| 脚注定义 | 块 | `[^1]: 内容` | ✅ 已实现（M4：`BlockKind::FootnoteDef`，正文内容/定义保留；点击跳转待后续） | — |
| HTML 块 | 块 | `<div>...</div>` | ⚠ 降级 Paragraph | 后续决策 |
| Frontmatter | 块（元数据） | YAML | ✅ 已实现 | — |
| 粗体 | 行内 | `**text**` / `__text__` | ✅ 渲染 + 灰色揭示 | — |
| 斜体 | 行内 | `*text*` / `_text_` | ✅ 渲染 + 灰色揭示 | — |
| 粗斜体 | 行内 | `***text***` | ✅ 渲染 + 灰色揭示 | — |
| 删除线 | 行内 | `~~text~~` | ✅ 渲染 + 灰色揭示 | — |
| 行内代码 | 行内 | `` `code` `` | ✅ 渲染（圆角背景）+ 灰色揭示 | — |
| 高亮 | 行内 | `==text==` | ✅ 已实现（M4：`InlineStyle::HIGHLIGHT` + 快捷键） | — |
| 链接 | 行内 | `[text](url)` | ✅ 渲染 + 灰色揭示（点击未实现） | — |
| 自动链接 | 行内 | `<https://...>` | ✅ 已实现（M4：LINK 样式 + 灰色揭示） | — |
| 图片（行内） | 行内 | `![alt](url)` 与文字混排 | ✅ 已实现（M3b：Image run + alt 文本渲染/揭示；位图绘制待后续） | — |
| 图片（独立块） | 块 | 单独一行 `![alt](url)` | ✅ 已实现（M3b：本地 PNG/JPEG 纹理 + 占位降级） | — |
| 引用式链接 | 行内 | `[text][ref]` | ✅ 已实现（M4：后处理为 LINK run；引用定义行保留为 Paragraph；点击未实现） | — |
| 脚注引用 | 行内 | `[^1]` | ✅ 已实现（M4：`InlineRunKind::FootnoteRef` 上标链接；点击跳转待后续） | — |
| 行内数学 | 行内 | `$...$` | ✅ 已实现（M5：`Math` run 等宽/代码底色降级显示） | — |
| 转义序列 | 行内 | `\*` `\\` | ✅ 解析支持 | — |
| 硬换行 | 行内 | 行尾两空格 / `\` | ✅ 解析 + 渲染 | — |
| 上标/下标 | 行内 | `^text^` / `~text~` | ✅ 已实现（M4：`SUPERSCRIPT`/`SUBSCRIPT`；delimiter 需边界） | — |
| 行内 HTML | 行内 | `<span>` | ⚠ 降级为文本 | M6 决策 |
| Wikilink | 行内 | `[[页面]]` / `[[页面|显示]]` | ✅ 已实现（M5：解析/链接样式/灰色揭示；补全与点击跳转待后续） | — |
| 多反引号行内代码 | 行内 | `` ``code with ` `` `` | ✅ 已实现（M4：解析 + 渲染验证） | — |

图例：✅ 已实现、⚠ 部分实现、❌ 未实现。

---

## 3. 块级元素规范

### 3.1 Paragraph

- **数据模型**：`BlockKind::Paragraph`；`text` 不含 `\n`。
- **渲染**：`body_size`（15px）、`line_height_body`（1.6）、`text.primary`。
- **编辑**：光标进入显示源码（行内标记灰色揭示）；Enter → `SplitBlock`。

### 3.2 Heading 1–6

- **输入**：块首 `# ` 到 `###### ` + 空格；已有正文时行首补标记 + 空格。
- **数据模型**：`BlockKind::Heading(u8)`，`u8 ∈ 1..=6`。
- **渲染**：字号 `body_size × heading_scale[level-1]`；行高 `line_height_heading`；`text.primary`；**字重 BOLD**（M2.5 加）。
- **编辑**：块首 Backspace 先降级 Paragraph 再合并；Enter 后新块回 Paragraph。

### 3.3 ListItem（有序/无序）

- **数据模型**：`BlockKind::ListItem { ordered: bool, indent: u8, number: u32 }`。
- **渲染**：marker 列宽 26px；`•` 或派生编号（`list_item_numbers` 按同层连续项计算）；缩进 `indent × 24px`；marker 颜色 `text.tertiary`。
- **序列化**：列表项缩进按父级列表标记实际宽度累计（有序 `编号位数 + ". "`，无序/任务 `"- "` 宽 2），保证有序多级列表保存重开后仍被解析为同一嵌套层级；相邻列表项单换行连接。
- **编辑**：Tab/Shift+Tab 缩进子树；块首输入另一 marker 切换类型；块首 Backspace 先退出列表；非空项 Enter 产生同层下一项；空项 Enter 顶层转为普通段落，嵌套项回退到上一级列表（沿用父级列表类型），走 `Command::ExitBlock`（可撤销/进 journal）。

### 3.4 任务列表（M3a 已实现）

- **输入**：`- ` 进入列表后输入 `[ ]` / `[x]`，输入 `]` 即转换为任务项（可再跟一个分隔空格，会被吞掉）；列表项内输入 `[ ]` / `[x]` 也可切换为任务项。
- **数据模型**：`ListItem` 加 `checked: Option<bool>`。`None` = 普通列表项；`Some(bool)` = 任务项。不变量：`checked.is_some()` 时 `ordered == false`；解析时遇到有序项的任务标记会归一化为无序任务项。
- **解析**：`Options::ENABLE_TASKLISTS`；解析为带 `checked` 的 ListItem（`Block.text` 不含 `[ ] ` 标记）。
- **渲染**：手绘 checkbox（14×14px，`radius-sm`；未勾选 `border` 描边 + `bg.content`；勾选 `accent` 填充 + 白勾）+ 文本。点击区域 20×20px。
- **编辑**：点击 checkbox → `Command::SetListItemChecked`（走撤销栈 + journal）；`Ctrl/Cmd+Shift+Enter` 切换当前项；非空任务项回车产生新的未勾选任务项；空任务项 Enter 顶层转为 Paragraph，嵌套项回退上一级（父级为任务列表则生成未勾选任务项，否则为普通列表项）。
- **序列化**：`- [ ] ` / `- [x] `；有序任务列表不支持（校验拒绝 `ordered && checked.is_some()`）。

### 3.5 代码块（Fenced）

- **数据模型**：`BlockKind::CodeBlock { lang: Option<String> }`；`text` 可含 `\n`。
- **渲染**：`code_bg` 背景，`radius-md`，等宽 `mono_size`，内边距 `space-3`。M5 已实现轻量语法高亮（`render/code_highlight.rs`：注释/字符串/数字/关键字着色，支持 Rust/Python/JS/TS/JSON/Shell/C-like，未知语言走通用规则；离线不引入 `syntect`）。
- **整块选中（2026-12-25）**：单击代码块选中整块（不显示光标），选中时在代码上下**揭示围栏源码** ` ```lang ` / ` ``` `，语言字段可直接点击编辑（Enter/失焦提交，Esc 取消；清空表示无语言）；双击代码块（或选中后 `Ctrl/Cmd+Enter`）进入代码内容编辑；选中态支持 `Delete`/`Backspace` 删除整块、`Ctrl/Cmd+C/X` 复制/剪切 Markdown 围栏源码、`Ctrl/Cmd+V` 替换粘贴。代码内容编辑时 Enter 插入 `\n`。

### 3.6 引用（Blockquote）

- **数据模型**：`BlockKind::Quote { callout: Option<CalloutKind> }`；`text` 可含 `\n`。
- **渲染**：左 3px `accent` 竖线 + 左缩进 `space-3`；文本 `text.secondary`。
- **编辑**：光标进入显示内容源码（与 Callout 一致）；Enter 在非空行插入换行保持引用；尾随空行 Enter 通过 `Command::ExitBlock` 去掉换行并拆出普通段落（空块直接退回 Paragraph）；行首 Backspace 删除换行回到上一行；块首 Backspace 退出引用恢复为普通段落。

### 3.7 Callout（M3a 已实现）

- **输入**：`> [!NOTE]` / `> [!TIP]` / `> [!WARNING]` / `> [!IMPORTANT]` / `> [!CAUTION]`，后续为内容。在引用块内输入 `[!TYPE]` + 回车，或在段落输入 `> [!TYPE]` + 回车，会转换为对应 Callout。
- **数据模型**：`Quote { callout: Some(CalloutKind) }`；`CalloutKind { Note, Tip, Warning, Important, Caution }`（M3a 先 5 种，扩展留后）。
- **解析**：Quote 首行匹配 `[!TYPE]` → 设 `callout`（`Block.text` 不含标记行）；不支持的 `[!FOO]` → `callout: None`（降级为普通 Quote，文本保留 `[!FOO]`）。
- **渲染**：类型对应颜色（Note/Tip → `accent`；Warning/Important → `warning`；Caution → `error`）作左 3px 边框 + 浅背景（`accent.weak` / `warning.bg` / `error_weak`）+ 类型图标；内容按 Quote 多行文本渲染。
- **编辑**：当前块显示内容源码（与 Quote 一致）；类型通过上述输入转换或 Markdown 源码修改；Enter 在非空行插入换行保持 Callout，尾随空行 Enter 通过 `Command::ExitBlock` 去掉换行并拆出普通段落（空 Callout 直接退回 Paragraph）；行首 Backspace 合并上一行；块首 Backspace 退出 Callout 恢复为普通段落。

### 3.8 分隔线（Divider）

- **数据模型**：`BlockKind::Divider`；`text` 为空。
- **渲染**：水平线，`border_subtle`，1px，上下 `space-2`。
- **编辑**：光标不能进 Divider；落在 Divider 上回退到相邻文本块。

### 3.9 表格（GFM）

- **数据模型**：`BlockKind::Table`；`text` 保留**原始 Markdown 表格源码**。
- **渲染**：网格——表头行 `bg.sidebar` + `text.secondary`；单元格 `radius-sm` + 内边距 `space-2`；列对齐按分隔行（`:---` / `:---:` / `---:`）；单元格内行内 Markdown 渲染。
- **编辑（M5 块选中语义）**：默认网格渲染；**单击表格任意位置选中整个表格块**（不显示光标、不进入源码/单元格编辑，显示整块选中高亮；即使当前处于整表源码态，单击也退出源码回到网格选中）；选中后**双击单元格**进入该单元格的单行源码编辑（网格保持，活动单元格覆盖 `TextEdit`，光标限制在单元格内）；单元格内 `Enter` 下移、`Tab` 右移、`Shift+Tab` 左移、`Shift+Enter` 上移，越过表尾结束编辑回到网格；**单元格编辑中点击同一表格的另一单元格时直接切换到目标单元格编辑（不进入整表源码）**；`Esc`/点击表外退出单元格编辑并提交（`DeleteRange+InsertText` 批次，可撤销/journal），退出时强制清除整表源码标记并回到**选中整个表格的网格态**（无光标、不显示源码；后续按键由块选中态接管，不会被网格输入拦截成整表源码）。块选中时：`Delete`/`Backspace` 删除整块，`Ctrl/Cmd+C/X` 复制/剪切 Markdown 源码，`Ctrl/Cmd+V` 用粘贴内容替换选中块；`Ctrl/Cmd+Enter` 进入整表源码编辑（**唯一自动/键盘入口**；手工创建表格后只选中网格，不自动进源码），`Esc` 退出源码恢复网格。表格网格上的普通 Text/Backspace/Delete/Tab/Paste/Cut 不再自动切整表源码。

### 3.10 数学块（M5 已实现降级显示）

- **数据模型**：`BlockKind::MathBlock`；`text` 保留 `$$ ... $$` 源码。
- **解析/序列化**：独立 `$$ ... $$` 段落识别为 MathBlock；序列化原样输出；`ParseOptions.math` 可关闭。
- **渲染**：**降级显示**——等宽字体 + `code_bg` 背景（不解析/排版公式）。
- **编辑**：块内回车插入换行；退出数学块（`SplitBlock`）产生普通段落。
- **后续**：公式排版作为独立 ADR（`pathfinder` 自绘 vs WebView vs 放弃）。

### 3.11 脚注定义（M4 核心已实现）

- **数据模型**：`BlockKind::FootnoteDef { label: String }`；`text` 为定义正文（可多行，不含 `[^label]: ` 前缀）。
- **解析/序列化**：pulldown-cmark `ENABLE_FOOTNOTES` 解析；序列化输出 `[^label]: 首行` + 续行缩进 4 空格；往返测试覆盖单行/多行。
- **渲染**：非当前块按行内 Markdown 渲染正文；正文 `[^label]` 通过行内后处理渲染为上标链接（`InlineRunKind::FootnoteRef`）。
- **编辑**：光标进入显示定义正文源码（当前不显示 `[^label]: ` 前缀；光标/标签编辑体验留待后续）。
- **待后续**：脚注引用点击跳转/回退、文档末尾脚注区聚合展示。

### 3.12 HTML 块（M6 决策）

- **当前**：降级为 Paragraph（内容保留，不渲染 HTML）。
- **决策依据**：`.md` 是真相源，剥离 HTML 会丢数据；M6 再决定是否做白名单 + sanitize 的有限渲染。

---

## 4. 行内元素规范

### 4.1 `InlineRun` 模型（`karst-markdown::inline`）

当前实现使用「样式位标志 + 语义类型 + 标记元数据」三部分，避免为每种语法不断增加布尔字段：

```rust
pub struct InlineRun {
    pub text: String,              // 渲染文本（去标记）
    pub style: InlineStyle,        // BOLD/ITALIC/STRIKE/CODE/LINK/HIGHLIGHT/SUPERSCRIPT/SUBSCRIPT
    pub kind: InlineRunKind,       // Text/TaskListMarker/RevealMarker/Math/WikiLink/FootnoteRef/Image
    pub marker: Option<MarkerInfo>,// 前后 Markdown 标记的显示文本与源码 char 范围
    pub source_start: usize,       // Block.text 中的 char 起止（含标记）
    pub source_end: usize,
}
```

- `InlineStyle` 是位标志，可组合（如粗斜体）；新增样式只需加一个标志。
- `InlineRunKind` 承载与样式正交的语义，供渲染/交互选择不同表现。
- `MarkerInfo`/`MarkerSpan` 在解析阶段填充，灰色揭示逻辑直接消费，渲染层不重新解析语法。
- 命令层的 `karst_core::InlineKind`（Bold/Italic/Code/Link/Strikethrough）仍用于 `ToggleInlineFormat` 快捷键切换，与运行期 `InlineRunKind` 区分。

**原则**：`Block.text` 始终是源码（含标记）；`InlineRun` 是渲染时解析的产物。灰色揭示由渲染层按光标位置决定是否把标记画成灰色。

### 4.2 行内标记灰色揭示（M2.5 核心）

| 格式 | 源码 | 光标不在范围 | 光标进入范围（含边缘） |
|---|---|---|---|
| 粗体 | `**text**` | **text**（粗体） | `**` 灰色（`text.marker`）+ **text** 保持粗体 |
| 斜体 | `*text*` | *text*（斜体） | `*` 灰色 + *text* 保持斜体 |
| 删除线 | `~~text~~` | ~~text~~ | `~~` 灰色 + ~~text~~ 保持删除线 |
| 行内代码 | `` `code` `` | `code`（等宽 + code_bg） | `` ` `` 灰色 + `code` 保持代码样式 |
| 链接 | `[text](url)` | text（accent 色） | `[]()` 灰色 + text 保持链接色 |

**边缘定义**：光标紧邻标记之前或之后（`|**text**` 或 `**text**|`）也触发揭示。

**为什么是灰色**：Bear 的“Reveal on Caret Entry”规则——揭示的标记用低对比度灰色（`text.marker`），让用户知道“在编辑标记”但不干扰写作节奏。Obsidian Live Preview 的社区反馈表明，光标进入时文本样式消失（整块回退源码）会产生“格式闪烁”；Karst 采纳 Bear 规则避免这个问题。

### 4.3 粗体 / 斜体 / 粗斜体

- **渲染**：`FontWeight::BOLD` / 斜体字形 / 粗斜体；颜色 `text.primary`。
- **快捷键**：`Ctrl/Cmd+B` / `Ctrl/Cmd+I`（M2.5-C）。

### 4.4 删除线

- **渲染**：`text.secondary` + 删除线。
- **快捷键**：`Ctrl/Cmd+Shift+X`（M2.5-C）。

### 4.5 行内代码

- **渲染**：`code_bg` + `radius-sm` + 等宽 `mono_size`；M2 已实现圆角 chip 方案。
- **快捷键**：`Ctrl/Cmd+E`（M2.5-C）。
- **多反引号**：pulldown-cmark 天然支持；M4 渲染层暴露。

### 4.6 链接

- **渲染**：`accent` 颜色 + 下划线（由渲染层按行统一自绘，保证中英文混排高度一致）；点击 → 外部打开（`WindowHost` 加 `open_url`）。
- **快捷键**：`Ctrl/Cmd+K` 插入/编辑链接（M2.5-C）。
- **引用式（M4）**：`[text][ref]` / `[text][]` 由行内后处理产出 LINK 样式 run，并保留标记元数据；引用定义行 `[ref]: url` 在块解析时保留为 Paragraph，避免保存时丢数据；自动链接 `<https://...>` 与多反引号行内代码由 pulldown-cmark 解析并渲染。

### 4.7 图片（M3b 已实现）

- **输入**：`![alt](url)`；url 可为相对路径（`attachments/<sha256>.<ext>`）、绝对路径或 `https://`。
- **数据模型**：
  - 独立一行的图片 → `BlockKind::Image { url, alt }`（`text` 保留原始 Markdown 源码，供源码编辑与往返）；
  - 与文字混排 → `InlineRunKind::Image` + `InlineImage { url, alt }`（`InlineRun` 元数据，`text` 为 alt 展示文本）。
  - 独立图片行：整段仅一张图片，或段落内以换行（如 HTML `<br>`）分隔的独立图片行，解析为 `BlockKind::Image`；链接包裹的独立图片 `[![alt](url)](href)` 也按图片块处理并保留原始源码在 `block.text`（M6d 修复）。
- **渲染（M3b 当前实现）**：
  - 块级本地图片：`image` crate 解码（启用 PNG/JPEG）→ `ctx.load_texture`；按 URL 缓存 `TextureHandle`；宽度自适应容器（不超过原图宽度），高度按宽高比；解码在首次进入视口布局时同步完成。
  - 块级占位：缺失附件 / 未配置附件根目录 / 远程 URL / 解码失败均绘制占位卡片（alt + 状态文案）；远程 URL 默认不下载（opt-in 与本地缓存待后续：当前离线依赖无 HTTP/TLS 客户端）。
  - 行内图片：当前渲染 alt 文本（链接色 + 下划线）+ 光标进入时灰色揭示 `![` / `](url)`；行内位图绘制留待后续。
  - 图片块默认按图片/占位渲染；**单击选中整个图片块**（不显示光标、显示选中描边），不自动切源码；块选中时 `Delete`/`Backspace` 删除、`Ctrl/Cmd+C/X` 复制/剪切 Markdown 源码、`Ctrl/Cmd+V` 替换选中块；图片获得焦点后按 `Ctrl/Cmd+Enter` 才显示 `![alt](url)` 源码，`Esc` 退出源码恢复渲染。
- **粘贴图片**：egui-winit 在剪贴板无文本、只有图片时生成 `Event::PasteImage(ColorImage)`（内部使用 `arboard::get_image`）；`karst-ui` 把 `ColorImage` 转为 RGBA8 → PNG → `attachments/<sha256>.png` → 插入图片语法。
- **拖放**：拖入 PNG/JPEG 文件 → 写入 `attachments/` → 插入独立图片语法；其它文件 → 写入附件并插入链接；拖入 `.md` 导入尚未实现。X11/Windows/macOS 经 winit `DroppedFile`；Linux Wayland 由 `karst-shell::wayland_dnd` 原生桥接（winit 0.30 Wayland 后端不派发 `DroppedFile`），解析 `text/uri-list` 后注入 egui `RawInput.dropped_files`，复用同一 UI 处理。
- **附件**：SHA-256 内容寻址（`attachments/<sha256>.<ext>`）；扩展名清洗、去重、原子写；不自动删除（孤儿清理工具 M5）。
- **限制/后续**：GIF/WebP 未启用；大图后台解码、悬停预览/点击外部打开未实现；行内位图渲染待后续；Wayland 拖放依赖源应用提供 `text/uri-list`（文件管理器通常支持）。

### 4.8 高亮（M4 已实现）

- **输入**：`==text==`。
- **解析**：行内后处理（`inline/highlight.rs`）按源码 `==` 配对，跳过代码/公式/图片等 run；支持与粗体/斜体样式叠加。
- **渲染**：背景 `highlight_bg`（亮/暗主题 token）；`text.primary`。
- **灰色揭示**：`==` 灰色；`RevealState` 返回 `InlineKind::Highlight`。
- **快捷键**：`Ctrl/Cmd+Shift+H`（`Command::ToggleInlineFormat`，支持选区/词）。

### 4.9 行内数学（M5 已实现降级显示）

- **输入**：`$...$`（pulldown-cmark `ENABLE_MATH`）。
- **解析**：`InlineRunKind::Math`，源码范围含 `$` 分隔符，标记元数据为 `$`/`$`。
- **渲染**：降级显示——等宽字体 + `code_bg` 背景 + 次要文本色；不做公式排版。
- 上/下标渲染：字号约 0.72 倍，关闭显式 line_height 使 epaint `valign` 生效（TOP/BOTTOM）。

### 4.10 脚注引用（M4 核心已实现）

- **输入**：`[^label]`。
- **解析/渲染**：行内后处理（`inline/footnote_ref.rs`）将 `[^label]` 产出为 `InlineRunKind::FootnoteRef`（上标、链接色），标记元数据为 `[^`/`]`；不要求整篇解析时存在定义表。
- **跳转（M4/M5）**：点击非当前块中的脚注引用跳转到匹配 label 的 `FootnoteDef` 块（`jump_to_footnote`，滚动跟随光标）；`Alt+Left` 通过返回栈回到来源位置。
- **待后续**：按文档顺序编号、脚注定义源码编辑显示 `[^label]: ` 前缀。

### 4.11 自动链接（M4 已实现）

- **输入**：`<https://...>`；pulldown-cmark 解析为 LINK run，渲染同链接，text 为 URL 本身。
- **引用式链接**：见 §4.6；引用定义行保留为 Paragraph。

### 4.12 转义与硬换行

- **转义**：`\*` `\\` 等 → 字面字符（pulldown-cmark 已处理）。
- **硬换行（MD-7 决策）**：行尾两空格或 `\` → 硬换行（渲染 `<br>`）；单换行 → 软换行（渲染为空格，但 `Block.text` 保留 `\n` 以便 roundtrip）。**M2.5 修正当前折为空格的处理**。

### 4.13 Wikilink（M5 已实现解析/渲染）

- **输入**：`[[Note Name]]`、`[[Note Name|Display]]`。
- **解析**：pulldown-cmark `ENABLE_WIKILINKS`；`InlineRunKind::WikiLink`（LINK 样式），标记元数据覆盖 `[[...]]` / `[[目标|` 前缀。
- **渲染**：链接色 + 下划线；光标进入时灰色揭示标记。
- **补全（M5）**：输入 `[[` 后弹窗列出当前笔记列表候选（过滤标题/ID，最多 8 条），`Up/Down` 选择、`Enter/Tab` 接受（替换为 `[[标题]]`）、`Esc` 关闭；点击候选同效。
- **跳转（M5）**：点击非当前块中的 Wikilink，经 `karst-editor-egui` 在鼠标按下时暂存跳转目标（避免揭示标记改变布局后松手命中失效），由 `karst-ui::open_wikilink` 按标题/ID 匹配 `note_list` 后 `switch_note`；未找到时显示错误。

---

## 5. 数据模型扩展（`karst-core`）

### 5.1 `BlockKind` 扩展

> 说明：M3a 已实现 `ListItem.checked` 与 `Quote { callout }`；M3b 已实现 `Image { url, alt }` 与行内 `InlineImage` 元数据；其余新块类型（MathBlock）仍按本清单在 M5 接入。新增字段/变体时按 `MARKDOWN-EXTENSIONS.md` 同步更新能力方法、哈希编码、解析/序列化规则与渲染分发。

```rust
pub enum BlockKind {
    Paragraph,
    Heading(u8),
    ListItem { ordered: bool, indent: u8, number: u32, checked: Option<bool> },
    CodeBlock { lang: Option<String> },
    Quote { callout: Option<CalloutKind> },
    Divider,
    Table,
    Image { url: String, alt: String },        // M3
    MathBlock,                                 // M5
    FootnoteDef { label: String },             // M4
}

pub enum CalloutKind { Note, Tip, Warning, Important, Caution }
```

**向后兼容**：新字段用 `#[serde(default)]`；旧数据反序列化为默认值。`content_hash` 的 `kind_tag` 扩展覆盖新变体。

### 5.2 `ListItem` 的不变量

- `checked.is_some()` → `ordered == false`（GFM 语义）。
- `number` 仅对 `ordered == true` 有意义；无序列表 `number = 0`。

### 5.3 附件目录

```
<vault>/
  attachments/
    <sha256-hex>.<ext>     # 内容寻址，去重
  .karst/
    cache/images/          # 远程图片缓存（M4）
```

`karst-vault` 已实现 `store_attachment(bytes, ext) -> Result<PathBuf, VaultError>`（M3b）：SHA-256 内容寻址、扩展名清洗、相同内容复用、原子写；返回相对 vault 的 `attachments/<sha256>.<ext>` 路径。

---

## 6. 编辑交互规范

### 6.1 输入拦截（自动转换）

| 触发 | 转换 | 阶段 |
|---|---|---|
| `# ` ~ `###### ` | Heading | ✅ |
| `- ` / `* ` / `+ ` | 无序列表 | ✅ |
| `1. ` … | 有序列表 | ✅ |
| `- [ ] ` / `- [x] ` | 任务列表 | M3 |
| `> ` | Quote | ✅ |
| `> [!NOTE]` | Callout | M3 |
| ```` ```lang ```` + Enter | CodeBlock | ✅ |
| `---` / `***` + Enter | Divider | ✅ |
| `$$` + Enter | MathBlock | M5 |
| `[^label]: ` | FootnoteDef | M4 |
| `| a | b |` + Enter | Table | ✅ |

**边界**：只在块首、标记完整时触发；已有正文时行首补标记也触发（M2 已实现）。

### 6.2 快捷键

| 快捷键 | 动作 | 阶段 |
|---|---|---|
| `Ctrl/Cmd+B` | 切换粗体 | **M2.5** |
| `Ctrl/Cmd+I` | 切换斜体 | **M2.5** |
| `Ctrl/Cmd+E` | 切换行内代码 | **M2.5** |
| `Ctrl/Cmd+K` | 插入/编辑链接 | **M2.5** |
| `Ctrl/Cmd+Shift+X` | 切换删除线 | **M2.5** |
| `Ctrl/Cmd+Shift+H` | 切换高亮 | ✅ M4 |
| `Ctrl/Cmd+P` | 打开命令面板（命令 + 笔记跳转） | ✅ M5 |
| `Home` / `End` | 当前逻辑行首/行尾 | ✅ M5 |
| `Ctrl/Cmd+A` | 全选（跨块） | ✅ M5 |
| `Shift+方向键` | 扩展选区（左右/上下、跨块） | ✅ M5 |
| `Ctrl/Cmd+Shift+Enter` | 切换任务项勾选 | M3 |
| `Ctrl/Cmd+Z/Y/Shift+Z` | 撤销/重做 | ✅ |
| `Ctrl/Cmd+S` | 保存 | ✅ |
| `Ctrl/Cmd+Shift+T` | 切换主题 | **M2.5** |

**格式切换语义**：作用于选区（如有）或光标所在词（如无选区）；已存在则移除标记。走 `Command::ToggleInlineFormat { kind }` → 撤销栈 + journal。

### 6.3 光标与选区

- 单块内选区（鼠标拖选）：已实现（M2）。
- `Home` / `End`（当前逻辑行首/行尾）、`Ctrl/Cmd+A` 全选、`Shift+左右/上下方向键` 扩展选区：M5 已实现。
- 跨块选区：键盘选区/全选与鼠标拖选（从当前块起拖）支持跨块；双击选词已实现；拖选经过图片/表格/代码块等非行内块时按拖动方向吸附块首/块尾，不切换块自身的渲染/编辑模式。
- 选区复制：完整选中的块按 Markdown 源码序列化（标题 `#`、列表 marker、任务项、代码围栏、引用/Callout、表格/图片源码、脚注定义等），部分选中的边缘块保留源码切片；块间按空行连接、相邻列表项单换行；删除走跨块 `DeleteRange`。
- 选区可视化：文本块按行高亮；图片/表格/分隔线绘制淡 `accent_weak` 底色 + `accent` 边框；代码块/数学块保留文本行高亮并加 `accent` 块边框，确保非文本块被选中时有明确视觉反馈。
- 待后续：三击选块。

### 6.4 剪贴板

- 纯文本粘贴：已实现（M2）。
- Markdown 源粘贴：已实现（解析为块，单批次）。
- 复制为 Markdown：已实现（选区源文）。
- 图片粘贴：M3。
- HTML 粘贴 → Markdown：M4 核心已实现——`karst-markdown::html_to_markdown` 保守转换常见富文本标签（标题/段落/粗体/斜体/代码/链接/图片/列表/引用/分隔线/换行/顶层表格（M6d：首行表头 + `| --- |`，支持 `<caption>`、`colspan`、单元格内 `<br>`/`<p>` 折叠与 `|` 转义）；未知标签剥离标签保留文本，`script`/`style` 内容丢弃）；`karst-ui` 在粘贴事件时读取系统 `text/html` 剪贴板并替换 `Event::Paste` 文本，读取失败或转换结果为空时保留纯文本。

### 6.5 拖放

- 拖入 `.md` → 新笔记导入；拖入图片 → `attachments/` + 插入；拖入其它文件 → `attachments/` + 插入链接。M3。
- 块拖拽排序：M5 待后续。

### 6.6 命令面板（M5 已实现）

- `Ctrl/Cmd+P` 打开/关闭；输入框过滤命令与笔记标题/路径。
- 命令：保存、切换主题、撤销、重做、清理孤儿附件（扫描 → 确认弹窗 → 手动删除）；笔记项：打开对应笔记（走 `switch_note` 保存/缓存/后台加载路径）。
- 键盘：`Up`/`Down` 选择、`Enter` 执行、`Esc` 关闭；点击条目同样执行。执行后焦点回到编辑器。

---

## 7. 渲染规范与 Token 映射

### 7.1 `RenderStyle`（`karst-editor-egui`）

```rust
pub struct RenderStyle {
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_tertiary: Color32,
    pub text_marker: Color32,
    pub accent: Color32,
    pub accent_weak: Color32,
    pub code_bg: Color32,
    pub border_subtle: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub error: Color32,
    pub highlight_bg: Color32,
}
```

`karst-ui` 从 `DesignTokens` 映射到 `RenderStyle`，每帧注入 `EditorView::set_render_style`。**主题切换自动驱动编辑器内部颜色**。

### 7.2 Token 映射表

| 元素 | 背景 | 文本 | 边框/装饰 |
|---|---|---|---|
| Paragraph | `bg.content` | `text.primary` | — |
| Heading | `bg.content` | `text.primary` | — |
| ListItem marker | — | `text.tertiary` | — |
| Task checkbox | `bg.content` | `accent`（勾选） | `border` 边框 |
| CodeBlock | `code_bg` | `text.primary` | `radius-md` |
| Quote | `bg.content` | `text.secondary` | 左 3px `accent` |
| Callout | `accent.weak` / `warning.bg` / `error_weak` | `text.primary` | 左 3px 类型色 |
| Table header | `bg.sidebar` | `text.secondary` | `border` |
| Table cell | `bg.content` | `text.primary` | `border_subtle` |
| Divider | — | — | `border_subtle` 1px |
| Image | `bg.sidebar`（占位） | `text.secondary`（alt） | `radius-md` |
| 行内代码 | `code_bg` | `text.primary` | `radius-sm` |
| Link | — | `accent` | 下划线 |
| Highlight | `highlight_bg` | `text.primary` | — |
| 行内标记（揭示时） | — | `text.marker` | — |

---

## 8. egui 实现建议

- **图片**（M3b 已实现基础版）：`image` crate（PNG/JPEG）解码 → `ctx.load_texture`；`view/image.rs` 按 URL 缓存 `TextureHandle`，缺失/远程/失败绘制占位卡片；大图后台线程 + `request_repaint`、远程 URL 异步下载 + 缓存留待 M4/后续优化。
- **拖放（Wayland）**（M3b 已实现）：`karst-shell::wayland_dnd` 复用 winit 的 `wl_display`（`Backend::from_foreign_display` guest 队列）创建 `wl_data_device`；在 `about_to_wait`/`window_event` 派发队列；后台线程读取 `text/uri-list` 并解析 `file://` URI，经 `ShellEvent::DroppedFiles` 注入 egui。
- **Task checkbox**（M3）：`Painter` 手绘 14×14px + 点击区域 20×20px；不用 `egui::Checkbox`（在文本内布局不便）。
- **Callout**（M3）：在 Quote 渲染基础上按 `callout` 换边框色 + 背景 + 图标。
- **数学**（M5）：M5 只做降级显示；公式排版独立 ADR。
- **语法高亮**（M5 已实现轻量版）：`render/code_highlight.rs` 词法分析 + `LayoutJob` 分段着色；按 `CodeBlock.lang` 选语言配置；`syntect` 因离线依赖不可用暂未引入（后续可替换/增强）。
- **附件**（M3b 已实现）：`karst-vault::store_attachment`（SHA-256、去重、原子写）；剪贴板图片来自 egui-winit `Event::PasteImage`（`ColorImage`）+ PNG 编码；拖放文件经 `Backend::store_attachment` 写入（Wayland 由 `wayland_dnd` 桥接）；孤儿清理 M5。

---

## 9. 分阶段路线图

具体里程碑与验收标准以 [ROADMAP.md](ROADMAP.md) 为准（2026-12 修订版）：M3a 任务列表 + Callout、M3b 图片/附件、M4 Markdown 扩展 II（脚注、高亮/上下标、链接增强、HTML 粘贴）、M5 编辑体验与性能。本文档只维护语法、交互与渲染规范，不重复维护阶段排期。

## 10. 决策记录（已确认）

| 编号 | 决策点 | 已确认选择 | 参照 |
|---|---|---|---|
| **MD-1** | 图片块级 vs 行内 | **混合**：独立一行 → `BlockKind::Image`；混排 → 行内 `Image` run | Obsidian |
| **MD-2** | 数学渲染 | **M5 降级显示源码**；公式排版独立 ADR | 无直接参照（Rust 生态限制） |
| **MD-3** | 语法高亮 | 原决策 `syntect`（M5）；当前离线环境改用自包含轻量词法高亮（后续可替换为 `syntect`） | Typora（CodeMirror） |
| **MD-4** | 远程图片 | **默认关闭**，设置页 opt-in（M4） | Obsidian + 隐私立场 |
| **MD-5** | Wikilink | **M5 支持**（`[[` + 自动补全） | Obsidian / Bear |
| **MD-6** | HTML 块 | **降级 Paragraph**；M6 决定是否有限渲染 | Notion 的反面（不剥离） |
| **MD-7** | 硬换行 | **行尾两空格/`\` → 硬换行；单换行 → 软换行但保留 `\n`** | CommonMark + Bear 折中 |
| **MD-8** | 附件删除 | **不自动删**；M5 孤儿清理工具（手动确认） | Obsidian |
| **MD-9** | 多反引号 | **M4 支持**（pulldown-cmark 天然支持） | CommonMark / Obsidian |
| **MD-10** | Callout 类型 | **M3 先 5 种核心**；扩展留后 | Obsidian（缩减版） |

---

## 11. 验收标准

每个语法元素的"五要素"验收：
1. **输入**：手工输入语法 → 正确解析为对应块/行内 run。
2. **渲染**：视觉样式符合 token 映射表。
3. **编辑**：光标进入显示源码（灰色标记）；离开显示渲染。
4. **序列化**：保存 → 重开 → 内容一致（roundtrip）。
5. **降级**：语法被破坏/不支持时，内容不丢、不崩溃。

自动化：`karst-editor` 的 parse/serialize roundtrip；`InlineRun` 解析；`ToggleInlineFormat` 命令。手工：Fedora GNOME Wayland 上的输入/渲染/编辑链路 + IME 回归 + 主题切换零偏移。
