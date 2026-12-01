# G6 支持设计

G6（AntV G6 v5，对照版本 5.1.1，commit `deb6698f`）是 `mermaid` 的兄弟前端：数据驱动、可以很大、可以交互的
节点-边图。分层沿用 `docs/mermaid-design.md` §13：

```text
g6（options JSON → 模型）──▶ diagram::network（模型 + 布局胶水 + 边路径 + 标签）
    ──▶ graphlayout（纯布局，std）──▶ vizshape Geometry ──▶ termdiagram（字符格）/ eguidiagram（egui、离屏 PNG）
```

Markdown 里将来是 ```` ```g6 ```` 块，内容是一份 G6 v5 options JSON；回调写成 termchart 的表达式。

## 1. 分阶段

| 阶段 | 内容 | 状态 |
|---|---|---|
| P1 | 库：`g6` 前端；grid / circular / concentric / radial / dagre / antv-dagre；节点、边、combo 的形状与样式；两个画家；语料、对照、稳健性与性能关卡 | 本轮完成 |
| P2 | 力导向族（force、d3-force、fruchterman、force-atlas2、mds），固定种子、可重复；布局放到 UI 线程之外 | 计划 |
| P3（建议） | 树布局（compact-box、dendrogram、indented、mindmap、fishbone、snake）、`treeToGraphData`、combo-combined | 建议 |
| P4（建议） | 交互（vizcomp）：拖动 / 缩放 / 折叠展开 combo 与节点 / hover 与选中状态；GPU 实例化绘制 | 建议 |
| P5（建议） | 集成：```` ```g6 ```` 块（预览、Live Panel、TUI）、`chart-check`、skill；插件里静态可画的部分（legend、title、hull） | 建议 |

P1 没有集成、没有 skill。后续阶段的布局现在降级（力导向 → radial，树布局 → dagre，其余 → grid），并给警告。

## 2. 几何 IR 与 GPU

每个元素的图元都带稳定下标的 `Role`：`Node(i)`（形状、标签、图标、圆环分段）、`Edge(i)`（路径）、
`EdgeLabel(i)`、`Cluster(i)`（combo 形状与标签），光晕是 `Decoration`。下标就是数据数组里（去掉无效 / 隐藏元素后）
的顺序，以后的实例化 GPU 路径可以按 `Role` 直接分组成每节点 / 每边的实例。

vizshape 本轮新增：`Symbol::{Ellipse, Star, PointyHexagon, TriangleLeft, TriangleRight, Donut}`、
`Curve::Bezier`（`P0 C1 C2 P1 …` 控制多边形；二次贝塞尔升阶成三次）、`Marker::{Diamond, Square}`。
透明度不进 IR：前端按画布背景预混（终端也没有 alpha）。

## 3. 选项映射

### 样式合并（与 G6 `getElementComputedStyle` 一致）

主题默认 < 色板颜色（节点 `fill` / 边 `stroke`）< 数据 `style` < 选项 `node.style`（全局覆盖数据，G6 规定）
< 数据 `states` 的主题状态样式 + `node.state[状态]`。主题默认值、状态表、色板取自 G6 `themes/base.ts`、`light.ts`、
`dark.ts`、`palettes/`。色板 `group` 的分组顺序按 JS `Object.keys`（整数样的键先按数值升序）。

### 回调

`{"expr": "…"}`，`d` 是元素数据（`d.id`、`d.data.x`、`d.style.x`），`i` 是下标；布局回调里的 `node` 当作 `d`。
`[a, b]` 数组字面量逐项求值（size / 坐标常见）。`{"__fn": "…"}`（语料工具转换不了的 JS）不执行，警告后用默认值。
整个 style 是一个回调的写法不支持（语料工具已拆成逐键表达式）。

### 布局

| G6 | 我们 | 选项 |
|---|---|---|
| `grid` | `graphlayout::GridLayout` | `width` `height`（默认画布）`begin` `rows` `cols` `preventOverlap`（默认开）`condense` `nodeSize` `nodeSpacing`（默认 10）`sortBy`（`degree` 默认 / `id` / 字段名 / 表达式） |
| `circular` | `CircularLayout` | `center` `radius` `startRadius` `endRadius`（螺旋）`startAngle` `endAngle` `clockwise` `divisions` `angleRatio` `nodeSpacing` `nodeSize` `ordering`（`topology` / `topology-directed` / `degree`） |
| `concentric` | `ConcentricLayout` | `center` `sortBy`（`degree` / 字段 / 表达式）`maxLevelDiff` `sweep` `clockwise` `equidistant` `preventOverlap` `startAngle` `nodeSize` `nodeSpacing` |
| `radial` | `RadialLayout` | `center` `focusNode` `unitRadius` `linkDistance` `maxIteration` `preventOverlap` `nodeSize` `nodeSpacing` `sortBy`（`data` / 字段 / 表达式）`sortStrength` |
| `dagre` | `LayeredLayout` | `rankdir` `nodesep` `ranksep` `controlPoints` |
| `antv-dagre` | `LayeredLayout` + 节点四周加 2×间距 | 同上；与 @antv/layout 一样把 `nodesep` / `ranksep` 加进节点尺寸，`edgeLabelSpace`（默认开）时层间距为 0 |
| 无 | 数据坐标（`style.x/y`）；都没有时网格（警告） | |

布局的视口是 `width` / `height`（默认 640×480），中心在视口中央；节点尺寸默认用元素的 `size`（G6 运行时也这样传）。

### 元素

| G6 | 我们 |
|---|---|
| 节点 `circle` `rect` `ellipse` `diamond` `triangle`（`direction`）`star` `hexagon` `donut` | 对应 `Symbol`；`rect` + `radius` → 圆角框；圆用短边 |
| `image` / `html` | 圆角框 / 框（警告）；html 的 `innerHTML` 去标签后当框内文字 |
| `labelText` `labelPlacement`（九宫格）`labelOffsetX/Y` `labelFontSize` `labelFontWeight` `labelFill` `labelFillOpacity` `labelOpacity` `labelBackground` `labelWordWrap` + `labelMaxWidth` | 标签框 |
| `iconText` `iconFill` `iconFontSize` | 正中的文字 |
| `halo` `haloLineWidth` `haloStroke` `haloStrokeOpacity` | 沿轮廓的宽描边（只在矢量后端） |
| `badges` `ports` | 不画（警告） |
| 边 `line` `polyline` `cubic` `cubic-horizontal` `cubic-vertical` `quadratic` | 端点裁到节点真实轮廓；控制点同 G6（`curveOffset` 垂直于连线，`perpendicular(v, false)`） |
| `cubic-radial` | 画成 `cubic`（警告） |
| `endArrow` / `startArrow` + `*ArrowType` | triangle / vee / triangleRect → 实心箭头，simple → 开放箭头，circle、diamond、rect |
| 边到 combo、端口、`router` | 跳过 / 忽略（警告） |
| combo `circle` / `rect`、`padding` | 内容框（成员框 + 成员标签 + 子 combo）加内边距；圆是内容框对角线的一半 |
| `collapsed` | 画成展开（警告） |

### 画布与主题

`width` / `height` 是布局视口；几何总是紧贴内容加 `padding`（默认 8px），`autoFit` 记在模型里交给宿主。
`theme: dark` 用 G6 暗色 token，`background` 覆盖预混底色；几何的 `theme` 是 `g6` / `g6-dark`。

## 4. 终端

- 像素布局后按档换算（每列 8 → 16px、行高是列宽两倍，五档，与 `TermDiagram` 的档数一致）；节点至少 3×2 格，
  标签在框里时框长到放得下文字，放大后的尺寸先换回像素再布局（间距按放大后的框算）。
- 斜线与曲线用盲文点画（每格 2×4 点，不盖框线与文字），箭头按八个方向选字符；横竖线仍是框线字符。
  曲线展平成折线；边端点裁到"节点框 ∪ 节点标签"上，线不穿过标签那一行。
- 圆 combo 画成框（字符格画不出大圆），内边距至少一格；光晕、圆环分段不画（终端没有半透明宽线），
  圆环 / 星形在框里有空间时放 `◎` / `★`。

## 5. 有意偏离

| 偏离 | 理由 |
|---|---|
| radial 初始位置用 BFS 树扇区（子树按叶子数分角度），不用 MDS；应力迭代有总量上限（`n² × 次数 ≤ 3e6`，少于 50 次时不迭代） | MDS 是 O(n³) 且结果的旋转 / 翻转取决于 SVD 实现；扇区让子树挨着、不交叉，大图时间有界（2000 节点 1.6ms）。对照分低（radial 桶 77%）主要是角度不同 |
| radial `preventOverlap` 在每个圆上按角度推开，`strictRadial: false` 不支持 | 确定、有界，节点始终在自己的圆上 |
| 边标签总是铺画布色底、不随边旋转 | G6 默认无底色、沿边旋转，被线穿过；水平带底色更易读，终端也只能水平 |
| `layout.sortBy` 是单参数表达式时按它排序 | G6 把单参数函数当比较器，返回值不是数时实际不排序（测试 demo `layout-grid`） |
| 色板 `type: 'value'` 配离散颜色数组时在数组上插值 | G6 用 0..1 的小数当下标，取不到颜色 |
| 没有布局也没有坐标时排成网格 | G6 全部叠在原点 |
| antv-dagre 的边走分层的拐点、直线段 | G6 的折线在目标正上方转弯；直一些的线交叉不变、更短 |
| 节点尺寸 ≤ 1000px，图边长 ≤ 1e6px，布局选项 ±1e6 | 不可信输入 |

## 6. 验收（P1）

- **语料**：G6 官网示例 178 个（`site/`）：解析成功 174（无警告 16、有警告 158），错误 4（都是超过 5000 节点的
  massive-data 示例，按上限报错），panic 0；布局属于后续阶段的 59 个（用降级布局画出）。终端 100 列放得下 152 个、
  60 列 145 个，其余按最舒展一档交给宿主浏览。最常见警告：`behaviors` / `plugins`（交互，不画）、力导向降级。
- **对照**（`compare_g6`，G6 测试快照里 options 能对上的 118 个：P1 范围 50 个，其余 68 个是交互 / 插件 / 后续布局，
  只渲染不评分）。容差分 = 结构平均误差（%，越小越好），严格分 = 像素误差：

| 桶 | n | 容差 mean | 容差 median | 严格 mean |
|---|---|---|---|---|
| nodes | 10 | 14.8 | 15.4 | 53.6 |
| edges | 14 | 48.0 | 70.7 | 69.7 |
| combos | 3 | 38.8 | 10.0 | 62.5 |
| elements（标签、状态、可见性、位置） | 8 | 31.2 | 41.1 | 36.5 |
| layout:grid | 1 | 7.0 | 7.0 | 26.1 |
| layout:circular | 5 | 4.6 | 6.4 | 36.2 |
| layout:concentric | 1 | 0.9 | 0.9 | 10.7 |
| layout:dagre | 3 | 37.9 | 23.8 | 74.0 |
| layout:radial | 5 | 77.3 | 76.9 | 80.1 |
| 全部 P1 | 50 | 34.3 | 16.0 | 56.6 |

  edges 桶的测试图用 radial 布局排一个星形，误差主要来自 radial 的角度（见偏离），边的画法本身对得上；
  combos 里 `combo-with-position` 是折叠 combo（P4）。截图：`~/.cache/gsdv-work/g6-p1/shots/`（参考 | 我们 | 叠加）。
- **性能**（release）：2000 节点 grid 0.5ms、circular 0.2ms、concentric 0.2ms、radial 1.6ms；dagre 500 节点 20ms；
  2000 节点 options 端到端（解析 + 布局 + 边 + 标签）33–35ms。关卡：`crates/g6/tests/perf_gates.rs`。
- **稳健性**：默认 1500 个变异用例（内置种子）+ 200 个随机串；加官网语料做种子跑 5000 个（`G6_FUZZ_CORPUS`）：不 panic、单个 < 250ms、几何有限。
