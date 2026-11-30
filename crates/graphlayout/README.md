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

以后的 force / radial / circular / concentric / grid / 树布局（compactBox、dendrogram、indented、mindmap）
各自是一个实现 `Layout` 的参数结构，与 `LayeredLayout` 并列。

```sh
cd crates/graphlayout && cargo test
```

MIT OR Apache-2.0。
