//! 复合图（compound graph）分层：子图有边跨过边框时，成员留在父图的分层图里，子图框横跨成员
//! 所在的层（mermaid / dagre 的做法，这里是自己的实现）。
//!
//! - **分层**：加虚拟的根 R、每个子图的上边框 T(X) 与下边框 B(X)（dagre 的 nesting graph）：
//!   `T(X) → 成员 → B(X)`，嵌套子图的边框一层套一层。真实边的最小跨度放大成 `S = 2D + 2` 层
//!   （D 是最大嵌套深度），于是任意两层真实节点之间有固定的槽位：D 个下边框、1 个标签、D 个
//!   上边框；最长路径后把子图的上边框往下拉到紧贴成员，再删掉没人用的边框槽位。`D = 0` 时与
//!   普通分层完全一样。
//! - **虚拟节点归属**：长边的虚拟节点按 dagre 的 parentDummyChains 归到它经过的子图（还在子图的
//!   层范围内就算在里面），所以边从子图的上 / 下边框或侧面（在通道里）进出。
//! - **排序**：每个子图在它的每一层都有左右边框节点。每层按子图树分级排序：子图整体以成员重心的
//!   平均值参与父级排序，子图内部递归排序，所以成员在每层连续、边框在两端；兄弟子图之间用一个
//!   全局顺序（每轮扫描后按成员重心更新），保证跨层的左右关系一致。
//! - **坐标**：同一子图的左边框（右边框）在所有层上是同一个变量。每层相邻节点的间距 + 子图的最小
//!   宽度构成一张约束 DAG；用 VPSC 的 satisfy（Dwyer 等 2005：按拓扑序把违反约束的块合并，块位置取
//!   成员期望位置的加权平均）把逐层 PAV 扫描的结果投影成可行解，交替几轮。结果严格满足：同层不
//!   重叠、子图框是矩形且包住成员、兄弟子图互不相交。

use std::collections::VecDeque;

use super::{Group, Kind, LEdge, LNode, Params, Ranking, edge_weight, place_layer, sep};

/// 同层相邻的 a（左）、b（右）中心之间的最小距离（考虑子图边框与内边距）。
pub(super) fn dist(
    nodes: &[LNode],
    side: &[Option<(usize, bool)>],
    groups: &[Group],
    p: &Params,
    a: usize,
    b: usize,
) -> f64 {
    let (ca, cb) = (nodes[a].cross, nodes[b].cross);
    let sa = side.get(a).copied().flatten();
    let sb = side.get(b).copied().flatten();
    match (sa, sb) {
        // 子图在这一层是空的：左右边框之间至少是框的最小宽度。
        (Some((x, true)), Some((y, false))) if x == y => {
            let g = &groups[x];
            (g.pad.0 + g.pad.1).max(g.min_cross) - (ca + cb) / 2.0
        }
        // 左边框 → 框内第一个元素（节点或子子图的左边框）。
        (Some((x, true)), _) => groups[x].pad.0 + (cb - ca) / 2.0,
        // 框内最后一个元素 → 右边框。
        (_, Some((x, false))) => groups[x].pad.1 + (ca - cb) / 2.0,
        _ => sep(nodes, a, b, p),
    }
}

fn depth_of(groups: &[Group], g: usize) -> usize {
    let mut d = 1;
    let mut cur = groups[g].parent;
    while let Some(p) = cur {
        d += 1;
        cur = groups[p].parent;
        if d > groups.len() {
            break;
        }
    }
    d
}

/// 复合图分层。端点是子图本身的边（[`LEdge::groups`]）先按子图边框分层；这样排出环时
/// （例如 `A --> B` 两个子图，同时 B 里的节点又连回 A 里的节点：锚点之间无环，边框之间有环）
/// 退回按锚点分层。
///
/// 示例：子图 0 = {a}、子图 1 = {b}，边 `0 --> 1`（锚点 a → b，groups = (Some(0), Some(1)))
/// -> b 的层在子图 0 的下边框之后。
pub(super) fn rank(
    nodes: &[LNode],
    edges: &[LEdge],
    groups: &[Group],
    reversed: Vec<bool>,
) -> Ranking {
    rank_with(nodes, edges, groups, &reversed, true)
        .or_else(|| rank_with(nodes, edges, groups, &reversed, false))
        .expect("按锚点分层总有结果")
}

/// [`rank`] 的一次尝试。`group_ends` 为真时子图端点用边框，约束图有环就返回 `None`；为假时
/// 只用锚点（约束图一定无环，保险起见仍补上漏掉的节点），总是 `Some`。
///
/// 示例：上面 `rank` 的例子，`group_ends = false` -> b 只比 a 晚一个真实层，两个框可能在
/// rank 方向重叠。
fn rank_with(
    nodes: &[LNode],
    edges: &[LEdge],
    groups: &[Group],
    reversed: &[bool],
    group_ends: bool,
) -> Option<Ranking> {
    let n = nodes.len();
    let ng = groups.len();
    let depth: Vec<usize> = (0..ng).map(|g| depth_of(groups, g)).collect();
    let dmax = depth.iter().copied().max().unwrap_or(1);
    let s = 2 * dmax + 2;
    let top = |g: usize| n + g;
    let bot = |g: usize| n + ng + g;
    let root = n + 2 * ng;
    let total = root + 1;
    let mut succ: Vec<Vec<(usize, i64)>> = vec![Vec::new(); total];
    let mut pred: Vec<Vec<(usize, i64)>> = vec![Vec::new(); total];
    let mut add = |a: usize, b: usize, len: usize| {
        succ[a].push((b, len as i64));
        pred[b].push((a, len as i64));
    };
    let mut real_in = vec![0usize; n];
    let mut real_out = vec![0usize; n];
    let mut ends: Vec<Option<(usize, usize)>> = Vec::with_capacity(edges.len());
    for (i, e) in edges.iter().enumerate() {
        if e.from == e.to {
            ends.push(None);
            continue;
        }
        let ((a, ga), (b, gb)) = if reversed[i] {
            ((e.to, e.groups.1), (e.from, e.groups.0))
        } else {
            ((e.from, e.groups.0), (e.to, e.groups.1))
        };
        let (ga, gb) = if group_ends { (ga, gb) } else { (None, None) };
        if ga.is_none() && gb.is_none() {
            // 真实边的 minlen 是 2 × 长度；放大成长度 × S。
            add(a, b, e.minlen.max(1) * (dmax + 1));
            real_out[a] += 1;
            real_in[b] += 1;
            ends.push(Some((a, b)));
            continue;
        }
        // 子图端点：起点用下边框、终点用上边框。长度是两端槽位之差（模 S，至少跨过一个标签槽位），
        // 长度 > 1 的边再加整数个 S。只有真实端点计入出入度（锚点不因这条边被往下拉）。
        let class = |v: usize, d: usize| -> usize {
            if v < n {
                0
            } else if v < n + ng {
                dmax + 1 + d
            } else {
                dmax + 1 - d
            }
        };
        let (t, dt) = match ga {
            Some(g) => (bot(g), depth[g]),
            None => (a, 0),
        };
        let (h, dh) = match gb {
            Some(g) => (top(g), depth[g]),
            None => (b, 0),
        };
        let mut base = (class(h, dh) + s - class(t, dt)) % s;
        if base == 0 {
            base = s;
        }
        add(t, h, base + e.minlen.saturating_sub(2) * (dmax + 1));
        if ga.is_none() {
            real_out[a] += 1;
        }
        if gb.is_none() {
            real_in[b] += 1;
        }
        ends.push(Some((t, h)));
    }
    // 槽位（相对 R，模 S）：真实节点 0；深度 d 的下边框 D+1-d；标签 D+1；深度 d 的上边框 D+1+d。
    for (v, node) in nodes.iter().enumerate() {
        match node.group {
            None => add(root, v, s),
            Some(g) => {
                let len = dmax + 1 - depth[g];
                add(top(g), v, len);
                add(v, bot(g), len);
            }
        }
    }
    for (g, group) in groups.iter().enumerate() {
        match group.parent {
            None => add(root, top(g), dmax + 2),
            Some(p) => {
                add(top(p), top(g), 1);
                add(bot(g), bot(p), 1);
            }
        }
        add(top(g), bot(g), 2 * (dmax + 1 - depth[g]));
    }
    // 拓扑序（Kahn）；只用锚点时去环后只有真实边可能成环，所以一定是 DAG，保险起见补上漏掉的。
    // 用子图边框时可能成环（见 `rank`），交给调用方退回。
    let mut indeg: Vec<usize> = pred.iter().map(Vec::len).collect();
    let mut queue: VecDeque<usize> = (0..total).filter(|&v| indeg[v] == 0).collect();
    let mut topo = Vec::with_capacity(total);
    while let Some(v) = queue.pop_front() {
        topo.push(v);
        for &(w, _) in &succ[v] {
            indeg[w] -= 1;
            if indeg[w] == 0 {
                queue.push_back(w);
            }
        }
    }
    if topo.len() < total && group_ends && edges.iter().any(|e| e.groups != (None, None)) {
        return None;
    }
    if topo.len() < total {
        let mut seen = vec![false; total];
        for &v in &topo {
            seen[v] = true;
        }
        topo.extend((0..total).filter(|&v| !seen[v]));
    }
    let mut rank = vec![0i64; total];
    for &v in &topo {
        for &(w, len) in &succ[v] {
            rank[w] = rank[w].max(rank[v] + len);
        }
    }
    // 出边多的真实节点往下拉（同普通分层）；子图的上边框拉到紧贴成员。
    for _ in 0..2 {
        for &v in topo.iter().rev() {
            let pull = if v < n {
                nodes[v].kind == Kind::Real
                    && real_out[v] > 0
                    && (real_in[v] < real_out[v] || real_in[v] == 0)
            } else {
                v < n + ng
            };
            if !pull || succ[v].is_empty() {
                continue;
            }
            let lowest = succ[v]
                .iter()
                .map(|&(w, len)| rank[w] - len)
                .min()
                .expect("非空");
            if lowest > rank[v] {
                rank[v] = lowest;
            }
        }
    }
    // 子图里没有任何边的成员（孤立成员）排到子图里有边的成员的最上一层（dagre 的 nesting graph +
    // network simplex 也把它们收进子图已占的层）。为什么需要：最长路径把孤立成员排在上边框
    // 紧后面，子图于是从很靠前的层一直跨到有边成员所在的层；两个兄弟子图（语料 flowchart/188 的
    // APA 与 BAPA，各有一个孤立的 Q）在 rank 方向重叠，只能在 cross 方向错开，图被拉长一倍、
    // 框里大片空白。只往下移，且不超过有边成员的最上一层，所以仍在子图的上下边框之间。
    let isolated = |v: usize| nodes[v].kind == Kind::Real && real_in[v] == 0 && real_out[v] == 0;
    let mut content_top: Vec<Option<i64>> = vec![None; ng];
    for v in (0..n).filter(|&v| nodes[v].kind == Kind::Real && !isolated(v)) {
        let mut cur = nodes[v].group;
        let mut guard = 0;
        while let Some(g) = cur
            && guard <= ng
        {
            content_top[g] = Some(content_top[g].map_or(rank[v], |r| r.min(rank[v])));
            cur = groups[g].parent;
            guard += 1;
        }
    }
    let mut moved = false;
    for v in (0..n).filter(|&v| isolated(v)) {
        if let Some(g) = nodes[v].group
            && let Some(r) = content_top[g]
            && r > rank[v]
        {
            rank[v] = r;
            moved = true;
        }
    }
    if moved {
        // 孤立成员移动后，上边框再拉到紧贴成员（逆拓扑序：内层子图的上边框先定）。
        for &v in topo.iter().rev().filter(|&&v| v >= n && v < n + ng) {
            if let Some(lowest) = succ[v].iter().map(|&(w, len)| rank[w] - len).min()
                && lowest > rank[v]
            {
                rank[v] = lowest;
            }
        }
    }
    // 压缩：保留真实槽位、标签槽位与有边框的层。
    let lo = (0..root).map(|v| rank[v]).min().unwrap_or(0);
    let hi = (0..root).map(|v| rank[v]).max().unwrap_or(0);
    let len = (hi - lo + 1).max(1) as usize;
    let mut border_rank = vec![false; len];
    for v in n..root {
        border_rank[(rank[v] - lo) as usize] = true;
    }
    let (s64, lab) = (s as i64, (dmax + 1) as i64);
    let mut map = vec![0usize; len];
    let mut next = 0usize;
    for (k, m) in map.iter_mut().enumerate() {
        let r = lo + k as i64;
        let class = r.rem_euclid(s64);
        if class == 0 || class == lab || border_rank[k] {
            *m = next;
            next += 1;
        } else {
            *m = next.saturating_sub(1);
        }
    }
    let at = |r: i64| map[(r - lo) as usize];
    let label_rank = edges
        .iter()
        .zip(&ends)
        .map(|(e, end)| {
            let (a, b) = (*end)?;
            e.label?;
            let (ra, rb) = (rank[a], rank[b]);
            // a 之后的第一个标签槽位（a 是真实节点时是 ra + lab；子图端点时 a 是下边框）。
            let first = ra + (lab - ra).rem_euclid(s64);
            if first >= rb {
                return None;
            }
            // 离中点最近的标签槽位。
            let kmax = (rb - 1 - first) / s64;
            let mid2 = rb + ra - 2 * first; // 2 × (中点 - 第一个槽位)
            let k = ((mid2 as f64) / (2.0 * s as f64))
                .round()
                .clamp(0.0, kmax as f64) as i64;
            Some(at(first + k * s64))
        })
        .collect();
    Some(Ranking {
        reversed: reversed.to_vec(),
        rank: (0..n).map(|v| at(rank[v])).collect(),
        label_rank,
        span: (0..ng)
            .map(|g| (at(rank[top(g)]), at(rank[bot(g)])))
            .collect(),
    })
}

/// 长边上每个虚拟节点所在的子图（dagre 的 parentDummyChains）：先沿起点的子图链往外走，过了
/// 子图的下边框层才出来；到公共祖先后再往终点的子图链里走，到了子图的上边框层就算进去。
pub(super) fn chain_groups(
    groups: &[Group],
    span: &[(usize, usize)],
    ga: Option<usize>,
    gb: Option<usize>,
    ranks: std::ops::Range<usize>,
) -> Vec<Option<usize>> {
    let anc = |g: Option<usize>| {
        let mut out = Vec::new();
        let mut cur = g;
        while let Some(x) = cur {
            out.push(Some(x));
            cur = groups[x].parent;
            if out.len() > groups.len() {
                break;
            }
        }
        out.push(None);
        out
    };
    let (pa, pb) = (anc(ga), anc(gb));
    let lca = pa.iter().copied().find(|x| pb.contains(x)).unwrap_or(None);
    let ia = pa.iter().position(|&x| x == lca).unwrap_or(pa.len() - 1);
    let ib = pb.iter().position(|&x| x == lca).unwrap_or(pb.len() - 1);
    let mut path: Vec<Option<usize>> = pa[..=ia].to_vec();
    path.extend(pb[..ib].iter().rev());
    let mut out = Vec::with_capacity(ranks.len());
    let mut idx = 0;
    let mut ascending = true;
    for r in ranks {
        if ascending {
            while path[idx] != lca && path[idx].is_some_and(|x| span[x].1 < r) {
                idx += 1;
            }
            if path[idx] == lca {
                ascending = false;
            }
        }
        if !ascending {
            while idx + 1 < path.len() && path[idx + 1].is_some_and(|x| span[x].0 <= r) {
                idx += 1;
            }
        }
        out.push(path[idx]);
    }
    out
}

/// 排序单元：一个节点，或一个子图在本层的整段。
enum Unit {
    Node(usize),
    Group(usize, Vec<usize>),
}

/// 复合图的排序与坐标。
pub(super) struct Compound<'a> {
    groups: &'a [Group],
    span: &'a [(usize, usize)],
    nodes: &'a [LNode],
    side: &'a [Option<(usize, bool)>],
    p: &'a Params,
    /// 每个子图（末尾一项是本图）的直接子子图。
    children: Vec<Vec<usize>>,
    /// 每个子图每层（从上边框层起）的 (左, 右) 边框节点。
    borders: Vec<Vec<(usize, usize)>>,
    /// 兄弟子图之间的全局顺序（越小越靠左）。
    gorder: Vec<usize>,
    /// 本轮扫描里每个子图成员重心的 (加权和, 权重和)。
    acc: Vec<(f64, f64)>,
}

impl<'a> Compound<'a> {
    pub(super) fn new(
        groups: &'a [Group],
        span: &'a [(usize, usize)],
        nodes: &'a [LNode],
        side: &'a [Option<(usize, bool)>],
        p: &'a Params,
        rank: &[usize],
        order0: &[usize],
    ) -> Self {
        let ng = groups.len();
        let mut children = vec![Vec::new(); ng + 1];
        for (g, group) in groups.iter().enumerate() {
            children[group.parent.unwrap_or(ng)].push(g);
        }
        let mut borders: Vec<Vec<(usize, usize)>> = span
            .iter()
            .map(|&(t, b)| vec![(usize::MAX, usize::MAX); b - t + 1])
            .collect();
        for (v, s) in side.iter().enumerate() {
            if let Some((x, left)) = *s {
                let slot = &mut borders[x][rank[v] - span[x].0];
                if left {
                    slot.0 = v;
                } else {
                    slot.1 = v;
                }
            }
        }
        // 初始的兄弟顺序：成员在初始 DFS 顺序里第一次出现的位置。
        let mut first = vec![usize::MAX; ng];
        for (i, &v) in order0.iter().enumerate() {
            if side[v].is_some() {
                continue;
            }
            let mut cur = nodes[v].group;
            while let Some(x) = cur {
                if first[x] != usize::MAX {
                    break;
                }
                first[x] = i;
                cur = groups[x].parent;
            }
        }
        let mut gorder = vec![0usize; ng];
        for sibs in &children {
            let mut s = sibs.clone();
            s.sort_by_key(|&g| (first[g], g));
            for (i, g) in s.into_iter().enumerate() {
                gorder[g] = i;
            }
        }
        Compound {
            groups,
            span,
            nodes,
            side,
            p,
            children,
            borders,
            gorder,
            acc: vec![(0.0, 0.0); ng],
        }
    }

    fn dist(&self, a: usize, b: usize) -> f64 {
        dist(self.nodes, self.side, self.groups, self.p, a, b)
    }

    /// 相邻交换只在同一子图的两个节点之间做。
    pub(super) fn can_swap(&self, a: usize, b: usize) -> bool {
        self.side[a].is_none()
            && self.side[b].is_none()
            && self.nodes[a].group == self.nodes[b].group
    }

    /// 按 (重心, 权重, 节点) 分级排好第 `li` 层：子图在每层连续、边框在两端、兄弟子图按全局顺序。
    pub(super) fn arrange(
        &mut self,
        li: usize,
        layer: &mut Vec<usize>,
        keyed: &[(f64, f64, usize)],
        pos_of: &[usize],
    ) {
        let ng = self.groups.len();
        let mut members: Vec<Vec<(f64, f64, usize)>> = vec![Vec::new(); ng + 1];
        for &(k, w, v) in keyed {
            if self.side[v].is_none() {
                members[self.nodes[v].group.unwrap_or(ng)].push((k, w, v));
            }
        }
        let mut out = Vec::with_capacity(layer.len());
        self.rec(None, li, &members, pos_of, &mut out);
        if out.len() == layer.len() {
            *layer = out;
        } else {
            debug_assert!(false, "复合图排序丢了节点");
        }
    }

    fn rec(
        &mut self,
        grp: Option<usize>,
        li: usize,
        members: &[Vec<(f64, f64, usize)>],
        pos_of: &[usize],
        out: &mut Vec<usize>,
    ) -> (f64, f64) {
        let ng = self.groups.len();
        let gi = grp.unwrap_or(ng);
        let mut units: Vec<(f64, f64, Unit)> = Vec::new();
        let (mut kw, mut w) = (0.0, 0.0);
        for &(k, wt, v) in &members[gi] {
            units.push((k, pos_of[v] as f64, Unit::Node(v)));
            kw += k * wt;
            w += wt;
        }
        for ci in 0..self.children[gi].len() {
            let y = self.children[gi][ci];
            let (t, b) = self.span[y];
            if li < t || li > b {
                continue;
            }
            let mut sub = Vec::new();
            let (ykw, yw) = self.rec(Some(y), li, members, pos_of, &mut sub);
            let tie = pos_of[self.borders[y][li - t].0] as f64;
            let key = if yw > 0.0 { ykw / yw } else { tie };
            self.acc[y].0 += ykw;
            self.acc[y].1 += yw;
            kw += ykw;
            w += yw;
            units.push((key, tie, Unit::Group(y, sub)));
        }
        units.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        // 兄弟子图占的位置不变，按全局顺序重新分配。
        let mut slots: Vec<Option<Unit>> = units.into_iter().map(|u| Some(u.2)).collect();
        let gslots: Vec<usize> = (0..slots.len())
            .filter(|&i| matches!(slots[i], Some(Unit::Group(..))))
            .collect();
        if gslots.len() > 1 {
            let mut gs: Vec<Unit> = gslots
                .iter()
                .map(|&i| slots[i].take().expect("有"))
                .collect();
            gs.sort_by_key(|u| match u {
                Unit::Group(y, _) => self.gorder[*y],
                Unit::Node(_) => 0,
            });
            for (&i, u) in gslots.iter().zip(gs) {
                slots[i] = Some(u);
            }
        }
        let bounds = grp.map(|x| self.borders[x][li - self.span[x].0]);
        if let Some((l, _)) = bounds {
            out.push(l);
        }
        for u in slots.into_iter().flatten() {
            match u {
                Unit::Node(v) => out.push(v),
                Unit::Group(_, sub) => out.extend(sub),
            }
        }
        if let Some((_, r)) = bounds {
            out.push(r);
        }
        (kw, w)
    }

    /// 一轮扫描结束：`update` 时按本轮成员重心更新兄弟子图的全局顺序，返回顺序是否变了。
    pub(super) fn end_sweep(&mut self, update: bool) -> bool {
        let mut changed = false;
        if update {
            for sibs in &self.children {
                if sibs.len() < 2 || sibs.iter().any(|&y| self.acc[y].1 <= 0.0) {
                    continue;
                }
                let mut s = sibs.clone();
                s.sort_by(|&a, &b| {
                    let ka = self.acc[a].0 / self.acc[a].1;
                    let kb = self.acc[b].0 / self.acc[b].1;
                    ka.total_cmp(&kb).then(self.gorder[a].cmp(&self.gorder[b]))
                });
                let mut old = sibs.clone();
                old.sort_by_key(|&g| self.gorder[g]);
                if old != s {
                    changed = true;
                    for (i, g) in s.into_iter().enumerate() {
                        self.gorder[g] = i;
                    }
                }
            }
        }
        self.acc.iter_mut().for_each(|a| *a = (0.0, 0.0));
        changed
    }

    /// cross 坐标：逐层 PAV 扫描与 VPSC 投影交替。约束图有环（不该发生）时返回 `None`。
    pub(super) fn coordinates(
        &self,
        layers: &[Vec<usize>],
        up: &[Vec<usize>],
        down: &[Vec<usize>],
    ) -> Option<Vec<f64>> {
        let n = self.nodes.len();
        let ng = self.groups.len();
        // 变量（块）：子图 x 的左边框是 2x，右边框是 2x+1，其余节点各自一个。
        let mut nb = 2 * ng;
        let blk: Vec<usize> = self
            .side
            .iter()
            .map(|s| match *s {
                Some((x, true)) => 2 * x,
                Some((x, false)) => 2 * x + 1,
                None => {
                    nb += 1;
                    nb - 1
                }
            })
            .collect();
        let mut bcross = vec![0.0; nb];
        for v in 0..n {
            bcross[blk[v]] = self.nodes[v].cross;
        }
        let mut cons: Vec<Con> = Vec::new();
        for l in layers {
            for w in l.windows(2) {
                cons.push(Con {
                    l: blk[w[0]],
                    r: blk[w[1]],
                    gap: self.dist(w[0], w[1]),
                });
            }
        }
        for (x, g) in self.groups.iter().enumerate() {
            cons.push(Con {
                l: 2 * x,
                r: 2 * x + 1,
                gap: (g.pad.0 + g.pad.1).max(g.min_cross) - bcross[2 * x],
            });
        }
        let (topo, in_of) = topo_order(nb, &cons)?;
        // 初始：从左紧排。
        let mut x = vec![0.0f64; nb];
        repair(&mut x, &cons, &topo, &in_of);
        let mut pos: Vec<f64> = (0..n).map(|v| x[blk[v]]).collect();
        let mut idx = vec![0usize; n];
        for l in layers {
            for (i, &v) in l.iter().enumerate() {
                idx[v] = i;
            }
        }
        let dist = |a: usize, b: usize| self.dist(a, b);
        let sweep = |pos: &mut Vec<f64>, x: &[f64], li: usize, use_up: bool, use_down: bool| {
            let l = &layers[li];
            let mut desired = Vec::with_capacity(l.len());
            let mut weight = Vec::with_capacity(l.len());
            for &v in l {
                if self.side[v].is_some() {
                    desired.push(x[blk[v]]);
                    weight.push(0.05);
                    continue;
                }
                let mut s = 0.0;
                let mut ws = 0.0;
                if use_up {
                    for &u in &up[v] {
                        let w = edge_weight(self.nodes, u, v);
                        s += w * pos[u];
                        ws += w;
                    }
                }
                if use_down {
                    for &d in &down[v] {
                        let w = edge_weight(self.nodes, v, d);
                        s += w * pos[d];
                        ws += w;
                    }
                }
                if ws > 0.0 {
                    desired.push(s / ws);
                    weight.push(ws);
                } else {
                    desired.push(pos[v]);
                    weight.push(0.05);
                }
            }
            let placed = place_layer(l, &desired, &weight, &dist);
            for (&v, p) in l.iter().zip(placed) {
                pos[v] = p;
            }
        };
        // 投影：节点期望留在扫描后的位置；子图边框期望紧贴成员（各层里最靠外的成员）。
        let project = |pos: &mut Vec<f64>, x: &mut Vec<f64>| {
            let mut d = vec![0.0; nb];
            let mut w = vec![1.0; nb];
            for v in 0..n {
                if self.side[v].is_none() {
                    d[blk[v]] = pos[v];
                }
            }
            for (g, rows) in self.borders.iter().enumerate() {
                let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
                let t = self.span[g].0;
                for (k, &(lv, rv)) in rows.iter().enumerate() {
                    let l = &layers[t + k];
                    let next = l[idx[lv] + 1];
                    if next != rv {
                        lo = lo.min(pos[next] - dist(lv, next));
                    }
                    let prev = l[idx[rv] - 1];
                    if prev != lv {
                        hi = hi.max(pos[prev] + dist(prev, rv));
                    }
                }
                d[2 * g] = if lo.is_finite() { lo } else { x[2 * g] };
                d[2 * g + 1] = if hi.is_finite() { hi } else { x[2 * g + 1] };
                w[2 * g] = 0.1;
                w[2 * g + 1] = 0.1;
            }
            *x = satisfy(&d, &w, &cons, &topo, &in_of);
            repair(x, &cons, &topo, &in_of);
            for v in 0..n {
                pos[v] = x[blk[v]];
            }
        };
        for _ in 0..6 {
            for li in 1..layers.len() {
                sweep(&mut pos, &x, li, true, false);
            }
            for li in (0..layers.len().saturating_sub(1)).rev() {
                sweep(&mut pos, &x, li, false, true);
            }
            project(&mut pos, &mut x);
        }
        for li in 0..layers.len() {
            sweep(&mut pos, &x, li, true, true);
        }
        project(&mut pos, &mut x);
        // 平移到从 0 开始（左边界）；字符格再取整。
        let min_left = (0..nb)
            .map(|b| x[b] - bcross[b] / 2.0)
            .fold(f64::INFINITY, f64::min);
        if min_left.is_finite() {
            x.iter_mut().for_each(|v| *v -= min_left);
        }
        if self.p.grid {
            let mut left: Vec<f64> = (0..nb).map(|b| (x[b] - bcross[b] / 2.0).round()).collect();
            for &b in &topo {
                for &c in &in_of[b] {
                    let l = cons[c].l;
                    let need =
                        (left[l] + (bcross[l] - bcross[b]) / 2.0 + cons[c].gap - 1e-9).ceil();
                    if left[b] < need {
                        left[b] = need;
                    }
                }
            }
            for b in 0..nb {
                x[b] = left[b] + bcross[b] / 2.0;
            }
        }
        Some((0..n).map(|v| x[blk[v]]).collect())
    }
}

/// 分离约束：`x[r] ≥ x[l] + gap`。
struct Con {
    l: usize,
    r: usize,
    gap: f64,
}

/// 约束图的拓扑序与每个变量的入约束；有环时返回 `None`。
fn topo_order(n: usize, cons: &[Con]) -> Option<(Vec<usize>, Vec<Vec<usize>>)> {
    let mut in_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut out_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, c) in cons.iter().enumerate() {
        in_of[c.r].push(i);
        out_of[c.l].push(i);
    }
    let mut indeg: Vec<usize> = in_of.iter().map(Vec::len).collect();
    let mut queue: VecDeque<usize> = (0..n).filter(|&v| indeg[v] == 0).collect();
    let mut topo = Vec::with_capacity(n);
    while let Some(v) = queue.pop_front() {
        topo.push(v);
        for &c in &out_of[v] {
            let r = cons[c].r;
            indeg[r] -= 1;
            if indeg[r] == 0 {
                queue.push_back(r);
            }
        }
    }
    (topo.len() == n).then_some((topo, in_of))
}

/// 按拓扑序把每个变量推到满足所有入约束的位置（只往右推）。
fn repair(x: &mut [f64], cons: &[Con], topo: &[usize], in_of: &[Vec<usize>]) {
    for &b in topo {
        for &c in &in_of[b] {
            let need = x[cons[c].l] + cons[c].gap;
            if x[b] < need {
                x[b] = need;
            }
        }
    }
}

/// VPSC 的 satisfy（Dwyer、Marriott、Stuckey 2005）：在分离约束下让 Σ w (x - d)² 尽量小。按拓扑序
/// 处理变量，所在块有违反的入约束时与约束左端的块合并（块内相对位置固定，块位置取加权平均）。
fn satisfy(d: &[f64], w: &[f64], cons: &[Con], topo: &[usize], in_of: &[Vec<usize>]) -> Vec<f64> {
    let n = d.len();
    let mut block_of: Vec<usize> = (0..n).collect();
    let mut offset = vec![0.0f64; n];
    let mut vars: Vec<Vec<usize>> = (0..n).map(|v| vec![v]).collect();
    let mut wsum: Vec<f64> = w.iter().map(|w| w.max(1e-6)).collect();
    let mut wpos: Vec<f64> = (0..n).map(|v| wsum[v] * d[v]).collect();
    let mut incons: Vec<Vec<usize>> = in_of.to_vec();
    for &v in topo {
        let mut b = block_of[v];
        loop {
            let list = std::mem::take(&mut incons[b]);
            let mut kept = Vec::with_capacity(list.len());
            let mut best: Option<usize> = None;
            let mut worst = 1e-9;
            let pb = wpos[b] / wsum[b];
            for c in list {
                let con = &cons[c];
                let bl = block_of[con.l];
                if bl == b {
                    continue;
                }
                kept.push(c);
                let viol = wpos[bl] / wsum[bl] + offset[con.l] + con.gap - (pb + offset[con.r]);
                if viol > worst {
                    worst = viol;
                    best = Some(c);
                }
            }
            incons[b] = kept;
            let Some(c) = best else { break };
            let (l, r, gap) = (cons[c].l, cons[c].r, cons[c].gap);
            let bl = block_of[l];
            // 以 bl 为参照：b 里的变量整体平移 shift，使 r 正好在 l 右边 gap 处。
            let shift = offset[l] + gap - offset[r];
            let (keep, drop, delta) = if vars[b].len() <= vars[bl].len() {
                (bl, b, shift)
            } else {
                (b, bl, -shift)
            };
            let moved = std::mem::take(&mut vars[drop]);
            for &u in &moved {
                offset[u] += delta;
                block_of[u] = keep;
            }
            vars[keep].extend(moved);
            wpos[keep] += wpos[drop] - delta * wsum[drop];
            wsum[keep] += wsum[drop];
            let extra = std::mem::take(&mut incons[drop]);
            incons[keep].extend(extra);
            b = keep;
        }
    }
    (0..n)
        .map(|v| {
            let b = block_of[v];
            wpos[b] / wsum[b] + offset[v]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn satisfy_keeps_order_and_gaps() {
        // 0 → 1 → 2，期望位置挤在一起。
        let cons = vec![
            Con {
                l: 0,
                r: 1,
                gap: 2.0,
            },
            Con {
                l: 1,
                r: 2,
                gap: 2.0,
            },
        ];
        let (topo, in_of) = topo_order(3, &cons).unwrap();
        let x = satisfy(&[0.0, 0.0, 0.0], &[1.0, 1.0, 1.0], &cons, &topo, &in_of);
        assert!((x[1] - x[0] - 2.0).abs() < 1e-9);
        assert!((x[2] - x[1] - 2.0).abs() < 1e-9);
        assert!((x[0] + x[1] + x[2]).abs() < 1e-9, "{x:?}");
    }

    #[test]
    fn cycles_in_constraints_are_reported() {
        let cons = vec![
            Con {
                l: 0,
                r: 1,
                gap: 1.0,
            },
            Con {
                l: 1,
                r: 0,
                gap: 1.0,
            },
        ];
        assert!(topo_order(2, &cons).is_none());
    }
}
