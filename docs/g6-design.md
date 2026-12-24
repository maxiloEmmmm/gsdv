# G6 支持设计

G6（AntV G6 v5，对照版本 5.1.1，commit `deb6698f`）是 `mermaid` 的兄弟前端：数据驱动、可以很大、可以交互的
节点-边图。分层沿用 `docs/mermaid-design.md` §13：

```text
g6（options JSON → 模型）──▶ diagram::network（模型 + 布局胶水 + 边路径 + 标签）
    ──▶ graphlayout（纯布局，std）──▶ vizshape Geometry ──▶ termdiagram（字符格）/ eguidiagram（egui、离屏 PNG）
```

Markdown 里是 ```` ```g6 ```` 块（P5），内容是一份 G6 v5 options JSON；回调写成 termchart 的表达式。

## 1. 分阶段

| 阶段 | 内容 | 状态 |
|---|---|---|
| P1 | 库：`g6` 前端；grid / circular / concentric / radial / dagre / antv-dagre；节点、边、combo 的形状与样式；两个画家；语料、对照、稳健性与性能关卡 | 完成 |
| P2 | 力导向族（force、d3-force、fruchterman、force-atlas2）、mds、combo-combined、布局流水线；固定种子、时间有界、纯函数；combo 感知的力与嵌套去重叠、连到 combo 的边、折叠 / 空 combo 画成节点、连接桩；radial 去重叠；终端各档复用像素布局 | 完成（§7） |
| P3 | 树布局（compact-box、dendrogram、indented、mindmap、fishbone、snake；方向、分树、径向）、`treeToGraphData`；表达式里的数组、`cubic-radial` 边、force 的 `centripetalOptions` / `leafCluster`、命名色板的分组顺序、combo 标签算进去重叠、终端盲文边不进节点框 | 本轮完成（§8） |
| P4 | GPU 画家（vizgpu 实例化，CPU 降级 / 对照）；G6 behaviors（vizcomp 状态机：拖动画布 / 元素、缩放、滚动、单击选中、悬停激活、折叠展开 combo 与树节点、聚焦、框选 / 套索）；插件 minimap / tooltip / grid-line / watermark；orth 路由、斜标签、终端缩进树；终端交互 | 完成（§9、§10） |
| P5 | 集成：```` ```g6 ```` 块（GUI 预览、Live Panel、TUI，与 ```` ```mermaid ```` 共用一条路）；gsdv 的 mermaid 切到 GPU 画家；静态插件 legend / title / hull；`chart-check` / `validate` 识别 g6 块（带位置的警告、JSON Schema）；skill | 完成（§11） |
| P6 | 示意图动画（G6 与 mermaid 共用）：布局 / 状态过渡（按 id 配对，enter / update / exit / collapse / expand / translate）、边流动（ant-line）、节点循环动效（呼吸、涟漪）；GPU / CPU / 终端三个画家；修掉拖动松开闪回 | 完成（§12） |

P1–P4 没有集成、没有 skill（P5 起有）。还不支持的布局（`random`）降级成 grid，并给警告。

## 2. 几何 IR 与 GPU

每个元素的图元都带稳定下标的 `Role`：`Node(i)`（形状、标签、图标、圆环分段）、`Edge(i)`（路径）、
`EdgeLabel(i)`、`Cluster(i)`（combo 形状与标签），光晕是 `Decoration`。下标就是数据数组里（去掉无效 / 隐藏元素后）
的顺序，以后的实例化 GPU 路径可以按 `Role` 直接分组成每节点 / 每边的实例。

vizshape 本轮新增：`Symbol::{Ellipse, Star, PointyHexagon, TriangleLeft, TriangleRight, Donut}`、
`Curve::Bezier`（`P0 C1 C2 P1 …` 控制多边形；二次贝塞尔升阶成三次）、`Marker::{Diamond, Square}`。
透明度不进 IR：前端按画布背景预混（终端也没有 alpha）。
`Prim::Text` 有转角 `angle`（弧度，顺时针，绕 `rect` 的中心；`rect` 是转之前的框，其他前端都给 0）：
eguidiagram 按 egui `TextShape::angle` 画、背景换成转过的四边形，termdiagram 不用。

## 3. 选项映射

### 样式合并（与 G6 `getElementComputedStyle` 一致）

主题默认 < 色板颜色（节点 `fill` / 边 `stroke`）< 数据 `style` < 选项 `node.style`（全局覆盖数据，G6 规定）
< 数据 `states` 的主题状态样式 + `node.state[状态]`。主题默认值、状态表、色板取自 G6 `themes/base.ts`、`light.ts`、
`dark.ts`、`palettes/`。色板 `group` 的分组顺序按 JS `Object.keys`（整数样的键先按数值升序）。

### 回调

`{"expr": "…"}`，`d` 是元素数据（`d.id`、`d.data.x`、`d.style.x`），`i` 是下标；布局回调里的 `node` 当作 `d`。
`[a, b]` 数组字面量逐项求值（size / 坐标常见）。`{"__fn": "…"}`（语料工具转换不了的 JS）不执行，警告后用默认值。
整个 style 是一个回调的写法不支持（语料工具已拆成逐键表达式）。
结果是数组的表达式（`d.style.size || [50, 20]`、`cond ? [a, b] : d.style.size`）逐项求值：termchart 的
`Expr::eval_list` 选出数组字面量或数组字段（`Scope::field_list`）；数组按 JS 当真值（`!d.children`），
`d.children.length` 是数组长度。数字转文字按 JS `String(n)`（`2`，不是 `2.0`）：色板分组键、标签都这样。

### 布局

| G6 | 我们 | 选项 |
|---|---|---|
| `grid` | `graphlayout::GridLayout` | `width` `height`（默认画布）`begin` `rows` `cols` `preventOverlap`（默认开）`condense` `nodeSize` `nodeSpacing`（默认 10）`sortBy`（`degree` 默认 / `id` / 字段名 / 表达式） |
| `circular` | `CircularLayout` | `center` `radius` `startRadius` `endRadius`（螺旋）`startAngle` `endAngle` `clockwise` `divisions` `angleRatio` `nodeSpacing` `nodeSize` `ordering`（`topology` / `topology-directed` / `degree`） |
| `concentric` | `ConcentricLayout` | `center` `sortBy`（`degree` / 字段 / 表达式）`maxLevelDiff` `sweep` `clockwise` `equidistant` `preventOverlap` `startAngle` `nodeSize` `nodeSpacing` |
| `radial` | `RadialLayout` | `center` `focusNode` `unitRadius` `linkDistance` `maxIteration` `preventOverlap` `nodeSize` `nodeSpacing` `sortBy`（`data` / 字段 / 表达式）`sortStrength` |
| `dagre` | `LayeredLayout` | `rankdir` `nodesep` `ranksep` `controlPoints` |
| `antv-dagre` | `LayeredLayout` + 节点四周加 2×间距 | 同上；与 @antv/layout 一样把 `nodesep` / `ranksep` 加进节点尺寸，`edgeLabelSpace`（默认开）时层间距为 0 |
| `force`（`gforce`） | `graphlayout::ForceLayout` | `linkDistance`（默认 200，可回调）`nodeStrength`（1000）`edgeStrength`（50）`nodeSize` `nodeSpacing` `preventOverlap`（默认开）`collideStrength` `gravity`（10）`factor` `coulombDisScale` `damping` `maxSpeed` `minMovement` `interval` `maxIteration`（500）`clustering` + `nodeClusterBy` + `clusterNodeStrength` `getMass` `center`；`centripetalOptions`（`leaf` / `single` / `others` 值或回调，`center` 是 `{x, y}` 或 `[x, y]`）、`leafCluster` + `nodeClusterBy`（同类叶子拉向它们初始位置的平均）；`getCenter` 忽略（警告） |
| `d3-force`（`d3-force-3d` 按二维） | `D3ForceLayout` | `link`（`distance` 30 / `strength` 1/min 度数 / `iterations`，或顶层 `linkDistance` `edgeStrength` `edgeIterations`；`false` 关）`manyBody`（`strength` -30 / `theta` / `distanceMin` / `distanceMax`，或 `nodeStrength`）`center`（`{x, y, strength}`、`centerX/Y/Strength`、`false`）`collide`（`radius` 默认 (nodeSize + nodeSpacing) / 2、`strength`、`iterations`；`preventOverlap` 或给了 `collide` 时开）`x` / `y`（`forceX/YPosition`、`forceX/YStrength`）`radial*` `alpha` `alphaMin` `alphaDecay` `alphaTarget` `velocityDecay` `iterations`；link 回调里 `d.source` / `d.target` 是节点对象 |
| `fruchterman`（`fruchterman-gpu` 在 CPU 上算） | `FruchtermanLayout` | `maxIteration`（1000）`gravity`（10）`speed`（5）`clustering` + `nodeClusterBy`（默认 `node.cluster`）+ `clusterGravity` `center` |
| `force-atlas2` | `ForceAtlas2Layout` | `kr`（5）`kg`（1）`ks` `ksmax` `tao` `mode: 'linlog'` `dissuadeHubs` `preventOverlap` `nodeSize` `nodeSpacing` `maxIteration`（0 按节点数自动）`barnesHut`（> 250 自动）`prune`（> 100 自动）`center` |
| `mds` | `MdsLayout` | `linkDistance`（50）`center`；≤ 300 节点经典 MDS，更多用 pivot MDS（64 个枢纽） |
| `combo-combined` | `ComboCombinedLayout` | `innerLayout` / `outerLayout` / `layout`（对象；回调不支持）默认内层同心圆、外层 force（都防重叠）；`comboPadding`（默认用 combo 的 `padding`）`comboSpacing` `nodeSpacing`；子 combo 当成与它的框同大的节点，边提升到同一层 |
| `compact-box` | `graphlayout::TreeLayout`（`TreeKind::CompactBox`，@antv/hierarchy 的 non-layered tidy） | `direction`（`LR` 默认 / `RL` / `TB` / `BT` / `H` / `V`）`getWidth`（18）`getHeight`（36）`getHGap`（18）`getVGap`（18）都可回调；`getSide`（`H` / `V` 分树，回调对根的子节点求值、`i` 是下标；默认前一半在右）`radial` `fixedRoot`；`getPreH` / `getPreV` 忽略（警告） |
| `dendrogram` | `TreeKind::Dendrogram` | `nodeSep`（20）`rankSep`（200）`subTreeSep`（10）`direction` `radial`；节点尺寸不参与（原版一样） |
| `indented` | `TreeKind::Indented` | `direction`（`LR` / `RL` / `H`，其余按 `LR` 并警告）`indent`（20，可回调）`dropCap`（默认开）`align: center` 与盒子回调；没有径向 |
| `mindmap` | `TreeKind::Mindmap` | `direction` `getSubTreeSep`（0，可回调）`radial` 与盒子回调 |
| `fishbone` | `graphlayout::FishboneLayout`（G6 `FishboneLayout`） | `direction`（`RL` 默认 / `LR`）`hGap` `vGap`（默认最大的节点宽 / 高）`getRibSep`（60，可回调）`nodeSize`（默认节点尺寸）`width` `height`；每条父子边带一个拐点（G6 写进 `controlPoints`，折线画成鱼刺） |
| `snake` | `graphlayout::SnakeLayout`（G6 `SnakeLayout`） | `cols`（5）`padding` `rowGap` `colGap`（默认按视口均分）`clockwise`（默认开）`nodeSize`（默认最大的节点尺寸）；`sortBy` 比较器不支持（警告），按拓扑序 |
| 布局数组 | `NetLayout::Pipeline` | 依次运行（最多 8 步），力导向族以上一步的结果为初值（G6 的 `[mds, force]` 流水线） |
| 树数据 | `treeToGraphData` | `data` 是一棵树（`{id, children: [...]}`，没有 `nodes` / `edges`）时按 G6 展开：先序，`children` 换成 id 数组、加 `depth`，每个父子关系一条边 |
| 无 | 数据坐标（`style.x/y`）；都没有时网格（警告） | |

布局的视口是 `width` / `height`（默认 640×480），中心在视口中央；节点尺寸默认用元素的 `size`（G6 运行时也这样传）。
力导向族把数据里的 `style.x/y` 当初值（G6 原样），没有的在视口内随机（固定种子）；d3-force 没有初值的按叶序排
（与 d3 一样，不随机）。逐节点 / 逐边的选项可以是 `{"expr": …}` 回调，求值成每个元素一个数。

树布局（`graphlayout::tree`）：树结构由边得到（`source → target` 是父 → 子，后面的边覆盖前面的，与 G6
`createTreeStructure` 一样；成环处按下标断开）。@antv/hierarchy 的四种照搬原版（源码取自 `@antv/hierarchy@0.7.1`
的 sourcemap）：每个节点一个带间距的盒子，盒子左上角的坐标直接当节点中心（G6 原样），`fixedRoot` 把根平移到原点，
`H` / `V` 把根的子节点分成两棵树、一棵镜像后拼在一起，`radial` 把层坐标当半径、排列坐标线性映到角度（原版的怪处
也照搬：根最先变换，之后的节点按"坐标 − 0"当半径）。树布局回调里的 `d` 是节点数据（含 `depth`、`children` id），
不是 hierarchy 的节点对象。原版的递归都改成迭代（5000 层的链不栈溢出），mindmap 的子树平移改成先记后推（O(n)）。
鱼骨图、蛇形照搬 G6 的 `layouts/fishbone.ts` / `snake.ts`。

### 元素

| G6 | 我们 |
|---|---|
| 节点 `circle` `rect` `ellipse` `diamond` `triangle`（`direction`）`star` `hexagon` `donut` | 对应 `Symbol`；`rect` + `radius` → 圆角框；圆用短边 |
| `image` / `html` | 圆角框 / 框（警告）；html 的 `innerHTML` 去标签后当框内文字 |
| `labelText` `labelPlacement`（九宫格）`labelOffsetX/Y` `labelFontSize` `labelFontWeight` `labelFill` `labelFillOpacity` `labelOpacity` `labelBackground` `labelWordWrap` + `labelMaxWidth` | 标签框 |
| 节点 `labelTransform`（`[['rotate', 度], ['translate', x, y]]` 或 `"rotate(90deg) translate(18px)"`） | 标签绕锚点（贴着节点的那一点，如 `right` 时是标签左边中点）转，再沿转过的坐标轴平移（只在矢量后端） |
| 节点 `transform: [['rotate', 度]]` | 标签放好后绕节点中心一起转；形状不转（圆没区别，其他形状警告），平移忽略 |
| `transforms: ['place-radial-labels']`（`offset` 默认 5） | 标签沿"第一个根节点 → 节点"的方向：叶子（没有出边）在外侧、其余在内侧，左半边转半圈不倒读；根节点不转 |
| `iconText` `iconFill` `iconFontSize` | 正中的文字 |
| `halo` `haloLineWidth` `haloStroke` `haloStrokeOpacity` | 沿轮廓的宽描边（只在矢量后端） |
| `badges` | 不画（警告） |
| `ports`（`key` `placement` 名字或 `[x, y]` 比例 `r` `linkToCenter` `fill` `stroke` `lineWidth`，节点的 `port` `portR` `port*` 默认） | 显示时画成节点框上的小圆（半径 `r`，缺省 `portR`），不显示时只留没给 `r` 的简单桩；边按 `sourcePort` / `targetPort` 连到桩上，没指定时取离对端最近的桩（G6 `findPort`）；自环不用桩。终端里一个桩占边框上的一格（`●`，填充色），同一条边上的桩各占一格、框按桩数加高 / 加宽，边从那一格离开框；框不到 3×3 格时没有桩 |
| 终端里的小节点（边长 ≤ 32px，G6 默认大小；没有框内文字、图标、桩） | 画成一个字符：填色与边框同色是实心 `●` `■` `◆` `▲` `★`，否则空心；布局仍按原大小留间距，左右两侧的标签隔一格 |
| 终端里横平竖直的 `line` / `polyline`（吸附到格子后每段都横或竖） | 画成制表线（虚线同样），其余画盲文；端点停在节点框上，只有线穿过标签时才停在标签外 |
| 没有填色的节点（`fillOpacity: 0`、`fill: "none"`） | 是透的：别的边和边标签从里面透出来，与 G6 一样 |
| 边 `line` `polyline` `cubic` `cubic-horizontal` `cubic-vertical` `quadratic` | 端点裁到节点真实轮廓；控制点同 G6（`curveOffset` 垂直于连线，`perpendicular(v, false)`） |
| `cubic-radial` | 控制点沿源节点相对圆心（第一个根节点，没有入边的节点）的径向方向；起点在源节点背向圆心的一侧、终点在目标节点朝向圆心的一侧（G6 `CubicRadial`） |
| `endArrow` / `startArrow` + `*ArrowType` | triangle / vee / triangleRect → 实心箭头，simple → 开放箭头，circle、diamond、rect |
| 边到 combo | 端点裁到 combo 画出来的外框（圆 combo 按圆裁）；不参与布局（G6 一样） |
| 折线 `router: {type: 'orth', padding}` | `network::orth`（G6 `utils/router/orth.ts` 逐函数移植）：从两端连接点（节点中心或桩）出发、绕开加了 `padding`（默认 10，数或 1–4 个数）的节点框，经过 `controlPoints`（含 dagre 的拐点），只走横竖段；端点再裁到轮廓 / 桩上，`radius` 画圆角 |
| 其他 `router`（`shortest-path` 等） | 不路由（警告），经过控制点 |
| 边 `labelAutoRotate`（默认真） | 矢量后端沿标签所在处的切向转，朝左时再转半圈（不倒读），偏移沿转过的坐标轴；`false` 横排；终端总是横排 |
| combo `circle` / `rect`、`padding` | 内容框（成员框 + 成员标签 + 子 combo）加内边距；圆是内容框对角线的一半 |
| `collapsed`（`collapsedSize` `collapsedFill/Stroke/LineWidth/FillOpacity` `collapsedMarker` `collapsedMarkerType` `collapsedMarkerFill/FontSize`） | 最外层的折叠 combo 画成一个节点（尺寸 `collapsedSize` 默认 32、填充不透明度 1、标记默认是直接子元素数），后代不画，连到后代的边改连到它、内部的边不画；位置是被折叠节点的平均坐标，没有时用 combo 自己的坐标（G6 `getComboPosition`）。角色是 `Node(i)`；交互式展开 / 折叠在 P4 |
| 空 combo（没有成员） | 画成节点：`collapsedSize` 加内边距，样式同展开的 combo（G6 `getEmptyKeySize`） |

### 画布与主题

`width` / `height` 是布局视口；几何总是紧贴内容加 `padding`（默认 8px），`autoFit` 记在模型里交给宿主。
GUI 宿主按 `autoFit` 把图缩放到画布；终端不能缩放，宿主先取最窄的一档排版，展开的图每档都放不下块宽时（且用户还没
折叠 / 展开过）改显示概览：顶层 combo 全部折叠的同一张图（`gsdv-tui` `diagram.rs` 的 `Overview`，后台和各档一起排好，
按块宽挑档），双击概览上的 combo 从概览的折叠状态展开它，之后折叠状态归用户的覆盖。
`theme: dark` 用 G6 暗色 token，`background` 覆盖预混底色；几何的 `theme` 是 `g6` / `g6-dark`。

## 4. 终端

- 像素布局后按档换算（每列 8 → 16px、行高是列宽两倍，五档，与 `TermDiagram` 的档数一致）；节点至少 3×2 格，
  标签在框里时框长到放得下文字，放大后的尺寸先换回像素再布局（间距按放大后的框算）。
- 斜线与曲线用盲文点画（每格 2×4 点，不盖框线与文字），箭头按八个方向选字符；横竖线仍是框线字符。
  曲线展平成折线；边端点裁到"节点框 ∪ 节点标签"上，线不穿过标签那一行。
- 圆 combo 画成框（字符格画不出大圆），内边距至少一格；光晕、圆环分段不画（终端没有半透明宽线），
  圆环 / 星形在框里有空间时放 `◎` / `★`。
- 迭代式布局（力导向族、MDS、radial、combo-combined 与含它们的流水线，`NetLayout::is_iterative`）在 `TermDiagram`
  里只跑一次像素布局（`network::place`，GUI 的节点尺寸），五个换算档复用它（`layout_cells_placed`）：每档只按自己的
  字符格框（含框外标签）由内向外去重叠，间距一格。便宜的布局（网格、分层）仍按档重跑。500 节点的 force 图五档都
  算一遍 135ms（P1 的做法是五次布局）。
- 连接桩只在矢量后端生效：字符格里桩比一格还小，边端点仍裁到"节点框 ∪ 标签"上。
- 树布局族（树、鱼骨图、蛇形）在字符格里每档重排：盒子至少是本档的字符格节点框（标签在框外时往那一侧对称
  加宽 / 加高）、间距至少两列 / 一行（`NetLayout::with_fit`）。G6 的盒子是像素（`getWidth: 32`），字符格的框与
  标签大得多，按原尺寸排会叠在一起。
- 盲文点不画进节点框内部与节点标签所在的格子（`Grid::block`）：斜线边穿过别的节点或标签时只在框外留点。
- 正交边在字符格里重新路由（`cell_orth`）：`router: orth` 的边、树布局（compact-box / dendrogram / indented /
  mindmap）的折线、缩进树的所有边。按字符格框的中心跑同一个 orth，所有点吸附到格子中线，横竖段画成框线
  （`├──`），不画盲文斜线；端点裁到节点框，线一出框就进自己标签（标签在下方、线竖着出来）时裁到"框 ∪ 标签"。
  终端适配的缩进树把盒子统一成最宽的那个，`RL` / `H` 镜像后兄弟节点对齐（各自加了标签宽，按 `x + 宽` 翻会错开）。
- 标签总是横排：几何里的转角（`Prim::Text::angle`）字符格后端不用，网络图在字符格里也不给转角。

## 5. 有意偏离

| 偏离 | 理由 |
|---|---|
| radial 初始位置用 BFS 树扇区（子树按叶子数分角度），不用 MDS；应力迭代有总量上限（`n² × 次数 ≤ 3e6`，少于 50 次时不迭代） | MDS 是 O(n³) 且结果的旋转 / 翻转取决于 SVD 实现；扇区让子树挨着、不交叉，大图时间有界（2000 节点 1.6ms）。对照分低（radial 桶 77%）主要是角度不同 |
| radial 不论 `preventOverlap` 都在每个圆上按角度推开（关时间距 4px），整圈放不下时把这一圈放大到刚好放下、外圈同量外移；`strictRadial: false` 不支持 | G6 关掉时节点叠成一摞（`radial-layout/basic` 里 23、26–32 叠在一起），标签读不出来；确定、O(n)，节点始终在自己的圆上（2000 节点仍 1.5ms） |
| 力导向族用固定种子（d3 的 LCG），初值在视口内"随机"；d3-force 没有初值时用叶序（与 d3 一样） | 可重复；G6 用 `Math.random`，所以与参考只能结构上比（整体形状、密度、聚类），不能逐点比 |
| 迭代次数按大小封顶：`min(请求, max(2e5 / 节点数, 60))`；fruchterman 被封顶时按比例放大每步位移上限，d3-force 被封顶时加快冷却（最后一步仍降到 `alphaMin`） | 时间有界（1000 节点约 200 步）；fruchterman 每步最多走 `√面积 / 10 × speed / 800`，少跑的步数要补回行程；d3 停在半热的状态还没展开 |
| 斥力 Barnes–Hut：G6 force 按 G6 的判据（θ = 1/0.9）、d3 θ 0.9（同 d3）、fruchterman 1/0.9（G6 逐对精确）、force-atlas2 0.8（G6 0.5）；G6 force 200 个、fruchterman 300 个节点以下逐对精确（d3 总用逐句移植的 d3-quadtree `graphlayout::force::d3_many_body`，树形与遍历顺序同 d3，结果与 d3 逐点一致） | 大图 O(n log n)；force-atlas2 的 0.5 每步的相互作用多一倍，肉眼看不出差别 |
| 逐节点的斥力与碰撞在 128 个节点以上分到最多 4 个作用域线程上算（d3 的碰撞在 500 个节点以下仍按 d3 的顺序逐个处理）；重合点的抖动用（节点, 步数）散列（d3 的斥力在 128 个节点以下与 d3 一样逐个算、取共用的 LCG） | 每步几十万次相互作用（CPU 密集）；每个节点的合力只取决于它自己，与线程数无关，结果确定；布局仍是纯函数 |
| d3-force 在 `alphaTarget ≥ alphaMin`（浏览器里会一直跑）时按默认的 300 步停 | 静态图要停下来 |
| G6 force 的 `clustering` 拉向同类节点的实时中心 | G6 在初始化坐标之前就算了中心（全是原点），实际是把所有聚类拉向原点 |
| force-atlas2 剪枝后的精调也用 Barnes–Hut | G6 退回 O(n²)，1000 节点要 50M 次 |
| MDS 用幂迭代取前两个特征向量，符号固定为"绝对值最大的分量为正"；> 300 个节点用 pivot MDS；结束后把压在一起的节点推开 | G6 的符号取决于 SVD 库（参考里 `mds/ld100` 是上下翻转、流水线是左右翻转，没有一种约定能都对上）；O(n³) 的 SVD 在几千节点时太慢；最短路距离相同的节点坐标重合 |
| 力导向族、MDS 遇到 combo 时把成员拉向所在 combo 的中心（每往外一层减半），结束后由内向外去重叠（combo 当刚体在父层推开）；节点-边图层再按"节点框 + 标签"推一次 | G6 的这些布局不感知 combo，成员散开、combo 互相压住；去重叠后 combo 不重叠、不压住旁边的节点 |
| `getCenter`、d3 的 `clustering`（force-in-a-box）、`centripetalOptions.center` 回调不支持（警告） | 依赖返回对象的 JS 回调或细节多（force-in-a-box 要移植 treemap 焦点），静态图意义不大 |
| `leafCluster` 的孤点拉向布局中心 | G6 拉向 `(100, 100)`（画布左上角附近），孤点跑到角落 |
| 多棵树（多个根）每棵单独排，再沿排列方向依次摆开（间距 40px）；鱼骨图多于 2 个根、蛇形不是一条路径时也照排 | G6 把多棵树都叠在原点；鱼骨图多于 2 个根、蛇形不是单一路径时不排（节点全在原点） |
| 蛇形总按拓扑序（Kahn，同 G6 的队列顺序），环上剩下的按下标接在后面 | G6 只接受一条路径，否则不排 |
| 鱼骨图的递归深度上限 1500（超出时用主骨的 y / 0），病态深链不栈溢出 | 原版递归，5000 层会爆栈 |
| 树布局在终端里按字符格框重排（见 §4） | 像素盒子在字符格里会叠在一起 |
| 整个 style 是 JS 回调（用 `this`）仍不支持 | 树例子里常见（`dendrogram/tb`、`mindmap/h`）：布局对得上、标签横排或没有，对照分因此偏高；斜标签本身已支持（见 §3 元素） |
| orth 判断"起点是不是节点中心"用 1e-6 的容差；G6 `Object.assign(defaultOptions, options)` 把上一条边的 `padding` 留给下一条的毛病不照搬；两个候选拐点都走回头路时（G6 取到 `undefined`）用第一个 | 中心由框与留白重新算出，差一个舍入误差就会走错分支；后两条是 G6 的缺陷 |
| 终端里树布局的折线、缩进树的所有边画成正交框线（G6 里没有 `router` 的折线是直线，自定义的 `indented` 边也降级成直线） | 斜线在字符格里是盲文点，缩进树的斜线横穿右侧的标签列，读不清；横竖框线与节点框接得上 |
| `place-radial-labels` 的叶子按"没有出边"判断、锚点不受 `labelPlacement` 影响（从节点中心沿径向量） | G6 看数据里的 `children`（普通图数据没有，全算叶子）；结果对树数据一样，对普通图更合理 |
| 节点 `transform: rotate` 只转标签，形状不转 | 几何 IR 的形状没有转角；G6 例子里转的都是圆节点（`compact-box/left-align`），转了也一样 |
| combo-combined 的 `layout` 回调不支持，只接受对象 | 回调按 combo id 选布局，表达式语言表达不了布局对象 |
| 折叠的 combo 画成节点，角色是 `Node(i)` 而不是 `Cluster(c)` | 静态图里它就是一个节点；交互式折叠（P4）再区分 |
| 自环不用连接桩 | 环要绕着节点画；G6 的自环接桩在静态图里少见 |
| 边标签总是铺画布色底（矢量后端随 `labelAutoRotate` 沿边转，底也一起转；终端总是横排） | G6 默认无底色，标签被线穿过；带底色更易读。转不转按 G6 的默认（转）：对照里转与不转容差分一样、严格分转了略好（edges 62.2 → 61.4），带底的斜字读得清，也不像横排那样盖住陡边的一大段 |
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
- **稳健性**：默认 1500 个变异用例（内置种子）+ 200 个随机串；加官网语料做种子跑 5000 个（`G6_FUZZ_CORPUS`）：不 panic、单个 < 250ms（P2 放宽到 500ms，见 §7）、几何有限。

## 7. 验收（P2）

- **对照**（`compare_g6`，范围扩到 P1 + P2：58 个快照）。容差分 = 结构平均误差（%，越小越好）；"P1" 列是 P1 的同一快照
  （力导向桶当时用 radial 代替画、只渲染不评分）：

| 桶 | n | P1 容差 | P2 容差 | P2 严格 | 说明 |
|---|---|---|---|---|---|
| layout:d3-force | 1 | 96.6 | 14.0 | 95.3 | d3-force 照搬（叶序初值、LCG、力的顺序），与 G6 几乎同形 |
| layout:d3-force-collision | 1 | 94.4 | 73.0 | 42.6 | 环形结构一致（像素分好），节点在环上的排列不同 |
| layout:d3-force-lattice | 1 | 78.9 | 59.6 | 92.3 | 网格结构一致，整体转了约 30°（混沌：四叉树细节不同） |
| layout:fruchterman | 2 | 88.9 | 84.3 | 89.9 | G6 用 `Math.random` 初值，参考还没收敛；我们的更舒展，只能结构上比 |
| layout:mds | 1 | 81.2 | 74.7 | 95.6 | 与参考上下翻转（SVD 符号）；重合节点推开（偏离） |
| layout:pipeline（mds → force） | 1 | 86.4 | 90.1 | 97.2 | 左右翻转，结构一致 |
| layout:combo-layout（combo-combined） | 1 | 84.6 | 86.1 | 89.2 | 内层同心圆、嵌套 combo、外层 force 都对上；外层随机初值，旋转不同 |
| layout:radial-layout | 5 | 77.3 | 77.9 | 83.4 | 总在圆上推开、放不下的圈放大：读得清，分数略降（偏离） |
| combos | 3 | 38.8 | 19.5 | 60.0 | `combo-with-position`（折叠 combo）97.8 → 39.8 |
| edges | 14 | 48.0 | 47.6 | 68.6 | `port` 30.6 → 25.9（连接桩） |
| elements | 8 | 31.2 | 28.3 | 29.9 | `z-index` 50.7 → 27.5 |
| 全部在范围内 | 58 | — | 37.9 | 59.7 | 其中 P1 的 50 个：34.3 → 32.7 |

  范围外的 `behaviors/collapse-expand-combo/default` 等折叠 combo 快照 74.4 → 17.6。
  截图（参考 | 我们 | 叠加）19 张：`~/.cache/gsdv-work/g6-p2/shots/`（d3-force × 3、fruchterman × 2、mds、流水线、
  combo-combined、combo × 3、antv-dagre combo、折叠 combo × 3、连接桩 × 2、radial × 2）。
- **语料**：178 个：解析成功 174（无警告 23、有警告 151），错误 4（> 5000 节点，按上限报错），panic 0；
  还在后续阶段的布局 26 个（树布局等）。终端 100 列放得下 152 个、60 列 139 个（P1 145：力导向图比降级的 radial
  舒展，放不下的交给宿主横向浏览）。最慢的是 1086 节点的 d3-force（解析 + 终端两种宽度 309ms）。
- **性能**（release，本机 4 核 8 线程，`perf_gates` 单独跑，中位数）：d3-force 1000 节点 / 2000 边 77ms（关卡 150）、
  fruchterman 500 节点 65ms（150）、force-atlas2 1000 节点 101ms（200）、G6 force 1000 节点 118ms（200）、
  mds 2000 节点 77ms（100，含去重叠）、combo-combined 1000 节点 20 个 combo 2.4ms（200）、终端渲染 500 节点 force
  图（五档都算）141ms（250）。P1 的关卡不变（radial 2000 节点 1.6ms、端到端 2000 节点 32ms）。
- **稳健性**：内置种子加了 7 个 P2 用例（各力导向布局与回调、流水线、combo-combined + 嵌套 / 折叠 / 空 combo、
  连接桩、连到 combo 的边）；默认 1500 + 200 例与语料做种子的 5000 例都通过：不 panic、几何有限；单例上限从 250ms
  放宽到 500ms（每例做两次布局：GUI 一次、终端一次，1086 节点的力导向每次约 115ms）。
- **P3 需要**：树布局（compact-box、dendrogram、indented、mindmap、fishbone、snake）与 `treeToGraphData`；
  表达式里的数组（`d.style.size || [50, 20]`，现在 `edges/polyline` 等的节点画成方的）；`tableau` 等命名色板的
  分组顺序（`d3-force-collision` 的颜色对不上）；终端里盲文边不穿过节点框内部；combo 的标签算进去重叠的框；
  `leafCluster` / `centripetalOptions`、d3 `clustering`（force-in-a-box）、combo-combined 的 `layout` 回调。
  交互式折叠与 GPU 实例化（vizgpu）在 P4。

## 8. 验收（P3）

- **新增**：`graphlayout::tree`（`Forest`、`TreeLayout` 的四种 @antv/hierarchy 算法与六个方向 + 径向、
  `FishboneLayout`、`SnakeLayout`、多棵树摆开、终端 `fit`）；g6 的树布局映射与 `treeToGraphData`；
  `cubic-radial` 边；termchart 表达式的数组（`Scope::field_list`、`Expr::eval_list`）；数字按 JS 转文字
  （`d3-force-collision` 的 tableau 分组颜色对上了）；force 的 `centripetalOptions` / `leafCluster`；
  `overlap::separate_nested_with`：嵌套 combo 的整体框逐层累加内边距、加上 combo 标签（之前只按后代节点框加一层
  内边距）；终端盲文点不进节点框内部与节点标签。
- **对照**（`compare_g6`，范围扩到 P1–P3：70 个快照，新增 12 个树布局快照）。容差分 = 结构平均误差（%，越小越好），
  "之前"是 P2 的同一快照（树布局当时降级成 dagre / grid）：

| 桶 | n | 之前 容差 | P3 容差 | 之前 严格 | P3 严格 | 说明 |
|---|---|---|---|---|---|---|
| layout:compact-box | 3 | 89.7 | 46.0 | 99.3 | 80.5 | `basic` / `top-to-bottom` 布局与参考重合；`left-align` 的标签是转 90° 的（不支持） |
| layout:dendrogram | 2 | 92.8 | 69.4 | 99.4 | 47.4 | `basic` 44.5；`tb` 的叶子标签转 90°、样式是 JS 回调 |
| layout:indented | 1 | 96.7 | 1.5 | 99.1 | 95.3 | 结构几乎完全重合（严格分高是 autoFit 缩放后的像素差） |
| layout:mindmap | 4 | 94.6 | 59.3 | 98.7 | 86.8 | `h-left` / `h-right` 26–28；`h` / `h-custom-side` 的整个样式是用 `this` 的 JS 回调（没有标签），布局本身重合 |
| layout:fishbone | 1 | 93.3 | 94.2 | 98.9 | 22.6 | 与参考逐像素重合（严格 22.6）；容差分高是对照工具的问题：没有文字时 autoFit 的缩放对不齐（参考框 9px、我们 32px） |
| layout:snake | 1 | 91.5 | 1.5 | 92.3 | 4.2 | 重合 |
| edges | 14 | 47.6 | 44.9 | 68.6 | 62.4 | `polyline` 31.8 → 11.8（数组表达式：节点不再是方的）；`cubic-radial` 91.0 → 73.6（严格 99.3 → 13.4） |
| elements | 8 | 28.3 | 26.2 | 29.9 | 21.2 | 数字标签按 JS 格式 |
| layout:d3-force-collision | 1 | 73.0 | 73.0 | 42.6 | 43.3 | 颜色对上了（tableau 分组）；排列仍不同（混沌） |
| layout:combo-layout | 1 | 86.1 | 86.4 | 89.2 | 89.5 | 嵌套 combo 框按真实大小去重叠 |
| 其余 P1 / P2 桶 | | | 不变 | | 不变 | |
| 全部在范围内 | 70 | — | 39.4 | — | 58.8 | P2 的 58 个：37.9 → 37.0（严格 59.7 → 57.0） |

  范围外的树相关快照也变好：`transforms/transform-position-radial-labels`（径向系统树）93.2 → 72.6、
  `runtime/graph/add-children-data` 93.1 → 33.4、`bugs/tree-update-collapsed-node` 86.7 → 52.3、
  `behaviors/collapse-expand-node` 96.7 → 80.8。截图（参考 | 我们 | 叠加）17 张：`~/.cache/gsdv-work/g6-p3/shots/`
  （compact-box × 3、dendrogram × 2、indented、mindmap × 3、fishbone、snake、cubic-radial、径向标签、
  add-children-data、polyline、d3-force-collision、collapse-expand-node）。
- **语料**：178 个：解析成功 174（无警告 14、有警告 160），错误 4（> 5000 节点），panic 0；还在后续阶段的布局
  0 个（P2 26 个）。终端 100 列放得下 156 个、60 列 145 个（P2 152 / 139）。
- **性能**（release，`perf_gates` 单独跑，中位数）：5000 个节点的随机树 / 5000 层的链，compact-box 2.1–2.3ms、
  compact-box `H` + 径向 1.9–2.1ms、dendrogram 1.1–1.3ms、indented `H` 1.1–1.2ms、mindmap `H` 1.5–1.7ms、
  fishbone 2.1ms（链 21ms：每层回溯）、snake 0.5ms，关卡 50ms。P1 / P2 的关卡不变。
- **稳健性**：内置种子加了 9 个 P3 用例（各树布局与回调、分树、径向、树数据、鱼骨图、蛇形、数组表达式、向心力 /
  叶子聚类、`cubic-radial`、成环的"树"、多个根、空图）；默认 1500 + 200 例与语料做种子的 5000 例都通过。
- **P4 需要**：交互（vizcomp：拖动 / 缩放、折叠展开 combo 与树节点——`collapsed` 的树节点现在照常画出子树、
  hover / 选中状态）；GPU 实例化绘制（vizgpu，`Role::Node(i)` / `Edge(i)` 已能按实例分组）；折线的 `router: orth`
  与斜着的标签（`labelTransform`）可以放在集成前；`random` 布局、d3 的 `clustering`。

## 9. P4：GPU 画家与交互（设计，先评审后实现）

P4 只动库（vizgpu、eguidiagram、vizcomp、diagram、g6、termdiagram），不集成、不加 skill。用户决定：图从一开始就走
GPU（"2B"），CPU 的 egui 形状路径保留为降级路径与对照基准（oracle）。

### 9.1 结构

```text
后台线程（有 VizGpu 与 egui 字体）
  Geometry + Style + 档位 b ──eguidiagram::gpu::compile──▶ SceneData（CPU 侧数组，纯数据，可测）
      每个图元：paint::prim_shapes(prim, Transform { origin: 0, scale: b })   ← 与 CPU 路径同一份代码
        → egui Shape 分类：
            Rect（圆角、填充 + 描边）             → RectInstance（SDF）
            Circle                               → PointInstance CIRCLE（SDF）
            开放折线 / 线段 / 虚线段 / 闭合描边    → SegmentInstance（斜接、端头；虚线已在 CPU 路径切好）
            凸多边形 / Mesh 填充（菱形、箭头……）  → 网格（egui Tessellator 细分，带羽化）
            文字 galley                           → GlyphVertex（覆盖率块复制进颜料图集，同 eguichart 着色文字）
        → 每个实例 / 网格顶点 / 字形顶点带 inst 字 = 元素号 + 1（元素号 = Role 的稳定下标，见 9.3）
      绘制顺序：按图元顺序分"层"（Role 种类相同的连续一段：所有 Edge(_) 是一层、所有 Node(_) 与其文字是一层……），
        层内按种类画：一般层 网格 → 矩形 → 点 → 线段 → 字形（填充在描边下、文字在最上）；边层 线段 → 网格（箭头盖住线头）→ 字形。
        层数 = Role 种类切换次数（G6 图 4～6 层；时序图几十层），不随节点数增长。
  ──upload──▶ GpuScene（不可变、Arc 共享）：每种实例一个顶点 buffer、网格的顶点 / 索引 buffer、颜料图集 bind group、
              状态 buffer（9.3），绘制表 [(层, 种类, 范围)]
UI 线程每帧：一个 egui_wgpu::Callback
  prepare：视图槽写 32 B 视图统一变量；有脏的状态字节就 write_buffer 这几个字节
  paint：按绘制表 set_pipeline / set_vertex_buffer / draw(0..6, range)（网格 draw_indexed）
```

模块：`eguidiagram::gpu::{compile（Shape → 实例，纯 CPU）, scene（上传、绘制表、画进 pass）, state（元素状态 buffer）,
callback（CallbackTrait）, offscreen（headless 渲染读回，对照与截图）}`，feature `gpu`（依赖 vizgpu）。
`eguidiagram::view` 加 GPU 入口（宿主给 `VizGpu` 与 `GpuView` 缓存），输入映射、小地图、焦点逻辑与 CPU 版共用。

### 9.2 坐标、档位与缩放

- 场景按档位 b 编译：坐标 = 内容坐标 × b，线宽、箭头、字号、虚线、`scale.max(0.6)` 这些非线性规则与 CPU 路径在
  `scale = b` 时逐条相同；视图统一变量 `translate = 原点`、`scale = s / b`（s 是当前缩放）。
- **vizgpu 扩展（不改变 eguichart）**：视图的 `_pad` 加一位"尺寸随视图缩放"（`_pad = mode + 4`，`mode = _pad & 3`）：
  点半径、矩形圆角与描边宽、线段线宽乘 `view.scale.x`。eguichart 从不设这一位，着色器结果逐位不变。于是缩放过程中
  （新档还没编译好）整个画面按 SDF 等比缩放、几何正确、边缘清晰，只有字形是拉伸的位图。
- 缩放停下 150 ms 后若 `|ln(s / b)| > 0.01`，后台按 `b = s` 重编译，编译好换入（`Arc` 交换）。平移从不重编译。
  字号 × s < 1 px 的文字不编译（与 CPU 一样不画）。

### 9.3 元素与状态 buffer（group 2，复用 vizgpu `state` 格式）

- 元素号：节点 i → i，边 j → N + j（边标签同号），combo / 子图 c → N + E + c，其他（标题、时序图元素）按 Role 依次编号。
  `ElemInfo { 中心, 槽 = 元素类（节点 / 边 / combo / 其他）}`；`SlotStyle` 是这一类的 active / inactive / selected /
  unselected 样式（G6 主题的状态样式换成透明度倍数、填充 / 描边覆盖、线宽覆盖）。
- 动态字节：bit0 active、bit1 selected、bit2 hidden（新）、bit3 inactive（新）。悬停高亮 ≤ 8 个元素时只写全局的热集合
  （64 B），不写字节。
- **vizgpu 扩展（不改变 eguichart）**：`StGlobal.flags` bit3 = "逐元素模式"：选中 > active > inactive > unselected
  逐元素决定（G6 一个元素可以同时被选中、别的元素被激活；G2 的规则是全局选中压过高亮）；bit2 hidden → 状态 5（剔除）。
  `SlotStyle.zoom = 2` = "平移整个元素（含字形）"：拖动时把被拖的元素换进拖动槽，每帧只写这个槽的 `window`（176 B）。
  eguichart 不设 bit3、不用 `zoom = 2`。

### 9.4 更新模型

| 变化 | 做法 | UI 线程成本 |
|---|---|---|
| 平移、滚动、缩放进行中 | 视图 32 B | O(1) |
| 缩放停下 | 后台按新档重编译，好了换入 | O(1) |
| 悬停 / 选中 / 激活 / 框选 | 写变化的状态字节或热集合 | O(变化的元素数) |
| 拖动节点 / combo | 被拖的元素（combo 连同后代）换进拖动槽，每帧写槽的平移；后台按新坐标重建几何（不重跑布局，`drag-element-force` 则以当前坐标为初值、被拖节点固定重跑力导向），最新者胜，好了换入 | O(被拖元素数) |
| 折叠 / 展开（combo、树节点） | 宿主带折叠集合重新解析 + 布局（后台），编译，换入；状态按 id 迁移 | O(1) |
| 换图 / 改主题 | 后台重编译 | O(1) |

### 9.5 降级与对照

- 降级：没有 `VizGpu`、`check_capabilities` 不过、device 丢失、或首个场景还没编译好时，同一个控件走 CPU
  `paint::shapes`（交互状态在 CPU 路径里按同一份状态样式改 egui 形状的颜色 / 线宽、跳过 hidden）。
- 对照：同一张图分别经 CPU 离屏（`offscreen::Offscreen`，软件光栅）与 GPU 离屏（headless `render_offscreen`）出 PNG，
  逐像素比：差 > 32 级的像素占比、平均绝对差；mermaid 语料与 G6 语料各跑一遍，报告分布与最差的几个。mermaid 在
  库里切到 GPU 路径的条件是对照过关（宿主切换是集成阶段的一行）。

### 9.6 性能关卡

`eguidiagram/tests/gpu_perf_gates.rs`（release、没有 adapter 时跳过）：5000 节点 / 10000 边的图，场景到达后
静止帧 UI p50 ≤ 80 µs，平移 / 缩放帧 UI p50 ≤ 1 ms；另报后台编译、上传耗时与 GPU 时间。

### 9.7 交互：vizcomp 状态机

`vizcomp::graph`（宿主持有状态、纯函数迁移，同 `pan_zoom`）：

```text
egui / 终端输入 ──画家映射 + 命中（节点 / 边 / combo / 画布）──▶ graph::Event
   ──graph::handle(&State, &Topology, &Behaviors, Event)──▶ Vec<Action>
   ──宿主：State::apply、pan_zoom::handle（画布类）、重建（拖动 / 折叠）──▶ 画家按 State 写状态 buffer
```

- 行为与 G6 选项对应：drag-canvas、zoom-canvas、scroll-canvas（映射到 `pan_zoom::Nav`）、drag-element（节点与 combo，
  `drag-element-force` 重跑布局）、click-select（单选 / `multiple` + 修饰键、`degree` 邻居、`unselectedState`）、
  hover-activate（`degree`、`inactiveState`）、collapse-expand（双击，combo 与树节点）、focus-element（点击后居中）、
  brush-select（Shift 拖框）/ lasso-select（多边形，便宜就做）。`Topology` 给邻居与 combo 成员，由画家从图模型建。
- 插件：minimap、tooltip、legend 复用 vizcomp；grid-line、watermark 便宜就做（画在内容下面）。
- 终端：选中、折叠 / 展开用键，平移复用 `termdiagram::view`，鼠标悬停高亮。

### 9.8 集成前遗留：orth 路由、斜标签、终端缩进树

- **orth 路由**：`diagram::network::orth` 逐函数移植 G6 `utils/router/orth.ts`（`pointToPoint` / `nodeToPoint` /
  `pointToNode` / `nodeToNode` / `insideNode` / `freeJoin`，比较按 G6 的精确相等，只有"起点是不是中心"用容差）。
  GUI 里 `router: orth` 的折线从连接点（节点中心或桩）出发，经过数据 / dagre 的控制点，端点再按普通折线裁到轮廓上；
  `padding` 数或数组。`d.style.controlPoints` 这种只取一条路径、结果是嵌套数组的表达式按 JS 原样取 JSON
  （`polyline-orth-with-cps` 示例的控制点之前丢了）。别的 `router` 仍警告。
- **斜标签**：几何 IR `Prim::Text::angle`（mermaid、flowchart、sequence、标题都给 0）；eguidiagram 转文字与底。
  网络图的 `NetLabel::turn`（`LabelTurn`）：边 `AlongEdge`（`labelAutoRotate`，默认真，与 G6 一致）、节点
  `labelTransform`（`Label`，绕锚点）、节点 `transform` 的旋转（`Element`，绕节点中心）、`place-radial-labels`
  （`Radial`）。整图边界与 combo 内容框按转后的外接矩形算。`dendrogram/tb` 的斜标签写在整个 style 的 JS 回调里，
  仍画不出。
- **终端缩进树**：见 §4（`cell_orth`、缩进树盒子统一宽度）。改前 `layout-indented-right-side` 的边是一片盲文斜线、
  穿过右侧的标签；改后是 `├───` 的树形框线。
- **对照**（`compare_g6`，70 个在范围内的快照；"之前"是 P3 的结果，按桶，容差 / 严格，越小越好）：

| 桶 | 之前 容差 | 之后 容差 | 之前 严格 | 之后 严格 | 说明 |
|---|---|---|---|---|---|
| edges | 44.9 | 44.5 | 62.4 | 61.4 | `polyline` 11.8 → 7.1（四条 orth 边与参考重合）；`polyline-orth` 69.5 → 68.4（dagre 节点顺序不同，边已是正交）；边标签沿边转：`cubic-vertical` 严格 29.8 → 23.5 |
| elements | 26.2 | 26.2 | 21.2 | 20.3 | `visibility` 严格 45.8 → 38.5（边标签沿边） |
| layout:compact-box | 46.0 | 39.7 | 80.6 | 72.4 | `left-align`（节点 `transform: rotate(90)`，叶子标签竖排）67.8 → 49.0 |
| layout:indented | 1.5 | 1.5 | 95.3 | 95.3 | 测试快照没有 `router`（G6 也画直线） |
| 全部在范围内 | 39.4 | 39.0 | 58.8 | 58.1 | |

  范围外：`bugs/element-orth-router` 6.0 → 0.0（与参考逐点一致）；`transforms/transform-position-radial-labels`
  72.6 → 80.6：标签的方向、内外侧与参考一致，分数变差是因为 G6 的 autoFit 只按节点适配、长标签被画布裁掉，
  我们把转过的标签算进边界，整图缩得更小。
- **截图**（`~/.cache/gsdv-work/g6-p4/shots/`，参考 | 我们 | 叠加）：`orth-element-orth-router`、`orth-polyline-orth`、
  `orth-polyline-default`、`orth-indented-tree`（缩进树测试数据加 `router: orth`，参考是 G6 的直线版）、
  `orth-polyline-orth-with-cps`（官网示例，没有参考）、`rot-compact-box-left-align`、`rot-radial-labels`、
  `rot-edge-labels-visibility`、`rot-edge-labels-cubic-vertical`；终端：`tui-indented-right-before.txt` /
  `tui-indented-right-after.txt`、`tui-indented-left-after.txt`、`tui-dagre-orth-after.txt`。
- **语料**：178 个，解析成功 174（无警告 15、有警告 159），错误 4（> 5000 节点），panic 0；终端 100 列放得下 157 个、
  60 列 146 个（P3 156 / 145）。`router` 的警告没有了。
- **稳健性**：内置种子加 3 个（orth：桩、控制点、重叠节点、留白数组、自环；斜标签：`labelTransform`、串形式的
  `transform`、径向标签 + 别的 transforms、`labelAutoRotate: false`、`RL` 缩进树）；几何检查加上转角有限。
  默认 1500 + 200 例与语料做种子的 5000 例都通过；g6 性能关卡单独跑通过。

## 10. 验收（P4）

### 10.1 落地与设计的出入

| 设计（§9） | 落地 |
|---|---|
| 形状分类 | 同设计；另外普通的圆 / 矩形 / 圆角矩形 / 胶囊节点直接出 SDF 实例（颜色仍取自 CPU 形状），不细分 48 边形——5000 个节点从 24 万条线段降到 5000 个点实例，放大后边缘清晰 |
| 层与种类顺序 | 加了第六种 `LabelRects`（文字底色，紧挨着字形之前画）：标签底色是矩形、圆节点是点，按"矩形 → 点"会被节点盖住（`element-label-copy` 对照 19.9% → 0.5%）。图元自己"描边之后又填充"（叠放的文档、叠放的矩形）时按形状顺序逐条出命令（`flowchart/382` 5.2% → 0.4%）；折线层不需要（线段 → 网格本来就是边的顺序） |
| 元素字节 bit2 隐藏 | 实现了（vizgpu `E_HIDDEN`），P4 里没用上：拖动用拖动槽，折叠由宿主重新布局 |
| 拖动 | 被拖的元素进拖动槽（vizgpu `ZOOM_MOVE_ALL`，字形也平移），每帧只写 176 B；松开时宿主按新坐标重建（`Network::with_centers`）。**限制**：拖动中相连的边停在旧位置，松开才跟上（G6 实时重算边）；`drag-element-force` 以当前坐标为初值重跑布局，被拖节点不固定 |
| 状态外观 | 一份表（`eguidiagram::interact::looks`），GPU 槽样式与 CPU 降级路径都由它来。光晕画不出来：节点 active 用墨色描边（强调色在蓝色节点上看不出来）、selected 墨色加粗 4；边 active 强调色 2.5、selected 加粗 3；inactive 按 G6 的透明度 |
| 命中 | `vizcomp::graph_index::GraphIndex`（GUI 与终端共用）：从几何推边的两端与 combo 成员，64 单位的网格；长边按线段走格子。**限制**：5000 节点 / 10000 边的图第一次显示时在 UI 线程建索引 62 ms（之后缓存） |
| 插件 | minimap（大于 400 个节点时缩略图画成一张贴图，按几何与尺寸缓存；这是浏览自带的小地图，G6 `minimap` 插件见 §13）、tooltip（悬停元素的标签文字）、grid-line（`follow` 与否）、watermark。legend 的交互见 §11.2 |
| mermaid 切到 GPU | 对照过关（下表），库里的切换点是 `eguidiagram::gpu::show_response`（与 `view::show` 同样的浏览，内容走 GPU、没就绪时 CPU）；gsdv 里换成它是集成阶段的事（不在本轮范围） |

### 10.2 GPU / CPU 对照

`examples/gpu_parity.rs`（Intel Iris Plus / Metal，ppp 2，CPU 是软件光栅）。"像素差"= 某通道差 > 32 级的像素占比：

| 语料 | n | 平均 | p50 | p90 | p99 | 最差 | ≤ 0.5% |
|---|---|---|---|---|---|---|---|
| mermaid（flowchart + sequence） | 715 | 0.049% | 0.004% | 0.185% | 0.584% | 0.771%（fc433） | 707 |
| G6 官网示例 | 174 | 0.046% | 0.001% | 0.201% | 0.623% | 0.733% | 168 |

剩下的差几乎都在圆的边缘：CPU 画 48 边形，GPU 画真圆（拼图见 `~/.cache/gsdv-work/g6-p4/parity/worst/`）。

### 10.3 性能（release，关卡单独跑）

`eguidiagram/tests/gpu_perf_gates.rs`：5000 节点（带标签）/ 10000 条带箭头的边。

| 项 | 数 | 关卡 |
|---|---|---|
| 后台编译 + 上传 | 85 ms（实例：5000 点、10000 线段、6 万网格顶点、14 万字形顶点；7 MB；4 条绘制命令） | — |
| 静止帧 UI（`show_graph` 一次调用） | p50 53 µs，p99 130 µs | p50 ≤ 80 µs |
| 平移 / 缩放 + 悬停命中帧 UI | p50 62 µs，p99 100 µs | p50 ≤ 1 ms |
| 第一帧（建命中索引） | 62 ms | — |

### 10.4 交互探针

- GUI：`examples/graph_probe.rs` → `~/.cache/gsdv-work/g6-p4/shots/gui/<场景>/`，每步左边是控件的 CPU 离屏帧、右边是
  同一视图与状态下 GPU 场景的离屏帧（状态经状态 buffer，不重建场景）。场景：select（单击 + degree 1、Shift 多选、
  点空白清空，unselectedState 变淡）、hover（148 节点 force 图，悬停度数最大的节点）、drag（拖动槽三步 + 松开重建）、
  zoom（捏合缩放两档、空白处拖动平移、Cmd + 滚轮，grid-line 不跟随）、collapse-combo（单击折叠 combo2、单击展开 combo1）、
  collapse-tree（双击折叠子树，节点上出现 `+8`；再双击展开）、brush、lasso、focus。
- 终端：`termdiagram/examples/graph_tui.rs` → `~/.cache/gsdv-work/g6-p4/shots/tui/<场景>/`（`.txt` 视口文字 + 状态掩码，
  `.ansi` 带颜色）。场景：select（悬停、单击、Shift 单击、Esc）、hover（悬停 + 方向键平移）、collapse-tree（Tab 移光标、
  空格选中、`c` 折叠 / 展开）、collapse-combo。
- orth 路由与斜标签的截图见 §9.8。

### 10.5 有意偏离（新增）

| 偏离 | 理由 |
|---|---|
| 折叠的树节点中间画 `+后代数` | G6 默认不画，折叠后看不出哪里还有收起的子树 |
| 状态外观不画光晕，改用描边 | 见 10.1 |
| `collapse-expand` 每张图一种触发方式（最后一个 behavior 的 `trigger`） | G6 用 `enable` 回调分 combo 配置；回调是 JS |
| 终端不拖元素 | 字符格粗，拖动只平移画布 |

### 10.6 验证

- clippy `-D warnings`：vizgpu、vizcomp、vizshape、graphlayout、diagram、g6、termdiagram、eguidiagram（`gpu,offscreen`）。
- 测试：各 crate 测试通过；eguichart `gpu_parity`（14）与 `interact`（5）在 vizgpu 改动后照常通过（新的着色器分支只在
  图示设的标志位下生效）。
- 稳健性：g6 `robustness` 的每个用例另跑 `g6::interaction`、命中索引 + 状态机（悬停、按下松开、Tab / `c`）、隔一个折叠后
  重新解析布局（64 KiB 以下的输入）；默认用例与语料做种子的 5000 例都通过。

## 11. P5：集成（2026-12-02）

### 11.1 一条路：```` ```g6 ```` 与 ```` ```mermaid ```` 共用集成

| 环节 | 做法 |
|---|---|
| 识别 | `diagram::markdown::is_lang` / `fenced_blocks`（从 mermaid 搬来的围栏扫描）；gsdv 的 `DiagramLang::{Mermaid, G6}`，`MarkdownBlock::Diagram` 带语言 |
| 解析 + 布局（后台） | `gui::diagram::layout_lang(lang, src, ctx, dark)`：同一个后台解析任务、同一个（语言、源码、主题、字体）LRU；g6 额外留下 `G6Model`（源码、`Network`、折叠覆盖、`g6::interaction` 的 behaviors / plugins） |
| `file=` | 同 mermaid / chart：`termchart::source::resolve_file_block`（工作区 / Markdown 目录内、2 MiB、不读 URL、块内不能再写内容），读过的文件交给 `chart_watch`；Live Panel 报同样的错 |
| 状态 | `DiagramViews` 每块一份 app 状态 `DiagramView { browse, graph: vizcomp::graph::State }`，只经 `MarkdownChartCommand::DiagramView` 改（AppEvent）；绘制读副本，`GraphView::set_state` 换入、修订号变了 GPU 状态重建 |
| 绘制缓存 | 同一张表里的 `DiagramCache::{Gpu(GpuDiagram), Graph(GraphView)}`（命中索引、缩略贴图、GPU 场景）。外观键（深浅 + 底色）变了就 `invalidate` 重编译 |
| GUI 画法 | mermaid：`eguidiagram::gpu::show_response`；g6：`graph_view::show_graph`。都是 `ChartGpu::core()` 那个 `VizGpu`；没有设备（软件 adapter、`GSDV_CHART_GPU=0`、设备丢失）或场景没编译好时 CPU |
| 宿主动作 | `DragEnd` / `ToggleCollapse` → `MarkdownChartCommand::DiagramRelayout(RelayoutJob)` → app 编号（只收最新代数）→ 后台 `Network::with_centers` 或 `g6::parse_state(覆盖)` + egui 布局 → `AppEvent::DiagramRelaid` → 换入"重排出的布局"（按解析结果的 `Arc` 认，`file=` / 源码变了作废）。折叠后选中与光标按 id 迁移（`g6::migrate`） |
| TUI | `tui/diagram.rs` 的 `DiagramBlocks` 加 g6 分支：后台 `build_lang`（`g6::parse_state` + 五档 `TermDiagram`），g6 块总是可交互（放得下时视口就是整张图），`termdiagram::interact::GraphBrowse` + `decorate`；折叠记覆盖后重排，视图与选中 / 光标按 id 接上 |
| 焦点 / 路由 | GUI 同 mermaid（Live Panel 的 `DiagramFocus`）；`Options::lock_tab` 让有焦点的图拿到 Tab。TUI 复用 `ChartPointer::route_diagram`：悬停 → `Hover`，单击选中、同格 400ms 内再点是双击；有焦点时 Tab / Shift+Tab / 空格 / 回车 / `c`（只给 g6 块），Esc 清空并释放 |
| 错误 | 同一个错误框，标题 `g6 error`（`file=` 时带文件名），正文 `line L:C · 原因` |

规则沿用 mermaid：无装饰（没有标题栏、按钮、边框；有焦点时的 1px 焦点框是 mermaid 已有的键盘提示），警告只在 chart-check 里报。

### 11.2 静态插件：legend 的字段从哪来

第一性原理：几何 IR 是外观，不该带数据；图例要的"分类 + 颜色 + 标记"只有前端同时知道——分类来自元素的 `data[字段]`
（G6 `nodeField` / `edgeField` / `comboField`：字段名，或返回字段名的回调），颜色来自元素合并后的样式（主题 < 色板 <
数据 < 选项）。所以 `g6::plugins` 在解析末尾把它们算成纯外观的 `NetLegend { items: [(分类, 颜色, 标记)] }`，
`diagram::network::plugins` 只负责摆放（标题在上、图例按 `position` 在四周、hull 在所有元素下面），三个后端（CPU、
GPU、字符格）都画得出来，交互宿主不用再碰数据。分类顺序按 JS `Object.values`（`value::object_key_order`，与色板分组共用）。

- **title**：主 / 副标题（G6 默认 16px 粗体 #1D2129 × 0.9、12px × 0.65、`align`、`spacing`），在内容上方；终端是两行字。
- **legend**：`marker` 按 G6 `markerMapping`（矩形是方块、椭圆是圆……），边是短线；横排按内容宽度（至少 240px / 30 列）
  折行，左右竖排；`titleText` 是粗体首行。终端里标记是彩色的 `● ■ ▲ ◆ ★ ─`。项的顺序与 G6 相同：节点、combo、边。
  交互（G6 legend 插件，`trigger`）：每一项的标记与文字带 `Role::Legend(i)`，项的成员（G6 `fieldMap`）随几何放在
  `Geometry::legend`；`GraphIndex` 先命中图例项（摆在内容外面，不与元素重叠）。状态机（`vizcomp::graph`）：`hover`
  （默认）悬停项时成员 active、移开恢复；`click` 单击切换项，成员并入 / 移出选中集合；`State::legend`（G6
  `selectedItems`）非空时其余项变淡 0.5（G6 `itemMarkerOpacity` / `itemLabelOpacity`）。终端里悬停 / 单击相同，
  键盘模式里 Tab 在节点之后也经过图例项（光标停在项上等同悬停，空格等同单击）。GPU：图例项是"其他"元素，进单独的
  图例槽（只有"变淡"一种样式，借选中位表示），图里的选中 / 激活全局标志不影响它。G6 的 legend 不隐藏元素（隐藏是 G2
  `legendFilter` 的语义），这里也不隐藏。
- **hull**：成员中心的凸包（单调链）向外扩"成员渲染框（节点 ∪ 标签）从中心量出的最大半边长 + `padding`"，`rounded`
  是凸包与圆的 Minkowski 和（15° 一段），`sharp` 是斜接偏移（限 4r）；一个点是圆 / 方，两个点是胶囊 / 矩形
  （G6 `computeHullPath` 的特例）。颜色按 `fillOpacity` / `strokeOpacity` 预混。几何 IR 新增 `Prim::Polygon`
  （闭合、可凹）：egui 填充 + 闭合描边（GPU 经同一份形状编译），字符格给中心落在里面的格子铺底色。标签在轮廓最下面，
  `labelBackgroundFill` 在矢量后端是圆角底，终端改成文字色。

### 11.3 主题

mermaid 的颜色在绘制时跟主题；g6 的颜色在解析时就定了（G6 主题、色板、预混）。options 没写 `theme` 时跟随宿主：
`g6::Overrides::default_dark`，GUI 按当前深浅解析（布局缓存键带上它，切换主题时重新解析打开的文档），Live Panel 按面板
底色判断，TUI 总是深色。写了 `theme` 时以 options 为准。

### 11.4 校验

- `diagram::validate`（feature `term`）：围栏块 → 解析 → 终端排版 → 自检，mermaid 与 g6 共用（节点-边图不做字符格对齐
  自检：斜边是盲文点）；`mermaid::validate` 是薄封装，输出不变；`g6::validate`（默认 feature）同样的接口。
- 位置：`g6::locate`（JSON 指针 → 行列，最小扫描）；警告带指针（`Warnings::push_at`，去重时留第一次的位置）：不认识的
  顶层选项、样式键（选项里或第一个写了它的数据元素）、不支持的行为 / 插件（指向列表里那一项）、不支持的布局、缺 id、
  重复 id、边连到不存在的节点。`parse` 不再对整个 `behaviors` / `plugins` 警告，只报不支持的项。JSON 语法错误本来就有行列
  （去掉 serde 文字里重复的位置）。
- `crates/g6/schema/options.schema.json`（`g6::validate::SCHEMA`）：gsdv 支持范围的 JSON Schema（顶层键封闭；布局、节点、
  边、combo、行为、插件的类型名是枚举；样式开放）。termchart 的 `validate` 示例对 g6 块先做 schema（错误按指针定位到
  文件行号）再做 g6 检查；gsdv 的 `chart-check` 用 g6 自己的检查（与 chart 块不带 schema 一致）。`tests/schema.rs`
  保证 schema 里的类型名解析器都认识。

### 11.5 Skill

gsdv-chart 的 description 写清三种块各自适合什么（数据图 / 流程与时序 / 关系、网络、层级、拓扑），SKILL.md 只加一条
引用；细节在 `graphs.md`（选哪种块、数据、布局怎么选、插件与交互、尺寸、`file=`、检查），`g6.schema.json` 随 skill
安装。gsdv-panel 的块说明与 explain 表加一行。

### 11.6 E2E（截图与产物：`~/.cache/gsdv-work/g6-p5/`）

- TUI：`tests/e2e/third_party/tui_g6.sh` → `tui/`（`.txt` + `.ansi`）：dagre 服务图的标题 / 副标题 / 图例 / hull 标签、
  没有源码与装饰；悬停（强调色）、单击选中（浅蓝底）、Esc 清空；缩进树单击两次折叠（`+2`）/ 展开，Shift+Tab + `c`
  折叠根（`+6`）再展开；错误框 `line 3:29`；宽图浏览（`◂ 224–323/323`）；`file=` 与热重载；chart-check 报
  `line 9, column 3: unknown option` 与 `line 10, column 15: plugin fisheye`；Live Panel md 块里的图点选。
- GUI：原外部窗口脚本 `gui_g6.sh` 已删除，GUI 界面验证改为 `crates/gsdv-gui/tests/*_kittest.rs`（egui_kittest）。
- 回归：`tui_mermaid.sh` 照常通过。

### 11.7 有意偏离与已知限制

| 项 | 说明 |
|---|---|
| legend 没写字段时用这类元素色板的 `field` | G6 没字段时图例为空；色板按字段分了色时图例就是这些颜色的说明 |
| hull `concavity`（凹包）按凸包画、`corner: smooth` 按圆角画（都有警告） | 凸包 + Minkowski 圆角已经读得清；凹包要移植 G6 的 concaveman |
| 标题在内容上方、图例在内容四周（几何的一部分） | G6 画在画布的独立图层上，随视口不动；我们的图会被浏览缩放，放进几何才能一起浏览、终端也有 |
| legend 不可交互（G6 悬停 / 点击图例高亮该类） | 静态插件；需要时由 `NetLegend` 加分类 → 元素下标即可接 `vizcomp::graph` |
| 终端里 g6 块总是占焦点路由（点击即选中） | 放得下的 mermaid 图不可交互；g6 的选中 / 折叠在小图上也有用 |
| GUI 拖动元素：松开时节点回到原位直到后台重排到达（几 ms–几十 ms） | 同 P4 的宿主模型 |
| Live Panel 切换主题后，面板里没写 `theme` 的 g6 图要等面板内容下次变化才换色 | 面板的解析按文本哈希去重，主题不在键里 |

### 11.8 验证

- 测试：vizshape、diagram（`term,egui`）、mermaid、g6（含 release 的 `robustness`、`schema`）、termdiagram、vizcomp、
  eguidiagram（`offscreen,gpu`）；`cargo test --bin gsdv`（634 通过）。
- clippy `-D warnings`：vizshape、diagram、mermaid、g6、termdiagram、vizcomp、eguidiagram（`gpu,offscreen`）、termchart 的
  `validate` 示例；gsdv 改过的文件没有新警告。
- E2E：`tui_g6.sh`、`gui_g6.sh`、`tui_mermaid.sh`（回归）通过。

## 12. P6：示意图动画（2026-12-09）

G6 与 mermaid 共用一套动画：前端把各自的写法翻译成共享 IR，三个画家（eguidiagram GPU、eguidiagram CPU、termdiagram）
只读 IR。库先做（对照、性能关卡），再接入 gsdv。

```text
g6 / mermaid 解析 ──▶ Geometry { keys, flows, pulses, motion }（diagram 布局带上；终端各档按格换算）
                         │
宿主换几何（同一块重写 / 折叠重排 / 拖动松开）──▶ vizshape::tween(旧, 新, Cause) → Tween { from, to, tracks }
                         │                     （后台；from / to 结构相同、按下标一一对应）
     ┌───────────────────┼─────────────────────────────┐
 eguidiagram GPU：两份结构稳定的编译、     eguidiagram CPU：         termdiagram：frame_into + 按格取整、
 按实例配对、vizgpu anim_mix 每帧只写时间   frame_into + 颜色乘透明度  颜色向背景混合、只画视口
                         │
       vizcomp::anim_clock::next_frame → egui request_repaint_after / uiloop wake_at（只是唤醒）
```

### 12.1 IR（vizshape `motion` / `tween`，vizcomp `anim_clock`）

| 类型 | 内容 |
|---|---|
| `Geometry.keys: Keys` | 节点 / 边 / combo 的稳定 id（按 Role 下标）；过渡按它配对，为空时按 Role 下标 |
| `Geometry.flows: Vec<(边, Flow { dash: [实, 空], speed })>` | 边流动；速度单位是几何单位 / 秒，正数从路径起点流向终点 |
| `Geometry.pulses: Vec<(节点, Pulse)>` | `Breathe { period, width, color }`、`Ripple { period, rings, spread, color }` |
| `Geometry.motion: Option<Arc<Motion>>` | `Motion { initial_enter, node / edge / combo: StageEffects }`；`None` = 不过渡 |
| `StageEffects` | 8 个阶段（`Stage`：enter、exit、update、show、hide、collapse、expand、translate）各一个 `Option<Vec<Effect>>` |
| `Effect { fields, part, timing }` | `Fields` 位集（OPACITY、POSITION、SIZE、FILL、STROKE、LINE_WIDTH、PATH、TEXT）、`Part`（All / Key / Label）、`Timing { duration, delay, ease, iterations, alternate }`（毫秒） |
| `Ease` | `Linear`、`Bezier([x1, y1, x2, y2])`、`Penner { family, mode }`；名字与公式照搬 `@antv/g`（`cubic-bezier` 用 G 的闭式解） |
| `tween(from, to, Cause, TweenOpts) -> Option<Tween>` | `Cause::{Initial, Data, Layout, Collapse { target }, Expand { target }}`；`TweenOpts { flatten_curves, corner_radius }`（矢量后端展平曲线，字符格不展平） |
| `Tween { from, to, tracks, total }` | 规范化后的一对几何（同下标同变体、同点数、同文字 / 字体、同形状 / 标记 / 曲线）+ 每图元一条 `Track { delay, duration, ease, alpha: [起, 止], fields, leaving }` |
| `Tween::frame_into(t, out, alpha)`、`snapshot(t)`、`same_structure(a, b)` | 逐帧插值（稳态不分配）；中断时取当前帧（丢掉 alpha < 0.5 与退场图元）作下一次的起点；结构检查 |
| `anim_clock` | `Transition`、`loop_ms`（进程级循环时间，所有图同相）、`next_frame(now, 过渡, 有循环, 可见)`：过渡中 16 ms、只有循环时 33 ms、不可见或没动画 `None` |

规范化规则（`tween_pair`）：

- 配对：有 keys 按种类 + id，同一元素内按"同变体第几个"；装饰 / 标题按出现顺序。结构对不上的图元交叉淡化（旧的插在新的前面、随元素移动）。
- 阶段：两边都有的按原因走 update（Data）/ translate（Layout）/ collapse / expand；新元素 enter（Expand 时从目标中心出来），消失的 exit（Collapse 时收进目标中心）。退场图元插在 `to` 里同种 Role 的最后一个之后，Role 重编号到目标元素之后，keys / flows / pulses / edge_curves 跟着走。
- 没列在 `fields` 里的属性在 `from` 里直接取终点值（G6 也只插值列出的字段）。点数不同时在最长段上插点（保形状）。SIZE 的"近 0"是 `MIN_SCALE = 0.05`（退化图形会改变 GPU 细分的顶点数）。字号不插值：字体不同就交叉淡化。
- `vizshape::curve::flatten` 是 eguidiagram 曲线采样的 f64 逐算法移植（12 组对照在 f32 精度内一致）。

### 12.2 G6 写法 → IR（`g6::{animation, flow, pulse, edge_key}`）

| 写法 | IR |
|---|---|
| 图级 `animation: false` | `motion = None`（过渡全关，首次也不播 enter；流动与循环照常） |
| 图级 `animation: true` / 不写 / `{duration, delay, easing, iterations, direction}` | 作为每条动效的基础时序；合并顺序同 G6：元素默认（1000 ms、`cubic-bezier(.25,.46,.45,.94)`）← 图级 ← 动效自己写的 |
| `node` / `edge` / `combo` 的 `animation: false` | 这一类不过渡 |
| `animation: { <阶段>: false \| 命名动画 \| [{fields, shape, duration, delay, easing, iterations, direction}] }` | 覆盖该阶段，没写的阶段沿用 `Motion::g6_default()`（G6 `themes/base.ts` 的表） |
| 命名动画 | G6 内置 `fade`、`translate`、`path-in`、`path-out`、`node-collapse`、`node-expand`、`combo-collapse`、`combo-expand`；gsdv 扩展 `zoom-in` / `zoom-out`（SIZE + OPACITY） |
| `edge.type: "ant-line"`（官方持久动画示例） | 直线 + `lineDash`（默认 `[10, 10]`）+ 40 px/s |
| 边样式 `flow: true \| 速度 \| {speed, dash} \| false` | gsdv 扩展，任何边类型；数据 / 选项 / 状态样式里都能写，也能是表达式 |
| `node.type: "breathing-circle"` / `"ripple-circle"`（官方示例） | 圆 + `Breathe { 1000 ms, 20 px }` / `Ripple { 5000 ms, 5 环, 25 px }` |
| 节点样式 `breathe` / `ripple: true \| {...}` | gsdv 扩展，任何形状 |
| 元素 id | 数据里的 id；没写 id 的边按 G6 默认 `source-target`，重复加 `#2`、`#3`；在过滤与折叠之前按整个数据数组分配，折叠、`with_centers`、树数据展开后不变 |

不认识的阶段 / 命名动画 / 字段 / 缓动 / 子图形给带行列的警告；schema（`crates/g6/schema/options.schema.json`）收了这些写法。

### 12.3 终端换算（`diagram::motion`）

flows / pulses 的长度与速度除以"每列像素数"（G6 各档 8～16 px / 列，mermaid 固定 8）；虚线段四舍五入、至少 1 格；
光晕宽与外扩至少 1 格。竖直段因此比 GUI 快一倍，换来横竖虚线节奏一致。

### 12.4 画法

| 能力 | GUI（GPU） | GUI（CPU 降级） | 终端 |
|---|---|---|---|
| 过渡 | 后台 tween + 两份结构稳定的编译（`CompileOpts::stable`：不去重点、固定曲线采样、不丢零宽图元、虚线不在 CPU 切段）→ 按实例下标配对、记录取所属图元的 Track；对不上的图元交叉淡化后重编，仍不行整次走 CPU（语料 0 次）；UI 线程每帧写参数 + 一个计算 pass；结束换上目标的静止场景 | `frame_into` + 颜色乘透明度 | `frame_into` 按格取整；颜色向背景混合，框线 / 线 alpha < 0.15、文字 alpha < 0.5 不画（交叉淡化时新旧文字只显示一份）；只画视口 |
| 边流动 | 着色器虚线（vizgpu 线段 `flags` bit6，路径长度 + 颜料表里的虚线记录，`StateGlobal::time`）；静态点线也改走它（实例数不随长度变） | 按相位切虚线 | 每格按沿路径格数算弧长，`(s − speed·t) mod 周期 < 实长` 的格子画线，空段补暗色 `·`（盲文斜线变稀疏），箭头总画 |
| 呼吸 | 圆节点画圆环、其他形状外扩圆角矩形，`anim_mix` 循环（往返）插值宽度 | 同样画环 | 边框色在原色与光晕色之间往返，相位过半换粗线 `┏━┓` |
| 涟漪 | 同上，多环错开外扩淡出 | 同样画环 | 节点外 `╭┄╮` 虚线框外扩淡出，只画在空格上 |
| 时钟 | `next_frame` 交给宿主；`Options.visible = false` 时不推进、不唤醒 | 宿主按 `motion::looping(geom)` 约重绘 | `Animator::next_frame(now, visible)` → uiloop `wake_at` |

**拖动松开不再闪回**：松手后保持被拖元素在落点，直到宿主的重排几何到达，再从"旧几何 + 落点"过渡到新几何
（drag-element 只有边改道，drag-element-force 全图过渡）。`GraphView` 自己设原因（DragEnd → Layout，折叠 / 展开 →
Collapse / Expand），宿主换几何前也可以 `set_cause`。

### 12.5 集成（gsdv GUI / TUI）

| 环节 | 做法 |
|---|---|
| 块身份 | 围栏块 id 按内容算，改了内容 id 就变；GUI `diagram_view::inherit` 与 TUI `pair_blocks` 同一规则：新旧都有的 id 当锚点切段，段内同语言第 k 个新块认回第 k 个消失的旧块。认上的块沿用浏览状态与画家缓存（GUI `GpuDiagram` / `GraphView`，TUI `Animator`），新几何到达就从旧几何过渡；换文档时清空 |
| 触发 | 编辑器改写、`file=` 文件变化、Live Panel 被 agent 更新 → `Cause::Data`；折叠 / 展开（`DiagramRelayout` / TUI 后台重排）→ Collapse / Expand；GUI 拖动松开 → Layout（`GraphView` 自己设，按块缓存、跨帧保留）。首次打开 g6 播 enter（TUI 等块第一次画出来才播），mermaid 不播 |
| 后台 | GUI：tween + 编译在 eguidiagram 后台；TUI：派发构建时把当前画面带给后台，排好新图后按同一块宽度挑档、建好过渡，经 `TuiDiagramBuilt` 送回，UI 线程只 `set_tween`；起点过期时只在两边都 ≤ 2000 个图元时在 UI 线程补建（约 2 ms），否则直接换 |
| 可见性 | 块上一帧真的画出来才算可见（滚出视口、Live Panel 收起、切走 workspace / 文件 / 中心模式都不可见）；GUI 窗口失焦时 `Options.visible = false`。不可见时不推进、不唤醒，没有动画零额外帧 |
| 唤醒 | GUI 经图表已有的 `request_repaint_after`（`ChartRenderContext::wake_at`），CPU mermaid 按 `motion::looping` 约帧；TUI 汇总进 `ChartBlocks::next_frame` → uiloop `wake_at`。只是唤醒，状态变化仍走 AppEvent |

E2E：`tui_diagram_anim.sh`（`~/.cache/gsdv-work/anim/e2e-tui/anim/`）：流动 / 呼吸 / 涟漪在不同时刻字符不同（同屏静止图差 0）；
改写 md 块、更新 Live Panel、折叠都截到与两端都不同的中途帧；不可见时 TUI 输出字节从 6166 B/s 降到 0。`tui_g6.sh`（折叠有动画后
改成等折叠结束）、`tui_mermaid.sh`、`tui_markdown_charts.sh`、`tui_live_panel.sh` 照常通过。GUI 侧的界面验证在
`crates/gsdv-gui/tests/*_kittest.rs`。

### 12.6 性能（release）

| 项 | 数 | 关卡 |
|---|---|---|
| tween 构建（5000 节点 / 10000 边，一半移动、±5% 增删，2.1 万图元） | 折线 25 ms、展平曲线 51 ms；峰值内存 17～25 MB | — |
| `frame_into`（同上，CPU 降级与终端用） | 1.0～1.9 ms / 帧，稳态 0 分配 | — |
| GUI 静止帧，全部边流动 + 200 个呼吸 / 涟漪节点 | UI（`show_graph`）p50 51 µs；回调 prepare p50 63 µs；GPU 6.1 ms | ≤ 80 µs |
| GUI 全图 Layout 过渡 | 后台 267 ms（tween 19 + 两份编译 102 + 上传 37 + 目标静止场景 42）；过渡帧 UI p50 66 µs、prepare + 派发 72 µs；GPU 20 ms（集显，14 万字形顶点占大头） | ≤ 1 ms |
| 终端（同规模，画布 1204×304 格，只画 120×40 视口） | 过渡帧 0.93～1.0 ms；流动 + 呼吸 + 涟漪帧 0.23～0.31 ms；建过渡 29～32 ms；整张静态绘制 8.5～9 ms | 过渡 < 8 ms、流动 < 4 ms |

原 P4 关卡（静止帧 54 µs）照常通过；eguichart 的 `gpu_parity` 14 项、`interact` 5 项不变（vizgpu 新位只在图示里设）。

### 12.7 对照

- GPU / CPU 动画对照（`eguidiagram/examples/gpu_parity --anim 80`，像素差 = 某通道差 > 32 级的占比）：t=0 ≤ 0.07%、t=total ≤ 0.07%、
  中途平均 0.08%～0.72%（最差 4.6%，文字边缘：CPU 在插值位置重新排版、GPU 插值两端已取整的字形顶点）；流动帧 0.11%（最差 0.6%）。
  端点对静止场景 ≤ 0.15%（tween 先展平曲线再裁箭头）。详表见 `docs/vizgpu-design.md`「第三轮」。
- 静止对照（点线改为着色器虚线后）：mermaid 715 张平均 0.050%（之前 0.049%）、最差不变；G6 174 张平均 0.068%。
- 终端：t=0 / t=total 帧与静态 from / to 逐格一致；mermaid 736 + G6 178 个语料的 4445 份几何，新旧静态画法 0 差异、视口画法与整张画完再裁 0 差异。

### 12.8 有意偏离

| 偏离 | 理由 |
|---|---|
| 流动方向统一"正速度 = source → target"；`ant-line` 顺着箭头流 | 官方示例 `lineDashOffset` 从 -20 增到 0，按 Canvas 语义是朝 source 走；流动是用来表达方向的，顺箭头读得清；反向写 `flow: -40` |
| `ant-line` 没写 `lineDash` 也按 `[10, 10]` 画；`breathing-circle` 不需要 `halo: true` | 官方那样是实线 / 没有光晕，看不出在动 |
| 自定义元素类（`ant-line`、`breathing-circle`、`ripple-circle`）当内置类型；另加样式键 `flow` / `breathe` / `ripple` | 官方要写 JS 类注册；JSON 里只能用名字。样式键能用在任何形状 / 边类型上、能按数据逐个写 |
| `zoom-in` / `zoom-out` 命名动画 | G6 没有内置缩放进出场 |
| 一个图元一条轨道：同阶段多条动效时属性取并集、时间段取最早开始到最晚结束、缓动取第一条 | GPU 每实例一条记录；分字段的时序收益小 |
| 过渡不处理 `iterations` / `alternate`；`direction: reverse` 降级成正向并警告；show / hide 不用 | 几何里没有显隐状态；循环只给流动与循环动效 |
| 边的 `sourceNode` / `targetNode` 过渡是旧路径到新路径的形变 | G6 每帧按插值后的节点重算边；形变在两端一致，中途差别小 |
| `ease-in-out` 用 CSS 的单条贝塞尔；只写曲线族的名字（`ease-cubic`）按 d3 习惯 | 与 G 的差 < 0.03；G 不认识这类名字会退成 linear |
| G6 重复的边 id 加后缀，不报错 | 过渡需要稳定 id；报错会让整张图画不出来 |
| 图级 `animation: false` 只关过渡，流动与循环照常 | G6 里持久动画也不受这个开关管 |
| 终端：呼吸用边框色 + 粗线表现、涟漪环数 `min(rings, round(spread) − 1)`、透明度从 1 开始淡 | 字符格没有光晕宽度；5 环挤在 3 格里每格永远有环，看不出在动 |

### 12.9 已知限制

- 过渡中不画呼吸 / 涟漪的环（环属于静止场景，结束后按全局循环时间接着，不跳相位）。
- 过渡结束换回静止场景时箭头附近可能轻跳（曲线先展平再裁箭头）。
- 拖动保持只在当前显示的是静止几何时生效；保持期间连着的边仍在旧位置（同 P4）。
- node-collapse 只动位置不淡出（同 G6），收起的后代在结束时消失；终端里收拢途中子节点标签会挤在一起。
- 不支持：per-datum `animation`、状态切换的动画、作用于 `halo` / `badge` 等子图形的动效（整条丢弃并警告）；mermaid
  `classDef … animation:` 写法。
- 集显上 5000 / 10000 规模的过渡每帧 GPU 约 20 ms（UI 线程不受影响）。
- 集成：没有 GPU 时 GUI 里的 mermaid 只有循环动效、没有过渡；GPU 设备在首次显示后才到时 g6 的 enter 会重播一次；
  折叠后块高度立刻变成新尺寸，过渡中的子节点会被裁掉一截；TUI 宽度变化换档时不过渡（直接换静态画面），放得下的图
  按新图宽度居中，宽度一变旧画面在第一帧会整体横移；TUI 两次重写同时在后台跑时，起点取派发那一刻的画面（可能小跳）。

## 13. minimap 插件（2026-12-14）

之前 `plugins: [{type: "minimap"}]` 只解析成一个没人读的开关，图上只有浏览自带的小地图（图放不下时才出现、浏览后
自动隐藏）。现在按 G6 v5 `plugins/minimap` 实现。

### 13.1 行为（与 G6 一致）

| 项 | G6 | 我们 |
|---|---|---|
| 显示 | 写了插件就常显 | 同；代替浏览自带的小地图（同一张图上只有一个） |
| 容器 | `size`（240×160）、`position`（`parsePlacement`：`x = 比例 × (画布宽 − 宽)`）、`containerStyle`（白底、1px `#ddd`） | 同；CSS 只画 `background` / `backgroundColor` 与 `border` / `borderWidth` / `borderColor` / `borderStyle` |
| 缩略图 | 复制每个元素的主图形（`shape: "key"`，边 → combo → 节点），相机按 `padding` 内缩后等比适应 `getBounds('elements')`，图心对容器中心 | 同一份 GPU 场景用缩略图的视图再画一次（`DiagramPaint::key_shapes_only`：不画文字、文字底色、循环动效的环；同一帧号，vizgpu 分到另一个视图槽）；没有 GPU 时画去掉文字的几何（按几何缓存）。两条路径都是主视图的等比缩小、线宽一起缩（G6 的 `lineWidth` 是世界单位）：GPU 重放主视图档位编好的场景，CPU 按主视图缩放生成形状再整体缩放（`paint::thumbnail_shapes`）；最细线宽下限（缩放 0.6）只按主视图的缩放算一次，不按缩略图的缩放再套一次。适应的是整张几何（标题、图例在里面） |
| 遮罩 | 主视图可见区域换到缩略图上，夹进容器；`maskStyle`（`rgba(0,0,0,0.1)`、1px `#ddd`） | 同 |
| 拖遮罩 | 遮罩跟着指针、夹在容器里，主视图按遮罩实际移动 / 缩略图缩放平移（`translateBy`），不看 behaviors | 同（`vizcomp::minimap_plugin::Layout::drag` → `Nav::Scroll`，不经内容的行为过滤） |
| 点 / 拖容器其余地方、在上面滚轮 | 容器是盖在画布上的 DOM，事件到不了画布：什么也不发生 | 同：容器与遮罩是图之上的两个 egui 区域（后登记的在上面），指针在上面时图不悬停、不点选、不缩放 |
| `delay` | 节流缩略图重绘 | 接受、无效果（每帧取同一份场景，没有延迟） |

分工：选项解析 `g6::minimap`（`Plugins.minimap: Option<Plugin>`）；布局与拖动是 `vizcomp::minimap_plugin`（容器、
`k`、内容原点、夹过的遮罩；纯函数）；egui 的区域、输入与绘制在 `eguidiagram::view`（`Options::g6_minimap`、
`Content::minimap_shapes`），`graph_view` 给出 GPU / CPU 内容；gsdv-gui 的 `configure` 把插件交给控件。AccessKit：容器
`minimap`、遮罩 `minimap viewport`（kittest 按它们找）。

### 13.2 有意偏离

| 偏离 | 理由 |
|---|---|
| 视口装不下 `size` 时等比缩小 | G6 不缩、伸出画布；我们的视口是页面里的一块，伸出去会被裁掉、遮罩拖不到 |
| 深色主题下没写样式时：容器用图的底色与稍亮的边，遮罩是白色 12% | G6 的白底 `#ddd` 是给浅色画布的，深色图上一块白板刺眼（标题插件同样处理） |
| 容器 / 遮罩的边框画在框内 | CSS content-box 的边框在框外，贴边放时会被视口裁掉 |
| `filter`、`shape` 不是 `key` 时警告并忽略 | 都是 JS 回调或子图形名；GPU 一帧只有一份元素状态，缩略图里单独隐藏元素要第二份状态 buffer |
| 缩略图里的元素带当前交互状态（选中、拖动中的位置） | G6 在重绘时克隆当前样式，效果相同；我们每帧都是最新的 |

### 13.3 终端

字符格画得出缩略图（`termdiagram::view` 已有的格子小地图），所以终端不跳过这个插件：写了插件的块默认打开小地图
（`m` 仍然切换），`termdiagram::view::g6_minimap_options` 把插件换成格子选项：一格按 10×20 px（G6 默认 240×160 正好
是终端默认的 24×8 格），`position` 取最近的角，写明的 `containerStyle` 底色 / 边框色与 `maskStyle` 边框色换成小地图的
底、边与可见区域色。点小地图只移动视图，不选中压在下面的元素（同 G6：容器盖在画布上）。跳过 / 不同的只有终端做不到或
没有意义的部分：

| 终端偏离 | 理由 |
|---|---|
| 图放得下视口时不画 | 终端的 g6 块放得下时视口就是整张图（没有缩放），缩略图只会盖住内容、重复一遍 |
| 极端长宽比时是贴边的滚动条 | 等比缩略图细成一行看不出位置（同浏览小地图） |
| 内容按格采样成 `▪` / `■`，不画元素的主图形 | 字符格没有像素 |
| 没写样式时不用 G6 的颜色；带 alpha 的颜色按不透明用 | `#ddd` 的遮罩边在终端里几乎看不见；终端没有半透明 |
| 按下 / 拖动缩略图任何地方都把可见区域移到那里（不只是拖遮罩） | 格子太粗，遮罩常常只有一两格，按准再拖不现实 |

### 13.4 验证

- kittest `gsdv-gui/tests/markdown_g6_minimap_kittest.rs`（wgpu）：Markdown 预览里一张 24 个节点、约 2900px 宽的图，
  不浏览就有 240×160 的 `minimap`，遮罩在里面且比容器窄，像素里有白底与蓝色节点；拖遮罩 80px：遮罩跟着移动、缩略图
  左边的图像素变了（主视图平移）；在容器上遮罩以外的地方拖：遮罩不动。默认走 GPU（标签不是 egui 文字），
  `GSDV_CHART_GPU=0` 走 CPU，两条都过；之后再开另一条路径，两条路径缩略图里边的墨量（每像素边长的暗度和）都接近 G6 的 `1px × k`，且彼此相差不超过约 35%（修之前 CPU 是 GPU 的 7.7 倍）。
- tmux `tests/e2e/third_party/tui_g6.sh`：没写插件的宽图默认没有小地图；写了插件（`maskStyle` 红边）的同一张图不按
  `m` 就有，可见区域是红色；点它不选中元素；键盘模式下 `m` 关掉。

