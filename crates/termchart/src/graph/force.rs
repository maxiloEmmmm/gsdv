//! 力导向布局：移植 d3-force v3（forceSimulation、forceLink、forceManyBody、forceCenter、
//! forceX / forceY；ISC 许可，Mike Bostock）。与 G2 `forceGraph` 一样，停止计时器后同步迭代
//! `ceil(log(alphaMin) / log(1 - alphaDecay))` = 300 步。
//!
//! 多体斥力与 d3 一样用 Barnes-Hut 四叉树（d3-quadtree 的 cover / add / visit / visitAfter
//! 顺序逐一移植，theta 0.9），随机抖动用与 d3 相同的 LCG：布局与 G2 一致且确定。

use super::Lcg;

/// 力导向参数。
#[derive(Debug, Clone, Copy)]
pub struct ForceOptions {
    /// 连通（`forceCenter`）；为假时用 `forceX` / `forceY` 把分离的子图拉向中心。
    pub joint: bool,
    /// 多体力强度（负数为斥力）。
    pub node_strength: f64,
    /// 连线力强度；`None` 用 d3 默认 `1 / min(度(源), 度(目标))`。
    pub link_strength: Option<f64>,
    /// 连线目标长度。
    pub link_distance: f64,
}

impl Default for ForceOptions {
    fn default() -> Self {
        ForceOptions {
            joint: true,
            node_strength: -30.0,
            link_strength: None,
            link_distance: 30.0,
        }
    }
}

/// 运行模拟，返回每个节点的 (x, y)。`links` 为节点下标对。
pub fn simulate(n: usize, links: &[(usize, usize)], o: ForceOptions) -> Vec<(f64, f64)> {
    let mut random = Lcg::default();
    let mut jiggle = move || (random.next_f64() - 0.5) * 1e-6;
    // 初始位置：叶序螺旋（d3 `initializeNodes`）。
    let initial_angle = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    let mut x: Vec<f64> = Vec::with_capacity(n);
    let mut y: Vec<f64> = Vec::with_capacity(n);
    for i in 0..n {
        let radius = 10.0 * (0.5 + i as f64).sqrt();
        let angle = i as f64 * initial_angle;
        x.push(radius * angle.cos());
        y.push(radius * angle.sin());
    }
    let (mut vx, mut vy) = (vec![0.0; n], vec![0.0; n]);
    let links: Vec<(usize, usize)> = links
        .iter()
        .copied()
        .filter(|&(s, t)| s < n && t < n)
        .collect();
    let mut count = vec![0usize; n];
    for &(s, t) in &links {
        count[s] += 1;
        count[t] += 1;
    }
    let bias: Vec<f64> = links
        .iter()
        .map(|&(s, t)| count[s] as f64 / (count[s] + count[t]) as f64)
        .collect();
    let strengths: Vec<f64> = links
        .iter()
        .map(|&(s, t)| {
            o.link_strength
                .unwrap_or_else(|| 1.0 / count[s].min(count[t]).max(1) as f64)
        })
        .collect();
    let alpha_min: f64 = 0.001;
    let alpha_decay = 1.0 - alpha_min.powf(1.0 / 300.0);
    let velocity_decay = 0.6;
    let steps = (alpha_min.ln() / (1.0 - alpha_decay).ln()).ceil() as usize;
    let mut alpha = 1.0;
    for _ in 0..steps {
        alpha += (0.0 - alpha) * alpha_decay;
        // forceLink
        for (k, &(s, t)) in links.iter().enumerate() {
            let mut dx = x[t] + vx[t] - x[s] - vx[s];
            if dx == 0.0 {
                dx = jiggle();
            }
            let mut dy = y[t] + vy[t] - y[s] - vy[s];
            if dy == 0.0 {
                dy = jiggle();
            }
            let l = (dx * dx + dy * dy).sqrt();
            let l = (l - o.link_distance) / l * alpha * strengths[k];
            let (dx, dy) = (dx * l, dy * l);
            let b = bias[k];
            vx[t] -= dx * b;
            vy[t] -= dy * b;
            vx[s] += dx * (1.0 - b);
            vy[s] += dy * (1.0 - b);
        }
        // forceManyBody（Barnes-Hut，theta 0.9）
        let tree = QuadTree::build(&x, &y, o.node_strength);
        for i in 0..n {
            tree.apply(
                i,
                &x,
                &y,
                alpha,
                o.node_strength,
                &mut vx,
                &mut vy,
                &mut jiggle,
            );
        }
        if o.joint {
            // forceCenter(0, 0)
            if n > 0 {
                let sx = x.iter().sum::<f64>() / n as f64;
                let sy = y.iter().sum::<f64>() / n as f64;
                for i in 0..n {
                    x[i] -= sx;
                    y[i] -= sy;
                }
            }
        } else {
            // forceX(0) / forceY(0)，强度 0.1
            for i in 0..n {
                vx[i] += -x[i] * 0.1 * alpha;
                vy[i] += -y[i] * 0.1 * alpha;
            }
        }
        for i in 0..n {
            vx[i] *= velocity_decay;
            x[i] += vx[i];
            vy[i] *= velocity_decay;
            y[i] += vy[i];
        }
    }
    x.into_iter().zip(y).collect()
}

/// d3-quadtree 节点：内部节点有四个子节点；叶子存一个点，坐标重合的点用 `next` 串起来。
struct Quad {
    children: Option<[Option<usize>; 4]>,
    data: usize,
    next: Option<usize>,
    /// accumulate 结果：强度和与按强度加权的重心。
    value: f64,
    x: f64,
    y: f64,
}

/// d3 `quadtree(nodes, x, y).visitAfter(accumulate)`。
struct QuadTree {
    quads: Vec<Quad>,
    root: Option<usize>,
    extent: [f64; 4],
}

impl QuadTree {
    fn build(x: &[f64], y: &[f64], strength: f64) -> QuadTree {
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
        let mut tree = QuadTree {
            quads: Vec::with_capacity(x.len() * 2),
            root: None,
            extent: [f64::NAN; 4],
        };
        if x0 > x1 || y0 > y1 {
            return tree;
        }
        tree.cover(x0, y0);
        tree.cover(x1, y1);
        for i in 0..x.len() {
            tree.add(i, x, y);
        }
        if let Some(root) = tree.root {
            tree.accumulate(root, x, y, strength);
        }
        tree
    }

    /// d3 `cover`（树为空时只扩展范围：每次翻倍向点所在方向延伸）。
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

    fn internal(&mut self) -> usize {
        let k = self.leaf(usize::MAX);
        self.quads[k].children = Some([None; 4]);
        k
    }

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

    /// d3-quadtree `add`。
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

    /// d3 forceManyBody `accumulate`（后序：子节点先算）。
    fn accumulate(&mut self, q: usize, xs: &[f64], ys: &[f64], strength: f64) {
        if let Some(children) = self.quads[q].children {
            let (mut s, mut weight, mut x, mut y) = (0.0, 0.0, 0.0, 0.0);
            for c in children.into_iter().flatten() {
                self.accumulate(c, xs, ys, strength);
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
                s += strength;
                k = self.quads[j].next;
            }
            let quad = &mut self.quads[q];
            quad.x = xs[data];
            quad.y = ys[data];
            quad.value = s;
        }
    }

    /// d3 forceManyBody `apply`：对节点 `i` 前序遍历四叉树（子节点 0..3）。
    #[allow(clippy::too_many_arguments)]
    fn apply(
        &self,
        i: usize,
        xs: &[f64],
        ys: &[f64],
        alpha: f64,
        strength: f64,
        vx: &mut [f64],
        vy: &mut [f64],
        jiggle: &mut impl FnMut() -> f64,
    ) {
        let Some(root) = self.root else { return };
        let [x0, y0, x1, y1] = self.extent;
        let mut stack = vec![(root, x0, y0, x1, y1)];
        const THETA2: f64 = 0.9 * 0.9;
        while let Some((q, qx0, qy0, qx1, qy1)) = stack.pop() {
            let quad = &self.quads[q];
            if quad.value == 0.0 {
                continue;
            }
            let mut x = quad.x - xs[i];
            let mut y = quad.y - ys[i];
            let w = qx1 - qx0;
            let mut l = x * x + y * y;
            if w * w / THETA2 < l {
                if x == 0.0 {
                    x = jiggle();
                    l += x * x;
                }
                if y == 0.0 {
                    y = jiggle();
                    l += y * y;
                }
                if l < 1.0 {
                    l = l.sqrt();
                }
                vx[i] += x * quad.value * alpha / l;
                vy[i] += y * quad.value * alpha / l;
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
                for k in (0..4).rev() {
                    if let Some(c) = children[k] {
                        let (a, b, c2, d) = boxes[k];
                        stack.push((c, a, b, c2, d));
                    }
                }
                continue;
            }
            if quad.data != i || quad.next.is_some() {
                if x == 0.0 {
                    x = jiggle();
                    l += x * x;
                }
                if y == 0.0 {
                    y = jiggle();
                    l += y * y;
                }
                if l < 1.0 {
                    l = l.sqrt();
                }
            }
            let mut k = Some(q);
            while let Some(j) = k {
                if self.quads[j].data != i {
                    let w = strength * alpha / l;
                    vx[i] += x * w;
                    vy[i] += y * w;
                }
                k = self.quads[j].next;
            }
        }
    }
}
