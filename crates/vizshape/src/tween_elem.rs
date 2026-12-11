//! 过渡的元素表：把一份几何的图元按"元素"分组（有 id 时按 Role 种类 + id，否则按 Role），记每个元素的
//! 图元（按绘制顺序）与外框；以及 Role 的种类、下标空间、动效类别。
//!
//! 示例：节点 `a`（形状 + 文字）、边 `e`（折线）、边标签 -> 3 个元素：`Id(Node, "a")` 2 个图元、
//! `Id(Edge, "e")`、`Id(EdgeLabel, "e")` 各 1 个。

use crate::geom::{Geometry, Point, Prim, Role};
use std::collections::HashMap;

/// Role 的种类（不含下标）：元素 id 的命名空间，也是退场图元插入的"层"。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    /// 节点。
    Node,
    /// 边。
    Edge,
    /// 边标签。
    EdgeLabel,
    /// 子图 / combo。
    Cluster,
    /// 参与者（顶部与底部同一层）。
    Participant,
    /// 生命线。
    Lifeline,
    /// 消息。
    Message,
    /// 便签。
    Note,
    /// 激活条。
    Activation,
    /// 片段。
    Fragment,
    /// box 分组。
    Group,
    /// 标题。
    Title,
    /// 装饰。
    Decoration,
}

/// [`Kind`] 的个数（按判别值做数组下标）。
pub(crate) const KINDS: usize = 13;

/// Role 的种类。示例：`Role::EdgeLabel(3)` -> `Kind::EdgeLabel`；`Participant { top: false, .. }` -> `Participant`。
pub(crate) fn kind(role: Role) -> Kind {
    match role {
        Role::Node(_) => Kind::Node,
        Role::Edge(_) => Kind::Edge,
        Role::EdgeLabel(_) => Kind::EdgeLabel,
        Role::Cluster(_) => Kind::Cluster,
        Role::Participant { .. } => Kind::Participant,
        Role::Lifeline(_) => Kind::Lifeline,
        Role::Message(_) => Kind::Message,
        Role::Note(_) => Kind::Note,
        Role::Activation(_) => Kind::Activation,
        Role::Fragment(_) => Kind::Fragment,
        Role::Group(_) => Kind::Group,
        Role::Title => Kind::Title,
        // 图例项与装饰一样按出现顺序配对（过渡里图例不单独成类）。
        Role::Decoration | Role::Legend(_) => Kind::Decoration,
    }
}

/// Role 下标所在的空间：同一空间的 Role 共用下标（边与边标签、参与者与生命线 / 激活条）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Space {
    /// 节点。
    Node,
    /// 边与边标签。
    Edge,
    /// 子图。
    Cluster,
    /// 参与者、生命线、激活条。
    Participant,
    /// 消息。
    Message,
    /// 便签。
    Note,
    /// 片段。
    Fragment,
    /// box 分组。
    Group,
}

/// [`Space`] 的个数。
pub(crate) const SPACES: usize = 8;

/// Role 的下标空间与下标；标题、装饰没有下标。
///
/// 示例：`EdgeLabel(2)` -> `Some((Edge, 2))`；`Lifeline(1)` -> `Some((Participant, 1))`；`Title` -> `None`。
pub(crate) fn index(role: Role) -> Option<(Space, usize)> {
    Some(match role {
        Role::Node(i) => (Space::Node, i),
        Role::Edge(i) | Role::EdgeLabel(i) => (Space::Edge, i),
        Role::Cluster(i) => (Space::Cluster, i),
        Role::Participant { index, .. } => (Space::Participant, index),
        Role::Lifeline(i) | Role::Activation(i) => (Space::Participant, i),
        Role::Message(i) => (Space::Message, i),
        Role::Note(i) => (Space::Note, i),
        Role::Fragment(i) => (Space::Fragment, i),
        Role::Group(i) => (Space::Group, i),
        Role::Title | Role::Decoration | Role::Legend(_) => return None,
    })
}

/// 换下标（种类不变）；没有下标的 Role 原样返回。
///
/// 示例：`reindex(EdgeLabel(2), 7)` -> `EdgeLabel(7)`；`reindex(Participant { index: 1, top: false }, 4)` -> `index 4, top false`。
pub(crate) fn reindex(role: Role, i: usize) -> Role {
    match role {
        Role::Node(_) => Role::Node(i),
        Role::Edge(_) => Role::Edge(i),
        Role::EdgeLabel(_) => Role::EdgeLabel(i),
        Role::Cluster(_) => Role::Cluster(i),
        Role::Participant { top, .. } => Role::Participant { index: i, top },
        Role::Lifeline(_) => Role::Lifeline(i),
        Role::Message(_) => Role::Message(i),
        Role::Note(_) => Role::Note(i),
        Role::Activation(_) => Role::Activation(i),
        Role::Fragment(_) => Role::Fragment(i),
        Role::Group(_) => Role::Group(i),
        Role::Title | Role::Decoration | Role::Legend(_) => role,
    }
}

/// 动效类别：用 [`crate::motion::Motion`] 的哪一组。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Class {
    /// `Motion.node`（节点与参与者等其他元素）。
    Node,
    /// `Motion.edge`（边、边标签、消息）。
    Edge,
    /// `Motion.combo`（子图）。
    Combo,
}

/// Role 的动效类别。示例：`Message(0)` -> `Edge`；`Cluster(1)` -> `Combo`；`Note(0)` -> `Node`。
pub(crate) fn class(role: Role) -> Class {
    match role {
        Role::Edge(_) | Role::EdgeLabel(_) | Role::Message(_) => Class::Edge,
        Role::Cluster(_) => Class::Combo,
        _ => Class::Node,
    }
}

/// 图元是不是元素的"标签"部分（G6 `shape: 'label'`）：文字，或边标签的任何图元（底框）。
///
/// 示例：节点的 `Text` -> `true`；边标签的底框 `Shape` -> `true`；节点的 `Shape` -> `false`。
pub(crate) fn is_label(p: &Prim) -> bool {
    matches!(p, Prim::Text { .. }) || matches!(p.role(), Role::EdgeLabel(_))
}

/// 图元变体的序号（同一元素内按"同变体第几个"配对）。示例：`Shape` -> 0、`Text` -> 2。
pub(crate) fn variant(p: &Prim) -> usize {
    match p {
        Prim::Shape { .. } => 0,
        Prim::Path { .. } => 1,
        Prim::Text { .. } => 2,
        Prim::Polygon { .. } => 3,
    }
}

/// 元素键：有 id 时按种类 + id，否则按 Role（无元素的标题、装饰各自成一个元素，按出现顺序配对）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ElemKey<'a> {
    /// 种类 + id。
    Id(Kind, &'a str),
    /// Role（含下标）。
    Role(Role),
}

/// Role 的元素键。`ids` 为真（两边都有 keys）且这个 Role 有 id 时按 id。
///
/// 示例：`nodes ["a"]`：`key_of(Node(0), keys, true)` -> `Id(Node, "a")`；`ids = false` -> `Role(Node(0))`。
pub(crate) fn key_of<'a>(role: Role, keys: &'a crate::geom::Keys, ids: bool) -> ElemKey<'a> {
    match ids.then(|| keys.of(role)).flatten() {
        Some(id) => ElemKey::Id(kind(role), id),
        None => ElemKey::Role(role),
    }
}

/// 一份几何的元素表（CSR：`prims[start[e]..start[e + 1]]` 是元素 `e` 的图元，按绘制顺序）。
pub(crate) struct Elems<'a> {
    /// 每个图元所属的元素。
    pub elem: Vec<u32>,
    /// 每个元素在 `prims` 里的起点（长度 = 元素数 + 1）。
    pub start: Vec<u32>,
    /// 按元素排好的图元下标。
    pub prims: Vec<u32>,
    /// 元素键 → 元素。
    pub map: HashMap<ElemKey<'a>, u32>,
    /// 每个元素的外框 `[x0, y0, x1, y1]`（没有点时是反的空框）。
    pub bbox: Vec<[f64; 4]>,
}

impl<'a> Elems<'a> {
    /// 建元素表（元素按首次出现的顺序编号）。
    ///
    /// 示例：`[Shape(Node 0), Path(Edge 0), Text(Node 0)]` -> 元素 0 = 图元 `[0, 2]`，元素 1 = `[1]`。
    pub fn of(geom: &'a Geometry, ids: bool) -> Elems<'a> {
        let n = geom.prims.len();
        let mut map: HashMap<ElemKey<'a>, u32> = HashMap::with_capacity(n);
        let mut elem = Vec::with_capacity(n);
        let mut count: Vec<u32> = Vec::new();
        let mut bbox: Vec<[f64; 4]> = Vec::new();
        for p in &geom.prims {
            let next = count.len() as u32;
            let e = *map.entry(key_of(p.role(), &geom.keys, ids)).or_insert(next);
            if e == next {
                count.push(0);
                bbox.push([f64::MAX, f64::MAX, f64::MIN, f64::MIN]);
            }
            count[e as usize] += 1;
            grow(&mut bbox[e as usize], p);
            elem.push(e);
        }
        // 计数 → 起点，再按图元顺序填（元素内保持绘制顺序）。
        let mut start = Vec::with_capacity(count.len() + 1);
        let mut acc = 0u32;
        for c in &count {
            start.push(acc);
            acc += c;
        }
        start.push(acc);
        let mut fill: Vec<u32> = start[..count.len()].to_vec();
        let mut prims = vec![0u32; n];
        for (i, &e) in elem.iter().enumerate() {
            prims[fill[e as usize] as usize] = i as u32;
            fill[e as usize] += 1;
        }
        Elems {
            elem,
            start,
            prims,
            map,
            bbox,
        }
    }

    /// 元素 `e` 的图元下标。示例：见 [`Elems::of`]。
    pub fn prims_of(&self, e: u32) -> &[u32] {
        &self.prims[self.start[e as usize] as usize..self.start[e as usize + 1] as usize]
    }

    /// 元素 `e` 的外框中心（空元素是原点）。示例：形状 `(0, 0, 10, 20)` -> `(5, 10)`。
    pub fn center(&self, e: u32) -> Point {
        let [x0, y0, x1, y1] = self.bbox[e as usize];
        if x0 > x1 {
            return Point::default();
        }
        Point::new((x0 + x1) / 2.0, (y0 + y1) / 2.0)
    }
}

/// 把图元的外框并进 `b`。示例：空框并上矩形 `(0, 0, 2, 2)` -> `[0, 0, 2, 2]`。
fn grow(b: &mut [f64; 4], p: &Prim) {
    let mut add = |x: f64, y: f64| {
        b[0] = b[0].min(x);
        b[1] = b[1].min(y);
        b[2] = b[2].max(x);
        b[3] = b[3].max(y);
    };
    match p {
        Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
            add(rect.x, rect.y);
            add(rect.right(), rect.bottom());
        }
        Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
            for q in points {
                add(q.x, q.y);
            }
        }
    }
}
