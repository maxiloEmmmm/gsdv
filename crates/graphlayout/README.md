# graphlayout

纯图布局算法，只依赖 std：不认识文字、样式或渲染，输入是带尺寸的节点、边与可嵌套的子图，输出是坐标。
对应 @antv/layout 的位置；mermaid flowchart 与以后的 G6 前端都经 `crates/diagram` 用它。

```rust
use graphlayout::{Edge, Graph, LayeredLayout, Layout, Node};

let node = Node { width: 40.0, height: 20.0, cluster: None };
let g = Graph { nodes: vec![node; 2], edges: vec![Edge::new(0, 1)], clusters: Vec::new() };
let p = LayeredLayout::default().layout(&g)?;   // p.nodes / p.edges / p.labels / p.clusters
```

| 模块 | 内容 |
|---|---|
| `graph` | `Graph` / `Node` / `Edge` / `Cluster` 输入、`Positions` 输出、`Layout` trait |
| `layered` | 分层（Sugiyama / dagre 式）：去环、分层、长边拆分、交叉最小化、坐标；复合子图（`compound`）；相邻层之间的通道走线（`channel`）。步骤公开，flowchart 布局直接组合它们 |
| `direction` | `TB` / `BT` / `LR` / `RL` 与层坐标 ↔ 屏幕坐标 |
| `geom` | `Point`、`Rect` |
| `grid` `circular` `concentric` `radial` | 只算中心的布局（`place::from_centers` 收尾）；radial 总在圆上去重叠，放不下的圈放大 |
| `force` | 力导向族：`ForceLayout`（G6 force）、`D3ForceLayout`（d3-force 的 link / manyBody / center / collide / x / y / radial；manyBody 用逐句移植的 d3-quadtree（`d3_many_body`），与 d3 逐点一致，termchart 的 G2 `forceGraph` 用 `D3ForceLayout::simulate`）、`FruchtermanLayout`、`ForceAtlas2Layout`；逐元素参数 `Param`；combo 拉力 `ClusterPull`；`par_map`（作用域线程，结果与线程数无关） |
| `mds` | 经典 MDS（≤ 300 节点）/ pivot MDS |
| `combined` | `ComboCombinedLayout`：子图由内向外各自排（`Part` 选内外层布局），再累加成全局坐标 |
| `quadtree` | Barnes–Hut 四叉树：远场合成（`far_field`）、按半径剪枝的近邻（`near`） |
| `overlap` | 去重叠后处理：`separate`（框两两推开，网格哈希）、`separate_nested`（子图由内向外，子图当刚体） |
| `rng` | 固定种子的 LCG（d3 的 `lcg`） |

力导向族确定（固定种子）、时间有界（迭代 `min(请求, max(2e5 / 节点数, 60))`、几百个节点以上 Barnes–Hut、
128 个节点以上逐节点的力分到最多 4 个线程），都是纯函数：宿主放到哪个线程上跑都行。
以后的树布局（compactBox、dendrogram、indented、mindmap）同样各自是一个实现 `Layout` 的参数结构。

```sh
cd crates/graphlayout && cargo run --release --example force_probe -- d3 1000 2000   # 耗时探针
```

```sh
cd crates/graphlayout && cargo test
```

MIT OR Apache-2.0。
