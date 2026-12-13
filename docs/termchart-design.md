# termchart 设计

状态：已实现（2026-11-21 定稿，之后随实现更新；下文的 M0～M5 阶段都已完成）。调研依据见 `docs/termchart-research.md`，与 G2 的差异见 `crates/termchart/docs/g2-differences.md`。
crate 名称：`termchart`（crates.io 可用），位置 `crates/termchart/`。

## 1. 目标与边界

**目标**：一个丰富的终端图表库，按 AntV G2 v5 的图形语法架构实现。除动画、3D 这类不适合终端的能力外，G2 的 mark、变换、比例尺、坐标系、组合、组件、标签和交互都要覆盖。三类使用者：

1. gsdv 的 TUI：性能监控、进度、数值指标、git/token 统计等。
2. 通用库：给任何 Rust 终端程序用，API 稳定、文档完整。
3. agent 生成图表：agent 输出一份 JSON spec，终端直接渲染。

**对齐原则**：在**建模与 API** 上对齐 G2（spec 结构、mark / 变换 / 比例尺 / 坐标系 / 组合 / 组件 / 交互的概念与字段名、推断规则），**具体算法与视觉细节按终端选择**，不为了和网页版逐像素一致而硬实现不适合终端的东西。例：刻度用 Extended Wilkinson 并按可用格数决定刻度数（G2 用 d3 ticks、固定 5 个）；坐标轴标签不旋转而是隐藏或截断；排行榜可以用 `terminal.bandStep` 一行一项。与 G2 的差异记录在 `crates/termchart/docs/g2-differences.md`。

**硬性约束**
- 核心不依赖 termframe、crossterm 或任何终端 IO：核心只把 spec 变成"字符格画布 + 命中表"。接 termframe 是一个 feature 里的适配器。这和 G2 把流程与 `@antv/g` 渲染分开是同一个思路，以后接 egui 或像素后端也只换适配器。
- 不引入 Ratatui（项目约束）。
- 库不读输入、不做阻塞 IO、不接管循环。线程只有两处，都是可选的后台计算、结果由宿主取回：`data:` URI 图片在一个按需起、队列空了就退出的解码线程（`termchart-image-decode`，`image.rs`）里解码；`Chart::set_keyframe_prefetch(true)`（默认关）时，`timingKeyframe` 的后续关键帧在一个后台线程（`termchart-keyframes`）里 prepare，宿主下一帧换入。交互状态归宿主所有，库只提供"输入 → 动作"的纯函数和"动作 → 新状态"的规约（第 9 节），符合 gsdv 的 `AppEvent` 规则和 uiloop 的处理函数规则。
- 慢工作可以放到后台：与尺寸无关的重计算（数据变换、统计、层级/关系布局）在 `prepare` 阶段完成，结果是 `Send` 的，宿主可以在后台线程算好再作为事件投递回来（第 5 节）。
- 许可证 MIT OR Apache-2.0。移植的代码在模块文档里注明出处与许可证（例如 `keyframe.rs`：AntV G2，MIT；`ticks.rs`：malevich（MIT OR Apache-2.0）、d3-array（ISC）与 @antv/scale（MIT）），没有单独的 `NOTICE` 文件。
- 依赖尽量少：核心依赖 `unicode-width`、仓库内的 `vizcomp`（坐标轴、图例、tooltip、框选等组件的后端无关部分）、`vizshape`（几何、文字度量、缓动）、`graphlayout`（forceGraph 的 d3-force 移植），unix 上另有 `libc`（`source.rs` 非阻塞打开数据源）；默认 feature `json` 带 `serde` / `serde_json`（spec 的 JSON 解析）；feature `termframe` 带适配器（`termframe`、`crossterm`）。PNG / inflate / base64 自己实现，不引入 `image`。时间处理自己实现（UTC 加固定偏移，日历刻度参考 malevich `stat/calendar.rs`），不引入 chrono。

**不做**
- 只排除终端在物理上做不到的事：HTML / CSS 排版（G2 的 `render`/`innerHTML`，转换成可见文字）、字号与文字旋转、alpha 与模糊。动画、3D（`cartesian3D`、z 通道、3D 形状）、渐变与图案填充、图片都按终端的方式实现（见 `crates/termchart/docs/g2-differences.md`）。
- 远程数据加载（G2 的 `fetch` 数据变换）：数据由宿主加载后交给图表，符合"不做阻塞 IO"。

## 1.1 性能原则

1. **分阶段缓存**：`prepare`（与尺寸无关）→ `layout`（与尺寸和交互状态有关）→ `render`（光栅化）。每一阶段按输入版本缓存；只有悬停之类的交互状态变化时，只重跑 `render` 里受影响的部分。
2. **大数据靠降采样，不靠蛮力**：折线用 M4（每个像素列保留首/末/最小/最大）或 LTTB；散点数量远超像素数时自动转为密度画布。目标：一百万个点的折线，`layout + render` 不超过 15ms（release）。
3. **稳态少分配**：子像素画布与字符格缓冲（`Raster`）跨帧复用，画布按画过的范围（脏矩形）清零与合成；表达式按源码、正则按模式、颜色解析与可读性调整按输入缓存（线程局部）。只有交互状态变化的重绘仍有少量按帧的小分配（查找表、字形列表），没有做到零分配，也没有计数分配器测试；性能由 `tests/perf_gates.rs` 的耗时上限守住。
4. **流式追加是增量的**：时间序列只追加时，比例尺定义域、M4 列桶都增量更新。目标：60fps、每帧追加一点，每帧开销 ≤ 0.5ms。
5. **适配器不制造差异**：termframe 适配器按行哈希复用 `Arc<str>`，内容没变的行不会在差量渲染里产生任何输出。
6. **性能即验收**：仿照 `crates/termframe/tests/perf_gates.rs` 建 `crates/termchart/tests/perf_gates.rs`，上面几个目标写成带上限的测试。

具体数字是初始目标，以第一版基准测试校准。

## 2. 总体架构

```text
Spec（serde / builder）
  │ normalize：补默认值、解析表达式、校验（带 JSON 路径的错误）
  ▼
视图树 ──组合展开（view / layer / flex / facet / repeat）──▶ 标准视图列表
  │
  ▼  prepare（与尺寸无关，可在后台线程）
数据变换 → mark 变换流水线 → 通道提取 → 按 scaleKey 分组推断比例尺（定义域、类型）
  │   输出 Prepared：列式数据、每个 mark 的下标/通道/比例尺描述，Send + Sync
  ▼  layout（与尺寸、交互状态有关，轻量）
组件推断 → 组件测量（整数格）→ 留白与绘图区 → 刻度 → 坐标系 → mark 几何（[I, P, S]）
  → 视觉数据（每个图元一条）→ 标签放置与标签变换
  │   输出 Plan：可 invert(格) → 数据、pick(格) → 图元
  ▼  render
图元按 shape 光栅化到子像素画布 → 按格合成字形与颜色 → 文字层 → 覆盖层（提示框、十字线、框选）
  │   输出 Raster（字符格）+ HitMap（格 → 图元）
  ▼  适配器（feature）
termframe 的 Line（底图 + 带样式 overlay），或未来的 egui / 像素后端
```

与 G2 的对应：`prepare` ≈ `initializeView` 里 `transformMarks` + `initializeMarks`；`layout` ≈ `initializeState`；`render` ≈ `plotView` 的 shape 绘制加标签。差别是 G2 每次交互都可能重跑 `initializeView`，我们把它拆成可缓存的三段（第 9.4 节）。

### 2.1 扩展点：注册表

和 G2 的 `library` 一样，所有可扩展部件都按名字注册在 `Registry` 里，spec 里的 `type` 字符串在注册表中查找：

| 命名空间 | trait | 说明 |
|---|---|---|
| `mark` | `Mark` | 声明通道、默认 shape、推断变换；`geometry(I, scales, values, coord) -> Geometry` |
| `shape` | `Shape` | 把一个图元的几何点光栅化到画布 |
| `transform` | `MarkTransform` | `(I, MarkState) -> (I, MarkState)` |
| `data` | `DataTransform` | 表 → 表 |
| `scale` | `ScaleKind` | 构造比例尺 |
| `coordinate` | `CoordinateKind` | 返回坐标变换列表 |
| `composition` | `Composition` | 节点 → 子节点 |
| `component` | `Component` | 测量与绘制坐标轴、图例等 |
| `labelPosition` / `labelTransform` | … | 标签位置与标签变换 |
| `interaction` | `Interaction` | 输入 → 动作 |
| `theme` / `palette` | … | 主题 token 与调色板 |

内置部件全部经由注册表注册，自定义部件和内置部件地位相同。

## 3. Spec 与 API

### 3.1 与 G2 spec 兼容

**字段命名和结构尽量与 G2 v5 的 spec 一致**（camelCase：`type`、`data`、`encode`、`transform`、`scale`、`coordinate`、`axis`、`legend`、`labels`、`tooltip`、`interaction`、`style`、`children`、`theme`）。理由是 agent 已经熟悉 G2 的写法，兼容的 spec 能直接生成，G2 文档里的大部分示例也能直接拿来测。与 G2 不同的地方集中记录在 `crates/termchart/docs/g2-differences.md`。终端特有的字段放在 `terminal` 命名空间下：

```json
{
  "type": "interval",
  "data": [{"genre": "Sports", "sold": 275}, {"genre": "Strategy", "sold": 115}],
  "encode": {"x": "genre", "y": "sold", "color": "genre"},
  "axis": {"y": {"labelFormatter": "~s"}},
  "labels": [{"text": "sold", "position": "top"}],
  "terminal": {"resolution": "eighths"}
}
```

```rust
let chart = Chart::interval()
    .data(rows)
    .encode("x", "genre").encode("y", "sold").encode("color", "genre")
    .label(Label::field("sold").position("top"));
```

### 3.2 表达式

JSON 放不下闭包，而 G2 的过滤、格式化、编码函数都可能需要逻辑。参考 G2 的 `@antv/expr`，提供一个小型的安全表达式语言，用在 `filter`、`map`、编码的 `transform`、`labelFormatter`、tooltip 格式化等处：

- 字面量、`d.field` 访问、四则运算、比较、逻辑、三元、`in`；
- 函数：`abs min max round floor ceil log sqrt pow`，`format(value, ",.2f")`（d3-format 子集），`time(value, "%Y-%m")`，`len upper lower`；
- 解析一次、编译成树后执行，没有循环，不会访问外部世界。

Rust builder 也可以直接传闭包（`Encode::func(|row| ...)`），这种 spec 不能序列化：序列化时报错并指出字段路径。

### 3.3 校验与错误

spec 检查（`termchart::check`，prepare 时调用）返回带 JSON 路径的错误，例如 `children[0].encode.y: 字段 "sold" 不在数据中，已有字段：genre, sales`，便于 agent 自行修正。JSON Schema 是静态文件 `crates/termchart/schema/spec.schema.json`（没有导出 feature），`cargo test -p termchart --test schema --test authoring_guide` 保证它与 `termchart::check` 的名字表、写作指南一致。

## 4. 数据模型

- **列式表** `Table`：列类型为 `F64 / I64 / Str（Arc<str>）/ Time（UTC 毫秒）/ Bool`，可空。行式 JSON 输入在 normalize 时转成列式。
- **编码**：`field`（列名）、`constant`（常量）、`column`（直接给一列）、`transform`（表达式或闭包），与 G2 的 `encode/{field,column,transform}` 对应。
- **数据变换**（G2 `src/data`）：

| 变换 | 计划 | 说明 |
|---|---|---|
| filter / map / sort / sortBy / slice / pick / rename / fold / join / inline / custom | M1 | `custom`/`map` 在 spec 里用表达式 |
| ema / kde / log | M2 | `log` 输出到调试钩子，不打印 |
| arc / cluster / tree / sankey / venn / wordCloud | M4 | 层级与关系布局 |
| fetch | 不做 | 由宿主加载数据 |

## 5. 运行时阶段与缓存

```rust
pub struct Chart { /* spec、注册表、缓存 */ }

impl Chart {
    /// 与尺寸无关的重计算；结果可在后台线程得到后交回。
    pub fn prepare(spec: &Spec, registry: &Registry) -> Result<Prepared, SpecError>;
}

impl Prepared {
    /// 与尺寸和交互状态有关；轻量，在渲染路径调用。
    pub fn layout(&self, size: CellSize, state: &ChartState, cache: &mut LayoutCache) -> &Plan;
}

impl Plan {
    pub fn render(&self, state: &ChartState, out: &mut Raster);
    pub fn pick(&self, cell: CellPos) -> Option<ElementRef>;       // 格 → 图元
    pub fn invert(&self, cell: CellPos) -> Option<DataPoint>;       // 格 → 数据坐标
    pub fn nearest(&self, cell: CellPos, by: NearestBy) -> Option<ElementRef>; // tooltip 用
}
```

- `Prepared` 是 `Send + Sync`，内部用 `Arc` 共享列数据。
- 缓存键：`Prepared` 由（spec 版本、数据版本）决定；`Plan` 由（`Prepared`、尺寸、影响布局的状态，例如过滤和视口）决定；悬停、高亮只影响 `render`。
- 流式：`Prepared::append(rows)` 对只追加的数据做增量更新（定义域、M4 列桶、滑动窗口）。数据变换中只要有一个不支持增量，就整体重新 `prepare`。

## 6. 能力覆盖与阶段

阶段定义见第 13 节。"终端做法"一列说明与 G2 不同的地方。

### 6.1 Mark

| Mark | 阶段 | 终端做法 |
|---|---|---|
| interval（柱/条/堆叠/分组/直方图/玫瑰/饼环的扇区） | M1 | 直角坐标用八分块（▁▂▃▄▅▆▇█ / ▏▎▍▌▋▊▉）做 1/8 格精度；极坐标走子像素填充 |
| line / lineX / lineY | M1 | 子像素折线；`smooth`（单调三次）、`hv/vh/hvh` 阶梯；直角阶梯可用制表符 |
| area | M1 | 子像素扫描线填充，可叠加描边 |
| point | M1 | 每点一个字形（● ○ ■ □ ◆ ▲ ▼ + × ·），或子像素点 |
| text | M1 | 文字层；不支持旋转 |
| rect / range / rangeX / rangeY | M2 | 子像素填充或整格背景色 |
| cell / heatmap | M2 | 整格背景色；也可用半块做到每格两个色值 |
| box / boxplot | M2 | 制表符与八分块拼接 |
| link / connector / vector / path / polygon / shape | M2 | 子像素线段与多边形填充；`shape` 是自定义绘制回调 |
| density | M2 | 小提琴图；密度画布 |
| gauge / liquid | M2 | 进度与数值场景；liquid 用子像素做波形 |
| image | M4 | 按半块逐像素画进同一画布（库自带 PNG 解码）；终端支持图片协议时适配器在同一位置画原图 |
| beeswarm / pack / partition / tree / treemap / sankey / chord / forceGraph / wordCloud | M4 | 需要移植布局算法（d3-hierarchy、d3-sankey、力导向、词云）；词云按格放置 |

### 6.2 标记变换

| 变换 | 阶段 |
|---|---|
| stackY normalizeY dodgeX groupX groupY group groupColor binX bin sortX sortY sort sortColor filter select selectX selectY symmetryY diffY flexX sample jitter jitterX jitterY stackEnter pack groupN，以及全部 `maybe*` 推断变换 | M1 做 stackY/normalizeY/dodgeX/groupX/binX/sortX/filter/select 与推断变换；其余 M2 |

`sample` 在终端里很重要：默认对超出像素数的序列做 M4/LTTB（参考 malevich `stat/m4.rs`、`stat/lttb.rs`）。

### 6.3 比例尺与刻度

- 比例尺：linear log pow sqrt time band point ordinal identity sequential quantize quantile threshold，全部 M1–M2。
- **刻度**：数值用 Extended Wilkinson（移植 malevich `src/scale/ticks.rs`），时间用日历感知的刻度（秒/分/时/日/周/月/年，参考 malevich `stat/calendar.rs`），对数刻度单独处理。**刻度数量按格数和标签宽度决定**，而不是固定的 5 个。
- 格式化：d3-format 子集（`,.2f`、`.1%`、`~s` 的 SI 前缀）与 strftime 子集。
- 调色板：category10/20；sequential/diverging 方案移植 d3-scale-chromatic 的常用子集（ylGnBu、viridis、blues、rdBu 等）。

### 6.4 坐标系

| 坐标系 | 阶段 | 说明 |
|---|---|---|
| cartesian / transpose | M1 | |
| polar / theta / radial / radar | M2 | 饼、环、玫瑰、雷达、径向条形 |
| parallel / helix / fisheye | M4 | fisheye 配合交互 |

和 G2 一样，坐标系是一串变换（translate、reflect、transpose、polar…），在 [0,1] 归一化空间组合。**终端特有的是格子宽高比**：一格大约是宽 1、高 2。坐标系知道绘图区的"视觉尺寸"（格数乘以宽高比），极坐标才是圆的而不是椭圆。宽高比默认 0.5，宿主可以设；termframe 以后可以用 `CSI 16 t` 查询格子的实际像素尺寸。

### 6.5 组合

| 组合 | 阶段 |
|---|---|
| view / spaceLayer / mark | M1 |
| spaceFlex / facetRect / repeatMatrix / facetCircle | M2 |
| geoView / geoPath（地图投影） | M4 |
| timingKeyframe | 已实现（`keyframe.rs`，见 9.5） |

分面之间同步比例尺（G2 `syncFacetsScales`）。

## 7. 光栅化层（终端特有部分的核心）

### 7.1 分辨率

每个 mark 可以选分辨率（`terminal.resolution`），默认值按 mark 类型和终端能力决定：

| 分辨率 | 每格子像素 | 颜色 | 用途 |
|---|---|---|---|
| `cell` | 1×1 | 前景 + 背景 | 热力图、整格条 |
| `eighths` | 横 8 或纵 8 | 前景 + 背景 | 柱、条的端部 |
| `halfblock` | 1×2 | 上下各一色 | 面积、色块、图片 |
| `quadrant` | 2×2 | 两色 | |
| `sextant` | 2×3 | 两色 | 需要字体支持 |
| `braille` | 2×4 | 一个前景色 | 折线、散点（默认） |
| `octant` | 2×4 | 两色 | 需要字体支持（Unicode 16） |

字符集降级阶梯：octant → sextant → quadrant → halfblock → ascii。字体是否支持 sextant/octant 无法可靠检测，所以默认用 braille 和 halfblock，由宿主显式打开。

### 7.2 画布与合成

- **子像素画布**：每个子像素记录（颜色索引，优先级），颜色索引指向每帧的颜色表。优先级来自 z 序、mark 顺序和交互状态（G2 的选中 3、高亮 2）。
- **按格合成**：
  - braille：一格只有一个前景色，取优先级最高的点的颜色；同优先级时取点数多的。
  - halfblock：上下两个子像素各自取色，前景和背景各管一半。
  - quadrant、sextant、octant：一格最多两色。取占比最大的两个颜色，每个子像素归到较近的那一个，类似 chafa 的两色量化。
  - 24-bit 下可选"混色"：重叠处取均方根混合（参考 UnicodePlots）。
- **图层顺序**：背景 → 网格 → mark（按 zIndex）→ 标签 → 组件 → 覆盖层（tooltip、十字线、框选）。文字层覆盖图形，但保留底下的背景色。
- **颜色深度**：truecolor → 256 色 → 16 色 → 单色，按终端能力量化，在颜色表上做一次即可。
- **透明背景**：主题可以不设背景，直接使用终端自身的背景色。这是终端里的常见需求。

### 7.3 输出

```rust
pub struct Raster { width: u16, height: u16, cells: Vec<Cell> }
pub struct Cell { glyph: Glyph /* 内联短字符串 */, width: u8, fg: Option<Rgb>, bg: Option<Rgb>, attrs: Attrs }
pub struct HitMap { cells: Vec<ElementId> /* 每格最上层图元 */ }
```

宽字符（中文标签）按 `unicode-width` 占两格，第二格标记为续格。

## 8. 布局、组件与标签

### 8.1 布局

沿用 G2 `computeLayout` 的做法：先测量四周组件，再得到绘图区；内容区至少占 1/4。区别是全部用**整数格**计算，文字宽度就是 `unicode-width`，高度就是行数，所以测量是精确的，不需要 G2 那样创建隐藏文本取包围盒。

### 8.2 坐标轴

- 横轴标签放不下时依次尝试：减少刻度数（重新取 Wilkinson 刻度）→ 每 N 个显示一个 → 截断加 `…` → 错行（两行交替）→ 隐藏。**终端里文字不能旋转，G2 的 rotate 策略不移植。**
- 纵轴标题：竖排字符或放在轴顶部。
- 网格线用淡色的制表符或点。
- 极坐标用 `axisArc`（圆周刻度）和 `axisRadar`（雷达径向轴）。

### 8.3 图例

- 分类图例：`marker + 标签`流式排成行或列，放不下时分页（左右箭头翻页，可交互）。
- 连续图例：一行色格（色带）加两端和中间的刻度。`legendContinuousBlock`、`legendContinuousSize` 等变体同样实现。
- 图例类型推断照搬 G2 的 `LEGEND_INFER_STRATEGIES`。

### 8.4 其他组件

标题和副标题、slider（一行宽的范围选择条）、scrollbar（一行宽）、tooltip（带边框的浮层，自动避开边缘）、十字线（制表符线）。

### 8.5 标签

- 位置：top bottom left right inside outside 四角 area spider surround，全部移植 G2 `shape/label/position` 的语义，换算成整格。
- 连接线：outside/spider 的折线用制表符，或子像素线。
- 标签变换：overlapHide、overlapDodgeY（按整行避让）、contrastReverse（WCAG 对比度，自动在黑白之间切换）、exceedAdjust、overflowHide。overflowStroke 依赖描边，终端里改成加背景色。

## 9. 交互

### 9.1 三层分工

参考 malevich 的分工，并采用 G2 的状态模型：

1. **核心计算**（`Plan`）：`pick`、`invert`、`nearest`，都是纯查询。
2. **交互控制器**（`Interaction` trait）：把抽象输入（指针移动、点击、拖动、滚轮、按键，不绑定 crossterm）翻译成 `ChartAction`。控制器是 `(input, &Plan, &ChartState) -> Vec<ChartAction>` 的纯函数。
3. **宿主**：拥有 `ChartState`，在事件处理里调用 `state.apply(action)`（只改内存，开销小），再请求重绘。`ChartState` 是普通数据，可序列化，可以持久化或在多图之间同步。

这样做完全符合 `AppEvent` 规则：库不碰 IO，状态变化都在宿主的事件处理函数里完成（后台线程只做第 1 节列出的两种计算，不改状态）。

### 9.2 状态样式

照搬 G2：每个图元有一组状态，`selected/unselected` 优先级 3，`active/inactive` 优先级 2，同组互斥；最终样式 = 原样式 + 各组胜出状态的样式。终端里不需要修改节点：`render` 时把状态当作样式覆盖叠加上去即可。默认 `inactive` 是变暗，`active` 是加亮或加粗。

### 9.3 交互清单

| 交互 | 阶段 | 终端做法 |
|---|---|---|
| tooltip（单点 / 系列 / 共享）+ 十字线 | M3 | 浮层；最近点 = `invert` + 按 x 二分（G2 `findSeriesElement`） |
| elementHighlight / ByColor / ByX，elementSelect / ByColor / ByX | M3 | 状态样式 |
| legendFilter / legendHighlight | M3 | 见 9.4 |
| brushHighlight / brushFilter（X / Y / 两维 / 轴） | M3 | 拖动画框，框用制表符 |
| sliderFilter / sliderWheel / scrollbarFilter | M3 | 视口状态 |
| chartIndex / poptip / elementHoverScale | M3 | poptip 显示被截断标签的全文；hoverScale 改成加粗或换字形 |
| elementPointMove | M4 | 拖动修改数据，输出事件，由宿主改数据 |
| drillDown / treemapDrillDown / fisheye / adaptiveFilter | M4 | |
| event（事件总线） | M3 | 控制器输出 `ChartAction::Emit(ChartEvent)`，由宿主转发 |
| **键盘导航**（终端扩展，G2 没有） | M3 | ←→ 沿 x 移动、↑↓ 切换系列、Enter 选中，tooltip 跟随焦点；没有鼠标的终端也能用 |

### 9.4 过滤与重算

G2 的图例过滤是插入一个 filter 变换，再整视图重新规划，并固定比例尺定义域，保证颜色不变。我们把 mark 变换流水线在 group/bin 之后设检查点：

- 过滤只重跑检查点之后的变换（例如 stackY），不重跑聚合；
- 比例尺定义域固定，颜色和坐标轴不跳动；
- 视口类状态（slider、缩放、平移）只影响 `layout`，不触发 `prepare`。

### 9.5 动画

终端的帧率受 uiloop 的 `max_frame_rate` 限制，字符格分辨率也低，所以动画以"看得出变化过程"为目标，不追求平滑质感。

- **时钟归宿主**：`ChartState` 里记录动画开始时间；`Plan::render(state, now, ..)` 按当前时间插值；`Plan::next_frame(now)` 返回下一次需要重绘的时间，宿主交给 uiloop 的 `ctx.wake_at`。没有动画时返回 `None`，不空转。
- **插值对象是几何与视觉数据**，不是像素：每个图元的点、颜色在新旧两份 `Plan` 之间按图元的 key 配对插值。
- **支持的动画**（对应 G2 `src/animation`）：

| 动画 | 终端做法 |
|---|---|
| growInX / growInY / scaleInX / scaleInY / scaleOutX / scaleOutY | 几何按比例从基线长出或收回，配合八分块很明显 |
| pathIn | 折线、面积按路径长度逐段画出 |
| waveIn | 极坐标按角度扫开，直角坐标按 x 扫开 |
| fadeIn / fadeOut | 颜色在背景色与目标色之间插值（truecolor 下有效，低色深时退化为直接出现） |
| zoomIn / zoomOut | 以中心缩放几何 |
| morphing（数据更新） | 同 key 图元的点和颜色插值：柱子平滑变长变短、排名变化时平滑换位、折线随新数据移动 |
| enter / update / exit | 新增图元走 enter，消失的走 exit，其余走 update |
| timingKeyframe | 组合：按顺序在多个视图之间做 update 过渡 |

- 默认时长按终端调整（400ms）；缓动名按 G 的 `EasingFunctions`（`ease`、`ease-in`、`in-out-cubic`、`out-bounce`、`cubic-bezier(…)`、`steps(n)` 等）解析，实现只有 vizshape `Ease` 一份，与 eguichart 共用。

## 10. 主题与调色板

- 主题是 token 生成的嵌套表（同 G2 `theme/create.ts`），包括 mark 和 shape 的默认样式、各组件样式、各交互的默认参数。
- 内置 light、dark、classic、classicDark、academy，外加 `gsdv`（取自 `docs/design/`：主色 `#2563EB`、浅边框）。
- 终端额外的 token：透明背景、网格字符、坐标轴字符、颜色深度降级策略。

## 11. 面向使用场景的预设

预设是普通的 composite mark（G2 的做法），可以展开成基本 mark，用户可以改：

| 预设 | 场景 | 展开 |
|---|---|---|
| `sparkline` | 性能 | line/area，无坐标轴，占 1 行 |
| `progress` | 进度 | interval + text，八分块，1 行 |
| `gauge` / `liquid` | 进度、数值 | 极坐标 mark |
| `stat` | 数值 | 大号数字（文字或块字形）+ 环比变化 + sparkline |
| `timeseries` | 性能 | line + 时间轴 + 流式窗口 + tooltip |
| `usageBar` | 统计 | 堆叠 interval + 图例 |

## 12. crate 结构与 feature

实际是平铺的模块文件（每个模块一个文件，复杂的用目录），不是最初草案里按阶段分的子目录：

```text
crates/termchart/
  src/
    lib.rs  chart.rs（Chart：缓存、动画时钟、关键帧）  opts.rs / json.rs（spec 树与 JSON 解析）  check.rs（spec 检查）
    data.rs  transform.rs  prepare.rs  stat.rs  expr.rs  format.rs  time.rs  source.rs（数据源）
    scale.rs  ticks.rs  coord.rs  three.rs（3D）  geo/（投影、TopoJSON）  graph/（层级、桑基、力导向）
    mark/（各 mark 的几何）  shape.rs  layout.rs  model.rs（Plan、Element、Columns）  render.rs
    canvas.rs  raster.rs（子像素画布、字符集、合成）  color.rs  texture.rs（渐变、图案）  image.rs
    animate.rs  keyframe.rs  interaction.rs  state.rs  guide.rs  theme.rs  palette.rs  metrics.rs
    adapter.rs（feature = "termframe"）
  schema/spec.schema.json
  tests/  perf_gates.rs  scenarios.rs  schema.rs  authoring_guide.rs
  examples/  gallery.rs（G2 示例验收）  validate.rs（spec 检查）  bench.rs  …
  tools/g2-examples/（G2 官网示例 → spec 的转换工具，node）
```

| feature | 默认 | 内容 |
|---|---|---|
| `json` | 是 | `serde` / `serde_json`：`Chart::from_json`、`json::parse` |
| `termframe` | 否 | `Raster` → termframe `Line`，以及 termframe 输入 → 抽象输入 |

## 13. 分阶段计划

| 阶段 | 内容 | 验收 |
|---|---|---|
| **M0** | 本设计确认；crate 骨架、注册表、`Raster`/子像素画布/字符集/颜色合成、快照测试工具、性能基准框架 | 画布单元测试与快照通过 |
| **M1** | 完整流程：spec + builder + 表达式 + 校验；列式数据与基础数据变换；interval/line/area/point/text/lineX/lineY；stackY/normalizeY/dodgeX/groupX/binX/sortX/filter/select 与推断变换；linear/log/time/band/point/ordinal/identity/sequential 比例尺，Wilkinson 刻度与格式化；cartesian/transpose；view/spaceLayer；坐标轴、图例、标题；light/dark/gsdv 主题；termframe 适配器 | 用 G2 文档里的柱/折线/面积/散点/堆叠/分组/直方图示例做快照；性能关卡第 1 版 |
| **M2** | polar/theta/radial/radar 与 axisArc/axisRadar；rect/range/cell/heatmap/box/boxplot/link/connector/vector/path/polygon/shape/density/gauge/liquid；其余比例尺和变换；标签与全部标签变换；spaceFlex/facetRect/repeatMatrix/facetCircle；ema/kde；预设 | 饼、环、玫瑰、雷达、热力图、箱线图、分面示例快照 |
| **M3** | 交互三层；tooltip/十字线/高亮/选中/图例过滤与高亮/框选/slider/scrollbar/键盘导航；流式追加与降采样 | 交互状态转移测试；流式与大数据性能关卡 |
| **M4** | 层级与关系布局：treemap/pack/partition/tree/sankey/chord/forceGraph/wordCloud/beeswarm；parallel/helix/fisheye；geoView/geoPath；image；elementPointMove/drillDown/fisheye 等交互 | 对应示例快照 |
| **M5** | gsdv 集成：TUI 里渲染 agent 输出的 spec（例如 Markdown 里的 ```` ```chart ```` 代码块）；可选的 sixel/kitty 像素后端 | 待定 |

### 13.1 G2 官方示例验收

闭环完成后，逐个实现 G2 官网 examples（<https://g2.antv.antgroup.com/zh/examples/>，源码在 G2 仓库 `site/examples/*/*/demo/*.ts`，共 429 个）。跳过 `threed` 分类的 15 个；`renderer` 分类只验收与渲染器无关的部分。做法：

1. 在 node 里用一个只记录、不渲染的 Chart 执行每个示例，导出 JSON spec；远程数据下载后存成测试数据。
2. termchart 逐个渲染成快照，人工过目一遍后固定下来。
3. 渲染失败或不支持的特性列成清单，作为后续工作的依据。

## 14. 测试

- **画廊对照**（代替入库的快照目录）：G2 官网示例画廊（`examples/gallery.rs`，429 个，100×30，语料由 `tools/g2-examples/regen.sh` 生成到 `~/.cache/gsdv-work/g2`）的文本 / ANSI 输出与改动前逐字节比较；改了输出的提交逐个说明原因。
- **场景验收**：`tests/scenarios.rs` 用示例程序同一份使用者代码跑 iperf3 多流折线、实时 Top 20。
- **单元与性质测试**：比例尺与刻度（刻度单调、覆盖定义域、标签不重叠）、坐标变换的 map/invert 互逆、表达式解析、变换（堆叠和归一化守恒）。
- **交互测试**：输入序列 → `ChartAction` → 状态，纯函数，容易覆盖。
- **性能关卡**：第 1.1 节的目标（`tests/perf_gates.rs`，release）。
- **模拟器裁判**：没有单独做；termframe 自己的裁判测试覆盖适配器之下的差量渲染。

## 15. 已定事项（2026-11-21）

1. 格子宽高比默认 0.5，宿主可设；以后需要时再让 termframe 查询格子像素尺寸。
2. sextant/octant 默认关闭，由宿主显式打开；默认用 braille 和 halfblock。
3. gsdv 优先集成为 Markdown 里的 ```` ```chart ```` 代码块（内容是 JSON spec），TUI 和 egui 预览都能显示。
4. egui 端最初按等宽文字画 `Raster`；现在由像素后端 `crates/eguichart` 按 G2 的像素布局绘制（`docs/eguichart-design.md`）。
