//! d3 `forceManyBody` 与它用的 d3-quadtree（ISC 许可，Mike Bostock），逐句移植：`cover` / `add` 建树、
//! `visitAfter(accumulate)` 聚合强度与重心、`visit(apply)` 前序遍历（子节点 0..3）。树的形状、遍历顺序与浮点
//! 运算顺序都与 d3 相同，所以 [`super::D3ForceLayout`] 的结果与 d3（G2 `forceGraph`、G6 `d3-force`）逐点一致。
//!
//! 与 [`crate::quadtree`] 的区别：那棵树按象限原地划分、叶子放多个点，给其余力导向算法剪枝用；这里要的是
//! 与 d3 完全相同的 Barnes–Hut 近似。

/// 四叉树节点：内部节点有四个子节点；叶子存一个点，坐标重合的点用 `next` 串起来。
#[derive(Debug, Clone)]
struct Quad {
    /// 四个子节点（象限 0 左上、1 右上、2 左下、3 右下）；叶子为 `None`。
    children: Option<[Option<usize>; 4]>,
    /// 叶子的点下标（内部节点无意义）。
    data: usize,
    /// 与本叶子坐标重合的下一个叶子。
    next: Option<usize>,
    /// `accumulate` 的强度和。
    value: f64,
    /// 按 |强度| 加权的重心 x（叶子是点的 x）。
    x: f64,
    /// 按 |强度| 加权的重心 y。
    y: f64,
}

/// d3 `quadtree(nodes, x, y).visitAfter(accumulate)` 的结果（建好后只读）。
#[derive(Debug, Clone)]
pub struct ManyBodyTree {
    /// 全部节点，`root` 指向根。
    quads: Vec<Quad>,
    /// 根（空树为 `None`）。
    root: Option<usize>,
    /// 根的范围 `[x0, y0, x1, y1]`（d3 `_x0.._y1`；空树全是 NaN）。
    extent: [f64; 4],
}

/// `forceManyBody` 一次作用的参数。
#[derive(Debug, Clone, Copy)]
pub struct ManyBodyParams {
    /// `alpha`。
    pub alpha: f64,
    /// `theta²`（d3 默认 0.81）。
    pub theta2: f64,
    /// `distanceMin²`（d3 默认 1）。
    pub distance_min2: f64,
    /// `distanceMax²`（d3 默认无穷）。
    pub distance_max2: f64,
}

impl ManyBodyTree {
    /// 由节点坐标与强度建树并聚合（d3 `force(alpha)` 的前半）。
    ///
    /// 示例：`build(&[0., 10.], &[0., 0.], &[-30., -30.])` -> 根的强度和 -60、重心 `(5, 0)`。
    pub fn build(x: &[f64], y: &[f64], strengths: &[f64]) -> ManyBodyTree {
        let (mut x0, mut y0, mut x1, mut y1) = (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        for (&px, &py) in x.iter().zip(y) {
            x0 = x0.min(px);
            y0 = y0.min(py);
            x1 = x1.max(px);
            y1 = y1.max(py);
        }
        let mut tree = ManyBodyTree {
            quads: Vec::with_capacity(x.len() * 2),
            root: None,
            extent: [f64::NAN; 4],
        };
        if x0 > x1 || y0 > y1 {
            return tree;
        }
        tree.cover(x0, y0);
        tree.cover(x1, y1);
        for i in 0..x.len().min(y.len()) {
            tree.add(i, x, y);
        }
        if let Some(root) = tree.root {
            tree.accumulate(root, x, y, strengths);
        }
        tree
    }

    /// d3 `cover`（树为空时只扩展范围：每次翻倍向点所在方向延伸）。
    ///
    /// 示例：空树 `cover(0.5, 0.5)` -> 范围 `[0, 0, 1, 1]`。
    fn cover(&mut self, x: f64, y: f64) {
        let [mut x0, mut y0, mut x1, mut y1] = self.extent;
        if x0.is_nan() {
            x0 = x.floor();
            x1 = x0 + 1.0;
            y0 = y.floor();
            y1 = y0 + 1.0;
        } else {
            let mut z = if x1 - x0 == 0.0 { 1.0 } else { x1 - x0 };
            while x0 > x || x >= x1 || y0 > y || y >= y1 {
                let i = (usize::from(y < y0) << 1) | usize::from(x < x0);
                z *= 2.0;
                match i {
                    0 => (x1, y1) = (x0 + z, y0 + z),
                    1 => (x0, y1) = (x1 - z, y0 + z),
                    2 => (x1, y0) = (x0 + z, y1 - z),
                    _ => (x0, y0) = (x1 - z, y1 - z),
                }
            }
        }
        self.extent = [x0, y0, x1, y1];
    }

    /// 新叶子，返回下标。示例：`leaf(3)` -> 存点 3 的叶子。
    fn leaf(&mut self, data: usize) -> usize {
        self.quads.push(Quad {
            children: None,
            data,
            next: None,
            value: 0.0,
            x: 0.0,
            y: 0.0,
        });
        self.quads.len() - 1
    }

    /// 新内部节点，返回下标。示例：`internal()` -> 四个空子节点。
    fn internal(&mut self) -> usize {
        let k = self.leaf(usize::MAX);
        self.quads[k].children = Some([None; 4]);
        k
    }

    /// 把 `child` 挂到 `parent` 的第 `i` 个象限（`parent` 为 `None` 时当根）。
    fn set_child(&mut self, parent: Option<usize>, i: usize, child: usize) {
        match parent {
            Some(p) => {
                if let Some(c) = self.quads[p].children.as_mut() {
                    c[i] = Some(child);
                }
            }
            None => self.root = Some(child),
        }
    }

    /// d3-quadtree `add`：下到点所在的叶子；与叶子的点重合时串在一起，否则一直分裂到两点分开。
    ///
    /// 示例：范围 `[0, 0, 1, 1]` 里加 `(0.2, 0.2)`、`(0.8, 0.8)` -> 根是内部节点，两点在象限 0 与 3。
    fn add(&mut self, d: usize, xs: &[f64], ys: &[f64]) {
        let (x, y) = (xs[d], ys[d]);
        let [mut x0, mut y0, mut x1, mut y1] = self.extent;
        let leaf = self.leaf(d);
        let Some(mut node) = self.root else {
            self.root = Some(leaf);
            return;
        };
        let mut parent: Option<usize> = None;
        let mut i = 0;
        while let Some(children) = self.quads[node].children {
            let (xm, ym) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let right = x >= xm;
            if right {
                x0 = xm
            } else {
                x1 = xm
            }
            let bottom = y >= ym;
            if bottom {
                y0 = ym
            } else {
                y1 = ym
            }
            parent = Some(node);
            i = (usize::from(bottom) << 1) | usize::from(right);
            match children[i] {
                Some(c) => node = c,
                None => {
                    self.set_child(parent, i, leaf);
                    return;
                }
            }
        }
        let (xp, yp) = (xs[self.quads[node].data], ys[self.quads[node].data]);
        if x == xp && y == yp {
            self.quads[leaf].next = Some(node);
            self.set_child(parent, i, leaf);
            return;
        }
        loop {
            let fresh = self.internal();
            self.set_child(parent, i, fresh);
            parent = Some(fresh);
            let (xm, ym) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let right = x >= xm;
            if right {
                x0 = xm
            } else {
                x1 = xm
            }
            let bottom = y >= ym;
            if bottom {
                y0 = ym
            } else {
                y1 = ym
            }
            i = (usize::from(bottom) << 1) | usize::from(right);
            let j = (usize::from(yp >= ym) << 1) | usize::from(xp >= xm);
            if i != j {
                self.set_child(parent, j, node);
                self.set_child(parent, i, leaf);
                return;
            }
        }
    }

    /// d3 forceManyBody `accumulate`（后序：子节点先算）：内部节点的强度和与按 |强度| 加权的重心，
    /// 叶子是重合各点的强度和。
    ///
    /// 示例：两个 -30 的叶子在 `(0, 0)`、`(10, 0)` -> 父节点 -60、`(5, 0)`。
    fn accumulate(&mut self, q: usize, xs: &[f64], ys: &[f64], strengths: &[f64]) {
        if let Some(children) = self.quads[q].children {
            let (mut s, mut weight, mut x, mut y) = (0.0, 0.0, 0.0, 0.0);
            for c in children.into_iter().flatten() {
                self.accumulate(c, xs, ys, strengths);
                let cq = &self.quads[c];
                let w = cq.value.abs();
                if w != 0.0 {
                    s += cq.value;
                    weight += w;
                    x += w * cq.x;
                    y += w * cq.y;
                }
            }
            let quad = &mut self.quads[q];
            quad.x = x / weight;
            quad.y = y / weight;
            quad.value = s;
        } else {
            let data = self.quads[q].data;
            let mut s = 0.0;
            let mut k = Some(q);
            while let Some(j) = k {
                s += strengths.get(self.quads[j].data).copied().unwrap_or(0.0);
                k = self.quads[j].next;
            }
            let quad = &mut self.quads[q];
            quad.x = xs[data];
            quad.y = ys[data];
            quad.value = s;
        }
    }

    /// d3 forceManyBody `apply`：节点 `i` 受的力加到速度 `v` 上（与 d3 一样逐项累加，浮点顺序相同）。
    /// 远处的格子（`宽² / θ² < 距离²`）整体当一个质点；近处展开到叶子逐个算；`jiggle` 给重合时的小偏移。
    ///
    /// 示例：两个 -30 的节点相距 10、alpha 1 -> 各自向外加 `10 × 30 / 100 = 3`。
    pub fn apply(
        &self,
        i: usize,
        (xs, ys): (&[f64], &[f64]),
        strengths: &[f64],
        p: ManyBodyParams,
        v: &mut (f64, f64),
        jiggle: &mut impl FnMut() -> f64,
    ) {
        let Some(root) = self.root else { return };
        let [x0, y0, x1, y1] = self.extent;
        let mut stack = vec![(root, x0, y0, x1, y1)];
        while let Some((q, qx0, qy0, qx1, qy1)) = stack.pop() {
            let quad = &self.quads[q];
            if quad.value == 0.0 {
                continue;
            }
            let mut x = quad.x - xs[i];
            let mut y = quad.y - ys[i];
            let w = qx1 - qx0;
            let mut l = x * x + y * y;
            // 足够远：整个格子当一个质点。
            if w * w / p.theta2 < l {
                if l < p.distance_max2 {
                    if x == 0.0 {
                        x = jiggle();
                        l += x * x;
                    }
                    if y == 0.0 {
                        y = jiggle();
                        l += y * y;
                    }
                    if l < p.distance_min2 {
                        l = (p.distance_min2 * l).sqrt();
                    }
                    v.0 += x * quad.value * p.alpha / l;
                    v.1 += y * quad.value * p.alpha / l;
                }
                continue;
            }
            if let Some(children) = quad.children {
                let (xm, ym) = ((qx0 + qx1) / 2.0, (qy0 + qy1) / 2.0);
                let boxes = [
                    (qx0, qy0, xm, ym),
                    (xm, qy0, qx1, ym),
                    (qx0, ym, xm, qy1),
                    (xm, ym, qx1, qy1),
                ];
                // 前序遍历：象限 0 先访问，所以倒着压栈。
                for k in (0..4).rev() {
                    if let Some(c) = children[k] {
                        let (a, b, c2, d) = boxes[k];
                        stack.push((c, a, b, c2, d));
                    }
                }
                continue;
            }
            if l >= p.distance_max2 {
                continue;
            }
            // 叶子：自己不受自己的力；重合的点（或别的点）在这里逐个算。
            if quad.data != i || quad.next.is_some() {
                if x == 0.0 {
                    x = jiggle();
                    l += x * x;
                }
                if y == 0.0 {
                    y = jiggle();
                    l += y * y;
                }
                if l < p.distance_min2 {
                    l = (p.distance_min2 * l).sqrt();
                }
            }
            let mut k = Some(q);
            while let Some(j) = k {
                let d = self.quads[j].data;
                if d != i {
                    let w = strengths.get(d).copied().unwrap_or(0.0) * p.alpha / l;
                    v.0 += x * w;
                    v.1 += y * w;
                }
                k = self.quads[j].next;
            }
        }
    }
}
