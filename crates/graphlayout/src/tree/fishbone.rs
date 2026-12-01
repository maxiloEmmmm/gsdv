//! 鱼骨图（G6 `FishboneLayout`，`layouts/fishbone.ts`）：根是鱼头，第一层子节点是鱼刺（交替画在主骨
//! 上下两侧），奇数层节点沿斜线排、偶数层节点横向排；边带一个拐点（折线边画成鱼刺的形状）。
//!
//! 坐标按原版的递归定义算（带记忆）：`y` 由祖先、最后的后代、前一个兄弟的子树决定，`x` 由鱼刺的
//! 起点（辅助点）与斜率 `hGap / vGap` 决定；鱼刺的起点随已排好的鱼刺右移（`ribX`），所以按原版的
//! 顺序（后序：子节点先）计算。递归深度有上限，超出（病态的深链）时用父节点的坐标代替。

use super::forest::Forest;
use super::pack;
use crate::force::Param;
use crate::geom::Point;
use crate::graph::{Graph, Layout, LayoutError, Positions};
use crate::place::{finite, from_centers};

/// 鱼骨图的参数（字段名对应 G6 选项）。
#[derive(Debug, Clone, PartialEq)]
pub struct FishboneLayout {
    /// 鱼头在右（`direction: 'RL'`，默认）；否则在左（`LR`）。
    pub right_to_left: bool,
    /// 横向间距（`hGap`；默认所有节点里最大的宽）。
    pub hgap: Option<f64>,
    /// 纵向间距（`vGap`；默认最大的高）。
    pub vgap: Option<f64>,
    /// 鱼刺之间的距离（`getRibSep`，逐节点，默认 60）。
    pub rib_sep: Param,
    /// 节点尺寸（`nodeSize`；默认用图里的节点框）。
    pub node_size: Option<(f64, f64)>,
    /// 视口宽（`RL` 镜像用）。
    pub width: f64,
    /// 视口高（主骨在 `height / 2`）。
    pub height: f64,
    /// 终端适配：间距至少是最大节点框加这么多 px（`None` 与 G6 一致）。
    pub fit: Option<f64>,
}

/// 默认值同 G6（`RL`、ribSep 60），视口 640×480。
impl Default for FishboneLayout {
    fn default() -> FishboneLayout {
        FishboneLayout {
            right_to_left: true,
            hgap: None,
            vgap: None,
            rib_sep: Param::Default,
            node_size: None,
            width: 640.0,
            height: 480.0,
            fit: None,
        }
    }
}

/// 递归深度上限。
const MAX_DEPTH: usize = 1500;

/// 一棵鱼骨的计算状态。
struct Fish<'a> {
    /// 森林。
    f: &'a Forest,
    /// 节点尺寸。
    size: &'a dyn Fn(usize) -> (f64, f64),
    /// 鱼刺间距。
    rib: &'a dyn Fn(usize) -> f64,
    /// 横向间距。
    hgap: f64,
    /// 纵向间距。
    vgap: f64,
    /// 主骨的 y。
    mid: f64,
    /// 根的深度（多棵树时不是 0）。
    base: usize,
    /// 每个节点的横向占位（`getHorizontalOffset`）。
    off: Vec<f64>,
    /// y 的记忆。
    ymemo: Vec<Option<f64>>,
    /// x 的记忆。
    xmemo: Vec<Option<f64>>,
    /// 下一根鱼刺的起点（`ribX`）。
    rib_x: f64,
    /// 当前递归深度。
    depth: usize,
}

impl Fish<'_> {
    /// 相对深度。
    fn d(&self, v: usize) -> usize {
        self.f.depth[v] - self.base
    }

    /// 偶数层。
    fn even(&self, v: usize) -> bool {
        self.d(v).is_multiple_of(2)
    }

    /// 父节点（根返回自己）。
    fn par(&self, v: usize) -> usize {
        self.f.parent[v].unwrap_or(v)
    }

    /// 父节点的 y。
    fn py(&mut self, v: usize) -> f64 {
        let p = self.par(v);
        self.y(p)
    }

    /// 节点的 y（原版 `calculateY`）。
    fn y(&mut self, v: usize) -> f64 {
        if let Some(y) = self.ymemo[v] {
            return y;
        }
        if self.d(v) == 0 {
            return self.mid;
        }
        if self.depth > MAX_DEPTH {
            return self.mid;
        }
        self.depth += 1;
        let vg = self.vgap;
        let y = if !self.even(v) {
            match self.f.children[v].last().copied() {
                None => self.py(v) + vg,
                Some(last) if self.f.children[last].is_empty() => self.y(last) + vg,
                Some(_) => {
                    // 先序里最后的后代：一路取最后一个子节点。
                    let mut ld = v;
                    while let Some(&c) = self.f.children[ld].last() {
                        ld = c;
                    }
                    let y = if self.even(ld) {
                        self.py(ld)
                    } else {
                        self.y(ld)
                    };
                    y + vg
                }
            }
        } else {
            let p = self.par(v);
            let idx = self.f.children[p].iter().position(|&c| c == v).unwrap_or(0);
            if idx == 0 {
                self.py(p) + vg
            } else {
                let prev = self.f.children[p][idx - 1];
                if self.f.children[prev].is_empty() {
                    self.y(prev) + vg
                } else {
                    let mut best = f64::NEG_INFINITY;
                    for dsc in self.f.preorder(prev).into_iter().skip(1) {
                        let y = if self.even(dsc) {
                            self.py(dsc)
                        } else {
                            self.y(dsc)
                        };
                        best = best.max(y);
                    }
                    best + vg
                }
            }
        };
        self.depth -= 1;
        self.ymemo[v] = Some(y);
        y
    }

    /// 节点的 x（原版 `calculateX`）。
    fn x(&mut self, v: usize) -> f64 {
        if let Some(x) = self.xmemo[v] {
            return x;
        }
        if self.d(v) == 0 {
            return (self.size)(v).0 / 2.0;
        }
        if self.depth > MAX_DEPTH {
            return 0.0;
        }
        self.depth += 1;
        let x = if self.even(v) {
            self.aux(v) + self.off[v] + (self.size)(v).0 / 2.0
        } else {
            let dy = self.y(v) - self.py(v);
            self.aux(v) + dy * self.hgap / self.vgap
        };
        self.depth -= 1;
        self.xmemo[v] = Some(x);
        x
    }

    /// 辅助点（鱼刺 / 小刺的起点 x，原版 `getAuxiliaryPoint`，不记忆）。
    fn aux(&mut self, v: usize) -> f64 {
        if self.d(v) == 1 {
            return self.rib_x;
        }
        if self.depth > MAX_DEPTH {
            return 0.0;
        }
        self.depth += 1;
        let p = self.par(v);
        let a = if self.even(v) {
            let gp = self.par(p);
            let dy = self.y(v) - self.y(gp);
            self.aux(p) + dy * self.hgap / self.vgap
        } else {
            let idx = self.f.children[p].iter().position(|&c| c == v).unwrap_or(0);
            let following: f64 = self.f.children[p][idx..].iter().map(|&s| self.off[s]).sum();
            self.x(p) - following - (self.size)(p).0 / 2.0
        };
        self.depth -= 1;
        a
    }
}

impl Layout for FishboneLayout {
    /// 鱼骨图。示例：根带两个子节点、`RL` -> 根在最右，两根鱼刺一上一下、在根的左边。
    fn layout(&self, graph: &Graph) -> Result<Positions, LayoutError> {
        graph.validate()?;
        let forest = Forest::from_graph(graph);
        let n = graph.nodes.len();
        let fit = self.fit.map(|g| finite(g).max(0.0));
        let size = |v: usize| -> (f64, f64) {
            let (w, h) = match self.node_size {
                Some(s) if fit.is_none() => s,
                Some(s) => (
                    s.0.max(graph.nodes[v].width),
                    s.1.max(graph.nodes[v].height),
                ),
                None => (graph.nodes[v].width, graph.nodes[v].height),
            };
            (finite(w).clamp(0.0, 1.0e5), finite(h).clamp(0.0, 1.0e5))
        };
        let (max_w, max_h) = (0..n)
            .map(size)
            .fold((0.0f64, 0.0f64), |a, s| (a.0.max(s.0), a.1.max(s.1)));
        // G6 `vGap ||= max 高`：0 也当没给。
        let pick = |v: Option<f64>, d: f64| match v.map(finite) {
            Some(v) if v != 0.0 => v.clamp(-1.0e5, 1.0e5),
            _ => d,
        };
        let mut hgap = pick(self.hgap, max_w);
        let mut vgap = pick(self.vgap, max_h);
        if let Some(g) = fit {
            hgap = hgap.max(max_w + g);
            vgap = vgap.max(max_h + g);
        }
        // 斜率要除以 vGap：全是 0 尺寸的节点时给 1。
        if vgap.abs() < 1e-9 {
            vgap = 1.0;
        }
        let rib = |v: usize| finite(self.rib_sep.get(v, 60.0)).clamp(-1.0e5, 1.0e5);
        let mid = finite(self.height) / 2.0;
        // 横向占位（后序）：hGap × (子节点数 + 1) + 孙节点的占位之和。
        let mut off = vec![0.0f64; n];
        let mut centers = vec![Point::default(); n];
        let mut ctrl: Vec<Option<Point>> = vec![None; n];
        let mut trees = Vec::new();
        for &root in &forest.roots {
            let pre = forest.preorder(root);
            for &v in pre.iter().rev() {
                let mut o = hgap * (forest.children[v].len() + 1) as f64;
                for &c in &forest.children[v] {
                    for &gc in &forest.children[c] {
                        o += off[gc];
                    }
                }
                off[v] = o;
            }
            let mut fish = Fish {
                f: &forest,
                size: &size,
                rib: &rib,
                hgap,
                vgap,
                mid,
                base: forest.depth[root],
                off: std::mem::take(&mut off),
                ymemo: vec![None; n],
                xmemo: vec![None; n],
                rib_x: size(root).0 + rib(root),
                depth: 0,
            };
            // 原版 `layout`：后序（子节点先），每根鱼刺排完后把 `ribX` 推到已排节点的最右 + ribSep。
            let post = postorder(&forest, root);
            let mut tmp_rib = 0.0f64;
            for &v in &post {
                let y = fish.y(v);
                let x = fish.x(v);
                centers[v] = Point::new(x, y);
                if v == root {
                    continue;
                }
                let a = fish.aux(v);
                let cy = if fish.even(v) { y } else { fish.py(v) };
                ctrl[v] = Some(Point::new(a, cy));
                tmp_rib = tmp_rib.max(x + (fish.rib)(v));
                if fish.d(v) == 1 {
                    fish.rib_x = tmp_rib;
                }
            }
            off = std::mem::take(&mut fish.off);
            // 奇数下标的鱼刺翻到主骨的另一侧。
            let root_y = centers[root].y;
            for (k, &rib_node) in forest.children[root].iter().enumerate() {
                if k % 2 == 1 {
                    for v in forest.preorder(rib_node) {
                        centers[v].y = 2.0 * root_y - centers[v].y;
                        if let Some(c) = &mut ctrl[v] {
                            c.y = 2.0 * root_y - c.y;
                        }
                    }
                }
            }
            if self.right_to_left {
                let w = finite(self.width);
                for &v in &pre {
                    centers[v].x = w - centers[v].x;
                    if let Some(c) = &mut ctrl[v] {
                        c.x = w - c.x;
                    }
                }
            }
            trees.push(pre);
        }
        for c in centers.iter_mut() {
            *c = Point::new(finite(c.x), finite(c.y));
        }
        let before: Vec<Point> = centers.clone();
        pack(
            graph,
            &mut centers,
            &trees,
            false,
            fit.unwrap_or(0.0).max(40.0),
        );
        let mut out = from_centers(graph, &centers);
        // 边：挂父子关系的那条边经过拐点（与节点一起平移）。
        for (v, c) in ctrl.iter().enumerate() {
            let (Some(c), Some(e)) = (c, forest.parent_edge[v]) else {
                continue;
            };
            let (Some(r), Some(path)) = (out.nodes.get(v).copied(), out.edges.get_mut(e)) else {
                continue;
            };
            let (dx, dy) = (r.center().x - before[v].x, r.center().y - before[v].y);
            if path.len() == 2 && c.x.is_finite() && c.y.is_finite() {
                path.insert(1, Point::new(c.x + dx, c.y + dy));
            }
        }
        Ok(out)
    }
}

/// 子节点正序的后序（子节点先于父节点）。示例：`0 → [1, 2]`、`1 → [3]` -> `[3, 1, 2, 0]`。
fn postorder(f: &Forest, root: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(v) = stack.pop() {
        out.push(v);
        stack.extend(f.children[v].iter());
    }
    out.reverse();
    out
}
