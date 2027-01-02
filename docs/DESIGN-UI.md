# Karst UI 设计规范

| 项 | 内容 |
| --- | --- |
| 文档版本 | v1.6（2026-12-25 M5.5a + M5.5b 完成） |
| 适用阶段 | M2.5 已实现；M5.5a、M5.5b 已完成 |
| 设计语言 | Layered 毛玻璃（半透明叠加 + 细边框，不做真实背景模糊） |
| 定位 | 内容区实色高对比；导航层/浮层可用半透明层次；克制、暖中性色 |
| 实现状态 | M2.5.2 已实现：`karst-ui::design`（token/Theme）、`karst-ui::widgets`（核心组件）、`karst-ui::icons`（矢量图标）、编辑器 `RenderStyle`/`RevealState`/800px 阅读列；M5.5a 已实现笔记生命周期、属性弹窗、标签 chips、删除确认与侧栏快捷键（见 §11）；设置弹窗为 M5.5b 提前落地 |
| 可复用规则 | UI/交互与 egui wgpu→glow 回退的跨项目规则见 [REUSABLE-RULES.md](REUSABLE-RULES.md) |

---

## 1. 设计原则

1. **内容优先**：内容区（编辑器）实色高对比；导航层/浮层才用半透明层次。
2. **暖中性色**：中性色偏暖（`#37352F` 不是纯黑，`#F7F7F5` 不是纯灰）——笔记应用“舒适感”的主要来源。
3. **单一强调色**：`accent` 只用于光标、选区、焦点、主按钮、链接；不引入第二强调色。
4. **零布局偏移**：两套主题只换颜色，间距/圆角/字体完全相同。
5. **token 驱动**：所有颜色/间距/圆角/字体来自 `DesignTokens`；代码 review 检查无硬编码 `Color32::from_rgb`。
6. **克制动效**：150ms 淡入/滑动；不做弹跳/缩放/粒子。

---

## 2. 颜色 Token（亮色 / 暗色成对）

| Token | 亮色 | 暗色 | 用途 |
|---|---|---|---|
| `text.primary` | `#37352F` | `#E8E8E5` | 正文、标题 |
| `text.secondary` | `#787774` | `#9B9A97` | 元数据、辅助 |
| `text.tertiary` | `#9B9A97` | `#6F6E6B` | 占位符、禁用、列表 marker |
| **`text.marker`** | **`#B5B5B5`** | **`#8A8985`** | **行内标记灰色**（Bear 规则；深色主题提亮以保持可见） |
| `bg.content` | `#FFFFFF` | `#181817` | 编辑器画布（实色） |
| `bg.sidebar` | `#F7F7F5` | `#1F1F1E` | 侧边栏 |
| `bg.topbar` | `#F4F4F2` | `#1B1B1A` | 顶栏 |
| `bg.surface` | `#F1F1EE` | `#252523` | 表头/浮层表面 |
| `bg.input` | `#FFFFFF` | `#242422` | 搜索/输入框表面 |
| `bg.hover` | `#EFEEEB` | `#2A2A28` | 列表 hover |
| `bg.selected` | `#E8E7E4` | `#2F2E2C` | 列表选中暖灰底（叠加 `accent.weak`） |
| `border` | 黑 × 7% alpha | 白 × 8% alpha | 外框、控件边框 |
| `border.subtle` | 黑 × 5.5% alpha | 白 × 6.3% alpha | 行分隔、顶栏下沿 |
| `accent` | `#2383E2` | `#5B9BF0` | 光标、选区、焦点、链接 |
| `accent.weak` | `accent` × 13% alpha | 同左 | 选区背景、选中态叠层 |
| `warning` | `#D97706` | `#F59E0B` | 冲突条 |
| `warning.bg` | `warning` × 12% alpha | 同左 | 冲突条背景 |
| `error` | `#DC2626` | `#F87171` | 错误 |
| `error.weak` | `error` × 12% alpha | 同左 | 错误背景 |
| `code.bg` | `#F4F3F0` | `#222220` | 代码块/行内代码背景 |
| `highlight.bg` | `#FFF3A3` | `#5C4A1A` | 高亮（M4） |

**中性色阶**：`neutral[0..12]` 是 12 级中间值（亮色 `#FFFFFF` → `#111110`；暗色反向），用于背景/边框/文本层级。上表是语义化 token，映射到 `neutral` 具体级。

---

## 3. 间距、圆角、字体

### 3.1 间距（4px 基础网格）

| Token | 值 | 用途 |
|---|---|---|
| `space-1` | 4px | 图标与文字、紧凑内边距 |
| `space-2` | 8px | 组件内间距、列表项内边距 |
| `space-3` | 12px | 块与块之间、卡片内边距 |
| `space-4` | 16px | 面板内边距 |
| `space-6` | 24px | 区块间距 |
| `space-8` | 32px | 页面边距 |

### 3.2 圆角

| Token | 值 | 用途 |
|---|---|---|
| `radius-sm` | 4px | 行内代码背景、小标签 |
| `radius-md` | 8px | 输入框、按钮、列表项选中态 |
| `radius-lg` | 12px | 面板、弹层、卡片 |

### 3.3 字体

- **UI 字体**：proportional 优先 `Inter` / `Noto Sans` / `DejaVu Sans` / `Liberation Sans` / `Cantarell` / `Adwaita Sans`；monospace 优先与比例主字体同族配对（`Noto Sans` ↔ `Noto Sans Mono` 等），无配对时再按 `JetBrains Mono` / `DejaVu Sans Mono` / `Liberation Mono` / `Noto Sans Mono` / `Adwaita Mono`。proportional/monospace 均不使用 CJK 字体作为主字体。行内代码与正文同字号、同行高，仅切换等宽 family，避免英文高度/基线不齐。
- **CJK fallback**：优先 `Noto Sans CJK SC` / `Noto Sans SC` / `Source Han Sans SC` 同一族服务常规与粗体；常规用 Regular face，strong 优先使用独立 Bold face（fontdb `weight >= 600`，UOS 静态字体即此路径），没有独立 Bold face 的可变字体则用同一 face + `wght=700`。不存在这些字体时才退回 `WenQuanYi Micro Hei` → `WenQuanYi Zen Hei` → `Droid Sans Fallback`。`KARST_CJK_FONT` 可指定 family 或字体路径。
- **正文大小**：`15px`；行高 `1.65`。
- **标题缩放**：H1 `1.9×`（28.5px）、H2 `1.4×`（21px）、H3 `1.17×`（17.55px）、H4 `1.07×`、H5/H6 `1.0×`；标题上留白 12px（叠加前块 12px 段间距 ≈ 24px），段间距 12px，列表项间距 4px，列表 marker 列宽 24px。
- **行内代码**：`0.88em` 等宽、圆角 4px、背景横向 3px / 纵向 3px 留白；只用于代码/命令/路径片段，不要把整句中文说明包进 code。
- **字重**：拉丁与 CJK 均有 Regular(400)/Bold(700) 数据，strong family 优先加载系统独立 Bold face（如 UOS 的 Noto Sans CJK SC Bold），没有独立 Bold face 的可变字体退回到 `wght=700` 可变轴。标题、粗体、主按钮、选中导航使用独立 strong family。

### 3.4 动效

| Token | 值 | 用途 |
|---|---|---|
| `motion-fast` | 150ms | hover、按钮反馈、Toast 进出 |
| `motion-normal` | 250ms | 面板开合 |

**不做**：弹跳、缩放、粒子、视差。

---

## 4. 组件规范

### 4.1 Button

| 变体 | 背景 | 文本 | 边框 | 用途 |
|---|---|---|---|---|
| Primary | `accent` | 白 | 无 | 主操作（保存、接受） |
| Secondary | 透明 | `text.primary` | `border` | 次操作（取消、重载） |
| Ghost | 透明 | `text.primary` | 无（hover 显 `bg.hover`） | 图标按钮、列表项 |
| Danger | `error` | 白 | 无 | 删除、放弃修改 |

状态：hover 时 Primary 用 `accent` 亮 10%；Ghost 显 `bg.hover`。圆角 `radius-sm`。内边距 `space-2 × space-1`。

### 4.2 侧边栏列表项

- 高度：`48px`（双行：标题 + 相对时间/摘要）。
- hover：`bg.hover` + `radius-md`。
- selected：`bg.selected` 暖灰底 + `accent.weak`（13%）叠层 + 左侧 **3px 圆角 `accent` 指示条**。
- title：`text.primary`，14px；选中时 Semibold，空标题显示“无标题笔记”，超宽截断加省略号。
- 相对时间/摘要：`text.tertiary`，12px，单行截断。

### 4.3 搜索框

- `bg.input` + 1px `border`；focus 时边框变 `accent`（不做外圈光环）。
- `radius-md`，高度 `34px`；左侧 15px 矢量搜索图标；文本左内边距 34px。
- 占位符：`text.tertiary`。
- 列表上方显示“笔记/搜索结果”分组标题（11px `text.tertiary`）。
- 当前笔记行标题从当前文档 live title 同步：编辑 H1 后左侧标题立即更新，并与顶栏一致。

### 4.4 顶栏

- 高度 `44px`，背景 `bg.topbar`，底部 1px `border.subtle`；左右内边距 16px。
- 左：`Karst`（Semibold 15px）+ `·` + 当前笔记标题（13.5px，`text.secondary`，超宽省略）；标题为空显示“无标题笔记”。
- 右：主题切换 Sun/Moon 图标按钮 + 更多菜单（切换主题/保存），按钮 32×32、`radius-md`、hover `bg.hover`。

### 4.5 表格

- 容器：`radius-md`（8px）+ 1px `border` 外框；无全网格。
- 表头：`bg.surface` 背景、Semibold 13px、上下内边距 10px、最小行高 44px；底部 1px `border.subtle`。
- 表体：最小行高 40px、行间极淡分隔；hover 行使用 `bg.hover`；单元格内边距 12×10px。
- 列宽：始终占满阅读列（≤800px），按内容测量权重分配，最小列宽 72px；数字列默认居中。
- 状态列：按普通单元格原样显示内容，不做状态徽章（保持 Markdown 语义与内容原貌）。

### 4.6 图标

- `karst-ui::icons` 自绘 Search/Sun/Moon/Note/Close/Warning/Info/Check/More，禁止依赖系统 emoji/Unicode 状态符号。
- 图标使用 1.5–2px 描边，颜色随 `text.primary`/`text.secondary`/状态色。
- 文档内容中的符号/emoji 通过 `Noto Emoji`/`Symbola` 回退字体渲染，回退顺序在 CJK 字体之前。

### 4.7 冲突条

- 背景 `warning.bg`；边框 1px `warning`；`radius-md`。
- 高度 44px，内边距 `space-3`。
- 左侧自绘 Warning 图标 + 文案（`text.primary`）+ 两个按钮（Secondary + Danger）。
- 修改冲突：A "以磁盘版本重载（丢弃我的修改）" / B "保留我的修改（覆盖磁盘）"。
- 删除冲突：A "放弃我的修改并关闭" / B "保留我的修改并重新创建文件"。

### 4.8 Toast

- 右下角，距边缘 `space-4`。
- 背景 `bg.content` + 1px `border` + 轻投影；`radius-lg`；内边距 `space-3`。
- 左侧自绘 Info/Warning/Close 图标 + 文本。
- 3 秒后淡出（`motion-fast`）。

### 4.9 命令面板（M5）

- 居中浮层，`bg.overlay`（半透明 0.88）+ `radius-lg`。
- 输入即过滤（自实现子序列打分）；`Esc` 关闭，`Enter` 执行。
- 条目：打开笔记、切换主题、AI 动作等。

### 4.10 Modal

- `egui::Window` 居中 + 遮罩（全屏半透明矩形）。
- `bg.content` + `radius-lg` + 内边距 `space-4`。
- 用于：冲突确认、删除确认、设置页（M5）。

### 4.11 EmptyState / Loading

- **EmptyState**：居中 `vertical_centered` + 40px 自绘图标（Note/Search）+ 标题（`text.primary`，Semibold）+ 副标题（`text.tertiary`）。
- **Loading**：三点脉冲（`animate_value_with_time`）或索引进度条。

---

## 5. 主题系统

### 5.1 `Theme` 枚举 + `apply`

```rust
pub enum Theme { Light, Dark }

impl Theme {
    pub fn tokens(&self) -> DesignTokens;
    pub fn apply(&self, ctx: &egui::Context);
}
```

`apply` 映射 `Visuals` + `Style.spacing`；两套 token 的 spacing/radius/typography/motion 完全相同。

### 5.2 切换入口

- 顶部栏的 Sun/Moon 矢量图标按钮（32×32，hover 背景）。
- 快捷键 `Ctrl/Cmd+Shift+T`。
- 持久化：`SessionState.theme`。

### 5.3 零布局偏移

- 两套主题只换颜色；间距/圆角/字体不变。
- 测试：切换主题后 `Panel` 宽度、`ScrollArea` 高度、字重/字号断言不变。

---

## 6. 行内标记灰色揭示（Bear 规则）

这是编辑器内最关键的 UI 规则，与 `MARKDOWN-EDITOR-SPEC.md` §4.2 一致：

- 光标进入行内格式范围（含边缘）→ 标记以 `text.marker` 灰色显示，文本保持渲染样式。
- 光标离开 → 标记折叠，纯渲染。
- 编辑器失焦 → 所有块渲染。

**为什么是灰色**：低对比度让用户知道“在编辑标记”但不干扰写作节奏；避免 Obsidian Live Preview 的“格式闪烁”问题。

---

## 7. 毛玻璃/层次感的现实边界

- egui 无原生背景模糊。M2.5 用**半透明叠加色 + 细边框**实现层次：`bg.sidebar` alpha 0.92、`bg.overlay` alpha 0.88。
- 真实背景模糊（wgpu 自定义着色器）成本高且与 glow 回退不兼容——定为推迟项，不阻塞 M2.5。
- 若后续实现真模糊，仅用于导航层/浮层；**内容区禁止**。

---

## 8. 布局骨架

```
┌──────────────┬──────────────────────────────────────┬─────────────────┐
│ 侧边栏 (可拖) │ 编辑器（单栏块级）                    │ 右侧面板 (可折叠) │
│ 搜索框        │  ┌ 标题/元信息区                      │ AI/大纲 (M5)    │
│ 标签 chips    │  │ 块序列（视口裁剪）                  │                 │
│ 笔记列表(虚拟)│  └                                    │                 │
└──────────────┴──────────────────────────────────────┴─────────────────┘
```

- 顶栏：`Panel::top("karst_topbar")`，44px，`bg.topbar`。
- 侧边栏：`Panel::left("karst_sidebar").resizable(true)`；`bg.sidebar` + `border.subtle`；内边距 12px。
- 编辑器：`CentralPanel`；`bg.content`；内容阅读列 `max_width=800px`、左右安全边距 24px、宽窗口水平居中；滚动条为 3/6px 浮动细条。
- 右侧面板：M5 之前可折叠为空。
- 顶部冲突条：`TopBottomPanel::top`。

---

## 9. 快捷键归属

| 快捷键 | 动作 | 归属 |
|---|---|---|
| `Ctrl/Cmd+B/I/E/K/Shift+X` | 行内格式切换 | 编辑器（M2.5） |
| `Ctrl/Cmd+Z/Y/Shift+Z` | 撤销/重做 | 编辑器 |
| `Ctrl/Cmd+S` | 保存 | UI 层 |
| `Ctrl/Cmd+Shift+T` | 切换主题 | UI 层（M2.5） |
| `Ctrl/Cmd+P` | 命令面板 | UI 层（M5 已实现） |
| `Ctrl/Cmd+N` | 新建笔记 | UI 层（M5.5a 已实现） |
| `Ctrl/Cmd+F` | 当前笔记内查找：编辑区上方紧凑卡片单行搜索；每输入/删除一个字符即时动态搜索并显示结果，Enter 下一处 / Shift+Enter 上一处；Esc 关闭并恢复原光标 | UI 层（评审后第二批 A 已实现；后续改为编辑区上方紧凑卡片） |
| `Ctrl/Cmd+H` | 当前笔记内查找并展开/聚焦替换行（替换/全部替换为图标按钮，走命令批次可一次撤销） | UI 层（评审后第二批 A 已实现） |
| `Collapse`/`Esc` | 关闭查找/搜索浮层，或退出补全/搜索状态 | UI 层 |
| `Ctrl/Cmd+Shift+P` | 打开当前笔记属性 | UI 层（M5.5a 已实现） |
| `F2` | 重命名标题（侧栏选中项优先，否则当前笔记） | UI 层（M5.5a 已实现） |
| `Delete` | 删除侧栏选中的笔记（仅侧栏焦点；编辑器焦点仍删除字符） | UI 层（M5.5a 已实现） |
| 侧栏上下键 / Enter | 选择笔记 / 打开选中笔记 | UI 层（M5.5a 最小键盘导航） |
| 方向键/Enter/Backspace/Delete | 编辑/光标 | 编辑器 |
| `Esc` | 关闭浮层/退出表格源码编辑 | UI 层 / 编辑器 |

**冲突协调**：命令面板使用 `Ctrl/Cmd+P`；`Ctrl/Cmd+K` 保留给编辑器链接快捷键（避免与命令面板冲突）。`Delete` 只有在 `sidebar_focused` 且侧栏有选中项时由 UI 层消费；编辑器聚焦时不消费，交给 `karst-editor-egui` 删字符。`Ctrl/Cmd+Shift+P` 必须早于命令面板处理，避免被 `Ctrl/Cmd+P` 误消费。查找/替换条是编辑区上方居中的紧凑卡片（最大宽 560px，仅占正文区宽度，不横跨侧栏/右侧面板，也不悬浮遮挡正文）：默认单行显示搜索图标（含 tooltip）、输入框、`Aa` 大小写（含 tooltip）、结果文本与关闭图标（含 tooltip）；点击搜索图标（或 `Ctrl/Cmd+H`）展开下方替换行（替换/全部替换为图标按钮并带 tooltip）；每输入/删除一个字符（或切换大小写）立即动态搜索，显示当前/总数或“无结果”，结果数 >1 时在输入框后显示下一处/上一处图标；Enter 下一处 / Shift+Enter 上一处；Esc 关闭并恢复原光标。侧栏全局搜索结果打开笔记后，会按搜索关键词高亮匹配项并跳到第一处匹配（清除搜索或切换普通笔记时清除）。`Ctrl/Cmd+F`/`Ctrl/Cmd+H` 与侧栏全局搜索区分：前者只查当前笔记并可替换，后者筛笔记列表；`Ctrl/Cmd+H` 不抢占编辑器 `Ctrl/Cmd+Shift+H` 高亮（仅精确匹配无 Shift/Alt 的 Cmd/Ctrl+H）。

---

## 10. 验收清单（M2.5 结束时）

### 自动化
- `cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace` 全绿。
- `Theme::tokens()` 返回合理的 token（亮色 `neutral[0]` 是白色、暗色是近黑）。
- `Theme::apply` 不 panic。
- `widgets::toast` 超时逻辑。
- 代码 review：`render.rs` / `state.rs` 无硬编码 `Color32::from_rgb`（除 token 定义处）。

### 手工（Fedora GNOME Wayland）
1. 主题切换（`Ctrl+Shift+T`）→ Light ↔ Dark → **零布局偏移**（截图对比）。
2. 光标进入 `**粗体**` → `**` 灰色显示，文本保持粗体；光标离开 → 纯渲染。
3. `Ctrl/Cmd+B` 选中文本 → 加粗/取消加粗，走撤销栈。
4. 侧边栏：hover/selected 状态正确，selected 有 3px accent 竖线。
5. 冲突条：warning 背景 + 两个按钮，A/B 点击生效。
6. Toast：右下角，3 秒淡出。
7. IME 回归：中文输入正常，候选框位置正确。
8. 无硬编码颜色：代码 review 检查。
9. M2.5.1 视觉验收：暗/亮截图各一张；内容居中阅读列、表格不横跨全屏、无竖条乱码、侧栏两行列表项完整、顶栏为产品 chrome、图标按钮有 hover 态。

---

## 11. M5.5 UI 补全与设计收口（M5.5a、M5.5b 已完成）

**目标**：把当前“搜索 + 只读标签筛选 + 笔记列表 + 编辑器”的最小外壳，补成能完成日常笔记管理的产品界面。详细评审见 [PROJECT-REVIEW-2026-12-25.md](PROJECT-REVIEW-2026-12-25.md) §4。

### 11.1 笔记生命周期

- **新建笔记**：侧栏顶部主按钮（`+`）、空状态 CTA、`Ctrl/Cmd+N`、命令面板条目；创建后自动打开并聚焦编辑器；新笔记使用 `notes/<NoteId>.md`，frontmatter 含 `id`/`title`/`created`/`updated`/`tags`。
- **删除笔记**：笔记行 hover/右键菜单或顶栏操作菜单；Danger 按钮 + 确认弹窗；默认移入 `.karst/trash/<id>-<timestamp>.md`，不永久删除；当前笔记删除后安全切换到下一篇或空态。
- **重命名标题**：编辑 frontmatter `title`（`F2` 或属性面板）；文件名仍使用 NoteId，不因标题变化移动文件；侧栏、顶栏、搜索结果同步更新。
- **脏编辑保护**：新建/删除/切换前若当前文档有未保存修改，必须显式保存、取消或确认丢弃；与冲突 A/B 规则保持一致。

### 11.2 标签与属性

- 属性面板/弹窗（当前笔记）：`title`、`tags`、`source_url` 可编辑；`created`/`updated` 只读。
- 标签输入：chips 显示当前笔记标签；支持输入添加、Backspace/× 删除、自动补全已有标签；提交前 trim、去重、拒绝空字符串。
- 标签变更作为元数据命令写入（`SetMeta`/命令批次），保留审计与撤销语义；写回后刷新侧栏标签筛选与搜索索引。
- 侧栏继续保留已有标签筛选 chips；全局标签重命名/批量删除留后续。

### 11.3 应用外壳与设置

- 侧栏：新建按钮、笔记行操作菜单（重命名/删除/属性）、空状态文案与主行动按钮。
- 顶栏：当前标题、保存状态、笔记操作菜单、设置入口（齿轮图标），保留主题切换。
- 设置弹窗：主题（已有）；为 M6 剪藏端口/token/状态与 M7 AI 来源/开关/隐私说明预留分区与只读占位，不提前暴露未实现开关。
- 命令面板补充：新建笔记、重命名、删除、属性、设置等动作，与快捷键共用实现。
- 帮助/快捷键说明：只列已实现动作；快捷键实现与文档同步。

### 11.3.1 侧栏笔记本树（2026-12-26）

- **数据模型**：`notes/<notebook>/<NoteId>.md`；`notes/` 下每个顶层文件夹是一个笔记本，文件夹内 `.md` 为一篇笔记；根目录旧笔记归入虚拟“未分类”。笔记本图标存于文件夹内 `.karst-notebook.json`（默认 `folder`），支持 `folder/book/briefcase/star/tag/heart` 六种矢量图标。
- **Vault/App**：`Vault::list_notes`/`orphan_attachments` 采用扁平扫描（`notes/*.md` + `notes/<notebook>/*.md`，深层目录忽略并告警）；`NoteSummary.notebook` 由 Vault 填充，UI 不再靠路径反推；隐藏路径组件由统一 `is_valid_note_path` 过滤，notify watcher 复用同一规则；`Vault::list_notebooks`/`create_notebook`/`note_path_in`/`require_notebook` 提供笔记本目录与严格校验；`NoteStore` 增加 `list_notebooks`、`create_notebook`、`create_new_note_in_notebook`；`None` 表示根目录“未分类”，`Some(name)` 必须存在且合法，非法/不存在分别报 `InvalidNotebookName` / `NotebookNotFound`。
- **侧栏布局（第一张图风格）**：顶部标题“笔记本” + 搜索/新建笔记本图标；每个笔记本为可折叠行（图标 + 名称 + 右侧 `+` 新建该笔记本内笔记）；展开后显示单行笔记（标题 + 右侧相对时间，当前笔记高亮）；笔记本列表底部为“回收站”行；下方为“标签”区（“全部笔记” + 标签行 + 数量，点击筛选，参考第二张图）。搜索框通过搜索图标展开。
- **新建笔记本**：顶栏菜单/命令面板/侧栏 `+` 打开独立模态（宽度 460）：名称输入 + 六种图标选择 + 错误提示；创建后刷新侧栏并 toast。名称校验拒绝空、`/`、`\`、`..`、隐藏名与超过 80 字符；重名报 `NotebookExists`。
- **搜索/命令面板**：笔记条目显示 `笔记本 / 标题`（未分类不显示前缀）。
- **缓存边界**：note cache 2（缓存时释放布局/渲染/图片缓存）；undo 深度 256 + 8MB 预算；图片纹理最多 32 项/约 64MB RGBA8 像素预算 LRU，上传前按最大边长 2048 降采样；`rendered_paints` 仅保留视口 ± 2 块，离屏释放行盒但保留高度估算。
- **重绘与 CPU**：`modal_dialog` 不再每帧无条件 `request_repaint`；由 `render` 仅在“无模态 → 有模态”的切换帧请求一次重绘，模态淡入完成后不持续重绘。Toast 前 3 秒使用 `request_repaint_after(3s)`，淡出阶段 16ms；loading 动画 33ms。`Shell` 使用 `repaint_deadline` + `ControlFlow::WaitUntil` 调度延迟重绘，不再用 `egui_ctx.has_requested_repaint()` 立即唤醒（该 API 对延迟重绘也返回 true，会造成忙循环）。`egui-winit` 对 `RedrawRequested` 也返回 `repaint: true`，Shell 对该事件不再二次 `request_redraw`，避免永久重绘循环。另有两条空闲唤醒源已修复：notify 事件过滤必须先于 hash 读取（读取文件会触发 inotify Access 事件形成自激循环）；IME 候选框区域按整数像素去重，避免 Wayland 重复回发 `Preedit("")` 引起每帧重绘。

### 11.4 组件与交互规范

| 组件 | 规范 |
| --- | --- |
| ConfirmDialog | 标题 + 说明 + Secondary「取消」+ Danger「确认」；Esc 取消；焦点默认落在取消；删除类必须使用 |
| NoteContextMenu | 重命名/属性/删除；键盘可达；点击外部关闭 |
| TagEditor | chips + 输入框 + 自动补全；`Enter`/`,` 提交；`Backspace` 删除末项；重复/空值忽略 |
| PropertiesPanel | 分组字段；只读字段使用 `text.tertiary`；修改即走命令并显示保存状态 |
| SettingsModal | 左侧分区或折叠分组；仅展示已实现项，未实现项标注“即将支持”或隐藏 |
| SaveStatus | 顶栏轻量状态（已保存/保存中/未保存/错误），颜色来自 token，不新增布局抖动 |

- 所有颜色/间距/圆角必须来自 `DesignTokens`；不使用系统 emoji 作为状态图标。
- 键盘：焦点顺序合理；模态打开时焦点在模态内；Esc 关闭；Tab 不逃逸；按钮有 hover/active/focus 视觉。
- 窄窗口：侧栏可拖窄，最小宽度下按钮不挤压标题；必要时折叠为图标或隐藏次要操作。
- 空/加载/错误：新建/删除/标签操作失败必须给出 Toast 或错误 banner，不允许静默失败。

### 11.5 验收清单（M5.5 完成时）

- 自动化：状态/后端测试覆盖新建、删除（trash）、重命名标题、标签增删/去重/非法输入、搜索索引更新、session/LRU 清理；egui 帧测试覆盖按钮/弹窗/菜单/标签编辑的鼠标与键盘操作。
- 手工（Fedora GNOME Wayland）：空 vault 新建 → 输入正文/标题/标签 → 关闭重启恢复；标签筛选；删除确认/取消/当前笔记切换；快捷键与命令面板；窄窗口与焦点检查。
- 数据安全：删除后可重启确认不复活且 trash 中存在原文件；外部修改/自身写入不产生误冲突；未保存修改受保护。

### 11.6 M5.5a 实现记录与 M5.5b 完成记录

**M5.5a（2026-12-25 完成）**：
- 平台外部打开：`WindowHost::open_url`（`karst-shell` 实现；`NoteStore` 不承担链接打开）；UI `open_link_request` 在调用前做 http/https/mailto 白名单校验，危险 scheme 拒绝并 Toast。
- `Backend: Send + Sync + NoteStore + Annotations`：`create_new_note() -> (NoteId, PathBuf)`、`delete_note(&NoteId)`、`rename_note_title`、`open_trash_dir`、`set_tags`、`set_property`；M2 方法签名不变。
- `karst-app::writer` 新增 `CreateNote` / `DeleteNote` / `UpdateMeta`：创建失败回滚；删除先原子写 `.karst/trash/<id>-<ms>[-counter].md` 再删原文件，并清理 journal 与 `.state`；不删附件。
- 当前笔记 `title/tags/source_url` 走 `EditorView::apply_batch` 的一个 `SetMeta` 批次（一次撤销）；非当前笔记重命名走 Backend + 缓存失效。
- UI：新建/删除（脏当前笔记确认后丢弃并 `discard_unsaved`；空 vault 保留空编辑器不自动新建）、重命名弹窗、属性弹窗（title/tags chips/source_url + 只读时间/extra；frontmatter.title 为空时标题输入框预填与侧栏一致的正文派生标题，保存通过 SetMeta 批量写回）、删除确认、垃圾桶目录入口、侧栏键盘导航、`Ctrl/Cmd+N`、`Ctrl/Cmd+Shift+P`、`F2`、`Delete`（仅侧栏焦点）、命令面板与右键菜单条目。
- 设置弹窗为上一轮提前实现的 M5.5b 内容，本轮冻结不扩展。

**M5.5b（2026-12-25 完成）**：
- 全局按钮 hover/active：所有可点击按钮（`widgets::button`/`button_sized`/`chip`/`menu_item`/`list_item`/`icon_button`、侧栏 `note_row`）统一使用 token 化常态/hover/active 颜色（Primary/Danger 亮度偏移、Secondary hover 描边 accent、Ghost 显示 `bg.hover` 底色、chip 选中态加深描边/底色），并显示手型光标；修复此前显式 `.fill(...)` 覆盖 egui hover 样式导致按钮悬停无反馈的问题；新增各变体与 chip hover 颜色变化测试。
- 模态状态机与遮罩：同一时刻只允许一个弹窗（`ModalKind`：设置/属性/删除确认/重命名/孤儿附件/命令面板）；所有打开入口先 `close_all_modals`，打开弹窗时关闭顶栏/右键菜单（`Popup::close_all`）；统一 `egui::Modal` 全屏遮罩（亮 `rgba(0,0,0,0.32)`、暗 `rgba(0,0,0,0.55)`）拦截指针；模态打开时主界面快捷键全部失效，背景控件清除焦点，编辑器 `set_input_suspended`；遮罩只拦截指针与背景交互，**不因点击遮罩关闭弹窗**；可关闭弹窗仅通过右上角 X、Esc 或 footer 按钮关闭，删除确认与孤儿清理必须明确点击取消/确认。
- 统一弹窗结构：header 48px 左对齐 17px/700 标题 + 28px X（无大灰条，底部 1px border.subtle）；标题栏空白/标题区域可拖动整个弹窗（`Sense::drag`，按弹窗 id 保存偏移量并用居中的 `Area::anchor` 约束在屏幕内；X 按钮和内容区不触发拖动）；普通弹窗 body 20px 内边距并在 `min(75vh,640px)` 内滚动；footer 56px 固定、按钮右对齐（Secondary/Primary/Danger）；宽度规范：属性 480、删除确认 420、重命名 460、命令面板 560；设置窗口使用 `modal_dialog_fixed`（默认 760×540，屏幕不足时按屏幕收缩），不随内容变高。
- 顶栏 SaveStatus：`SaveState::{Saved, Unsaved, Saving, Error, Conflict}`（无 Idle；无当前笔记时不显示；冲突覆盖）；writer 异步保存成功发出 `BackendEvent::Saved`，`SaveFailed` 保留错误状态。
- 弹出菜单遮罩：顶栏下拉菜单、侧栏右键菜单打开时绘制 `menu_backdrop`（与模态一致的 `backdrop` 颜色，关闭 `fade_in`）；遮罩位于 `Order::Middle`（高于 root UI 的 `Order::Background`、低于菜单弹层的 `Order::Foreground`），拦截背景指针交互；点击遮罩仅关闭菜单（`Popup::close_all`），不会打开或关闭模态框。菜单打开期间（以及 CentralPanel 绘制前再次检测 `Popup::is_any_open` 以覆盖同帧）编辑器通过 `set_input_suspended` 挂起：不读取全局指针做表格行 hover、不处理点击/单元格编辑、禁用 `ScrollArea` 滚轮/拖拽，避免鼠标在菜单上移动穿透到正文。
- 设置弹窗与独立帮助弹窗：设置（标题“设置”，固定 760×540，屏幕不足时收缩）参考主窗口分为左右两栏：左侧 188px 分区导航（`bg_sidebar` 背景 + 右侧细分隔线，外观/Sun、常规/Settings、剪藏与 AI/Star 方案，`nav_item` 左侧矢量图标、34px 行高、hover/选中态）+ 右侧独立纵向滚动区 + 内边距 24px 的卡片分组（`bg_sidebar` 柔和底色 + `border_subtle` 描边；长设置项在右侧滚动，不带动左侧导航，也不随内容改变窗口高度）。主题改为亮色/暗色分段选择器，常规页含笔记数量、存储目录（省略号 + hover 全路径）、垃圾箱按钮及“快捷键与帮助”查看入口，剪藏与 AI 页为带 M6/M7 角标的只读占位卡片；快捷键与帮助拆为独立弹窗（`ModalKind::Help` / `open_help()`，宽度 560，标题“快捷键与帮助”），按笔记与文件 / 编辑与撤销 / 块编辑分组显示两列 kbd 快捷键，顶栏“帮助与快捷键”菜单和命令面板“帮助与快捷键”直接打开；两者与其它弹窗互斥。两者统一 header/body/footer，内容在限高 body 内滚动，footer 右对齐“关闭”Secondary；所有模态表单统一使用 `setting_row`（固定 120px label 列 + 16px 间距，标签与单行控件垂直居中）、多行控件用 `setting_row_top`（标签与首行对齐）、只读文本用 `form_value` 按 `button_padding.x` 缩进以与输入框内文字左对齐；设置页与属性/重命名/新建笔记本弹窗不再各自定义标签列宽（section 标题/值 primary、label secondary），footer 按钮在 56px 区域内垂直居中；删除重复的保存状态行，复制 Token 按钮禁用，不暴露未实现配置；顶栏菜单与命令面板增加“帮助与快捷键”入口。
- 上下文菜单：`egui::Popup::context_menu` + `widgets::menu_frame` + `widgets::menu_item`（210px 宽、32px 项高、hover 圆角、分组分隔线）；顶栏下拉菜单同样 token 化；笔记行加入“在文件管理器中显示”（`NoteStore::reveal_note_in_file_manager`，Linux `xdg-open` 打开所在目录）。
- 空/加载/错误：初始 `pending_open` 展示 loading + 文案；无当前笔记展示中央空态与新建 CTA；Toast 改为队列（最多 5 条，顺序显示，3 秒淡出）；持久错误 banner 保留；侧栏“+ 新建”改为 32px Ghost 按钮放“笔记”分组标题右侧；顶栏“已保存”12px secondary；亮/暗分割线统一 rgba(0,0,0,0.07)/rgba(255,255,255,0.08)。
- 自动化：UI 保存状态/Toast 队列/设置与空态渲染测试；App 异步 `Saved` 事件、`CreateNote` 故障注入回滚、删除保留附件、索引创建/更新/删除命中测试。
- 手工验收清单见 [M5.5b-ACCEPTANCE.md](M5.5b-ACCEPTANCE.md)（Fedora GNOME Wayland smoke 与 xdg-open 仍需人工确认）。
