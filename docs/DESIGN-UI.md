# Karst UI 设计规范

| 项 | 内容 |
| --- | --- |
| 文档版本 | v1.3（2026-12 文档整理） |
| 适用阶段 | M2.5 已实现；覆盖后续里程碑的 UI 扩展 |
| 设计语言 | Layered 毛玻璃（半透明叠加 + 细边框，不做真实背景模糊） |
| 定位 | 内容区实色高对比；导航层/浮层可用半透明层次；克制、暖中性色 |
| 实现状态 | M2.5.2 已实现：`karst-ui::design`（token/Theme）、`karst-ui::widgets`（核心组件）、`karst-ui::icons`（矢量图标）、编辑器 `RenderStyle`/`RevealState`/800px 阅读列 |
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

- **UI 字体**：已安装 `Inter` 时优先；否则 GNOME 系统 UI 字体（`gsettings font-name`，本机 Adwaita Sans）或 `fc-match sans-serif:lang=en`；回退顺序为拉丁主字体 → 符号/emoji 回退 → CJK 回退 → egui 默认字体。
- **等宽字体**：已安装 `JetBrains Mono` 时优先；否则 GNOME `monospace-font-name`（本机 Adwaita Mono）或 `fc-match monospace:lang=en`。
- **正文大小**：`15px`；行高 `1.65`。
- **标题缩放**：H1 `1.9×`（28.5px）、H2 `1.4×`（21px）、H3 `1.17×`（17.55px）、H4 `1.07×`、H5/H6 `1.0×`；标题上留白 12px（叠加前块 12px 段间距 ≈ 24px），段间距 12px，列表项间距 4px，列表 marker 列宽 24px。
- **行内代码**：`0.88em` 等宽、圆角 4px、背景横向 3px / 纵向 3px 留白；只用于代码/命令/路径片段，不要把整句中文说明包进 code。
- **字重**：系统 UI 字体与 CJK 回退分别有 Regular(400)/Semibold(600) 数据；标题、粗体、主按钮、选中导航使用独立 strong family 的 Semibold。正文 wght=400，辅助 normal + `text.secondary`。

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
| `Ctrl/Cmd+K` | 命令面板 | UI 层（M5，与编辑器内 `Ctrl/Cmd+K` 链接快捷键冲突需协调） |
| 方向键/Enter/Backspace/Delete | 编辑/光标 | 编辑器 |
| `Esc` | 关闭浮层/退出表格源码编辑 | UI 层 / 编辑器 |

**冲突协调**：`Ctrl/Cmd+K` 在 M2.5 先给编辑器（链接快捷键）；M5 命令面板改用 `Ctrl/Cmd+P`（或与编辑器协调后决定）。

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
