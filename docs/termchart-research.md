# 终端图表调研

日期：2026-11-21。服务于 `docs/termchart-design.md`。源码证据来自当天的浅克隆（G2 v5.4.8 `dd0d4be`，其余见各节），路径相对各自仓库根目录。标注"未验证"的条目没有读到源码。

## 1. 结论

- **没有能直接采用的实现。** 唯一接近的 malevich 明确不做饼图、环图、极坐标、雷达、双 Y 轴，mark 集合封闭在 8 种直角坐标 mark；其余要么依赖 Ratatui（项目禁止），要么不是 Rust，要么在终端里只能贴位图。
- **所有终端图表库都不是完整的图形语法**：多数是"一种图一个组件"，组合能力弱。malevich 是"小型 mark 语法"，但只有直角坐标系。
- **决定**：按 AntV G2 v5 的架构自己实现（`termchart`），渲染层和算法大量借鉴 malevich、tui-chart、UnicodePlots。G2 是 MIT，malevich 是 MIT OR Apache-2.0，移植代码需保留出处。

## 2. 现有实现对比

| 项目 | 语言 / 最近提交 / 热度 | 类型广度 | 刻度 | 标签冲突 | 同格多色 | 交互 | 能否采用 |
|---|---|---|---|---|---|---|---|
| **malevich** | Rust / 2026-11 / 189★、crates.io 8k、v1.25、约 3.6 万行 | 8 种 mark（area/bars/categories/cells/line/points/range/rule/text），统计层丰富 | Extended Wilkinson（Talbot 2010），精确小数（`src/scale/ticks.rs`） | 日期轴取不冲突的最密标注（`src/plot/layout.rs:605`） | 子像素 OR，前景后写覆盖（`src/render/surface.rs:137`）；halfblock 上下两色（`render/canvas.rs:144`） | 核心层 `Mapping::data_at`、`Viewport`、`stat::nearest`；控制器 `PlotState` 只在 `ratatui` feature（`src/adapter.rs`）；流式 `stream::Ring` | 不行：README 明确不做饼/环/极坐标/雷达/3D/双 Y 轴/刻度格式回调 |
| tui-chart | Rust / 2026-11 / 4★、crates.io 4.5k、约 2.1 万行 | 很广：折线、柱、K 线、直方图、热力图、仪表、雷达、树图、饼图、日历热力图、堆叠面积 | nice 1/2/2.5/5（`src/util.rs`） | `next_free` 游标跳过（`src/layout.rs:106`） | 点带优先级，最高者定色（`src/braille.rs:63`）；`OverlapPolicy`（`src/canvas.rs:29`） | 渲染时 `HitMap::capture`；悬停提示、点击、图例隐藏、X 轴缩放平移（`src/interact.rs`） | 不行：依赖 ratatui |
| ratatui Chart/Canvas | Rust / 2026-11 / 23k★ | Chart（散点/折线/柱）、BarChart、Sparkline、Canvas | 不生成，用户给标签（`ratatui-widgets/src/chart.rs:884`） | 按标签数均分 | braille 位 OR，颜色后写覆盖（`canvas.rs:209`）；Marker：Dot/Block/Bar/Braille/HalfBlock/Quadrant/Sextant/Octant | 无 | 禁用；字符算法可参考 |
| ntcharts | Go / 2026-11 / 816★ | 柱、折线（流式/时间序列/波形）、热力图、迷你图、K 线；kitty 图片 | 等距格位取值（`linechart/axis.go:214`），对数轴 `ticks.go` | 重叠跳过（`linechart/linechart.go:~517`） | braille OR，样式后写覆盖（`canvas/graph/graph.go:189`） | bubbletea 滚轮缩放、拖动平移、方向键（`linechart/updatehandler.go`） | 语言不符；`spec` 包按图表类型而非图形语法 |
| UnicodePlots.jl | Julia / 2026-10 / 1.6k★ | bar/box/contour/density/heatmap/histogram/line/polar/scatter/spy/stairs/surface/image | 只标 min/max，范围外扩取整（`common.jl:412`） | 标签放固定装饰位 | 可选混色：24-bit 下取两色均方根（`common.jl:514`） | 无 | 语言不符；画布种类最全（ascii/block/braille/density/dot/heatmap/lookup/octant） |
| plotext | Python / 2026-11 / 2.2k★ | 最广：柱、K 线、热力图、日期轴、子图、流式 | `linspace`，不取 nice | 贪心插入，占格即丢（`_methods/ruler.py`） | 推测后写覆盖（未验证） | 无 | 语言不符 |
| charton | Rust / 453★ | Altair 风格图形语法 | nice 1/2/5/10（`src/scale/linear.rs:41`） | — | — | 终端只能贴 PNG（Nushell 插件） | 不是字符格渲染 |
| kuva / dataviz / plotters / cgrustplot | Rust | 很广 | — | — | — | — | 像素/SVG 为主 |
| textplots / rasciigraph / textcanvas | Rust | 少 | — | — | — | — | 太弱 |
| termdash / termui / asciigraph（Go）、blessed-contrib / asciichart（JS）、YouPlot（Ruby） | — | 仪表盘组件 | — | — | — | termdash 有缩放 | 语言不符，固定组件 |

其他图形语法的终端实现：ggterm（TS，JSON spec，ASCII/braille 与 Vega-Lite 双后端，已停止活跃开发）、plotcli（R，ggplot2 → braille）、AsciiPlot（Lean 4）。Vega-Lite 没有直接的终端渲染器。

## 3. 值得借鉴的点

| 方面 | 参考 |
|---|---|
| spec 模型、运行时流程、mark/变换/比例尺/坐标系/组合、标签位置、交互状态模型、主题 | **G2**（见第 4 节） |
| 刻度（Extended Wilkinson）、时间刻度、统计（bin/kde/box/ewma/lttb/m4/contour/ecdf…）、子像素画布、`Raster` 格网、字符集与颜色降级阶梯、流式环形缓冲 | **malevich**（`src/scale`、`src/stat`、`src/render`、`src/stream`） |
| 交互三层分工：核心计算（Mapping/Viewport）↔ 手势控制器 ↔ 宿主事件循环，库不读输入 | **malevich**（`docs/interaction.md`） |
| 同格颜色按优先级、渲染时生成命中表 | **tui-chart** |
| 画布种类、24-bit 混色 | **UnicodePlots** |
| 子图、日期轴、功能清单 | **plotext** |

## 4. G2 v5 架构要点

### 4.1 流程（`src/runtime/plot.ts`）

1. `plot()` 对视图树做 BFS：非标准节点由 composition 展开成标准视图（`spaceFlex` 按比例切分尺寸，`facetRect` 生成分面，`repeatMatrix` 重复矩阵）。分面视图之间用 `syncFacetsScales` 同步比例尺。
2. `initializeView` → `transformMarks`：composite mark 展开成多个 mark，`component.*` 类静态 mark 变成组件。
3. `bubbleOptions`：mark 上的 coordinate/interaction/style 合并到视图。
4. `initializeMarks`：每个 mark 跑 `applyMarkTransform`（`src/runtime/mark.ts`），流水线固定为 `applyDefaults, applyDataTransform, flatEncode, inferChannelsType, maybeVisualChannel, extractColumns, …, preInference, 用户 transform, postInference, extractTooltip`，每个变换签名 `(I, mark) => [I, mark]`。
5. 通道按 `scaleKey` 分组，合并比例尺选项后 `inferScale`（`src/runtime/scale.ts`）：显式 type 优先；有序值 → band/ordinal；时间 → time；否则数值型。数值比例尺默认 `nice=false, tickCount=5`（`inferOptionsQ`，`scale.ts:496`）。调色板：定义域 ≤10 用 category10，否则 category20；sequential 默认 `ylGnBu`（`scale.ts:433`）。
6. `initializeState`：`inferComponent`（坐标轴、图例由通道推断，图例类型见 `component/constant.ts:27` `LEGEND_INFER_STRATEGIES`）→ `computeLayout`（`src/runtime/layout.ts`：先测组件尺寸算四周留白，内容至少占 `MIN_CONTENT_RATIO = 1/4`）→ `createCoordinate` → `placeComponents` → 应用比例尺 → 调 mark 函数得到 `[I, P, S]` → 生成每个图元的"视觉数据"（points、index、markKey、viewKey、各通道值、tooltip title/items，`plot.ts:811-858`）。
7. 绘制：每个视觉数据按 `shape` 通道（有序比例尺，值域是 mark 的 shape 名）> `style.shape` > `defaultShape` 选 shape（`plot.ts:1597-1667`），shape 签名 `(options, context) => (points, value, defaults, point2d) => DisplayObject`。
8. 标签：元素绘制后收集（`plotLabel`/`getLabels`，`plot.ts:1176-1278`），按位置函数（`shape/label/position/*`：top/bottom/left/right/inside/outside/spider/surround/area/四角）放置，再跑标签变换。
9. 交互挂载（第 4.5 节）。

### 4.2 Mark

- `Mark = (index, scale, value, coordinate) => [index, points, series?]`，`value` 已经过比例尺映射到 [0,1]；点经 `coordinate.map` 进入绘图区坐标。例：`src/mark/interval.ts` 用 band 宽度算矩形四点。
- `Mark.props` 声明 `channels`（名字、比例尺类型、required、independent）、`defaultShape`、`shape` 映射、`preInference`/`postInference`、`composite`。
- Mark 全集：area beeswarm box boxplot cell chord connector density forceGraph gauge heatmap image interval line lineX lineY link liquid pack partition path point polygon range rangeX rangeY rect sankey shape text tree treemap vector wordCloud。

### 4.3 变换、比例尺、坐标系、组合

- 标记变换：bin binX diffY dodgeX filter flexX group groupColor groupN groupX groupY jitter jitterX jitterY normalizeY pack sample select selectX selectY sort sortColor sortX sortY stackEnter stackY symmetryY（另有一组 `maybe*` 推断变换）。
- 数据变换：arc cluster custom ema fetch filter fold inline join kde log map pick rename sankey slice sort sortBy tree venn wordCloud。
- 比例尺：band identity linear log ordinal point pow quantile quantize sequential sqrt threshold time。刻度来自 `scale.getTicks()` 或 `tickMethod(min, max, tickCount)`（`component/axis.ts:115-125`）。
- 坐标系：cartesian fisheye helix parallel polar radar radial theta transpose。每个坐标系是一串变换，例如 `transpose = [transpose, translate(.5,.5), reflect.x, translate(-.5,-.5)]`，`polar = [translate(0,.5), reflect.y, translate(0,-.5), polar(...)]`（`src/coordinate/*.ts`）。
- 组合：view spaceLayer spaceFlex facetRect facetCircle repeatMatrix mark geoView geoPath timingKeyframe。

### 4.4 组件与布局

- `computeComponentSize`（`src/runtime/component.ts:581`）只测留白区组件：
  - 纵轴宽 = 最宽标签 + tickLength + labelSpacing。
  - 横轴：`overflowX` 检查总宽、越界和相邻重叠，溢出则改为旋转 90°。
  - 加上标题尺寸。
- 坐标轴标签重叠策略：rotate（尝试 0/15/30/45/60/90°）、ellipsis、hide、wrap（`axis.ts:241-268`）。
- 图例：分类图例按项测宽后流式排成行/列；连续图例是色带加标签。
- 标题、slider、scrollbar 各自测量；`groupComponents` 把同侧组件打包。

### 4.5 交互

- 交互 = `(options) => (target, viewInstances, emitter) => destroy`，target 是 `{view, container, options, setState, update}`。
- 元素靠类名和节点上的 `__data__` 定位；原生指针事件冒泡后，以 `element:*`、`${markType}:*`、`plot:*` 等名字重新发到 emitter（`interaction/event.ts`）。
- 状态样式（`interaction/utils.ts` `useState`）：selected/unselected 优先级 3，active/inactive 优先级 2；同组互斥；最终样式 = 原样式 + 各组胜出状态的样式，直接改节点，不重绘。
- 过滤靠重新规划：`legendFilter` 用 `setState(reducer)` 插入一个 filter 变换（放在 group/bin 之后），并固定比例尺定义域保证颜色稳定，再只对该视图重跑 `initializeView` + `plotView`。
- tooltip 用 `coordinate.invert` 加 x 方向二分查找最近点（`tooltip.ts:742`）。
- 交互全集：adaptiveFilter brushAxisHighlight brush{,X,Y}{Filter,Highlight} chartIndex drillDown elementHighlight{,ByColor,ByX} elementHoverScale elementPointMove elementSelect{,ByColor,ByX} event fisheye legendFilter legendHighlight poptip scrollbarFilter sliderFilter sliderWheel tooltip treemapDrillDown。

### 4.6 主题

`theme/create.ts` 由 token 生成嵌套表：padding/margin、color、category10/20、`theme[mark][shape]` 默认样式、各组件样式、每种交互的默认参数。light/dark/classic/classicDark/academy 只是 token 不同。

### 4.7 与渲染器的耦合

- **与渲染器无关**（可直接移植）：`data/ transform/ encode/ scale/ coordinate/ composition/ palette/ theme/ mark/`（gauge 除外），以及 `plot.ts` 里的比例尺推断、布局计算、视觉数据生成。
- **与 `@antv/g` 强耦合**（终端要重写）：`shape/`、`runtime/component.ts` 的文字测量、`component/`（底层是 `@antv/component`）、`label-transform/`、`interaction/`、`animation/`、数据联接 `Selection`（enter/update/exit/morph）。
