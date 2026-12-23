# egui 桌面应用通用规则：UI/交互与 wgpu → glow 回退

| 项 | 内容 |
| --- | --- |
| 适用范围 | 使用 egui 0.37 / winit 0.30 的桌面应用（不依赖具体业务领域） |
| 验证基线 | egui 系列 `0.37.0`、winit `0.30.13`、glutin `0.32.3`、glutin-winit `0.5.0`、glow `0.17.0` |
| 目标 | 把“能跑的原型”提升为有统一设计系统、稳定状态和可回退渲染路径的桌面应用 |

规则按 `UI-x` / `EGUI-x` 编号，可直接在设计或代码评审中引用。

---

## 1. 视觉原则

- **U1.1 token 优先**：颜色、间距、圆角、字体、动效全部来自一个 `DesignTokens`；业务 UI 不写死颜色、不写魔法间距。
- **U1.2 单一强调色**：只保留一个 `accent`，用于焦点、选中、光标/主操作、链接；不要混用多套高饱和色。
- **U1.3 暖中性色**：背景与文本使用暖中性灰，不用纯黑/纯灰；亮暗主题成对定义。
- **U1.4 主题零布局偏移**：亮/暗只换颜色；间距、圆角、字号、布局尺寸完全一致。
- **U1.5 克制动效**：150ms 左右的淡入/位移足够；不做弹跳、缩放、粒子。
- **U1.6 内容优先**：内容区用实色高对比背景；导航层/浮层才使用稍高的表面层级、低透明边框或轻阴影。

---

## 2. 颜色与主题

### 2.1 语义 token

| Token | 亮色 | 暗色 | 用途 |
|---|---|---|---|
| `text.primary` | `#37352F` | `#E8E8E5` | 正文、标题 |
| `text.secondary` | `#787774` | `#9B9A97` | 辅助信息 |
| `text.tertiary` | `#9B9A97` | `#6F6E6B` | 占位符、弱提示 |
| `bg.content` | `#FFFFFF` | `#181817` | 主内容画布 |
| `bg.sidebar` | `#F7F7F5` | `#1F1F1E` | 侧栏 |
| `bg.topbar` | `#F4F4F2` | `#1B1B1A` | 顶栏 |
| `bg.surface` | `#F1F1EE` | `#252523` | 卡片/表头/浮层 |
| `bg.input` | `#FFFFFF` | `#242422` | 输入框 |
| `bg.hover` | `#EFEEEB` | `#2A2A28` | hover |
| `bg.selected` | `#E8E7E4` | `#2F2E2C` | 选中暖灰底 |
| `border` | 黑 7% alpha | 白 8% alpha | 外框、控件边框 |
| `border.subtle` | 黑 5.5% alpha | 白 6.3% alpha | 分隔线 |
| `accent` | `#2383E2` | `#5B9BF0` | 强调 |
| `accent.weak` | accent × 13% | 同左 | 选区、选中叠层 |
| `warning` / `error` | `#D97706` / `#DC2626` | `#F59E0B` / `#F87171` | 警告/错误 |
| `code.bg` | `#F4F3F0` | `#222220` | 代码片段背景（若需要） |

### 2.2 规则

- **U2.1** 至少区分“画布、侧栏、顶栏、表面、输入框、hover、selected”七级，不要让画布与侧栏几乎同色。
- **U2.2** 选中态 = `bg.selected` 暖灰 + `accent.weak` 弱叠层，可再加 3px 圆角 accent 指示条；避免整块冷蓝实底。
- **U2.3** 边框统一低透明 rgba；不要用纯黑实线或死灰实线。
- **U2.4 主题切换**：同时映射 `Visuals`、`Style.spacing`、`TextStyle`，只改颜色/描边；切换后 `request_repaint`，需要时恢复输入焦点。
- **U2.5 字体纹理/缓存稳定**：主题切换时不要改变 egui 的 `TextOptions`（尤其 `color_transfer_function`），否则 egui 每次切换都可能清空整个字体 atlas 并重建缓存，造成明显卡顿。
- **U2.6** 主题偏好持久化；配置字段缺失时有默认值。

---

## 3. 版面与层级

- **U3.1 内容主列**：内容密集的界面使用居中主列，建议 `max-width: 720–900px`（如 800px），左右安全边距约 24px；不要塞满超宽窗口。
- **U3.2 顶栏**：44px 高；`bg.topbar` + 底部 1px `border.subtle`；左右内边距 16px。左侧放应用名/当前上下文标题，右侧放图标按钮或菜单；不要放版本号等调试信息。
- **U3.3 侧栏**：可拖拽宽度、`bg.sidebar` + 1px `border.subtle`、内边距 12px；结构为“搜索/过滤 → 分类/标签 → 分组标题 → 虚拟化列表”。
- **U3.4 滚动条**：细浮动滚动条（约 3/6px），不挤压内容宽度。
- **U3.5 浮层**：Toast 位于角落、约 3 秒淡出；模态居中、`radius-lg`；持久错误用置顶 banner，临时提示用 Toast。

---

## 4. 排版与字体

- **U4.1 正文与标题**：正文字号建议 14–16px（如 15px）、行高 1.6–1.7（如 1.65）；标题用比例阶梯（示例 H1 1.9×、H2 1.4×、H3 1.17×、H4 1.07×），不要靠单一字号区分层级。
- **U4.2 间距节奏**：正文段间距约 12px；标题前留白约为段间距的 2 倍；列表/紧密项间距更小（约 4px）。标题与段落不要用同一间距。
- **U4.3 字体选择**：拉丁字体优先用户/系统可用的高质量字体（如 `Inter`）；等宽优先 `JetBrains Mono`；否则取系统 UI 字体/等宽字体（Linux：GNOME `font-name` → `fc-match sans-serif:lang=en`；等宽同理）。
- **U4.4 回退顺序**：拉丁主字体 → 符号/emoji 字体 → CJK 字体 → egui 内置字体。**emoji 必须排在 CJK 之前**：CJK 字体常把 ✅/⚠/❌ 之类字符渲染成窄符号或竖条。
- **U4.5 真实字重**：若使用可变字体，用 `FontTweak.coords` 的 `wght=400/600`（或对应轴）创建常规/半粗数据，并注册独立的 strong family；`RichText::strong()` 在 egui 0.37 只改颜色，不会真正加粗。
- **U4.6 加载时机**：字体注册必须在 `Painter`/首帧之前；同一字体文件共享 `Arc` 字节，避免重复读盘；TTC 按 face index 加载。
- **U4.7 排版一致性**：同一层级文本的字号/行高/颜色应来自 token；标题/正文/辅助的三级层次要稳定，不要只在个别页面临时调字号。

---

## 5. 组件与状态

- **U5.1 按钮**：Primary（accent 底、白字、Semibold）、Secondary（透明/表面底 + 1px 边框）、Ghost（透明无边框 + hover 背景）、Danger（error 底/白字）；统一圆角、内边距与 hover/pressed 态。
- **U5.2 输入框**：高度约 34px；`bg.input` + 1px `border`；左侧可配 15px 矢量图标；focus 只把边框改成 `accent`，**不要外发光/外圈光环**；占位符 `text.tertiary`；输入控件使用固定 id。
- **U5.3 列表行**：两行结构（主文本 14px + 辅助文本 12px），高度约 48px；hover 用 `bg.hover` + `radius-md`；选中用暖灰 + accent 13% 弱叠层 + 左侧 3px 圆角指示条；空主文本显示占位标题；超宽按像素宽度截断并加 `…`。
- **U5.4 标签/过滤 chip**：胶囊圆角、高度约 24px、12.5px 文本；选中使用 `accent.weak` + accent 边框/文字，不做高对比实心色块。
- **U5.5 图标**：应用 chrome 的图标统一自绘矢量或打包图标字体；**不要依赖系统 emoji/Unicode 符号**。图标 16–18px、线宽约 1.5–2px；按钮热区 32×32；hover 有圆角背景；带镂空的图标（如月亮）镂空色应跟随当前按钮背景。
- **U5.6 空状态**：居中 40px 图标 + 标题（Semibold）+ 一行弱化说明；不要堆大段文字。
- **U5.7 Toast/错误**：Toast 3 秒淡出；持续错误用置顶 banner/冲突条并给明确动作；图标同样用矢量图标。
- **U5.8 边框与阴影**：1px 低透明边框；浮层可加轻阴影，不做硬阴影/重描边。

---

## 6. 交互规则

- **U6.1 焦点**：默认焦点、点击聚焦、Tab 顺序明确；自定义按键（方向键/Tab）由获得焦点的组件消费时，使用 egui focus lock，避免焦点跳到其它控件。
- **U6.2 IME（对非拉丁输入至关重要）**：IME 允许状态必须覆盖所有文本输入控件——任意输入框聚焦就 `set_ime_allowed(true)`，并把候选窗位置设到当前控件/光标；不要因为另一个组件失焦就全局禁用 IME。
- **U6.3 派生数据一致**：窗口标题、列表标题、内容标题使用同一来源（例如“用户标题 → 内容中的首个标题 → 首个非空首行 → 占位标题”）；源内容编辑后，派生标题实时刷新，保存/切换后再从后端刷新。
- **U6.4 异步输入**：搜索/过滤等输入做防抖（如 300ms），每次请求带单调 `request_id`，过期结果丢弃；失败要有可见错误状态，不能静默变空。
- **U6.5 撤销/命令路径**：会修改数据的交互统一走可撤销的命令路径；快捷键使用平台修饰键抽象（`Modifiers::COMMAND`，即 Ctrl/Cmd），并在 UI 中提供对应提示。
- **U6.6 状态语义**：持久错误与临时反馈分流；冲突/危险操作必须明确展示可选动作与后果，不能只弹一条错误文本。
- **U6.7 不篡改内容语义**：不要用自定义 Badge/Checkbox 等视觉组件改写用户输入的内容语义；按原内容显示。自定义组件只用于应用自身状态。
- **U6.8 主题切换**：切换后立即请求重绘并保留合理焦点；不改变布局尺寸。

---

## 7. UI 反模式 / Review 清单

- 硬编码颜色/间距；亮暗主题各写一套布局尺寸。
- 纯黑硬分割线、选中态大片冷蓝、输入框 focus 外发光。
- 内容贴边或横跨超宽窗口；无主列/无安全边距。
- 标题与段落同一间距、字号层级不清晰、标题只改颜色不改字重。
- 用系统 emoji/Unicode 作为 chrome 图标；emoji 字体排在 CJK 之后。
- 窗口/列表标题与内容标题不一致，编辑后派生标题不刷新。
- 把用户内容改成自定义 Badge/Checkbox；所有边线都用同样重的颜色/粗细。
- 只测数据模型，不测渲染输出；无渲染后端冒烟测试。

---

## 8. egui 渲染后端：wgpu → glow 回退

### EGUI-1 版本与依赖

| 依赖 | 已验证版本 | 说明 |
|---|---|---|
| `egui` / `egui-winit` / `egui-wgpu` / `egui_glow` | `0.37.0` | 保持同一版本线 |
| `glow` | `0.17.0`（经 `egui_glow::glow`） | 统一用该 re-export |
| `winit` | `0.30.13` | 与 egui-winit/glutin-winit 对齐 |
| `glutin` | `0.32.3`，`default-features=false, features=["egl","glx","x11","wayland"]` | GL 上下文/表面 |
| `glutin-winit` | `0.5.0`，features 同上 | DisplayBuilder/窗口集成 |
| `pollster` | 与项目已有版本一致 | 同步等待 wgpu async 初始化 |

注意：`egui_glow 0.37.0` 的 manifest `rust-version` 为 `1.95`，工具链需满足。**不要引入 eframe**，否则无法直接控制窗口与 wgpu/glow 双后端。

### EGUI-2 渲染器抽象

- **EGUI-2.1** 定义 `Renderer::{Wgpu, Glow}`，`backend_name()` 返回 `"wgpu"`/`"glow"`；大对象放 `Box` 或用 `#[allow(clippy::large_enum_variant)]`，保证 `clippy -D warnings` 通过。
- **EGUI-2.2** `GlowBackend` 持有：`egui_glow::Painter`、`glutin::context::PossiblyCurrentContext`、`Surface<WindowSurface>`、`Display`、`Config`、`Arc<glow::Context>`；`Drop` 中必须调用 `painter.destroy()`。
- **EGUI-2.3** 环境变量选择后端（示例名 `APP_RENDERER=auto|wgpu|glow`，缺省/未知 = `auto`，大小写不敏感；未知值打日志）。解析函数加单测。
- **EGUI-2.4** `auto`：先尝试 wgpu，失败记录 wgpu 错误并回退 glow；两者都失败返回包含两端原因的错误（如 `RendererInit { wgpu, glow }`）。显式 `wgpu`/`glow` 模式不互相回退；回退只在启动/窗口创建阶段发生，不热切换。
- **EGUI-2.5** 启动日志打印实际后端；失败日志给出可执行建议：强制 glow、切 X11（`WINIT_UNIX_BACKEND=x11`）、检查显卡驱动/OpenGL/Vulkan。
- **EGUI-2.6** 创建顺序：先建 winit window + `egui-winit::State`，再 `create_renderer(event_loop, egui_ctx, window)`；字体注册在 `Painter`/渲染器创建之前完成。

### EGUI-3 glow 初始化与绘制

1. `glutin_winit::DisplayBuilder::new().with_preference(pref).build(event_loop, template, picker)` 获取 `Config`（不传 window_attributes 时返回 `(None, config)`）。
2. 偏好顺序：先 `ApiPreference::FallbackEgl`，失败再 `ApiPreference::PreferEgl`；X11 上只要 GLX 的 visual/surface 不兼容，应让 EGL 有机会重试。
3. Template：`alpha_size=8`、`depth_size=0`、`stencil_size=0`、`transparency=false`；picker 优先 `num_samples` 小且 `hardware_accelerated()` 的配置。
4. 用已建窗口的 raw window handle 构建 `ContextAttributesBuilder`；`gl_config.display()` 获取 `Display`；依次 `create_context` → `window.build_surface_attributes(Default::default())` → `create_window_surface` → `make_current`。
5. `glow::Context::from_loader_function_cstr(|s| gl_display.get_proc_address(s))` 创建 `Arc<glow::Context>`；`egui_glow::Painter::new(gl.clone(), "", None, true)`。
6. 每帧：`screen = window.inner_size().into()`；`painter.clear(screen, clear_color)`；`painter.paint_and_update_textures(screen, pixels_per_point, primitives, textures_delta)`；显式清空 `textures_delta.set/free`；最后 `gl_surface.swap_buffers(&gl_context)`。egui_glow 不会自动清屏；先 clear，再 paint，最后 swap。
7. `Resized`：wgpu 调 `painter.on_window_resized(viewport, w, h)`；glow 调 `gl_surface.resize(&gl_context, w, h)`。尺寸用 `NonZeroU32` 保护零尺寸。

### EGUI-4 主题、字体与缓存

- **EGUI-4.1** `Visuals.text_options` 跨主题保持相同（包括 `color_transfer_function`）；否则 egui 每次主题切换会清空字体 atlas/galley 缓存并重栅格化，大字体下明显卡顿。
- **EGUI-4.2** 自建渲染缓存（例如自己保存的 `Arc<Galley>` 或调色板）必须把主题颜色纳入失效键；发现 render style 变化时清空缓存并重排。
- **EGUI-4.3** egui 在字体 atlas 填充率过高或 `TextOptions` 改变时会清空自己的字体 atlas/galley 缓存；自建缓存中的 `Galley` 可能仍指向旧 atlas UV，导致文字空白/错乱。可每帧检查 `ctx.fonts(|f| f.num_galleys_in_cache()) == 0`，为 0 时丢弃自建渲染缓存。
- **EGUI-4.4** `Painter::galley(pos, galley, fallback)` 只替换 `Color32::PLACEHOLDER`；galley 已烘焙具体颜色时，要换色请用 `painter.galley_with_override_text_color(...)` 或重建 galley。
- **EGUI-4.5** 字体回退顺序见 U4.4；`FontTweak.coords` 设置可变字体轴；`FontId` 本身没有字重轴。

### EGUI-5 IME 与焦点

- IME 允许状态覆盖所有文本输入控件，而不是只跟随某个主输入区；主输入区失焦但另一个输入框聚焦时必须保持 `set_ime_allowed(true)`。
- 输入控件聚焦时同步设置 IME 光标矩形；平台输出必须每帧交给 `egui-winit::State::handle_platform_output`。
- 方向键/Tab 等由组件消费时使用 focus lock；避免 egui 默认焦点导航抢走按键。

### EGUI-6 诊断与测试

- 渲染后端选择单测：`auto/wgpu/glow/未知/大小写/空白`。
- 字体测试：emoji 排在 CJK 之前；可变字体 Regular/Semibold 轴值正确；系统字体缺失时不 panic。
- headless egui 测试：主题切换后颜色改变、主题切换保持同一 `TextOptions`、主题缓存可恢复、输入框聚焦时 IME 允许状态正确、图标/矢量绘制不 panic。
- 冒烟测试（把 `your-app` 换成实际二进制）：
  ```sh
  timeout 8s env APP_RENDERER=glow ./target/debug/your-app
  timeout 8s env APP_RENDERER=glow WINIT_UNIX_BACKEND=x11 ./target/debug/your-app
  timeout 8s ./target/debug/your-app
  ```
  预期：退出码 `124`（超时前未崩溃）且 stderr 出现实际后端名（`glow` / `wgpu`）。

### EGUI-7 新项目接入清单

1. 依赖：按 EGUI-1 锁定版本；workspace 根声明 `egui_glow`、`glutin`、`glutin-winit`。
2. 模块：`design`（token/主题）、`widgets`（组件）、`icons`（矢量图标）、`renderer`（双后端）、`fonts`（字体注册）、`window`（先 window+egui_state 再 renderer）、`shell`（绘制/Resize/日志/失败提示）。
3. 渲染循环：每帧检查 `num_galleys_in_cache`；`TextOptions` 跨主题稳定；Resize 分派到当前后端；错误日志带可执行建议。
4. 验收：`cargo fmt --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、三条冒烟命令、亮暗截图 + 非拉丁输入法回归。
