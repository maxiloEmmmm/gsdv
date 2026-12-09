//! flowchart / graph 的图模型（节点、边、子图）与布局（[`layout`]）。解析在前端（`mermaid` crate）。

mod layout;

use crate::geom::{LineKind, Marker, Symbol};
use crate::style::StyleProps;
use crate::text::Label;
use std::sync::Arc;
use vizshape::motion::{Flow, Motion};

pub use layout::layout;

/// 方向（与 [`graphlayout::Direction`] 是同一个类型）。
pub use graphlayout::Direction;

/// 节点。
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// id。
    pub id: String,
    /// 标签（没写时是 id）。
    pub label: Label,
    /// 形状。
    pub shape: Symbol,
    /// `class` / `:::` 指定的类名。
    pub classes: Vec<String>,
    /// 合并后的样式（`classDef default` → 各个类 → `style`）。
    pub style: StyleProps,
    /// 第一次出现的行。
    pub line: usize,
}

/// 边或子图端点。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EndRef {
    /// 节点下标。
    Node(usize),
    /// 子图下标。
    Cluster(usize),
}

/// 边。
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    /// 起点。
    pub from: EndRef,
    /// 终点。
    pub to: EndRef,
    /// 标签。
    pub label: Option<Label>,
    /// 线型。
    pub kind: LineKind,
    /// 起点标记（`<-->`、`o--o`、`x--x`）。
    pub start: Marker,
    /// 终点标记。
    pub end: Marker,
    /// 最少跨几层（`-->` 为 1，`--->` 为 2 …）。
    pub length: usize,
    /// `linkStyle` 样式。
    pub style: StyleProps,
    /// 边 id：显式的 `A e1@--> B`，否则 mermaid 的默认 id（`L_A_B_0`）；前端保证唯一，过渡按它配对。
    pub id: String,
    /// 所在行。
    pub line: usize,
}

/// 子图。
#[derive(Debug, Clone, PartialEq)]
pub struct Cluster {
    /// id。
    pub id: String,
    /// 标题。
    pub title: Label,
    /// 父子图。
    pub parent: Option<usize>,
    /// 子图里写的 `direction`。
    pub direction: Option<Direction>,
    /// 合并后的样式。
    pub style: StyleProps,
    /// 类名。
    pub classes: Vec<String>,
    /// 所在行。
    pub line: usize,
}

/// 解析出的流程图。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Flowchart {
    /// 整体方向。
    pub direction: Direction,
    /// 节点。
    pub nodes: Vec<Node>,
    /// 每个节点所在的子图（最内层）。
    pub node_cluster: Vec<Option<usize>>,
    /// 边，按出现顺序（`linkStyle` 的下标就是这个顺序）。
    pub edges: Vec<Edge>,
    /// 子图。
    pub clusters: Vec<Cluster>,
    /// 单条边的曲线（`linkStyle … interpolate`、`e1@{ curve: … }`），按边下标。
    pub edge_curves: Vec<(usize, crate::geom::Curve)>,
    /// 边流动（`e1@{ animate: true }`、`animation: fast | slow`；长度单位 px），按边下标。
    pub flows: Vec<(usize, Flow)>,
    /// 过渡配置（前端填，mermaid 是 `Motion::mermaid_default()`）；布局原样放到 `Geometry::motion`。
    pub motion: Option<Arc<Motion>>,
}

impl Flowchart {
    /// 按 id 找节点。
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// 按 id 找子图。
    pub fn cluster(&self, id: &str) -> Option<&Cluster> {
        self.clusters.iter().find(|c| c.id == id)
    }

    /// 子图嵌套深度（顶层子图为 1）。
    pub fn cluster_depth(&self, mut c: usize) -> usize {
        let mut d = 1;
        while let Some(p) = self.clusters[c].parent {
            d += 1;
            c = p;
            if d > self.clusters.len() {
                break;
            }
        }
        d
    }
}
