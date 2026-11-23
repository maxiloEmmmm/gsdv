# eguichart 设计

状态：实施中（2026-11-22）。crate 位置 `crates/eguichart/`。

## 1. 目标

在 egui 里按 AntV G2 v5 的语义画图表，效果对齐 G2 网页版（像素级布局、抗锯齿、真实 alpha、渐变、
图案、旋转文字、虚线、箭头、圆角、全部 mark 形状、全部动画类型按显示器刷新率播放），性能好于网页版。
spec 与 termchart 完全相同（G2 兼容 JSON + `opt!` Rust 构造），Markdown 里的 ```` ```chart ```` 代码块
在 TUI 和 egui 预览里写法一致。

termchart 是 G2 语义的唯一实现处。egui 端不是"另一个 G2"，而是 termchart 核心的第二个后端：

```text
                     ┌──────────── termchart（共享核心，与尺寸 / 后端无关）────────────┐
spec / data ──prepare──▶ Prepared（数据变换、mark 变换、通道、比例尺推断、复合 mark 展开）
                     │   Mark::geometry（归一化几何）、Coordinate、Scale、build_elements（通道 →
                     │   颜色 / 透明度 / 形状 / 大小 / tooltip / key）、legend_entries、tick_labels、
                     │   ChartState / Action、keyframe 时间线、缓动                           │
                     └──────────────────────────────────────────────────────────────────┘
                              │ 终端后端                         │ 像素后端
                      layout.rs（整数格）                 eguichart::layout（px，移植 G2 computeLayout）
                      render.rs（字符格画布）              eguichart::paint（egui Shape / Mesh）
```

## 2. 共享什么、各自做什么

| 层 | 归属 | 说明 |
|---|---|---|
| spec 解析、表达式、数据变换、mark 变换、比例尺推断、复合 mark 展开 | termchart `prepare` | 原样复用，`Prepared` 是 `Send + Sync`，可在后台线程算 |
| 比例尺实例化 | termchart `ScaleDesc::instantiate_policy` | 新增 `TickPolicy::G2`：不默认 nice、`tickCount` 默认 5、d3 ticks / nice、G2 的标签格式（`prettyNumber` → `String`）；终端走原来的 `Terminal` 策略，输出不变 |
| 坐标系 | termchart `Coordinate` | 单位无关：像素后端用 `aspect = 1`、`Coordinate::fit_full_circle()`（G2 的极坐标总是内切整圆；终端把不满一圈的弧放大填满绘图区） |
| mark 几何 | termchart `Mark::geometry` | 归一化空间。`GeomCtx::pixel` 告诉几何"单位是 px、不做整格对齐"：interval 的 `size`、text 的 `style.x/y` px、M4 列数按像素列算；终端分支不变 |
| 视觉通道 → 图元 | termchart `layout::build_elements_with` | 颜色、透明度、形状、大小、tooltip、匹配 key、渐变点色、trail 线宽；像素后端不调用终端专用的 `Mark::fit` |
| 图例项、刻度文字、坐标轴标题、视口 | termchart `layout::{legend_entries, tick_labels, axis_title, viewport, adaptive_y_domain}` | 由 `pub(crate)` 改为 `pub` |
| 交互状态与动作 | termchart `ChartState` / `Action` / `apply` | 同一份状态结构；像素后端的 `pointer` / `brush` 存像素坐标（u16 够用） |
| 动画时钟、缓动、关键帧 | termchart `animate::ease`、`keyframe` | eguichart 按 G2 语义插值（真实 alpha、按路径长度的 pathIn、按角度的 waveIn、scale 变换） |
| 布局（组件测量、留白、绘图区） | eguichart | 移植 G2 `runtime/layout.ts` 的 `computeLayout` / `computePadding` / `placeComponents` 与 `runtime/component.ts` 的组件尺寸；文字宽度由 egui 字体实测 |
| 组件绘制（坐标轴、网格、图例、标题、slider、scrollbar、tooltip、十字线） | eguichart | 按 G2 主题 token（`theme/create.ts` + `light.ts`）与 `@antv/component` 的默认外观 |
| 图元绘制 | eguichart `shape` | 每种 mark × shape 一个画法，输出 egui `Shape`；填充 / 描边 / 渐变 / 图案 / 虚线 / 箭头 / 圆角 |
| 数据标签 | eguichart | G2 `shape/label/position/*` 与 `label-transform/*` 的像素版 |

为什么不把终端的 `layout.rs` 参数化成"按单位布局"：它的每一步都带着字符格的决定（一格一类、带比例尺整格对齐、
标签不旋转只隐藏、整行避让、图例按格流式排列），这些在 G2 里都不存在；把它们做成开关会让同一个函数同时承载两套
互相矛盾的规则，而 G2 自己的布局代码本来就是像素的，直接移植它才是"G2 语义只有一份"——G2 的那一份。
共享的是两边都必须一致的东西：数据、比例尺、几何、视觉映射、状态。

## 3. termchart 的改动（最小、隔离）

1. `scale.rs`：`TickPolicy { Terminal, G2 }`、`ScaleDesc::instantiate_policy`；`instantiate` 等于 `Terminal`。
2. `ticks.rs`：`d3_ticks`、`d3_nice`、`d3_tick_increment`（移植 d3-array，BSD-3）。
3. `mark/mod.rs`：`GeomCtx::pixel`（终端恒为 `false`）。`basic.rs` 的 interval / text / line 在 `pixel` 时用 px 单位。
4. `layout.rs`：几个已有函数改为 `pub`，`build_elements` 加 `fit` 参数的包装。
5. `coord.rs`：`Coordinate::fit_full_circle`。

6. 只给像素后端的 G2 默认：复合 mark 展开时可以带 `_pixelStyle`（mark 级，垫在用户 `style` 下面）和标签的
   `_pixel`（垫在标签选项下面），终端忽略它们。sankey 用它给节点描边 `#000`、边 `fillOpacity 0.5`、
   节点标签 `textAlign start/end` + `fontSize 10`。

验收：`gallery` 在 `/tmp/g2-harness/resolved` 上 100×30 的输出与改动前逐字节相同；`cargo test -p termchart`、
`perf_gates` 全部通过。

## 4. eguichart 结构

```text
crates/eguichart/
  src/
    lib.rs        入口与 re-export（Chart、ChartState、Action、opt!）
    chart.rs      Chart：持有 termchart::Chart（spec、数据、窗口、颜色记忆、关键帧、prepare 缓存），
                  外加像素布局缓存、网格缓存、动画；`show(ui, size, &state) -> ChartResponse`
    measure.rs    TextMeasure：egui 字体实测宽高（布局用）；离屏 / 测试用同一套字体
    theme.rs      G2 主题 token（light / dark / classic / classicDark / academy）
    layout.rs     像素布局：组件推断、尺寸、computeLayout、placeComponents、实例化比例尺、图元
    axis.rs       坐标轴：刻度、标签（autoRotate / autoHide / autoEllipsis / autoWrap）、网格、标题；
                  直角、圆弧（axisArc）、径向（axisLinear）、雷达（axisRadar）
    legend.rs     分类图例（流式 / 网格、分页）、连续图例（色带、分段色块、大小）
    shape.rs      图元画法（mark × shape）
    path.rs       曲线插值（d3-shape：linear / smooth(monotone) / curveCatmullRom / step / vh / hv / hvh）、
                  虚线、箭头、圆角扇形、SVG path 解析的像素版
    paint.rs      Brush：纯色、线性 / 径向渐变（按顶点色细分）、图案（点 / 线 / 方格，按裁剪生成几何）
    label.rs      数据标签位置与标签变换
    interact.rs   egui 输入 → Action（像素命中、tooltip、高亮、选中、图例过滤、框选、slider、缩放平移）
    tooltip.rs    tooltip 浮层与十字线
    animate.rs    G2 动画：enter（growInX/Y、scaleInX/Y、zoomIn、fadeIn、pathIn、waveIn、morphing）、
                  update（morph）、exit（scaleOut*、zoomOut、fadeOut、pathOut）
    cache.rs      网格缓存（plan、样式状态、原点不变时复用已细分的 Mesh）
    offscreen.rs  （feature `offscreen`）离屏渲染：egui 细分 → 软件光栅（三角形 + 字体纹理采样）→ PNG
  examples/
    gallery.rs    批量渲染 G2 官网示例（PNG + 报告）
    compare.rs    G2 集成测试快照对照：resvg 渲染 SVG，左右拼图，差异统计
    bench.rs      基准
  tests/perf_gates.rs
  tools/g2-tests/ 从 G2 `__tests__/plots/**` 提取 spec 的脚本
```

## 5. 像素布局（移植 G2）

按 G2 `initializeState` 的顺序：

1. 组件推断（`inferComponent`）：title、slider / scrollbar、图例（`legendCategory` / `legendContinuous*`，按字段合并）、
   坐标轴（`axisX` / `axisY` / `axisArc` / `axisLinear` / `axisRadar`），默认 position / order / size / crossPadding
   取自各组件 `props`。
2. `computeLayout`：margin（主题 16）、padding `auto` 时按组件实测尺寸（`computeComponentSize`：坐标轴 =
   标签最大宽/高 + tickLength + labelSpacing (+ titleSpacing + 标题)；横轴标签放不下时 `labelAutoRotate` 旋转 90°），
   内容区至少 1/4（`maybeClamp`），横轴首尾标签超出时扩边。极坐标按圆弧标签算 inset。
3. `placeComponents`：按 position 分区、按 order 由内向外排；图例成组（`groupComponents`）居中。
4. 坐标系 = 绘图区（`innerWidth × innerHeight`，减 inset），比例尺按 G2 策略实例化，图元 = `build_elements_with`。
5. 标签放置与标签变换。

文字宽度用 egui 实际字体测量（G2 用 canvas 的 `measureText`），字号、行高按 G2 主题（12px，标题 16px 粗体）。

## 6. 绘制

- 全部输出 egui `Shape`：填充多边形用自己三角化后的 `Mesh`（凹多边形、带洞区域用耳切法），描边用 epaint 的
  抗锯齿线（feathering）。半透明是真实 alpha（`Color32::from_rgba_unmultiplied`）。
- 渐变：G2 `l(angle) 0:#a 1:#b`、`r(x, y, r) …`；线性渐变按色标把多边形切成条带、每个顶点按投影插值颜色；
  径向渐变按同心环细分。线的渐变（`style.gradient`）按点着色。
- 图案（`pattern`）：`dot` / `line` / `square`，裁剪到图元多边形内的几何。
- 文字：`TextShape` 支持旋转（`angle`）；对齐（textAlign / textBaseline）按 G2 语义换算锚点。
- 自定义图形（`gtree.rs`）：termchart `shape` 的 G 图形树（spec 里的树或注册闭包的返回值）按真实像素画：
  `g`、`rect`、`circle`、`ellipse`、`line`、`polyline`、`polygon`、`path`、`text`、`image`，`transform`、透明度、
  渐变、虚线。接入点：shape mark 的 `style.render`、`<mark>.<shape>` 图元形状闭包、仪表盘 `pointerShape` /
  `pinShape`（没给时画 G2 默认的线指针与白心轴心）、liquid `style.shape`（内置 circle / rect / pin / diamond /
  triangle 或闭包 `shape(x, y, r)`）、slider `handleIconShape`、框选 `maskHandleWRender` / `maskHandleERender`、
  图例 `symbol.<名字>` 与 `itemMarker`（名字、图形树、图片地址，或按项求值的回调 / 表达式）。
- 水波图（`liquid.rs`）：G2 `shape/liquid`：背景、裁到 `半径 + border / 2` 形状里的水波（Greiner–Hormann
  求交，凹形状也正确；静止帧几层水波重合，合成成一层）、背景色间隔圈、外框、中心文字。
- 图片（`image.rs`）：image mark、图形树的 `image` 节点、图例图片标记。数据来自 termchart 的 `ImageStore`
  （宿主 `Chart::provide_image`）或 `data:` URI；PNG / JPEG / GIF / WebP 解码、SVG 光栅化（feature `svg`，
  resvg）都在后台线程，纹理按内容缓存在 egui 上下文里，完成后请求重绘；解码中的那一帧不进网格缓存。
  `Chart::image_sources()` 列出还缺的地址（含图形树、图例里用到的）。离屏渲染同步解码。
- 粗线的尖角（转角 > ~150°）按 SVG `miterlimit` 的效果断开，闭合线去掉与起点重合的终点（否则斜接出刺）。
- 主题：`dark` / `classicDark`，或任何背景是深色（相对亮度 < 0.2，例如 gsdv 暗色模式注入的宿主背景）的主题
  用深色 token（文字 / 刻度 0.65、网格 0.15）；宿主背景时视图不铺 #141414。gsdv 浅色主题刻度文字 0.5
  （WCAG ≥ 3）。
- 每层一份 `Mesh`（不含文字），按 plan + 样式状态（高亮 / 选中 / 过滤）+ 原点缓存；只有 tooltip 变化时
  不重新细分。文字每帧由 galley 缓存生成。

## 7. 性能

> 下面是当前的 CPU 细分实现。GPU 优先的重新设计（wgpu、后台场景构建、实例化 SDF、密度渲染）见
> [`eguichart-gpu-design.md`](eguichart-gpu-design.md)。

- 大数据：折线按像素列 M4（每列首 / 末 / 最小 / 最大），1M 点只细分约 4×宽度个点。
- 缓存：prepare（spec / 数据版本）→ layout（尺寸、`layout_key`）→ mesh（plan、样式状态、原点）。
  悬停只重画 tooltip 浮层。
- 流式追加：termchart 的窗口与颜色记忆照常工作；像素后端只重新布局，不重新解析 spec。
- 性能关卡 `tests/perf_gates.rs`：100 万点折线 layout + 细分、Top 20 替换 + 细分、流式追加、悬停。

## 8. 交互与事件架构

`Chart::show(ui, size, &state)` 返回 `ChartResponse { response, actions, next_frame }`：

- 库不修改状态。宿主把 `actions` 作为 `AppEvent` 投递（或在拥有状态的当前 UI pass 内 `state.apply`），符合
  "所有 UI 可见状态变化走唯一 AppEvent 队列"。
- `next_frame` 是动画的下一帧时间，宿主交给 `request_repaint_after` / uiloop `wake_at`；它只是唤醒信号，
  动画进度由时间算出，不是业务状态。
- 键盘导航需要焦点时用 `uiloop::egui::keep_focus`，不每帧 `request_focus`。

## 9. 验收

- 画廊 1：`/tmp/g2-harness/resolved` 的 399 个官网示例（640×480 PNG）。
- 画廊 2：G2 集成测试快照（`__tests__/integration/snapshots/static/*.svg`）对照：resvg 渲染 SVG，左右拼图，
  按类别统计差异。
- 两份画廊都逐张人工过目，修正后再固定。
