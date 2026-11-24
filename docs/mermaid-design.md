# Mermaid 图（termdiagram）设计

状态：phase 1 完成（2026-11-24）——解析、布局、终端渲染、校验工具。phase 2 完成（2026-11-24）——egui 渲染器、
Markdown 预览（TUI + GUI）与 Live Panel 集成，见 §11。crate：`crates/termdiagram/`。

## 1. 目标与边界

- 在 Markdown 预览与 Live Panel 里渲染 ```` ```mermaid ```` 块，支持 `flowchart`（及 `graph` 别名）与
  `sequenceDiagram`。
- **不用外部图表 / 布局 / 渲染库**（没有 mermaid-rs、dagre、graphviz、JS 引擎）。解析、分层布局、走线、
  光栅化全部自己实现；核心只依赖 `unicode-width`。
- 与 termchart 同样的原则：终端是第一个后端，只跳过终端物理上做不到的事（字号、曲线、透明度、图标）；
  GUI 后端用同一份几何画矢量图形，保真度更高。
- 语法以 mermaid 官方文档与测试为准；mermaid 的代码一行没有移植（mermaid 是 MIT，只用作参考与语料）。

## 2. 总体架构

```text
src/source.rs      预处理：大小上限、frontmatter（title / config 警告）、%%{init}%% 指令、图类型；行号不变
src/flowchart/     parse.rs（手写扫描器）→ Flowchart AST；layered.rs（Sugiyama 核心）；layout.rs（子图递归、端口、通道走线）
src/sequence/      解析与布局（参与者列、消息行、激活条、便签、片段）
src/geom.rs        几何 IR：Shape / Path / Text，与后端无关
src/metrics.rs     Metrics trait（量文字、节点外框、间距）；CellMetrics（字符格）、PixelMetrics（近似像素）
src/render.rs      IR → 字符格（Grid）；框线方向位合并
src/grid.rs        字符格画布：宽字符、方向位合并成 ┬ ┼ 等
src/check.rs       布局自检（测试、gallery、validate 共用）
src/validate.rs    Markdown 里 mermaid 块的检查（termchart 的 validate 也调用）
src/lib.rs         parse / layout / TermDiagram（按宽度缓存、自动收紧）
```

## 3. 解析

- 手写扫描器，按字符前进，每轮至少前进一个字符（不会死循环），不递归（子图 / 片段嵌套用显式栈），
  所以深度嵌套只会触发上限错误，不会栈溢出。
- 错误（无法继续）：括号 / 引号不闭合、超出上限、不支持的图类型、空图。带行列（按字符计）与 hint。
- 警告（继续渲染）分三类：`Ignored`（能解析但这里不用：click、指令、config、图标）、`Unknown`
  （不认识的行，跳过）、`Degraded`（支持的写法里的不支持取值：未知形状画成矩形、超长标签截断）。
- flowchart 语义与 mermaid 一致的几处：子图"认领"它里面第一次提到的节点（内层先关闭所以内层优先）；
  与子图同名的节点引用改接到子图；`style` 一个不存在的 id 会建出节点；`linkStyle` 按边出现顺序编号
  （`A & B --> C` 展开后的顺序）；下一行以连线开头时接续上一条语句。
- 标签统一成 `text::Label`（行 × 带样式的段）：实体、`<br>`、少量 HTML 标签、Markdown 字符串。

## 4. flowchart 布局

### 4.1 子图递归

每个图（根或子图）单独做一次分层布局，子图在父图里是一个"超级节点"。跨子图边界的边拆成几段：
在子图里从内部端点接到边框上的**端口**，在父图里从端口接到另一端。端口的方向（入口在 rank 起始
一侧，出口在末尾一侧）由父图的分层决定，所以先在父图里分层（只需要节点种类），再递归布局子图得到
尺寸与端口位置，再完成父图的排序与坐标。结果：

- 子图总是把成员框在一起、互不相交（递归结构保证）；
- 子图与外面没有任何边相连时单独布局，用自己的 `direction`，没写时与父图交替（父图 `TB` → `LR`，
  其余 → `TB`，与 mermaid dagre 的 extractor 相同）；有边进出时沿用父图方向（mermaid 也是这样）；
- 代价：子图是原子的，跨子图的环（`three → two → c2 ∈ three`）只能反向一条边，不能像 dagre 那样让
  子图框横跨多层。

### 4.2 分层（`layered.rs`，层坐标系：rank 向下、cross 向右）

1. **去环**：Eades–Lin–Smyth 贪心反馈弧集（反复摘汇点 / 源点，否则摘出度减入度最大者），平手按输入
   顺序，结果确定。
2. **分层**：最长路径，然后把"出边多于入边"的节点往下拉到后继允许的最低层（缩短边，近似网络单纯形）。
   边的最小跨度是 `2 × 长度`：两层真实节点之间总有一层留给**边标签节点**（mermaid / dagre 同样的做法）。
   入口端口固定在第一层之前，出口端口在最后一层之后。
3. **拆长边**：跨多层的边拆成虚拟节点链；有标签的边在链中间放一个带尺寸的标签节点。
4. **交叉最小化**：中位数重心法上下交替扫描（最多 24 轮，连续 4 轮没改进就停）+ 相邻交换，按交叉数
   （树状数组计逆序对）保留最好的排列。
5. **cross 坐标**：每层在"顺序不变、相邻间距 ≥ 最小值"的约束下做加权保序回归（PAV），目标是邻层邻居
   的加权平均；长边链的权重大（拉直）。上下扫描 6 轮 + 一轮双向。字符格下再取整：左边界取整，节点
   cross 尺寸取奇数，使中心落在格子中央（竖线不错位）。

### 4.3 连接点与通道走线（`layout.rs`）

- 每个节点每一侧的连接点按对端位置排序后均匀分布（间距 `port_sep`，避开拐角）；菱形 / 圆形集中在中间；
  字符格左右方向（LR / RL）里节点只有 3 行高，一侧连了多条边的矩形类节点加高到 `2k + 1` 行，尖角
  形状则所有连接点汇到尖上。
- **拉直**：长边的虚拟节点链能整体对齐到起点出口或终点入口（不挤到同层邻居）时就对齐，去掉无谓的弯。
- **通道**：相邻两层之间是一条通道。每段边先竖直离开上层节点，在分配的横向轨道上拐弯，再竖直进入
  下层节点。共享连接点的段合成一个线网；轨道分配用带竖向约束的左边算法（线网 A 的上引脚与 B 的下引脚
  同列时 A 必须在 B 上面，否则竖线会穿过横线；约束成环时打破一个）。通道高度 = 轨道数 + 箭头。
  相邻两个真实节点层之间至少 `rank_gap`。
- 自环画在节点右侧，占下方通道的一条轨道。
- 每个图在层坐标系里排完后按方向变换到屏幕坐标（BT / RL 翻转 rank 轴，LR / RL 交换两轴）；子图的
  内容已经在自己的屏幕坐标里，父图只平移它。

### 4.4 子图框

内容外接矩形（字符格按整格算）加内边距，端口所在的边贴到框上。终端里标题写在上边框上
（`┌── 标题 ──┐`），框至少能放下标题；GUI 里标题在框内顶部（`cluster_pad_top` 留了位置）。

## 5. sequenceDiagram 布局

参与者列按标签宽度定宽，相邻列间距按跨越它们的消息 / 便签 / 自消息的需要加大；消息逐行向下堆叠，
激活条叠在生命线上（嵌套错开），便签与片段框按覆盖的参与者范围定宽，片段可嵌套并在左上角标关键字与
条件，`else` / `and` / `option` 用虚线分隔；`rect` 与 `box` 是背景块；`autonumber` 在消息起点画编号。
细节见 `src/sequence/` 的模块文档。

## 6. 几何 IR（phase 2 的输入）

`Geometry { width, height, prims }`，`prims` 按绘制顺序：背景（子图框、`rect` / `box`）→ 边 → 节点 →
文字。三种图元：

- `Shape { rect, kind, paint, role }`：`kind` 是 `Node(NodeShape)`（约 45 种 flowchart 形状）或
  `Cluster` / `Actor` / `Note` / `Activation` / `Fragment` / `Group` / `Block` / `NumberBadge` 等。
  GUI 按 `rect` 画对应的矢量形状（菱形、圆柱、平行四边形……）。
- `Path { points, stroke, start, end, role }`：正交折线（只有横竖段）；`stroke.kind` 是实线 / 点线 /
  粗线 / 不可见；`start` / `end` 是箭头 / 开放箭头 / 叉 / 圆。**端点落在节点外接矩形的边上**：
  非矩形形状（菱形、圆）需要 GUI 把首尾段裁到真实轮廓上（首尾段都是横或竖，裁剪很简单）。
  GUI 可以把拐角画成小圆角。
- `Text { rect, label, align, font, color, background, role }`：`label` 是多行、带粗体 / 斜体 / 代码段的
  文字；`background` 为真时（边标签、终端里的子图标题）先铺背景再写字。
- `role` 指回解析结果（`Node(i)` / `Edge(i)` / `Cluster(i)` / `Message(i)` …），用于悬停、选中、测试。
- `paint` / `stroke.color` 里是 `style` / `classDef` / `linkStyle` 的颜色，`None` 表示用主题默认色。

**单位**由 `Metrics` 决定。GUI 应实现自己的 `Metrics`：`text_width` 用 egui 的字形测量，`line_height`
用字体行高，`node_box` 决定各形状的内边距（可以参考 `PixelMetrics`），`spacing` 里 `grid = false`。
布局本身与单位无关，所有测试同时在字符格与像素度量下检查不变量。

## 7. 终端渲染

- 三遍：所有形状 → 所有线 → 所有文字。线经过的每一格按"上 / 右 / 下 / 左"方向位与已有框线合并
  （`grid.rs`），所以边接到边框处成为 `┬` `├`，穿过子图框成为 `┼`，与绘制顺序无关；线不会覆盖文字。
- 字形：节点细线框，圆角形状 `╭╮╰╯`，粗线 `━`（`==>`），点线 `┄┆`（`-.->`），菱形 `╱╲<>`，六边形
  `{ }`，平行四边形 / 梯形斜边 `╱╲`，圆柱顶部一条虚线，箭头 `▲▼◀▶`，开放箭头 `^v<>`，叉 `×`，圆 `●`。
- 颜色：`style` / `classDef` 的填充铺背景色（文字自动取对比色），描边色与文字色照用；没写的用主题
  （蓝色节点边框、灰色边、紫色片段），文字默认用终端前景色，深浅背景都可读。
- 适配宽度：`TermDiagram::render(width)` 先舒展、再紧凑间距、再把标签折到 24 / 16 / 10 列；都放不下就
  返回最窄的那档并报告 `needed_width`（宿主横向滚动），不截断、不叠字。每档布局按需计算并缓存。

## 8. 不可信输入

与 termchart 的"不可信 spec 上限"同样的思路（`diag::Limits`）：源码字节、节点、边、序列语句、参与者、
嵌套深度、标签长度、分层图规模（含虚拟节点，防止 `A ---------> B` 这类长边把图撑爆）、字符格总数。
解析是线性的，超限立即返回错误；测试覆盖了 3 000 节点、10 000 层嵌套、6 万行输入都在毫秒级失败。

## 9. 验收

- 语料：从 mermaid 仓库的文档（`flowchart.md`、`sequenceDiagram.md`）、e2e 图例（`e2e/diagrams/`）与
  解析器 / 渲染测试（`*.spec.*` 里的模板字符串）抽取的 785 个 flowchart 与 381 个 sequenceDiagram。
  每个文件按 100 与 60 列渲染，不 panic；布局自检（框不重叠、子图包住成员、边端点在边框上、只有横竖段、
  字符格对齐）零问题。解析错误都来自 mermaid 自己"应当报错"的测试用例。
- 单元测试：每个语法特性、布局不变量（四个方向的层序、无重叠、边接边框、子图包含成员、轨道不重叠、
  确定性）、上限。
- 性能关卡：`tests/perf_gates.rs`（release）：200 节点 flowchart、300 条消息 sequenceDiagram 布局 < 50ms。

## 10. 已知限制

- 子图是原子的（见 4.1），跨子图的环会多出向上的边；mermaid 用 dagre 的复合图可以让子图横跨多层。
  同理，两个兄弟子图之间的边（`c1 ∈ three → a2 ∈ one`）把目标子图整体压到下一层，而 mermaid 让两个子图
  并排、边从侧面进去（语料 flowchart/098）。要做到需要多层的超级节点加侧面端口，或者复合图分层，留给以后。
- 边总是正交折线；mermaid 默认是 basis 曲线。GUI 可以在拐角处画圆角。
- 交叉最小化是启发式的，复杂图可能比 dagre 多几个交叉。
- 终端里非矩形形状是近似的（菱形是带尖角的框，圆是圆角框加括号）。

## 11. phase 2：GUI 渲染与集成

### 11.1 GUI 渲染（`src/gui/diagram.rs`）

- `EguiMetrics`：`text_width` 用 egui 字形测量（与预览正文同一字族，按字符串缓存），行高、间距与形状内边距
  沿用 `PixelMetrics`（`grid = false`，1 单位 = 1pt）。flowchart 标签按 200pt 自动折行（mermaid 的
  `wrappingWidth`）。
- 轮廓：`termdiagram::outline::node_outline` 给每种形状一个多边形（加叠层与装饰线），绘制与裁剪共用；
  `clip_edges` 沿首 / 尾段把端点推进到真实轮廓上，并去掉端点旁几个单位的小台阶（子图边框端口与节点
  连接点错开）。只给矢量后端用，字符格后端仍要求端点在外接矩形上。
- 绘制：凸多边形交给 egui，凹多边形耳切三角化（边由描边盖住）；正交边拐角画小圆角，箭头 / 开放箭头 /
  叉 / 圆按末段方向画，线收短到箭头底边；虚线用 `Shape::dashed_line`；子图标题盖住穿过它的边；
  序列图的小人 / boundary / control / entity、激活条、便签、片段标签页、自动编号圆点。颜色由主题派生
  （白 / 深色表面、`#2563EB`、浅边框），`style` / `classDef` / `linkStyle` 的颜色照用。只画与裁剪区
  相交的图元。没有做悬停提示。

### 11.2 Markdown 与 Live Panel 集成

- GUI：`markdown_preview::parse` 把 ```` ```mermaid ```` 围栏变成 `MarkdownBlock::Diagram`；同一个后台
  解析任务（`MarkdownParsed`、`DocumentLoaded`、Live Panel 的 `ParseMarkdown`）随后调用
  `markdown_diagram::layout_blocks` 完成解析 + 布局，结果随 blocks 回到 UI 线程。UI 线程从不解析或布局；
  编辑后随重新解析刷新。布局与宽度、主题无关（按宽度整体缩放，主题只影响绘制），所以按（源码、字体）
  缓存（64 项 LRU），只改其他段落时直接复用。宽度不够时整体缩小，字号不小于 10pt，再窄就横向滚动。
- TUI：`src/gui/tui/diagram.rs`，挂在 `ChartBlocks` 上，与 chart 块共用同步、围栏块钩子与指针路由。
  后台算好全部几档终端排版（`AppEvent::TuiDiagramBuilt`），测量按块宽度挑第一档放得下的；都放不下时用最窄
  的一档、下面一行滚动提示，点击获得焦点后 `←` / `→` 或拖动横向滚动（滚轮仍滚动预览）。栅格按档位缓存，
  绘制只拷贝可见行。TUI 只有深色配色。
- 错误：解析错误画内联错误框（"mermaid error"，块内 `line:col` 与 hint）；警告只由 `chart-check` /
  `validate` 报告（`gsdv chart-check` 现在同时检查 ```` ```mermaid ```` 块，行号是文件里的行）。
- 没有做 `file=x.mmd`：GUI 的布局在 Markdown 后台解析里完成，那里没有文档路径与文件观察；需要时再接
  chart 的文件引用解析器。
- Live Panel：图就是 Markdown 围栏块，放在 `md` 块里即可（TUI 与 GUI 都有测试）。没有加单独的
  `diagram` 块类型，理由见 `docs/live-panel-design.md` §12。

### 11.3 性能（release）

| 场景 | 耗时 |
|---|---|
| 200 节点 flowchart，GUI 后台解析 + 布局（egui 字形测量） | ≈ 22 ms（后台线程） |
| 同上，每帧生成形状：视口 1200×900 / 整张图 | ≈ 0.13 ms / 0.7 ms |

`src/gui/diagram_test.rs` 的 `flowchart_200_lays_out_in_the_background_and_paints_cheaply` 打印这些数字并设
宽松上限。
