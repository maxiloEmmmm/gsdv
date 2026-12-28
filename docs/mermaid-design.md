# Mermaid 图（mermaid → diagram → termdiagram / eguidiagram）设计

状态：phase 1 完成（2026-11-24）——解析、布局、终端渲染、校验工具。phase 2 完成（2026-11-24）——egui 渲染器、
Markdown 预览（TUI + GUI）与 Live Panel 集成，见 §11。库优先轮（2026-11-25）——GUI 渲染器搬进
`crates/eguidiagram`（带离屏 PNG）、mermaid 参考图对照工具、复合子图布局、曲线边、mermaid 默认度量与配置、
随机输入稳健性测试，见 §12。crate 分层见 §13。

## 1. 目标与边界

- 在 Markdown 预览与 Live Panel 里渲染 ```` ```mermaid ```` 块，支持 `flowchart`（及 `graph` 别名）与
  `sequenceDiagram`。
- **不用外部图表 / 布局 / 渲染库**（没有 mermaid-rs、dagre、graphviz、JS 引擎）。解析、分层布局、走线、
  光栅化全部自己实现；核心只依赖 `unicode-width`。
- 与 termchart 同样的原则：终端是第一个后端，只跳过终端物理上做不到的事（字号、曲线、透明度、图标）；
  GUI 后端用同一份几何画矢量图形，保真度更高。
- 语法以 mermaid 官方文档与测试为准；mermaid 的代码一行没有移植（mermaid 是 MIT，只用作参考与语料）。

## 2. 总体架构

crate 分层与依赖见 §13.1；下表是各职责现在所在的文件（最初都在 `crates/mermaid` 一个 crate 里）。

```text
mermaid/src/source.rs           预处理：大小上限、frontmatter（title / config 警告）、%%{init}%% 指令、图类型；行号不变
mermaid/src/flowchart/          parse.rs（手写扫描器）→ Flowchart 模型；shapes.rs（形状表）、edge_id.rs、flow.rs（边流动）
mermaid/src/sequence/           序列图解析
mermaid/src/validate.rs         Markdown 里 mermaid 块的检查（termchart 的 validate 也调用；通用部分在 diagram/validate.rs）
diagram/src/flowchart/          图模型；layout.rs（子图：原子递归 / 复合展开，调用 graphlayout 分层与通道走线）
diagram/src/sequence/           序列图模型与布局（参与者列、消息行、激活条、便签、片段）、check.rs（布局自检）
diagram/src/metrics.rs          LayoutMetrics（间距、形状尺寸）；CellLayout（字符格）、PixelMetrics / Measured（像素）
diagram/src/check.rs            flowchart 布局自检（测试、gallery、validate 共用）
diagram/src/term.rs             TermDiagram（feature term：按宽度缓存、自动收紧）
diagram/tests/perf_gates.rs     性能关卡
graphlayout/src/layered.rs      Sugiyama 核心；layered/compound.rs（复合图分层、排序、坐标）、layered/channel.rs（通道走线）
vizshape/src/geom.rs            几何 IR：Shape / Path / Text，与后端无关（diagram::geom 重导出）
vizshape/src/metrics.rs         文字度量 Metrics trait
termdiagram/src/render.rs       IR → 字符格（Grid）；框线方向位合并
termdiagram/src/grid.rs         字符格画布：宽字符、方向位合并成 ┬ ┼ 等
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

### 4.1 子图：原子与复合

与 mermaid（dagre-wrapper）同样的语义，先把每个子图分成两类：

- **原子子图**：没有边跨过它的边框（没有"一端在里面、一端在外面"的边；接在子图本身的边不算）。
  单独递归布局，用自己的 `direction`，没写时与所在的图交替（`TB` → `LR`，其余 → `TB`，与
  mermaid 的 extractor 相同），在所在的图里是一个超级节点；接在它本身的边连到框上。
- **复合子图**：有边跨过边框。成员留在所在的图里一起分层（方向跟所在的图，子图自己的
  `direction` 不生效，mermaid 也是这样），子图框横跨成员所在的层。于是两个兄弟子图之间的边
  （语料 flowchart/098 的 `c1 ∈ three → a2 ∈ one`）不会把 `one` 整个压到下一层：两个子图并排，
  c1 与 a1 同层，边在通道里从侧面进 `one`；跨子图的环也只是普通的环。

`layout.rs` 对根与每个原子子图各做一次布局，复合子图展开成成员并记成分组（`layered::Group`）。
复合图的分层（`layered/compound.rs`，自己实现的 dagre 式复合布局）：

1. **分层**：加虚拟的根与每个子图的上 / 下边框节点（dagre 的 nesting graph）：`上边框 → 成员 →
   下边框`，嵌套子图一层套一层。真实边的最小跨度放大到 `S = 2D + 2` 层（D 是最大嵌套深度），使任意
   两层真实节点之间有固定的槽位：D 个下边框、1 个标签、D 个上边框。最长路径之后把子图上边框往下拉到
   紧贴成员，删掉没用到的边框槽位。所以子图框的上 / 下边框各有自己的一层，框外的通道与框内的通道
   互不混杂。没有复合子图时与普通分层完全相同。
2. **长边的虚拟节点**按 dagre 的 parentDummyChains 归属到经过的子图（还在子图的层范围内就算在里面）。
3. **排序**：每个子图在它的每一层都有左 / 右边框节点。每层按子图树分级排序：子图整体以成员重心的
   平均值参与父级排序、内部递归排序，所以成员在每层连续、边框在两端；兄弟子图之间用一个全局顺序
   （每轮扫描后按成员重心更新，变了就把所有层按新顺序重排），保证跨层的左右关系一致；相邻交换只在
   同一子图的两个节点之间做。初始顺序按节点第一次出现的顺序（与 mermaid 一致，先出现的靠左）。
4. **坐标**：同一子图的左边框（右边框）在所有层上是同一个变量，每层相邻节点的间距与子图的最小宽度
   （标题）构成一张约束 DAG。逐层 PAV 扫描（同普通坐标）与 VPSC 的 satisfy 投影（Dwyer 等 2005：按
   拓扑序把违反约束的块合并，块位置取期望位置的加权平均；子图边框期望紧贴成员）交替 6 轮，最后按
   拓扑序补一遍约束。字符格在约束图上取整（左边界取整后只往右推），所以边框跨层严格对齐。
5. **框与边**：框的 cross 范围是左右边框，rank 范围从上边框层的顶到下边框层的底；边框层的高度加上
   里侧通道不小于内边距，外侧通道至少留 `rank_gap / 2`。左右方向标题沿 rank 方向写，框不够长时加长
   下边框层。接在复合子图本身的边（`three --> two`）与 mermaid 一样接到子图里的一个锚点成员上（优先
   直接成员里最先出现的节点）参与分层，画的时候在子图边框处截断。

选这个方案而不是"跨多层的超级节点 + 侧面端口"：后者仍要在父图里知道子图内部每一层的位置，侧面端口
需要在层内（不是通道里）走线，与现有的通道走线不兼容；复合图把所有走线都留在通道里，原有的通道、
拉直、取整都直接可用，不变量（框不重叠、框包住成员、非成员不在框里）由排序与约束 DAG 保证。

### 4.2 分层（`layered.rs`，层坐标系：rank 向下、cross 向右）

1. **去环**：Eades–Lin–Smyth 贪心反馈弧集（反复摘汇点 / 源点，否则摘出度减入度最大者），平手按输入
   顺序，结果确定。
2. **分层**：最长路径，然后把"出边多于入边"的节点往下拉到后继允许的最低层（缩短边，近似网络单纯形）。
   边的最小跨度是 `2 × 长度`：两层真实节点之间总有一层留给**边标签节点**（mermaid / dagre 同样的做法）。
   有复合子图时见 4.1。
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

原子子图：内容外接矩形（字符格按整格算）加内边距；复合子图见 4.1。终端里标题写在上边框上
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
  粗线 / 不可见；`start` / `end` 是箭头 / 开放箭头 / 叉 / 圆 / 半箭头（序列图 `-|\` `-\\`）。
  矢量后端按 `Geometry::curve`（与单条边的 `edge_curves`）把 flowchart 边的顶点当控制点画曲线，见 §12.3。**端点落在节点外接矩形的边上**：
  非矩形形状（菱形、圆）需要 GUI 把首尾段裁到真实轮廓上（首尾段都是横或竖，裁剪很简单）。
  GUI 可以把拐角画成小圆角。
- `Text { rect, label, align, font, color, background, role }`：`label` 是多行、带粗体 / 斜体 / 代码段的
  文字；`background` 为真时（边标签、终端里的子图标题）先铺背景再写字。
- `role` 指回解析结果（`Node(i)` / `Edge(i)` / `Cluster(i)` / `Message(i)` …），用于悬停、选中、测试。
- `paint` / `stroke.color` 里是 `style` / `classDef` / `linkStyle` 的颜色，`None` 表示用主题默认色。
- 图级字段：`curve`、`edge_curves`、`theme`（图里写的主题名）、`theme_variables`（`themeVariables` 颜色），
  来自 frontmatter `config:` 与 `%%{init}%%`（§12.4）。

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
- 性能关卡：`crates/diagram/tests/perf_gates.rs`（release）：200 节点 flowchart、200 节点 / 20 子图的复合图、300 条消息
  sequenceDiagram 布局 < 50ms。
- 稳健性：`crates/mermaid/tests/robustness.rs`（release）：种子变异 + 随机记号串，不 panic、单例 < 250ms、输出有界（§12.6）。
- 与 mermaid 的保真度：`eguidiagram` 的 `compare` 对照（§12.2）。

## 10. 已知限制

- 复合子图（4.1）的排序是启发式的：兄弟子图的左右顺序、节点与子图交错的位置常与 mermaid 不同
  （例如 flowchart/098 里原子子图 `two` 的位置）；边可能在通道里横穿一个与它无关的子图（两端在子图
  两侧的不同层时）。接在复合子图本身的边接到锚点成员上再截断，边可能从侧面而不是底边出来，与
  mermaid 一样取决于锚点。复合子图的标签节点可能落在截断点之内（接在子图本身且带标签的边）。
- 原子子图的方向规则按 mermaid 源码（与所在的图交替）；mermaid 实际渲染里没有内部边的子图有时仍
  按父图方向横排（语料 192、517），没有跟。
- 边的走线是正交通道（字符格需要）；GUI 把同一组顶点按 `basis` 画成曲线（§12.3），所以曲线形状与
  mermaid（dagre 的点 + d3 basis）相近但不相同；边端点按侧边均匀分布，mermaid 是朝节点中心汇聚。
- 序列图的消息前缀 `wrap:` 只去掉前缀、不单独折行（`sequence.wrap` / `%%{wrap}%%` 整图折行是支持的）。
- 交叉最小化是启发式的，复杂图可能比 dagre 多几个交叉。
- 终端里非矩形形状是近似的（菱形是带尖角的框，圆是圆角框加括号）。

## 11. phase 2：GUI 渲染与集成

### 11.1 GUI 渲染（现在在 `crates/eguidiagram`，见 §12.1；gsdv 的 `crates/gsdv-gui/src/workspace/diagram.rs` 只接主题与缓存）

- `EguiMetrics`：`text_width` 用 egui 字形测量（与预览正文同一字族，按字符串缓存），行高、间距与形状内边距
  沿用 `PixelMetrics`（`grid = false`，1 单位 = 1pt）。flowchart 标签按 200pt 自动折行（mermaid 的
  `wrappingWidth`）。
- 轮廓：`eguidiagram::outline::node_outline` 给每种形状一个多边形（加叠层与装饰线），绘制与裁剪共用；
  `clip_edges` 沿首 / 尾段把端点推进到真实轮廓上，并去掉端点旁几个单位的小台阶（子图边框端口与节点
  连接点错开）。只给矢量后端用，字符格后端仍要求端点在外接矩形上。
- 绘制：凸多边形交给 egui，凹多边形耳切三角化（边由描边盖住）；边按 `curve` 画曲线（§12.3），箭头 / 开放箭头 /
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
- TUI：`crates/gsdv-tui/src/workspace/tui/diagram.rs`，挂在 `ChartBlocks` 上，与 chart 块共用同步、围栏块钩子与指针路由。
  后台算好全部几档终端排版（`AppEvent::TuiDiagramBuilt`），测量按块宽度挑第一档放得下的；都放不下时用最窄
  的一档、下面一行滚动提示，点击获得焦点后 `←` / `→` 或拖动横向滚动（滚轮仍滚动预览）。栅格按档位缓存，
  绘制只拷贝可见行。TUI 只有深色配色。
- 错误：解析错误画内联错误框（"mermaid error"，块内 `line:col` 与 hint）；警告只由 `chart-check` /
  `validate` 报告（`gsdv chart-check` 现在同时检查 ```` ```mermaid ```` 块，行号是文件里的行）。
- `file=x.mmd` 与浏览：见 §17（第六轮，集成）。
- Live Panel：图就是 Markdown 围栏块，放在 `md` 块里即可（TUI 与 GUI 都有测试）。没有加单独的
  `diagram` 块类型，理由见 `docs/live-panel-design.md` §12。

### 11.3 性能（release）

| 场景 | 耗时 |
|---|---|
| 200 节点 flowchart，GUI 后台解析 + 布局（egui 字形测量） | ≈ 22 ms（后台线程） |
| 同上，每帧生成形状：视口 1200×900 / 整张图 | ≈ 0.13 ms / 0.7 ms |

`crates/gsdv-gui/src/workspace/diagram_test.rs` 的 `flowchart_200_lays_out_in_the_background_and_paints_cheaply` 打印这些数字并设
宽松上限。

## 12. 库优先轮：独立的 GUI 渲染、对照与保真度

### 12.1 `crates/eguidiagram`

GUI 渲染器（形状轮廓、边裁剪、箭头、文字、配色）从 gsdv 的 `crates/gsdv-gui/src/workspace/diagram.rs` 搬进兄弟 crate
`crates/eguidiagram`，与 termchart / eguichart 的分法一样。理由：termdiagram 的核心保持只依赖
`unicode-width`（TUI、校验工具、chart-check 都用它，不该被 egui 拖着编译）；egui 的版本只在一个 crate 里
约束；可选 feature 在工作区里会被特性合并悄悄打开，兄弟 crate 没有这个问题。

- `Style`（配色 `Palette` + 字族 + 字号）、`EguiMetrics`（egui 字形测量）、`layout()`（解析 + 布局 +
  `clip_edges`）、`paint()` / `shapes()`、`curve::sample()`。
- `Palette::mermaid_default()` 与 mermaid 默认主题一致，`mermaid_named()` 近似 neutral / forest / dark / base；
  `Palette::from_base()` 由宿主主题派生（gsdv 用它）。`themeVariables` 总是覆盖；图里的主题名只在
  `Style::follow_diagram_theme` 时生效（gsdv 关掉，跟随应用主题）。
- feature `offscreen`：真 egui 上下文跑一帧 → epaint 细分 → 软件光栅（移植自 eguichart）→ PNG；
  `Offscreen::with_mermaid_fonts()` 加载 Trebuchet MS（mermaid 默认字体）与 CJK 回退。
- gsdv 只保留：主题 → `Style`、后台布局缓存、错误框文字。

### 12.2 对照方法（`crates/eguidiagram/examples/compare.rs`）

- 参考图：`crates/mermaid/tools/mermaid-ref/render-refs.sh` 用固定版本的 mermaid CLI
  （`@mermaid-js/mermaid-cli` 11.12.0 + mermaid 11.17.2，默认主题，deviceScaleFactor 1，`useMaxWidth`
  关掉所以 1 个 SVG 单位 = 1px）调用 CLI 自己的 `renderMermaid()` 出 PNG 与 SVG，再在同一个 Chromium 里
  从 SVG 抽结构：节点 / 子图 / 参与者 / 便签 / 激活条 / 片段框、边 / 消息 / 生命线的路径采样点、每个文字块
  的内容与字形外接框。缓存在 `~/.cache/gsdv-work/mermaid/ref/{flowchart,sequence}/`，可续跑；语料由 `crates/mermaid/tools/corpus.sh` 生成（固定 mermaid 提交，幂等）。
- 我们这边：同一份源码用 mermaid 默认字体与配色离屏渲染（同样 1 单位 = 1px），几何里抽同样的结构
  （边按实际画的曲线采样）。
- **容差分（结构级）**：先按两边全部元素的外接框对齐（每轴缩放 + 平移），再用按内容配对的文字中心做
  每轴最小二乘精调；然后逐类贪心配对：文字按内容（只比字母数字）+ 距离，框按 IoU，线按对称倒角距离。
  元素误差：框 `1 − IoU`，文字 / 线 `min(1, 距离 / τ)`（τ = 0.1·√(宽·高)，限制在 20～120px），缺失或多余
  算 1；分数是全部元素的平均误差。对整体缩放与字体细节不敏感，对布局结构（层、顺序、子图位置、
  边的走向）敏感。
- **严格分（像素级）**：两张图各自裁到墨迹外接框、左上对齐，逐像素灰度差 / 墨迹量（eguichart 的严格分）；
  另给 2px 邻域的像素容差分作参考。
- 分桶：按源码特性（方向、子图 / 多子图 / 嵌套 / 跨子图边、形状、边样式、边标签、样式、配置；序列图的
  片段、便签、激活、自动编号、box、create/destroy、小人类参与者、特殊箭头、rect）。报告给每桶的
  mean / median / p90、最差 N 个、我们报错 / panic 的文件；`--baseline` 给前后对比；`--shots` 出
  参考 | 我们 | 叠加 的拼图。
- "之前"的分数用同一个对照程序配上改动前的库（7b64cce，`--curve rounded` 即 phase 2 的画法）算出。

### 12.3 曲线

`Geometry::curve` 默认 `Basis`（mermaid 默认），由 `flowchart.curve` 配置、`linkStyle … interpolate` 与
`e1@{ curve: … }` 改写；矢量后端（`eguidiagram::curve`）把边的顶点当控制点采样：`basis`（d3 的均匀
三次 B 样条，起止于首尾点）、`linear`、`step*`、平滑族（cardinal / catmullRom / natural / monotone / bump
统一画成 Catmull-Rom）、`rounded`（phase 2 的正交圆角）。箭头方向仍由末段决定（B 样条在端点与末段相切）。
走线本身仍是正交通道，字符格后端不受影响。

### 12.4 mermaid 默认度量与配置

- `PixelMetrics` 用 mermaid 的默认值（按 16px 字号缩放）：节点间距 / 层间距 50；`padding` 15 决定各形状尺寸
  （矩形 文字+60 × 文字+30，圆角矩形 +30 × +30，菱形 边长 = 宽 + 高 + 30，圆 直径 = 宽 + 15，圆柱、六边形、
  体育场、平行四边形按 mermaid 的公式）；序列图参与者框至少 150 × 65（小人类参与者占同宽的列），
  `actorMargin` 50，消息间距与 mermaid 的 54px 节奏一致，消息撑开的列距再加一个 `actorMargin`。
- 配置：frontmatter `config:`（YAML 子集）与 `%%{init: …}%%`（宽松 JSON：单引号、裸键、尾逗号）摊平成
  `a.b.c`，指令覆盖 frontmatter。解释的键：`flowchart.curve` / `nodeSpacing` / `rankSpacing` /
  `wrappingWidth`，`sequence.mirrorActors` / `actorMargin` / `messageMargin` / `width` / `height` / `wrap`，
  `theme`，`themeVariables.*`（颜色与 `fontSize`）。与渲染无关的键（`securityLevel`、`htmlLabels`、外边距……）
  静默接受；其余（`look`、`layout`、`fontFamily` 等）汇成一条警告。间距类配置只用于像素度量。
- 序列图：半箭头 `-|\` `-|/` `-\\` `-//`（及反向、点线）画成半个实心 / 线状箭头（终端用 `◥◢◤◣╱╲`）；
  中心连接 `A()->>()B` 接到生命线中心并画圆点；`destroy` 的参与者在销毁处画框（mermaid 一样），生命线到框为止；
  box 标题居中、填充用原色。
- flowchart：一个顶层子图的 id 在另一个子图里被提到时，成为那个子图的子图（mermaid 的语义）。

### 12.5 分数（mean error %，越小越好；1117 个 mermaid 接受的语料文件）

| 桶 | n | 容差 前 → 后 | 严格 前 → 后 |
|---|---|---|---|
| flowchart:all | 755 | 36.4 → 29.8 | 76.9 → 60.8 |
| flowchart:subgraph | 184 | 63.0 → 48.8 | 86.4 → 77.9 |
| flowchart:subgraph-cross-edges | 121 | 70.7 → 50.1 | 87.2 → 78.7 |
| flowchart:subgraph-multi | 118 | 72.3 → 54.3 | 88.1 → 80.3 |
| flowchart:subgraph-nested | 30 | 61.1 → 42.2 | 85.3 → 80.3 |
| flowchart:dir-LR | 188 | 38.6 → 26.8 | 78.5 → 57.1 |
| flowchart:shapes | 348 | 37.3 → 33.5 | 76.4 → 65.6 |
| flowchart:edge-styles | 66 | 27.0 → 14.9 | 78.7 → 53.3 |
| flowchart:edge-labels | 178 | 36.8 → 32.0 | 81.9 → 71.6 |
| flowchart:config | 336 | 53.2 → 45.2 | 82.7 → 71.9 |
| sequence:all | 362 | 35.4 → 28.1 | 91.7 → 71.0 |
| sequence:actors | 106 | 39.0 → 35.1 | 92.0 → 83.6 |
| sequence:fragments | 66 | 38.5 → 33.6 | 92.9 → 73.2 |
| sequence:notes | 97 | 38.5 → 33.6 | 91.0 → 78.7 |
| sequence:box | 14 | 48.3 → 31.8 | 79.9 → 34.4 |
| sequence:create-destroy | 12 | 54.3 → 29.6 | 94.8 → 85.5 |

所有桶都在两档分数上改进（完整表见 `compare` 的 `report.md`）。严格分整体偏高是预期的：像素级任何
几个像素的错位都算差，它主要用来看趋势。语料 1166 个文件：0 panic；我们只在 3 个 mermaid 自己也拒绝的
输入上报错；mermaid 拒绝而我们接受的有 46 个（多是 mermaid 12 的新语法或故意写错的测试）。

### 12.6 稳健性与性能

- `tests/robustness.rs`（release，同 perf_gates 的模式）：内置种子（加 `TERMDIAGRAM_FUZZ_CORPUS` 目录下的
  全部 `.mmd`），确定性的变异（删 / 复制 / 交换片段、插入语法记号、随机字符、深嵌套、超长行与长链）与
  纯随机记号串；每例解析、字符格与像素布局、终端 100 / 60 列渲染；断言不 panic、单例 < 250ms、几何有限
  且有界、字符格数不超上限。默认 4000 例 ≈ 2.6s；以语料为种子 20 000 例 ≈ 4.5s，最慢一例 ≈ 44ms。
  它找到并修掉了一个 panic（实体解码在多字节字符中间切片）。
- perf gates（release）：200 节点 flowchart ≈ 14ms，200 节点 / 20 子图复合图 ≈ 32ms，300 条消息序列图
  ≈ 0.4ms，都 < 50ms。

### 12.7 剩下的差距（按分数影响排序）

1. 复合子图的兄弟顺序与节点 / 子图交错位置（subgraph 桶仍是最差的一组，flowchart/098 里 `two` 在左边）。
2. 配置里的 `layout: elk`、`look: handDrawn` 等不支持的渲染选项（config 桶）。
3. 边端点不朝节点中心汇聚、曲线控制点来自正交通道而不是 dagre 的点。
4. 图标 / 图片形状（`icon:` / `img:`）只画文字；mermaid 12 的新语法在参考版本里被拒绝。
5. 序列图消息的 `wrap:` 前缀；小人类参与者图形尺寸与 mermaid 略有差别。

## 13. Architecture direction (agreed 2026-11-25)

**已完成（2026-11-30）。** 纯重构，输出逐字节不变（见下面"重构验证"）。下面先是原来商定的方向，最后是落地的 crate 图。

**分层：**

1. **前端**（语言 → 图模型）：
   - `mermaid`（flowchart、sequence）
   - 以后加 `g6`（G6 的 JSON spec：nodes / edges / combos）
2. **`diagram`**：共享的图模型（节点、边、clusters / combos、序列图模型）、几何 IR、文字度量 `Metrics` trait。
   序列图布局放在这里，因为它不是图布局。
3. **`graphlayout`**：纯布局算法，不渲染、只依赖 std：现在是分层（dagre 式）+ 复合子图；以后加 force、
   radial、circular、concentric、grid 与树布局（compactBox、dendrogram、indented、mindmap），对应 @antv/layout。
4. **后端**：只画几何 IR，不认识 mermaid 或 G6：
   - `termdiagram`：TUI 字符格
   - `eguidiagram`：egui 矢量与离屏 PNG

**关系：**

- G2（termchart / eguichart）是兄弟，与 AntV 一样。
- mermaid 的 pie / xychart / quadrant / sankey 如果以后支持，应当映射成 G2 spec，而不是在 `diagram` 里重写。
- G6 的交互（拖拽、缩放、折叠、小地图）属于后端，复用 eguichart P7 的交互思路。

**重叠：**

| mermaid | G6 | 关系 |
|---|---|---|
| flowchart | graph + dagre 布局 | 共享模型 + 分层布局 |
| subgraph | combo | 共享 |
| state / class / ER | node-link | 部分重叠 |
| mindmap | mindmap / 树布局 | 共享 |
| sequence、gantt、timeline、gitgraph | — | 只有 mermaid |
| — | force / radial / circular / concentric / grid、数据映射、大图、交互 | 只有 G6 |

**什么时候用哪个：** mermaid 用来快速用文字写一张图（文档、解释）；G6 用于数据驱动、大规模或需要交互的图。

### 13.1 落地的 crate 图（2026-11-30）

```text
graphlayout   std      分层（Sugiyama）+ 复合子图 + 通道走线；Graph → Layout trait → Positions（LayeredLayout）
vizshape      std      几何 IR（Geometry / Prim / Symbol / Curve）、文字度量 Metrics trait、颜色与样式、Label
diagram       ← graphlayout, vizshape, unicode-width
                       图模型（flowchart / sequence）、flowchart 布局胶水、序列图布局、LayoutMetrics
                       （CellLayout / PixelMetrics / Measured）、标签标记与折行、配置、诊断与上限、布局自检
              feature term → termdiagram：TermDiagram（按宽度收紧排版）
              （egui 布局在 eguidiagram::layout：egui 字形测量 + 裁边）
mermaid       ← diagram（feature validate → diagram/term）
                       源码预处理、frontmatter / %%{init}%% 映射、flowchart 与序列图解析、Markdown 块、validate
termdiagram   ← vizshape, unicode-width       字符格绘制、CellMetrics（vizshape Metrics）
eguidiagram   ← diagram, vizshape, egui, unicode-width
                       egui 布局（layout::layout）、绘制、EguiMetrics、形状轮廓与裁边、离屏 PNG、compare
```

- termdiagram 不依赖 `diagram` 或 `mermaid`（只在 dev-dependencies / 示例里用）；`diagram` 可选地依赖它，提供
  `term` 便利入口。egui 布局放在 eguidiagram（它依赖 `diagram`），这样 `diagram` 不依赖 egui，终端侧
  （gsdv-core / g6 / mermaid）不会因 feature 合并而等待或重编 egui / GPU 栈。gsdv 的调用是 `mermaid::parse(src)` + `diagram::term::TermDiagram::new` /
  `eguidiagram::layout::layout` + `eguidiagram::paint`。
- mermaid 是独立 crate 而不是 `diagram` 的模块：`validate` 要用终端排版（`diagram/term`），放在 `diagram` 里会让
  模型层依赖前端；以后的 G6 前端与它并列，只做 JSON → 模型。
- 布局的度量分两层：后端实现 vizshape 的 `Metrics`（字宽、行高、是否取整）；`diagram::metrics::LayoutMetrics`
  再加上这一种单位下的间距与形状尺寸（`CellLayout::comfortable(&termdiagram::CellMetrics)`、
  `PixelMetrics::new(16.0)`、`Measured { text: &egui_metrics, base: &pixel }`）。
- 折行（`diagram::text::Wrap`）与标签标记解析留在 `diagram`：断词要 Unicode 宽度表，vizshape 只依赖 std。
- `graphlayout` 有自己的 `Point` / `Rect` / `Direction` 变换，不依赖 vizshape；flowchart 布局只用它的层坐标结果。

**重构验证：** 语料按 mermaid@11.12.0 的文档、spec 与 demo 重新抽取（498 flowchart + 238 sequence；原来的
1166 个文件被 `/tmp` 清理删掉了）。重构前用 master 构建、重构后用新 crate，各跑一次：`gallery` 100 / 60 列的
文字与 ANSI 快照及报告、每个文件的警告 / 错误、egui 布局几何（`{:#?}`）与离屏 PNG、`compare` 分数（同一份
参考图），全部逐字节相同。

## 14. 第三轮：按可读性取舍的保真度 + 浏览（2026-12-01，只动库）

参考图是向导不是目标：用 compare 分数找差异，逐个按可读性判断——mermaid 更好就采纳；我们更好就保留，
记成**有意偏离**（`crates/mermaid/tools/mermaid-ref/deviations.tsv` + compare 报告的 `dev` 列、
`tolerant excl. dev` 列和 "deliberate deviations" 表）；只是不同就不动。

### 14.1 compare 的新列

- `cross ours / ref`：边与边的交叉数（`eguidiagram::compare::crossings`：有交点的边对数，去掉离端点
  10 单位以内的部分，汇聚到同一节点的边不算交叉）。子图顺序、去环方式这类改动用它判断是否更乱，
  不追 mermaid 的左右顺序。
- `--before-shots <master 的 shots>`：截图拼成 `参考 | 改前 | 改后`。

### 14.2 修复（按可读性问题从重到轻）

| 问题 | 改法 | 依据 |
|---|---|---|
| 序列图 `wrap:` / `nowrap:` 前缀只被去掉，一条长消息把参与者推开到几倍宽 | 消息、便签各自带折行开关（`Message::wrap` / `Note::wrap`），`wrap:` 按 150px（字符格 24 列）折，跨多列时按实际跨度重折 | 语料 sequence/178：1270px → 450px，与 mermaid 一致 |
| 没写任何折行设置的超长标签 | 超过三倍参与者宽度（450px）的标签折行（**有意偏离**，mermaid 不折） | 图宽有上限，GUI 适应宽度时字不会缩到不可读 |
| `%%{init: {'config': {…}}}%%` 被整体忽略 | `config.X` 归到当前图类型（mermaid `detectInit`） | sequence/077、142 |
| `click A "/u" "AAA⏎6000"` 的跨行 tooltip 第二行变成孤立节点 | 跳过 `click` 时引号里的换行不算 | flowchart/011、012 |
| `fa:fa-check` 图标被删掉 | 有公认等价单宽符号的映射（✓ 字体里没有，用 √；×、●、■、★、箭头、+ −），其余仍去掉 | 终端与 egui 默认字体都能画 |
| 有环的图起点被排到底部，边绕回去缠成一团 | 去环优先用 DFS（dagre `dfsFAS`，按源码顺序）；DFS 反向的边比 Eades 贪心多出 max(2, 25%) 以上时（大图、大量随手回边）退回贪心，免得长边成倍增加 | flowchart/245、362：A / Start 回到顶部；交叉 110 → 89，子图桶 30 → 6 |
| 一个节点扇出到很宽的一排子节点时，分散的连接点各走一条轨道，横段错开、互相穿过 | 矢量后端：一侧 ≥ 3 条边且对端跨度超过节点宽两倍时连接点汇到中点、在两层中线拐弯（字符格仍分散）；对端在正下方时仍分散 | flowchart/257；交叉 89 → 47（mermaid 67） |
| `flowchart-elk` 没有任何提示 | 警告"ELK 不支持，按分层布局画"（`layout: elk`、`look: handDrawn` 原本就有警告） | |

### 14.3 有意偏离（保留我们的画法）

| 类别 | 文件 | 理由 |
|---|---|---|
| `long-label-wrap` | sequence 012 020 022 024 027 029 152 169 171 173 177 179 205 | 见上：超长标签折行，图宽有上限 |
| `cycle-order` | flowchart/061 | 参考图（`flowchart-elk` 降级）从 Flow 1 开始；我们从 Start 开始，顺着读 |
| `icon-text-only` | flowchart/390、391 | 图标 / 图片节点只画文字：没有图标字体，mermaid 对没注册的图标包画 "?" 方块；不从不可信 Markdown 拉网络图片 |
| 数据库 / 小人参与者的名字（不逐文件列出） | sequence `actors` 桶 | mermaid 把名字放在圆柱 / 小人下面；我们放在圆柱里面、小人下面，更紧凑，读起来一样清楚——只是不同，不改 |
| 子图左右顺序（不逐文件列出） | flowchart `subgraph-*` 桶 | 交叉数已比 mermaid 少（6 对 13），左右顺序不同不影响可读性 |

### 14.4 分数（容差分 mean error %，越小越好；同一份参考图）

| 桶 | 前 | 后 | 后（不含偏离） | 交叉 前 / 后 / mermaid |
|---|---|---|---|---|
| flowchart（429） | 28.0 | 26.8 | 26.5 | 110 / 47 / 67 |
| 其中带子图（102） | 50.7 | 48.1 | 48.1 | 30 / 6 / 13 |
| 其中有样式（75） | 26.1 | 20.3 | 20.3 | 24 / 1 / 12 |
| sequenceDiagram（231） | 28.0 | 26.7 | 25.3 | — |
| 其中带配置（20） | 35.4 | 25.4 | 25.4 | — |
| 其中带便签（85） | 35.3 | 33.1 | 31.5 | — |

剩下的差距（sequence/142 已在 §15 修掉）：
自环与回边的绕行侧、序列图片段框的内边距等，见 compare 报告的 worst 表。

### 14.5 浏览（库层，宿主驱动）

状态机在 `vizcomp`（宿主持有状态，纯函数迁移），输入映射与绘制在画家里：

```text
宿主事件 ──画家 input 映射──▶ vizcomp::pan_zoom::Nav ──handle(&View, &Frame, Nav)──▶ Action
   ──View::apply──▶ 新 View ──画家 paint(view)：内容 + 冻结表头 + 小地图（vizcomp::minimap 出 vizshape 图形）
```

- `vizcomp::pan_zoom`：`View { scale, x, y, mode: Fit | Actual | Free }`、`Frame { content, viewport,
  min_scale, max_scale, readable }`；`Nav::{Drag, Scroll, Zoom{factor, at}, ZoomStep, FitWidth, Actual,
  Toggle{at}, Center, Resize}`；图放得下时滚动 / 拖动返回 `Ignore`（交给外层页面）。`View::initial_at`
  + `start_point`：起点（第一个节点 / 参与者）不在视口里时横向对准它（很宽的树不会显示一片空白）。
  `frozen_offset`：表头滚出顶部时下移的距离。
- `vizcomp::minimap`：`Minimap::Thumbnail`（角上的等比缩略图）或 `Minimap::Bars`（等比缩略图短边不足
  `min_side` 时——很长的时序图、很宽的树——改成贴右边 / 下边的细滚动条，只画溢出的方向，粗 `bar_width`）；
  `to_content` 把小地图上的点换回内容坐标（滚动条只换算它的方向）；`shapes(items)` 出 vizshape 图形。
  （r4：原来极端长宽比时把缩略图拉成 32px 宽、整个视口高的长条，放大浏览时盖住右侧的消息箭头。）
- `eguidiagram::view`：`show(ui, geom, style, &mut Browse, &Options) -> Response`，或拆开用 `input` /
  `paint_view_with`。默认适应宽度但正文不小于 10pt（16px 正文 → 缩放下限 0.625），否则按可读尺寸平移浏览；
  拖动平移；有焦点时滚轮 / 触控板平移（未聚焦交给外层滚动）；Ctrl/Cmd + 滚轮、捏合以指针为中心缩放；
  有焦点时方向键平移、`+` / `-` 缩放、`0` 适应宽度、`1` 原尺寸；双击切换；点 / 拖小地图跳转（小地图半透明 0.7、指针在上面时不透明；自动隐藏：指针 32px 内或浏览后
  1.2s 内显示，再 0.3s 淡出；滚动条离边 12px，避开外层 ScrollArea 的浮动滚动条）；点右上角
  `keys` 徽标取得 / 让出焦点（只在按下那帧请求，不每帧请求；点 / 拖图本身不改焦点，键盘留给宿主原来的输入目标）。示例：`examples/browse.rs`（开窗口，feature `demo`）、
  `examples/browse_probe.rs`（离屏脚本：事件序列 → 每步 PNG + `steps.txt`，`--bench` 量帧耗时）。
- `termdiagram::view`：`Browse::{new, apply, resize}`、`input`、`paint(grid, view, viewport, header_rows, opts)`；
  方向键 / `hjkl` 平移，PageUp / PageDown 翻页，Home / End，滚轮纵向、Shift + 滚轮横向，拖动平移；
  可选小地图（`m`；终端没有半透明，内容字形优先，小地图只画在空格上、有字的格只染底色；极端长宽比时是
  最右一列 `▕▐` / 最下一行 `▁▄` 的滚动条）；时序图冻结表头（复制参与者行到视口顶部，下面一条 `▔` 分隔）。示例：
  `examples/browse_tui.rs`（crossterm 交互，或 `--script` 每步一帧文字快照）。
- `TermDiagram::render`：先试间距与折行档位；都放不下时用正常间距的第一档（`fits = false`），交给宿主
  浏览，而不是最挤的一档。
- 性能（release，720×560 视口，输入 + 迁移 + 生成形状 + 细分）：200 节点 flowchart 每帧中位数 0.70ms、
  p95 1.3ms；300 条消息的时序图 0.45ms / 1.1ms（关卡：`crates/eguidiagram/tests/perf_gates.rs`，
  中位数 < 4ms、p95 < 12ms）。

## 15. 第四轮：小地图不挡内容、`<br>` 便签、平行边、离屏字形（2026-12-01，只动库）

| 问题 | 改法 | 依据 |
|---|---|---|
| 放大浏览长时序图时，小地图（极端长宽比被拉成 32px 宽的长条）盖住右侧消息箭头 | 见 §14.5：等比缩略图短边不足 `min_side` 时改成贴边细滚动条；egui 半透明 + 自动隐藏；终端内容字形优先 | 探针 `browse_probe` / `browse_tui --script` |
| `wrap: true` 时带 `<br>` 的便签每段再按 150px 折，2 行变 4 行 | 标签有显式换行时换行处算行尾，只有超过超长兜底宽度（450px）的段才再折（`Ctx::wrap_for_label`）；mermaid 遇到 `<br>` 完全不折，我们保留超长段兜底 | sequence/142：容差分 51.4 → 23.0 |
| 同一对节点之间的三条平行边在通道里拧成一股 | 通道轨道分配加不交叉的软约束：X 的上引脚落在 Y 的横段里（或 Y 的下引脚落在 X 的横段里）时 X 排在 Y 上面，两个方向都要求时不加（`graphlayout::layered::channel`）；分层后平行链在每层按同一顺序占位（`align_parallel`） | flowchart/188：交叉 3 → 0；全部 flowchart 交叉 47 → 35（mermaid 67），各桶分数不变或略好 |
| 离屏渲染把 `N` 画成 `Il`（各缩放） | 根因是 egui 0.37 的 skrifa TrueType hinting（normal、light 都会）把 Trebuchet MS 的 `N` 斜笔压塌，不是图集 / 采样；离屏的 mermaid / CJK 字体关掉 hinting（`FontTweak { hinting: Some(false) }`）。屏幕上的 GUI 用 egui 默认字体，`N` 正常，不受影响 | 参考图（macOS Chrome）本来不 hint；容差分各桶不变或略好，像素严格分 ±0.3 |

## 16. 第五轮：嵌套子图的排布、标题不被边穿过、滚动条不压内容（2026-12-01，只动库）

compare 新增两列：图的尺寸（`w h ref_w ref_h`，报告的 "size" 表给面积比的几何平均与长宽比误差
mean |ln(我们的宽高比 ÷ 参考)|）与 `title_hits`（`eguidiagram::compare::title_hits`：子图标题文字被画出来的边
曲线穿过的个数）。

| 问题 | 改法 | 依据 |
|---|---|---|
| 嵌套的兄弟子图（flowchart/188 的 APA 与 BAPA）上下叠放，图高一倍、框里大片空白 | 方向交替本来就对（LR → TB → LR）；根因在分层：子图里没有边的成员（BAPA 的 Q）被最长路径排在上边框紧后面，子图跨到有边成员的层，与兄弟子图在 rank 方向重叠，只能 cross 方向错开。孤立成员改排到子图里有边成员的最上一层（`graphlayout::layered::compound`）。端点是复合子图本身的边（`S1 --> S2`、`P1 --> P1.5`）按边框分层：起点的下边框 → 终点的上边框（`LEdge::groups`），整个目标子图排在后面；边框之间成环时退回按锚点分层 | fc188 面积比 3.10 → 1.81；fc129 / 219 / 225 并排或上下有序，与 mermaid 一致 |
| 边从上方进子图时穿过标题（"BAPA"、"section"、"B"） | 矢量后端：长边拉直时最后一条通道是标题带就先对齐到终点，拐弯移到框外（`straighten`）；仍被穿过的标题沿上沿挪到最近的空处（`dodge_titles`，框不够宽时保持居中）。字符格：标题在边框线上，原来直接盖掉竖线（`┌── section ──` 里看不到边），同样挪开 | 标题被穿过 40 → 14（剩下的框比标题加两侧的边还窄，如 fc009 / 202） |
| 放大浏览长时序图时，下边的细滚动条划过最下面那条消息的标签 | 滚动条模式下视口右 / 下留边槽（`bar_margin + bar_width + 4` = 20px），内容只在其余部分排版与裁剪，滚动条画在边槽里（`eguidiagram::view::bar_gutters` / `minimap_layout`）；缩略图模式不留。只是横向放不下的宽图，高度加上下边槽 | 探针 seq-long / fc200 第 5 步 |

分数（容差分 mean error %，同一份参考图；前 = 28d88d0）：

| 桶 | 前 | 后 | 面积比 前 / 后 | 长宽比误差 前 / 后 | 交叉 前 / 后 / mermaid |
|---|---|---|---|---|---|
| flowchart（429） | 26.8 | 26.2 | 0.85 / 0.84 | 0.22 / 0.21 | 35 / 35 / 67 |
| 带子图（102） | 48.1 | 45.6 | 1.01 / 0.96 | 0.33 / 0.29 | 0 / 0 / 13 |
| 嵌套子图（26） | 61.6 | 60.8 | 0.95 / 0.93 | 0.35 / 0.34 | 0 / 0 / 1 |
| 多个子图（64） | 58.3 | 57.3 | 1.02 / 0.97 | 0.40 / 0.37 | 0 / 0 / 13 |
| sequenceDiagram（231） | 26.5 | 26.5 | — | — | — |

有意偏离（新增）：`title-dodge`（flowchart 128、213、218）：标题挪开后 compare 按文字中心拟合对齐，
框与线的分数虚高；mermaid 的标题始终居中、被边切开。保留不改：fc204（我们三个子图并排，mermaid 把
one 叠到 three 下面再绕一条长回边）、fc201（`_one` 在 One 的顶层、`b` 在框侧）、子图内边距 30px
（mermaid 8px；嵌套三层时我们的面积比到 1.4–1.6，但层次更清楚）。

## 17. 第六轮：集成到 gsdv 预览与 Live Panel（2026-12-01）

| 宿主 | 做法 |
|---|---|
| GUI 预览 / Live Panel md 块 | `markdown_diagram::render_diagram_block` 用 `eguidiagram::view::show`（有 GPU 设备时 `gpu::show_response`，见 §19）：适应宽度（正文 ≥ 10pt），块高 ≤ 预览 / 面板看得见的高度的 3/4（至少 160pt；只高出一行字以内时整张画出），放不下时可读尺寸浏览，这一高度测量与绘制都取自 `markdown_diagram::FigureSpace`；小地图、冻结表头（只在全屏；正文和面板里整张图一起移动）、单击取焦点、有焦点时滚轮 / 方向键、Ctrl/Cmd + 滚轮 / 捏合缩放、双击切换。浏览状态 `diagram_view::DiagramViews` 归 `MarkdownCharts`（标识同 chart：`fenced_block_id`，同位置编辑沿用），绘制只读副本，变化经 `MarkdownChartCommand::DiagramView`（AppEvent）合并；缩放变化让预览重新测量。不可见的块只按 `eguidiagram::view::height` 占位，不处理输入、不画 |
| TUI 预览 / Live Panel md 块 | `tui/diagram.rs` 用 `termdiagram::view`：块高 ≤ 预览可见行数的 3/4，放不下时多一行提示（只高出这一行时整张画出，不要提示）；冻结表头只在全屏；焦点、拖动、Esc 复用 `ChartPointer`（`route_diagram` / `route_diagram_key`，宿主按目标块是不是 mermaid 选映射）。面板 md 块的图也走这条路由（面板先把指针 / 按键交给它） |
| `file=` | `termchart::source::resolve_file_block`（与 chart `file=` 同一沙箱：工作区 / Markdown 目录内的普通文件、2 MiB、不读 URL；块内还写了内容时报错）；GUI 在 Markdown 后台解析里读，TUI 在后台构建里读；读过的文件交给 `chart_watch`，改动后 GUI 重新解析文档、TUI 重建该块。面板没有 Markdown 路径，报 chart 同样的错误。`chart-check` / `validate` 经 `mermaid::validate::check_markdown_with` 解析 `file=` |

按键 / 鼠标（TUI）：点击取焦点；←→↑↓ / `hjkl` 平移（横 8 列、纵 2 行）、PgUp / PgDn 翻页、Home / End、
有焦点时滚轮纵向 / Shift + 滚轮横向（图滚到头时交还预览）、拖动；`m` 小地图；Esc 释放。

## 18. 第七轮：Agent 视图里面板图的键盘焦点、消息标签不被生命线穿过（2026-12-01）

| 问题 | 改法 | 依据 |
|---|---|---|
| GUI Agent 视图：终端每帧 `keep_focus`，面板图单击取得的焦点下一帧就被抢回，只能拖动 / 缩放 / 双击，方向键与"有焦点时滚轮"无效 | 焦点归属是 app 状态：面板图的 egui 焦点与 `LivePanelView::diagram_focus` 不一致时发 `MarkdownChartCommand::DiagramFocus`（`AppEvent::LivePanelView` 合并）；持有期间 Agent 终端不请求焦点（没焦点也就不读按键，`agent_terminal_yields_to_panel_diagram`）。Esc 由 `eguidiagram::view` 自己处理（焦点锁含 Esc，吃掉按键再让出），所以 Esc 那一帧焦点还在图上，终端 / modal 看不到这个 Esc；点别处由 egui 让出焦点，图上报后终端下一帧取回。图被收起 / 滚出视口时 egui 自动丢焦点，终端发现"状态说图拿着、egui 里没人拿着"就投递 `ReleaseDiagramFocus` 并取回。modal 里图有焦点时面板不再把 Esc / 方向键当作关闭 / 滚动 | capture.request E2E：点图 → 3×↓ + 滚轮平移图、终端无回显；Esc 后 ↓ 回显到终端，Esc 本身不进终端；再点图、点终端 → ↑ 回显到终端；modal：第一下 Esc 只让出图的焦点，第二下关面板 |
| 序列图消息标签被中间参与者的生命线从字中间划过（"write chunk 4" 被 Auth 穿过） | 生命线在消息标签处断开（`sequence::layout::lifeline_segments`：标签框横向多留 4px / 1 格，纵向只占标签本身）。不给标签铺底色：标签可能落在 `rect` 彩色背景块或激活条上，铺画布色会留一道色带。字符格里文字本来就盖住那一格，所以终端输出不变；compare 把同一参与者的几段合回一条线（mermaid 只有一条） | 序列图 231 个文件容差分 26.5 → 26.5、严格分 68.7 → 68.7（各桶 ±0.0） |

已知：Esc 关闭 modal 面板时这个 Esc 也会进 Agent 终端（master 上就是这样，与本轮无关）。

## 19. GPU 画家（2026-12-02，G6 P5）

GUI 预览与 Live Panel 里的 mermaid 块改用 `eguidiagram::gpu::show_response`（`docs/g6-design.md` §10.2 的对照通过）：同样的浏览、
输入与小地图，内容是后台编译的 GPU 场景；没有图表 GPU 后端（`ChartGpu`，软件 adapter、`GSDV_CHART_GPU=0`、设备丢失）
或场景还没编译好的那几帧走 CPU 形状。场景缓存（`GpuDiagram`）是块的绘制缓存（`DiagramViews`），主题 / 面板底色变了就
重编译。```` ```g6 ```` 块与 mermaid 共用解析、`file=`、状态与错误框（`docs/g6-design.md` §11）；fence 扫描与检查移到
`diagram::markdown` / `diagram::validate`，`mermaid::validate` 是薄封装，输出不变。

## 20. 动画（2026-12-09，G6 P6）

与 G6 共用一套示意图动画（IR、三个画家、集成都见 `docs/g6-design.md` §12），mermaid 这边只有写法与默认值：

| 写法 | 结果 |
|---|---|
| `e1@{ animate: true }` | 边流动，同 mermaid 11 的 `edge-animation-fast`：虚线 9,5、45 px/s（900 px / 20 s） |
| `e1@{ animation: fast \| slow }` | fast 45 px/s、slow 18 px/s（900 px / 50 s）；优先于 `animate`；不认识的值警告，`animate` 仍生效 |
| 节点 `@{ animate / animation }` | 照旧静默忽略（mermaid 只给边动画） |
| 同一块重写、`file=` 文件变化 | 过渡：`Motion::mermaid_default()`（mermaid 没有过渡，gsdv 自定：update / translate 平移 + 变色 + 尺寸 400 ms，enter / exit 淡入淡出 300 ms，缓动 `cubic-bezier(.25,.46,.45,.94)`，首次显示不播） |

- 配对 id（`Geometry.keys`）：节点 id；边是显式 `e1@` 或 mermaid 的默认规则 `L_A_B_n`（同一对端点第二条起 n 是"前面的条数 + 1"，
  会跳过 1；撞了加 `_2`）；子图 id 原样。时序图没有 keys，按 Role 下标配对。
- 不可见边（`~~~`）不流动。流动的边按目标几何画：过渡一开始就在流。
- 终端里流动的边用实线字形按相位画，空段补暗色 `·`；速度按 8 px / 列换算成格 / 秒（`diagram::motion`）。
- 偏离：mermaid 的 CSS 动画每 20 s / 50 s 回绕一次（900 不是 14 的整数倍，回绕时虚线跳一下），我们连续流动；`classDef … animation:` 写法不解析。
