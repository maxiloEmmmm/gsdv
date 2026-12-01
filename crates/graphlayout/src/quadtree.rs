//! Barnes–Hut 四叉树：力导向布局里"每个节点受所有节点斥力"从 O(n²) 降到 O(n log n)。
//!
//! 每个格子记录成员的电荷和（带符号，算力）、按电荷绝对值加权的中心（算方向）与成员的最大半径
//! （碰撞查询剪枝）。远处的格子（`格子边长 < θ × 距离`）整体当成一个质点；近处展开到叶子逐个算。
//! 建树按象限原地划分下标数组，不逐个插入；重合的点（或深度到上限）留在同一个叶子里。

/// 格子：正方形区域与聚合量。
#[derive(Debug, Clone, Copy)]
struct Cell {
    /// 左上角 x。
    x0: f64,
    /// 左上角 y。
    y0: f64,
    /// 边长。
    size: f64,
    /// 按 |电荷| 加权的中心 x。
    cx: f64,
    /// 按 |电荷| 加权的中心 y。
    cy: f64,
    /// 电荷和（带符号）。
    charge: f64,
    /// 成员的最大半径。
    rmax: f64,
    /// 四个子格（`u32::MAX` 表示没有）；叶子全是 `u32::MAX`。
    children: [u32; 4],
    /// 叶子的成员：`order[start..end]`。
    start: u32,
    /// 叶子成员的结束位置（不含）。
    end: u32,
}

/// 没有子格。
const NONE: u32 = u32::MAX;

/// 最深的层数：再往下的点都放进同一个叶子（重合点或极近的点）。
const MAX_DEPTH: usize = 40;

/// 叶子里最多直接放几个点（再多就分裂）：小叶子逐个精确算，比再分几层便宜。
const LEAF_SIZE: usize = 4;

/// 四叉树（建好后只读）。
#[derive(Debug, Clone)]
pub struct QuadTree {
    /// 格子，`cells[0]` 是根。
    cells: Vec<Cell>,
    /// 按叶子分组后的点下标。
    order: Vec<u32>,
    /// 点的 x。
    x: Vec<f64>,
    /// 点的 y。
    y: Vec<f64>,
    /// 点的电荷。
    charge: Vec<f64>,
    /// 点的半径。
    radius: Vec<f64>,
}

impl QuadTree {
    /// 由点坐标、电荷与半径建树（`charge` / `radius` 为空时按 1 / 0）。非有限坐标当 0。
    ///
    /// 示例：`build(&[0., 10.], &[0., 0.], &[1., 1.], &[])` -> 根的电荷 2、中心 `(5, 0)`。
    pub fn build(x: &[f64], y: &[f64], charge: &[f64], radius: &[f64]) -> QuadTree {
        let n = x.len().min(y.len());
        let fin = |v: f64| if v.is_finite() { v } else { 0.0 };
        let mut t = QuadTree {
            cells: Vec::with_capacity(2 * n + 1),
            order: (0..n as u32).collect(),
            x: x[..n].iter().copied().map(fin).collect(),
            y: y[..n].iter().copied().map(fin).collect(),
            charge: (0..n)
                .map(|i| charge.get(i).copied().map_or(1.0, fin))
                .collect(),
            radius: (0..n)
                .map(|i| radius.get(i).copied().map_or(0.0, fin))
                .collect(),
        };
        if n == 0 {
            return t;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for i in 0..n {
            x0 = x0.min(t.x[i]);
            y0 = y0.min(t.y[i]);
            x1 = x1.max(t.x[i]);
            y1 = y1.max(t.y[i]);
        }
        let size = (x1 - x0).max(y1 - y0).max(1e-9);
        let mut order = std::mem::take(&mut t.order);
        t.node(&mut order, 0, x0, y0, size, 0);
        t.order = order;
        t
    }

    /// 递归建一个格子（`idx` 是 `order[base..base + idx.len()]`），返回格子下标。
    ///
    /// 示例：两个点分在左右两半 -> 根有两个叶子子格。
    fn node(
        &mut self,
        idx: &mut [u32],
        base: usize,
        x0: f64,
        y0: f64,
        size: f64,
        depth: usize,
    ) -> u32 {
        let me = self.cells.len() as u32;
        self.cells.push(Cell {
            x0,
            y0,
            size,
            cx: 0.0,
            cy: 0.0,
            charge: 0.0,
            rmax: 0.0,
            children: [NONE; 4],
            start: base as u32,
            end: (base + idx.len()) as u32,
        });
        // 只在很深时检查"全部重合"（重合的点永远分不开）；浅层的检查是白费的 O(n)。
        let coincident = depth > 16
            && idx.iter().all(|&i| {
                self.x[i as usize] == self.x[idx[0] as usize]
                    && self.y[i as usize] == self.y[idx[0] as usize]
            });
        if idx.len() > LEAF_SIZE && depth < MAX_DEPTH && !coincident {
            let (mx, my) = (x0 + size / 2.0, y0 + size / 2.0);
            // 先按 y 分上下，再各自按 x 分左右：象限 0 左上、1 右上、2 左下、3 右下。
            let mid = partition(idx, |i| self.y[i as usize] < my);
            let (top, bottom) = idx.split_at_mut(mid);
            let tl = partition(top, |i| self.x[i as usize] < mx);
            let bl = partition(bottom, |i| self.x[i as usize] < mx);
            let h = size / 2.0;
            let parts = [
                (0, tl, x0, y0),
                (tl, mid, mx, y0),
                (mid, mid + bl, x0, my),
                (mid + bl, idx.len(), mx, my),
            ];
            let mut children = [NONE; 4];
            for (q, &(a, b, cx0, cy0)) in parts.iter().enumerate() {
                if b > a {
                    children[q] = self.node(&mut idx[a..b], base + a, cx0, cy0, h, depth + 1);
                }
            }
            self.cells[me as usize].children = children;
            // 聚合子格。
            let (mut w, mut sx, mut sy, mut q, mut r) = (0.0, 0.0, 0.0, 0.0, 0.0f64);
            for &c in children.iter().filter(|&&c| c != NONE) {
                let cell = self.cells[c as usize];
                let a = cell.charge.abs();
                w += a;
                sx += cell.cx * a;
                sy += cell.cy * a;
                q += cell.charge;
                r = r.max(cell.rmax);
            }
            self.finish(me, w, sx, sy, q, r, idx);
        } else {
            let (mut w, mut sx, mut sy, mut q, mut r) = (0.0, 0.0, 0.0, 0.0, 0.0f64);
            for &i in idx.iter() {
                let i = i as usize;
                let a = self.charge[i].abs();
                w += a;
                sx += self.x[i] * a;
                sy += self.y[i] * a;
                q += self.charge[i];
                r = r.max(self.radius[i]);
            }
            self.finish(me, w, sx, sy, q, r, idx);
        }
        me
    }

    /// 写入格子的聚合量；电荷全为 0 时中心取成员的平均位置。示例：见 [`QuadTree::build`]。
    #[allow(clippy::too_many_arguments)]
    fn finish(&mut self, me: u32, w: f64, sx: f64, sy: f64, q: f64, r: f64, idx: &[u32]) {
        let (cx, cy) = if w > 0.0 {
            (sx / w, sy / w)
        } else {
            let k = idx.len().max(1) as f64;
            (
                idx.iter().map(|&i| self.x[i as usize]).sum::<f64>() / k,
                idx.iter().map(|&i| self.y[i as usize]).sum::<f64>() / k,
            )
        };
        let c = &mut self.cells[me as usize];
        c.cx = cx;
        c.cy = cy;
        c.charge = q;
        c.rmax = r;
    }

    /// Barnes–Hut 远场：对点 `skip`（位置 `(px, py)`）以外的所有点调用 `f(dx, dy, 电荷)`，
    /// `(dx, dy)` 是从该点指向质点的向量；`格子边长 < theta × 距离` 的格子合成一个质点。
    ///
    /// 示例：两个点 `(0,0)`、`(10,0)`，对点 0 -> `f(10, 0, 1)` 一次。
    pub fn far_field(
        &self,
        skip: usize,
        px: f64,
        py: f64,
        theta: f64,
        mut f: impl FnMut(f64, f64, f64),
    ) {
        if self.cells.is_empty() {
            return;
        }
        let theta2 = theta * theta;
        let mut stack = Stack::new();
        while let Some(c) = stack.pop() {
            let cell = &self.cells[c as usize];
            let (dx, dy) = (cell.cx - px, cell.cy - py);
            let d2 = dx * dx + dy * dy;
            let leaf = cell.children == [NONE; 4];
            // 含查询点自己的格子不合成（否则把自己的电荷算进去）；叶子里有多个点时远处也合成。
            let inside = px >= cell.x0
                && px <= cell.x0 + cell.size
                && py >= cell.y0
                && py <= cell.y0 + cell.size;
            if !inside && cell.size * cell.size < theta2 * d2 {
                f(dx, dy, cell.charge);
                continue;
            }
            if leaf {
                for &j in &self.order[cell.start as usize..cell.end as usize] {
                    let j = j as usize;
                    if j != skip {
                        f(self.x[j] - px, self.y[j] - py, self.charge[j]);
                    }
                }
            } else {
                for &k in &cell.children {
                    if k != NONE {
                        stack.push(k);
                    }
                }
            }
        }
    }

    /// 近邻：对可能与圆 `(px, py, r)` 相交的点 `j`（含查询点自己）调用 `f(j)`。只按外接框剪枝，
    /// 调用方自己判断是否真的相交、是否跳过自己或已算过的对。
    ///
    /// 示例：点 `(0,0)` 半径 5、`(8,0)` 半径 5，查询点 0 -> `f(0)`、`f(1)`。
    pub fn near(&self, px: f64, py: f64, r: f64, mut f: impl FnMut(usize)) {
        if self.cells.is_empty() {
            return;
        }
        let mut stack = Stack::new();
        while let Some(c) = stack.pop() {
            let cell = &self.cells[c as usize];
            let reach = r + cell.rmax;
            if cell.x0 > px + reach
                || cell.x0 + cell.size < px - reach
                || cell.y0 > py + reach
                || cell.y0 + cell.size < py - reach
            {
                continue;
            }
            if cell.children == [NONE; 4] {
                for &j in &self.order[cell.start as usize..cell.end as usize] {
                    f(j as usize);
                }
            } else {
                for &k in &cell.children {
                    if k != NONE {
                        stack.push(k);
                    }
                }
            }
        }
    }
}

/// 遍历用的定长栈（不分配）：深度上限 [`MAX_DEPTH`]，每层最多压 3 个兄弟，容量足够。
struct Stack {
    /// 元素。
    buf: [u32; 4 * MAX_DEPTH + 8],
    /// 个数。
    len: usize,
}

impl Stack {
    /// 只含根（格子 0）的栈。示例：`Stack::new().pop()` -> `Some(0)`。
    fn new() -> Stack {
        Stack {
            buf: [0; 4 * MAX_DEPTH + 8],
            len: 1,
        }
    }
    /// 压栈（满了就丢，理论上不会发生）。示例：`push(3)` 后 `pop()` -> `Some(3)`。
    fn push(&mut self, v: u32) {
        if self.len < self.buf.len() {
            self.buf[self.len] = v;
            self.len += 1;
        }
    }
    /// 出栈。示例：空栈 -> `None`。
    fn pop(&mut self) -> Option<u32> {
        self.len = self.len.checked_sub(1)?;
        Some(self.buf[self.len])
    }
}

/// 原地划分：满足 `pred` 的排到前面，返回分界位置（不稳定）。示例：`[3,1,2]`、`< 2` -> `[1,3,2]`、1。
fn partition(v: &mut [u32], pred: impl Fn(u32) -> bool) -> usize {
    let mut k = 0;
    for i in 0..v.len() {
        if pred(v[i]) {
            v.swap(i, k);
            k += 1;
        }
    }
    k
}
