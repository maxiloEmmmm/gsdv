# g6

AntV G6 v5 前端：把 G6 的 options JSON 解析成 `diagram` 的节点-边图（`diagram::network::Network`），
布局交给 `graphlayout`，绘制交给 `termdiagram`（字符格）/ `eguidiagram`（egui）。与 `mermaid` 并列，
只做 JSON → 模型。设计、选项映射与偏离见 [`docs/g6-design.md`](../../docs/g6-design.md)。

```rust
let parsed = g6::parse(r#"{
  "data": {"nodes": [{"id": "a"}, {"id": "b"}], "edges": [{"source": "a", "target": "b"}]},
  "node": {"style": {"labelText": {"expr": "d.id"}}},
  "edge": {"style": {"endArrow": true}},
  "layout": {"type": "circular"}
}"#)?;
// 终端：
let mut term = diagram::term::TermDiagram::new(parsed.clone());
let text = term.render(100)?.grid.to_plain();
// GUI：eguidiagram::layout::layout(&parsed, Some(ctx), &style) -> Geometry -> eguidiagram::paint
```

## 支持（P1–P3，P4 的集成前遗留）

- `data`：`nodes` / `edges` / `combos`，元素的 `id`、`data`、`style`、`combo`、`type`、`states`；
  也可以是一棵树（`{id, children: [...]}`），按 G6 `treeToGraphData` 展开。
- `node` / `edge` / `combo`：`type`、`style`（静态值或 `{"expr": "…"}` 回调，`d` = 元素数据、`i` = 下标；
  结果是数组的表达式逐项求值：`[a, b]`、`d.style.size || [50, 20]`；数组按 JS 当真值，`d.children.length`）、`state`、`palette`（命名 / 数组 / `{type: group|value, field, color, invert}`）。
- 节点：circle、rect（`radius` → 圆角）、ellipse、diamond、triangle（四个方向）、star、hexagon、donut
  （`donuts` 分段）；image / html 降级成框（html 只留文字）。标签九宫格位置、偏移、字号、粗细、颜色与
  透明度、背景、`labelWordWrap`；斜标签：`labelTransform`（旋转 / 平移）、节点 `transform: rotate`、
  `transforms: [place-radial-labels]`（只在 GUI）；`iconText`；`halo`（选中 / 激活）。
- 边：line、polyline（`radius`、`controlPoints`、`router: {type: orth, padding}` 正交路由）、cubic、cubic-horizontal、cubic-vertical、cubic-radial、quadratic
  （`curvePosition` / `curveOffset` / 控制点）、自环；箭头 triangle / vee / simple / circle / diamond / rect；
  标签 start / center / end / 比例，GUI 里随 `labelAutoRotate`（默认真）沿边转、不倒读。终端里正交路由的边、
  树布局的折线与缩进树的边画成横竖框线。
- 连接桩：节点 `ports`（`placement` 名字或比例、`r` / `portR`、`linkToCenter`），边 `sourcePort` / `targetPort`，
  没指定时取最近的桩。
- combo：circle、rect，`padding`，嵌套；边可以连到 combo；`collapsed` 的 combo 画成带数量标记的节点
  （后代不画、边改连到它），空 combo 画成节点。
- 布局：grid、circular、concentric、radial、dagre、antv-dagre；力导向族 force、d3-force、fruchterman、
  force-atlas2（G6 force 的 `centripetalOptions` / `leafCluster`），mds，combo-combined；布局数组是流水线
  （如 `[mds, force]`）；树布局 compact-box、dendrogram、indented、mindmap（方向 LR / RL / TB / BT / H / V、
  `getSide` 分树、径向，盒子与间距可回调），fishbone（鱼刺带拐点），snake。力导向固定种子、可重复，迭代按大小
  封顶；有 combo 时成员拉向 combo 中心、combo 之间去重叠。见设计文档的映射表与偏离。没有布局时用数据坐标，
  也没有坐标时排成网格（警告）。
- `width` / `height`（布局视口）、`autoFit`、`padding`、`theme: light | dark`、`background`。
- 交互（P4，静态渲染不看）：`g6::interaction(src)` 把 `behaviors` / `plugins` 解析成 `vizcomp::graph::Behaviors`
  （drag-canvas、zoom-canvas、scroll-canvas、drag-element[-force]、click-select（`multiple`、`trigger`、`degree`、
  `unselectedState`）、hover-activate（`degree`、`inactiveState`）、collapse-expand（`trigger`）、focus-element、
  brush-select / lasso-select（`trigger`、`mode: union`））与插件（minimap（`size`、`padding`、`position`、`containerStyle` / `maskStyle` 的 background / border；
  `vizcomp::minimap_plugin` 布局，GUI 常显、拖遮罩平移，终端打开格子小地图）、tooltip、legend（`trigger: hover | click`）、grid-line、watermark），
  其余列为不支持（`parse` 的警告指向列表里的那一项）。`g6::parse_state(src, limits, &Overrides)` 带交互式折叠覆盖解析：combo 折叠 / 展开，树节点
  （数据 `style.collapsed` 或覆盖）折叠时后代不画、节点上标 `+后代数`；`Network::folded` 是折叠着的节点，
  `g6::toggle_collapse(net, elem, &mut overrides)` 是宿主处理 `ToggleCollapse` 的规则，`g6::collapsible_trees` 判断
  树节点能不能折。画家一侧见 `eguidiagram::graph_view`、`termdiagram::interact`。
- 静态插件（P5，画进几何，GUI / GPU / 终端都有）：`title`（主副标题、`align`）、`legend`（`nodeField` /
  `edgeField` / `comboField` 字段或返回字段名的表达式，分类按 JS `Object.values` 顺序，颜色取元素合并后的填充 /
  描边；没写字段时用这类元素色板的 `field`；`position`、`titleText`、`itemLabelFontSize`、`itemMarkerSize`）、
  `hull`（成员凸包向外扩 `padding` + 成员半边长，`corner: rounded | sharp`（`smooth` 按圆角），颜色按不透明度预混，
  `labelText` / `labelBackgroundFill`）。几何里是 `Role::Title` / `Role::Legend(i)`（图例项，成员在
  `Geometry::legend`）/ `Role::Decoration`，轮廓是 `Prim::Polygon`。图例项按 G6 legend 交互：`hover`（默认）悬停时
  该类元素 active，`click` 单击切换该类元素选中；有被点 / 悬停的项时其余项变淡（0.5）。项的顺序是节点、combo、边。
- 动画（解析成 `vizshape::motion` 的 IR，布局带到 `Geometry`，画家另做）：
  - 过渡：图级 `animation`（`false` 全关；`true` / 时序对象 `{duration, delay, easing, iterations, direction}` 是
    每条元素动效的基础时序）与 `node` / `edge` / `combo` 的 `animation`（`false` 关这类元素；按阶段 `enter` / `exit` /
    `update` / `show` / `hide` / `collapse` / `expand` / `translate` 覆盖主题默认：`false`、命名动画 `fade` / `translate` /
    `path-in` / `path-out` / `node-collapse` / `node-expand` / `combo-collapse` / `combo-expand`（gsdv 加 `zoom-in` /
    `zoom-out`）、或 `[{fields, shape: key|label, …时序}]`），合并规则同 G6 `getElementAnimationOptions`，结果是
    `Network::motion`；首次显示播 enter。不认识的阶段 / 命名动画 / 字段 / 缓动 / 子图形给带位置的警告。
  - 边流动：`type: ant-line`（官方示例的自定义边：直线 + `lineDash` 默认 `[10, 10]` + 40 px/s）、样式键 `flow`
    （`true` / px/s 的数（负数反向）/ `{speed, dash}` / `false`）→ `NetEdge::flow`。有意偏离：官方 `ant-line` 的偏移
    `-20 → 0` 让虚线朝 source 退，gsdv 统一正速度 = source → target。
  - 节点循环动效：`type: breathing-circle`（光晕 0 ↔ 20 px、1000 ms 往返）、`ripple-circle`（5 环、各 5000 ms、
    错开 1000 ms、外扩 25 px、透明度 0.5 → 0）、样式键 `breathe` / `ripple`（`true` 或覆盖参数的对象）→
    `NetNode::pulses`；呼吸取代静态 `halo`。`flow` / `breathe` / `ripple` 在数据样式、选项样式、状态样式里都能写。
  - 元素 id：节点 / combo 的 `id`，边的 `id` 或 G6 默认 `source-target`（重复时加 `#2`、`#3`），按整个数据数组分配，
    折叠 / 展开 / 拖动 / 树数据展开后不变；`Geometry::keys` 与 Role 下标一一对应。

不支持的选项给警告（去重计数）并降级，不 panic。上限：`g6::Limits`（4 MiB、5000 节点、10000 边、500 combo、
嵌套 24 层、标签 1000 字符、200 万次表达式求值），节点尺寸 ≤ 1000px，图的边长 ≤ 1e6px。

## 校验（feature `validate`，默认开）

`g6::validate::check_markdown_with` / `check_source`：Markdown 里 ```` ```g6 ```` 块的解析 → 终端排版 → 布局自检
（通用部分在 `diagram::validate`，与 mermaid 共用），gsdv 的 `chart-check` 用它。警告带块内位置（`g6::locate`：
JSON 指针 → 行列）：不认识的顶层选项与样式键、不支持的行为 / 插件、缺 id、边连到不存在的节点、不支持的布局。
`schema/options.schema.json`（`g6::validate::SCHEMA`）是 gsdv 支持范围的 JSON Schema，termchart 的 `validate`
示例用它做结构检查；`tests/schema.rs` 保证 schema 里的类型名解析器都认识。

## 工具与验证

| 内容 | 命令 |
|---|---|
| 语料（G6 官网示例 + G6 测试快照的 options） | `crates/g6/tools/g6-examples/regen.sh`（输出 `~/.cache/gsdv-work/g6`，Node 只在这里用一次） |
| 终端渲染一个文件 | `cd crates/g6 && cargo run --example render -- file.json 100 [--ansi]` |
| 语料统计 + 100 / 60 列渲染 | `cd crates/g6 && cargo run --release --example corpus -- ~/.cache/gsdv-work/g6/site [输出目录]` |
| 与 G6 快照对照（结构分 + 像素分 + 分桶报告 + 截图） | `cd crates/eguidiagram && cargo run --release --features offscreen --example compare_g6` |
| 随机 / 变异输入 | `cd crates/g6 && cargo test --release --test robustness`（`G6_FUZZ_CORPUS`、`G6_FUZZ_CASES`） |
| 性能关卡（单独跑） | `cd crates/g6 && cargo test --release --test perf_gates -- --test-threads 1` |
| 力导向耗时探针 | `cd crates/graphlayout && cargo run --release --example force_probe -- d3 1000 2000` |
