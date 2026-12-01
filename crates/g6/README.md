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
// GUI：diagram::egui::layout(&parsed, Some(ctx), &style) -> Geometry -> eguidiagram::paint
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
  brush-select / lasso-select（`trigger`、`mode: union`））与插件（minimap、tooltip、legend、grid-line、watermark），
  其余列为不支持。`g6::parse_state(src, limits, &Overrides)` 带交互式折叠覆盖解析：combo 折叠 / 展开，树节点
  （数据 `style.collapsed` 或覆盖）折叠时后代不画、节点上标 `+后代数`。画家一侧见 `eguidiagram::graph_view`、
  `termdiagram::interact`。

不支持的选项给警告（去重计数）并降级，不 panic。上限：`g6::Limits`（4 MiB、5000 节点、10000 边、500 combo、
嵌套 24 层、标签 1000 字符、200 万次表达式求值），节点尺寸 ≤ 1000px，图的边长 ≤ 1e6px。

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
