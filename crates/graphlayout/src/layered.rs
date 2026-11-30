//! 分层图（Sugiyama）的核心步骤，在"层坐标系"里工作：层沿 rank 轴（向下）排，
//! 同层节点沿 cross 轴（向右）排。方向变换由调用方做。
//!
//! 1. 去环：贪心反馈弧集，指向前面的边反向。
//! 2. 分层：最长路径，再把只有出边多的节点往下拉（缩短边长，近似网络单纯形的效果）。
//! 3. 长边拆成虚拟节点链；带标签的边在中间那层放一个"标签节点"。
//! 4. 交叉最小化：重心法上下扫描若干轮 + 相邻交换，保留交叉最少的排列。
//! 5. cross 坐标：每层按顺序与最小间距约束做加权保序回归（PAV），上下扫描若干轮，长边链权重大
//!    以拉直。
//! 6. 通道走线（[`channel`]）：相邻两层之间的边分配横向轨道。
//!
//! 有复合子图（[`Group`]，成员留在本图里、框横跨多层的子图）时，2、4、5 步换成
//! `compound` 里的复合图版本：分层带上下边框层，排序让每个子图在每层连续，坐标让子图的
//! 左右边框跨层对齐。

pub mod channel;
mod compound;
mod simple;

pub use simple::LayeredLayout;

/// 节点种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 真实节点或原子子图（超级节点）。
    Real,
    /// 长边的虚拟节点。
    Dummy,
    /// 边标签节点。
    Label,
    /// 复合子图在某一层的左 / 右边框。
    Border,
}

/// 节点。
#[derive(Debug, Clone)]
pub struct LNode {
    /// cross 方向尺寸。
    pub cross: f64,
    /// rank 方向尺寸。
    pub rank: f64,
    /// 种类。
    pub kind: Kind,
    /// 所在的复合子图（`None` 是本图）。
    pub group: Option<usize>,
}

/// 边（输入）。
#[derive(Debug, Clone)]
pub struct LEdge {
    /// 起点。
    pub from: usize,
    /// 终点。
    pub to: usize,
    /// 最少跨的层数。
    pub minlen: usize,
    /// 标签尺寸（cross, rank）。
    pub label: Option<(f64, f64)>,
    /// 端点是复合子图本身时的子图编号（起点, 终点）；`from` / `to` 仍是它的锚点成员（链从锚点画，
    /// 在框上截断）。分层时这一端用子图的下（起点）/ 上（终点）边框代替锚点：`A --> B` 两个子图
    /// 时 B 整个排在 A 后面，而不是只有两个锚点有先后、两个框在 rank 方向重叠后被迫横向错开。
    pub groups: (Option<usize>, Option<usize>),
}

/// 复合子图：成员留在本图的分层图里，子图框横跨成员所在的层。
#[derive(Debug, Clone)]
pub struct Group {
    /// 父子图（`None` 是本图）。
    pub parent: Option<usize>,
    /// cross 方向起始 / 末尾一侧从框外沿到内容的距离（含边框线）。
    pub pad: (f64, f64),
    /// 框在 cross 方向的最小宽度（放标题）。
    pub min_cross: f64,
}

/// 间距参数。
#[derive(Debug, Clone, Copy)]
pub struct Params {
    /// 真实节点之间的间距。
    pub node_sep: f64,
    /// 涉及虚拟节点的间距。
    pub dummy_sep: f64,
    /// 坐标取整。
    pub grid: bool,
    /// 交叉最小化轮数上限。
    pub order_iters: usize,
}

/// 一条边在分层图里的链：从层序靠前的一端到靠后的一端。
#[derive(Debug, Clone)]
pub struct Chain {
    /// 经过的节点（含两端）。
    pub nodes: Vec<usize>,
    /// 是否被反向（原边从 `nodes.last()` 指向 `nodes[0]`）。
    pub reversed: bool,
    /// 标签节点（若有）。
    pub label: Option<usize>,
}

/// 结果。
#[derive(Debug, Clone)]
pub struct Layered {
    /// 所有节点（输入节点在前，然后是虚拟节点，最后是子图边框）。
    pub nodes: Vec<LNode>,
    /// 每个节点的层。
    pub rank: Vec<usize>,
    /// 每层的节点（按 cross 顺序）。
    pub layers: Vec<Vec<usize>>,
    /// 每个节点的 cross 中心坐标。
    pub pos: Vec<f64>,
    /// 每条输入边的链（自环为空链）。
    pub chains: Vec<Chain>,
    /// 子图边框节点：(子图, 是左边框)。
    pub side: Vec<Option<(usize, bool)>>,
    /// 每个复合子图的上 / 下边框层。
    pub span: Vec<(usize, usize)>,
    /// 每个复合子图框在 cross 方向的 (左, 右) 外沿。
    pub group_cross: Vec<(f64, f64)>,
}

impl Layered {
    /// 同层相邻的 a（左）、b（右）中心之间的最小距离。
    pub fn min_dist(&self, groups: &[Group], p: &Params, a: usize, b: usize) -> f64 {
        compound::dist(&self.nodes, &self.side, groups, p, a, b)
    }
}

/// 分层结果：每条边是否反向、每个节点的层。
#[derive(Debug, Clone)]
pub struct Ranking {
    /// 每条边是否反向。
    pub reversed: Vec<bool>,
    /// 每个节点的层。
    pub rank: Vec<usize>,
    /// 每条边标签节点所在的层（`None` 时取两端中间）。
    pub label_rank: Vec<Option<usize>>,
    /// 每个复合子图的上 / 下边框层。
    pub span: Vec<(usize, usize)>,
}

/// 去环 + 分层（只看节点种类与所在子图，不看尺寸）。
pub fn rank(nodes: &[LNode], edges: &[LEdge], groups: &[Group]) -> Ranking {
    let reversed = break_cycles(nodes.len(), edges);
    if !groups.is_empty() {
        return compound::rank(nodes, edges, groups, reversed);
    }
    let rank = assign_ranks(nodes, edges, &reversed);
    Ranking {
        reversed,
        rank,
        label_rank: vec![None; edges.len()],
        span: Vec::new(),
    }
}

/// 一步完成：[`rank`] + [`build`]。
pub fn layout(
    nodes: Vec<LNode>,
    edges: &[LEdge],
    groups: &[Group],
    params: &Params,
    max_nodes: usize,
) -> Option<Layered> {
    let r = rank(&nodes, edges, groups);
    build(nodes, edges, r, groups, params, max_nodes)
}

/// 拆长边、排序、定 cross 坐标；`max_nodes` 限制节点总数（含虚拟节点与子图边框，超过返回 `None`）。
pub fn build(
    nodes: Vec<LNode>,
    edges: &[LEdge],
    ranking: Ranking,
    groups: &[Group],
    params: &Params,
    max_nodes: usize,
) -> Option<Layered> {
    let Ranking {
        reversed,
        rank,
        label_rank,
        span,
    } = ranking;
    // 拆长边。
    let mut all = nodes;
    let mut rank = rank;
    let mut chains = Vec::with_capacity(edges.len());
    for (i, e) in edges.iter().enumerate() {
        if e.from == e.to {
            chains.push(Chain {
                nodes: Vec::new(),
                reversed: false,
                label: None,
            });
            continue;
        }
        let (a, b) = if reversed[i] {
            (e.to, e.from)
        } else {
            (e.from, e.to)
        };
        let (ra, rb) = (rank[a], rank[b]);
        let mut path = vec![a];
        let mut label = None;
        let mid = label_rank[i]
            .filter(|&r| r > ra && r < rb)
            .unwrap_or(ra + (rb - ra) / 2);
        let on_path = if groups.is_empty() || rb <= ra + 1 {
            Vec::new()
        } else {
            compound::chain_groups(groups, &span, all[a].group, all[b].group, ra + 1..rb)
        };
        for r in ra + 1..rb {
            if all.len() >= max_nodes {
                return None;
            }
            let is_label = e.label.is_some() && r == mid && label.is_none();
            let (c, h) = if is_label {
                e.label.expect("有标签")
            } else {
                (if params.grid { 1.0 } else { 0.0 }, 0.0)
            };
            all.push(LNode {
                cross: c,
                rank: h,
                kind: if is_label { Kind::Label } else { Kind::Dummy },
                group: on_path.get(r - ra - 1).copied().flatten(),
            });
            rank.push(r);
            if is_label {
                label = Some(all.len() - 1);
            }
            path.push(all.len() - 1);
        }
        path.push(b);
        chains.push(Chain {
            nodes: path,
            reversed: reversed[i],
            label,
        });
    }
    // 复合子图每层的左右边框。
    let mut side: Vec<Option<(usize, bool)>> = vec![None; all.len()];
    for (x, &(t, b)) in span.iter().enumerate() {
        for r in t..=b {
            for left in [true, false] {
                if all.len() >= max_nodes {
                    return None;
                }
                all.push(LNode {
                    cross: if params.grid { 1.0 } else { 0.0 },
                    rank: 0.0,
                    kind: Kind::Border,
                    group: Some(x),
                });
                rank.push(r);
                side.push(Some((x, left)));
            }
        }
    }
    let layer_count = rank.iter().copied().max().map(|m| m + 1).unwrap_or(0);
    let mut layers = vec![Vec::new(); layer_count];
    // 初始顺序：按输入顺序做 DFS，使相连的节点相邻。
    let order0 = initial_order(&all, &chains, &rank);
    for &v in &order0 {
        layers[rank[v]].push(v);
    }
    let (up, down) = adjacency(all.len(), &chains);
    let pos = if groups.is_empty() {
        order_layers(&mut layers, &up, &down, params.order_iters, None);
        align_parallel(&mut layers, &chains);
        coordinates(&all, &layers, &up, &down, params)
    } else {
        let mut cx = compound::Compound::new(groups, &span, &all, &side, params, &rank, &order0);
        order_layers(&mut layers, &up, &down, params.order_iters, Some(&mut cx));
        align_parallel(&mut layers, &chains);
        cx.coordinates(&layers, &up, &down)
            .unwrap_or_else(|| coordinates(&all, &layers, &up, &down, params))
    };
    let mut group_cross = vec![(f64::INFINITY, f64::NEG_INFINITY); span.len()];
    for (v, s) in side.iter().enumerate() {
        let Some((x, left)) = *s else { continue };
        let gc = &mut group_cross[x];
        if left {
            gc.0 = gc.0.min(pos[v] - all[v].cross / 2.0);
        } else {
            gc.1 = gc.1.max(pos[v] + all[v].cross / 2.0);
        }
    }
    Some(Layered {
        nodes: all,
        rank,
        layers,
        pos,
        chains,
        side,
        span,
        group_cross,
    })
}

/// 去环（深度优先，dagre `dfsFAS`）：按节点输入顺序做 DFS，出边按输入顺序走，指向栈上节点的边反向。
///
/// 为什么优先于 Eades 贪心（[`break_cycles_greedy`]，由 [`break_cycles`] 选）：贪心让反向边最少，但不管作者写的顺序，环里的"起点"
/// 可能被排到底部（语料 flowchart/245：`A-->B … E-->A`，A 被排在最下面，边绕回去缠成一团）。
/// DFS 跟着源码顺序走，环从先写的节点开始，与 mermaid 一致，读起来是作者想的方向。
/// 迭代实现（显式栈），6 万节点也不会爆栈。
///
/// 示例：节点 0..3，边 `0→1, 1→2, 2→0` -> 反向 `[false, false, true]`（`2→0` 指回栈上的 0）。
fn break_cycles_dfs(n: usize, edges: &[LEdge]) -> Vec<bool> {
    let mut out_e: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (i, e) in edges.iter().enumerate() {
        if e.from != e.to {
            out_e[e.from].push((e.to, i));
        }
    }
    let mut reversed = vec![false; edges.len()];
    let mut visited = vec![false; n];
    let mut on_stack = vec![false; n];
    // (节点, 下一条要看的出边下标)
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for root in 0..n {
        if visited[root] {
            continue;
        }
        visited[root] = true;
        on_stack[root] = true;
        stack.push((root, 0));
        while let Some(top) = stack.last_mut() {
            let (v, k) = *top;
            if k == out_e[v].len() {
                on_stack[v] = false;
                stack.pop();
                continue;
            }
            top.1 += 1;
            let (w, ei) = out_e[v][k];
            if on_stack[w] {
                reversed[ei] = true;
            } else if !visited[w] {
                visited[w] = true;
                on_stack[w] = true;
                stack.push((w, 0));
            }
        }
    }
    reversed
}

/// 分层：最长路径 + 向下拉。
fn assign_ranks(nodes: &[LNode], edges: &[LEdge], reversed: &[bool]) -> Vec<usize> {
    let n = nodes.len();
    let mut succ: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    let mut pred: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (i, e) in edges.iter().enumerate() {
        if e.from == e.to {
            continue;
        }
        let (a, b) = if reversed[i] {
            (e.to, e.from)
        } else {
            (e.from, e.to)
        };
        succ[a].push((b, e.minlen.max(1)));
        pred[b].push((a, e.minlen.max(1)));
    }
    // 拓扑序（Kahn）。
    let mut indeg: Vec<usize> = pred.iter().map(Vec::len).collect();
    let mut queue: std::collections::VecDeque<usize> = (0..n).filter(|&v| indeg[v] == 0).collect();
    let mut topo = Vec::with_capacity(n);
    while let Some(v) = queue.pop_front() {
        topo.push(v);
        for &(w, _) in &succ[v] {
            indeg[w] -= 1;
            if indeg[w] == 0 {
                queue.push_back(w);
            }
        }
    }
    // 去环后一定是 DAG；保险起见把漏掉的补上。
    if topo.len() < n {
        let mut seen = vec![false; n];
        for &v in &topo {
            seen[v] = true;
        }
        topo.extend((0..n).filter(|&v| !seen[v]));
    }
    let mut rank = vec![0i64; n];
    for &v in &topo {
        for &(w, len) in &succ[v] {
            rank[w] = rank[w].max(rank[v] + len as i64);
        }
    }
    // 只有出边（或出边更多）的节点往下拉到后继允许的最低位置。
    for _ in 0..2 {
        for &v in topo.iter().rev() {
            if nodes[v].kind != Kind::Real || succ[v].is_empty() {
                continue;
            }
            if pred[v].len() < succ[v].len() || pred[v].is_empty() {
                let lowest = succ[v]
                    .iter()
                    .map(|&(w, len)| rank[w] - len as i64)
                    .min()
                    .expect("非空");
                if lowest > rank[v] {
                    rank[v] = lowest;
                }
            }
        }
    }
    let min = rank.iter().copied().min().unwrap_or(0);
    rank.iter().map(|&r| (r - min) as usize).collect()
}

/// 平行边（两端相同、跨同样层数的链）在每一层按同一顺序占它们那几个位置：按第一层虚拟节点的
/// 先后定序，之后每层把这组虚拟节点占的位置排序后依次分给它们。
///
/// 为什么需要：平行链两两可以互换，交叉最小化看不出区别（重心相同），各层的先后可能不一致，
/// 几条边在中途交换位置、拧成一股（语料 flowchart/188：三条 `D --> I`）。只在这组自己占的位置里
/// 重新分配，和其他边的交叉数不变，组内交叉变成 0，画出来是并排的几条车道。
///
/// 示例：链 `[0, 5, 7, 1]` 与 `[0, 6, 8, 1]`，第 1 层 `[5, 6]`、第 2 层 `[8, 7]` -> 第 2 层改成 `[7, 8]`。
fn align_parallel(layers: &mut [Vec<usize>], chains: &[Chain]) {
    let mut groups: std::collections::BTreeMap<(usize, usize, usize), Vec<usize>> =
        std::collections::BTreeMap::new();
    for (ci, ch) in chains.iter().enumerate() {
        if let (Some(&a), Some(&b)) = (ch.nodes.first(), ch.nodes.last())
            && ch.nodes.len() > 3
        {
            groups.entry((a, b, ch.nodes.len())).or_default().push(ci);
        }
    }
    if groups.values().all(|g| g.len() < 2) {
        return;
    }
    // 节点 -> (层, 层内位置)。
    let n = layers.iter().flatten().copied().max().map_or(0, |m| m + 1);
    let mut at = vec![(0usize, 0usize); n];
    for (r, layer) in layers.iter().enumerate() {
        for (i, &v) in layer.iter().enumerate() {
            at[v] = (r, i);
        }
    }
    for group in groups.values().filter(|g| g.len() >= 2) {
        let mut order = group.clone();
        order.sort_by_key(|&ci| at[chains[ci].nodes[1]].1);
        let len = chains[order[0]].nodes.len();
        for k in 2..len - 1 {
            let r = at[chains[order[0]].nodes[k]].0;
            let mut slots: Vec<usize> = order.iter().map(|&ci| at[chains[ci].nodes[k]].1).collect();
            slots.sort_unstable();
            for (&ci, &s) in order.iter().zip(&slots) {
                let v = chains[ci].nodes[k];
                layers[r][s] = v;
                at[v] = (r, s);
            }
        }
    }
}

fn adjacency(n: usize, chains: &[Chain]) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let mut up = vec![Vec::new(); n];
    let mut down = vec![Vec::new(); n];
    for c in chains {
        for w in c.nodes.windows(2) {
            down[w[0]].push(w[1]);
            up[w[1]].push(w[0]);
        }
    }
    (up, down)
}

fn initial_order(nodes: &[LNode], chains: &[Chain], rank: &[usize]) -> Vec<usize> {
    let n = nodes.len();
    let mut adj = vec![Vec::new(); n];
    for c in chains {
        for w in c.nodes.windows(2) {
            adj[w[0]].push(w[1]);
            adj[w[1]].push(w[0]);
        }
    }
    let mut seen = vec![false; n];
    let mut out = Vec::with_capacity(n);
    // 从层序最小的节点开始 DFS。
    let mut roots: Vec<usize> = (0..n).collect();
    roots.sort_by_key(|&v| rank[v]);
    for r in roots {
        if seen[r] {
            continue;
        }
        let mut stack = vec![r];
        while let Some(v) = stack.pop() {
            if seen[v] {
                continue;
            }
            seen[v] = true;
            out.push(v);
            for &w in adj[v].iter().rev() {
                if !seen[w] {
                    stack.push(w);
                }
            }
        }
    }
    out
}

/// 两层之间的交叉数（树状数组计逆序对）。
fn crossings_between(
    upper: &[usize],
    lower: &[usize],
    down: &[Vec<usize>],
    pos_of: &[usize],
) -> usize {
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for &u in upper {
        for &w in &down[u] {
            pairs.push((pos_of[u], pos_of[w]));
        }
    }
    if pairs.len() < 2 {
        return 0;
    }
    pairs.sort_unstable();
    let m = lower.len() + 1;
    let mut tree = vec![0usize; m + 1];
    let mut count = 0;
    for (seen, &(_, b)) in pairs.iter().enumerate() {
        // 已插入里比 b 大的个数。
        let mut i = b + 1;
        let mut le = 0;
        while i > 0 {
            le += tree[i];
            i &= i - 1;
        }
        count += seen - le;
        let mut i = b + 1;
        while i <= m {
            tree[i] += 1;
            i += i & i.wrapping_neg();
        }
    }
    count
}

fn total_crossings(layers: &[Vec<usize>], down: &[Vec<usize>], pos_of: &[usize]) -> usize {
    layers
        .windows(2)
        .map(|w| crossings_between(&w[0], &w[1], down, pos_of))
        .sum()
}

fn refresh_pos(layers: &[Vec<usize>], pos_of: &mut [usize]) {
    for l in layers {
        for (i, &v) in l.iter().enumerate() {
            pos_of[v] = i;
        }
    }
}

fn order_layers(
    layers: &mut [Vec<usize>],
    up: &[Vec<usize>],
    down: &[Vec<usize>],
    iters: usize,
    mut cx: Option<&mut compound::Compound>,
) {
    let n = up.len();
    let mut pos_of = vec![0usize; n];
    refresh_pos(layers, &mut pos_of);
    // 复合图：先把初始顺序整理成"每个子图在每层连续"。
    if let Some(cx) = cx.as_deref_mut() {
        cx.end_sweep(false);
        rearrange(layers, cx, &mut pos_of);
    }
    let mut best = layers.to_vec();
    let mut best_cross = total_crossings(layers, down, &pos_of);
    if best_cross == 0 {
        return;
    }
    let mut stall = 0;
    for it in 0..iters {
        let downward = it % 2 == 0;
        let idx: Vec<usize> = if downward {
            (1..layers.len()).collect()
        } else {
            (0..layers.len().saturating_sub(1)).rev().collect()
        };
        for li in idx {
            let nbrs = if downward { up } else { down };
            let layer = &mut layers[li];
            let mut keyed: Vec<(f64, f64, usize)> = layer
                .iter()
                .enumerate()
                .map(|(i, &v)| {
                    let ns = &nbrs[v];
                    let b = if ns.is_empty() {
                        i as f64
                    } else {
                        let mut ps: Vec<usize> = ns.iter().map(|&w| pos_of[w]).collect();
                        ps.sort_unstable();
                        // 中位数（偶数个取两中间的平均）。
                        let m = ps.len();
                        if m % 2 == 1 {
                            ps[m / 2] as f64
                        } else {
                            (ps[m / 2 - 1] + ps[m / 2]) as f64 / 2.0
                        }
                    };
                    (b, if ns.is_empty() { 0.0 } else { 1.0 }, v)
                })
                .collect();
            if let Some(cx) = cx.as_deref_mut() {
                cx.arrange(li, layer, &keyed, &pos_of);
            } else {
                keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then(pos_of[a.2].cmp(&pos_of[b.2])));
                for (i, &(_, _, v)) in keyed.iter().enumerate() {
                    layer[i] = v;
                }
            }
            for (i, &v) in layer.iter().enumerate() {
                pos_of[v] = i;
            }
        }
        // 兄弟子图的全局顺序变了：所有层按新顺序重排（层内其余顺序不变）。
        if let Some(cx) = cx.as_deref_mut()
            && cx.end_sweep(true)
        {
            rearrange(layers, cx, &mut pos_of);
        }
        let can_swap = |a: usize, b: usize| cx.as_deref().is_none_or(|cx| cx.can_swap(a, b));
        transpose(layers, up, down, &mut pos_of, &can_swap);
        let c = total_crossings(layers, down, &pos_of);
        if c < best_cross {
            best_cross = c;
            best = layers.to_vec();
            stall = 0;
            if c == 0 {
                break;
            }
        } else {
            stall += 1;
            if stall >= 4 {
                break;
            }
        }
    }
    layers.clone_from_slice(&best);
}

/// 复合图：按当前顺序重新分级排列每一层（只调整子图的连续性与兄弟子图的顺序）。
fn rearrange(layers: &mut [Vec<usize>], cx: &mut compound::Compound, pos_of: &mut [usize]) {
    for (li, layer) in layers.iter_mut().enumerate() {
        let keyed: Vec<(f64, f64, usize)> = layer
            .iter()
            .enumerate()
            .map(|(i, &v)| (i as f64, 0.0, v))
            .collect();
        cx.arrange(li, layer, &keyed, pos_of);
        for (i, &v) in layer.iter().enumerate() {
            pos_of[v] = i;
        }
    }
    cx.end_sweep(false);
}

/// 相邻交换：交换后与上下两层的交叉都不增加且总数减少就换。
fn transpose(
    layers: &mut [Vec<usize>],
    up: &[Vec<usize>],
    down: &[Vec<usize>],
    pos_of: &mut [usize],
    can_swap: &dyn Fn(usize, usize) -> bool,
) {
    let pair_cross = |a: usize, b: usize, nbrs: &[Vec<usize>], pos_of: &[usize]| -> usize {
        // a 在 b 左边时，a、b 的邻边之间的交叉数。
        let mut c = 0;
        for &x in &nbrs[a] {
            for &y in &nbrs[b] {
                if pos_of[x] > pos_of[y] {
                    c += 1;
                }
            }
        }
        c
    };
    for _ in 0..4 {
        let mut improved = false;
        for layer in layers.iter_mut() {
            if layer.len() > 200 {
                continue;
            }
            for i in 0..layer.len().saturating_sub(1) {
                let (a, b) = (layer[i], layer[i + 1]);
                if !can_swap(a, b) {
                    continue;
                }
                let before = pair_cross(a, b, up, pos_of) + pair_cross(a, b, down, pos_of);
                let after = pair_cross(b, a, up, pos_of) + pair_cross(b, a, down, pos_of);
                if after < before {
                    layer.swap(i, i + 1);
                    pos_of[a] = i + 1;
                    pos_of[b] = i;
                    improved = true;
                }
            }
        }
        if !improved {
            break;
        }
    }
}

/// 加权保序回归：在 `y` 单调不减的约束下最小化 Σ w (y - t)²。
fn pav(t: &[f64], w: &[f64]) -> Vec<f64> {
    // (加权和, 权重和, 个数)
    let mut blocks: Vec<(f64, f64, usize)> = Vec::with_capacity(t.len());
    for i in 0..t.len() {
        blocks.push((t[i] * w[i], w[i], 1));
        while blocks.len() >= 2 {
            let k = blocks.len();
            let (s1, w1, _) = blocks[k - 2];
            let (s2, w2, _) = blocks[k - 1];
            if s1 / w1 > s2 / w2 {
                let (_, _, c2) = blocks.pop().expect("至少两个");
                let last = blocks.last_mut().expect("至少一个");
                last.0 += s2;
                last.1 += w2;
                last.2 += c2;
            } else {
                break;
            }
        }
    }
    let mut out = Vec::with_capacity(t.len());
    for (s, wt, c) in blocks {
        let v = s / wt;
        out.extend(std::iter::repeat_n(v, c));
    }
    out
}

fn sep(nodes: &[LNode], a: usize, b: usize, p: &Params) -> f64 {
    let gap = match (nodes[a].kind, nodes[b].kind) {
        (Kind::Real | Kind::Label | Kind::Border, Kind::Real | Kind::Label | Kind::Border) => {
            p.node_sep
        }
        _ => p.dummy_sep,
    };
    (nodes[a].cross + nodes[b].cross) / 2.0 + gap
}

/// 按顺序与间距放置一层，使每个节点尽量靠近 `desired`。
fn place_layer(
    layer: &[usize],
    desired: &[f64],
    weight: &[f64],
    dist: &dyn Fn(usize, usize) -> f64,
) -> Vec<f64> {
    let mut offs = Vec::with_capacity(layer.len());
    let mut s = 0.0;
    for i in 0..layer.len() {
        if i > 0 {
            s += dist(layer[i - 1], layer[i]);
        }
        offs.push(s);
    }
    let t: Vec<f64> = desired.iter().zip(&offs).map(|(d, o)| d - o).collect();
    let y = pav(&t, weight);
    y.iter().zip(&offs).map(|(y, o)| y + o).collect()
}

fn edge_weight(nodes: &[LNode], a: usize, b: usize) -> f64 {
    let d = |v: usize| matches!(nodes[v].kind, Kind::Dummy | Kind::Label);
    match (d(a), d(b)) {
        (true, true) => 8.0,
        (true, false) | (false, true) => 2.0,
        _ => 1.0,
    }
}

fn coordinates(
    nodes: &[LNode],
    layers: &[Vec<usize>],
    up: &[Vec<usize>],
    down: &[Vec<usize>],
    p: &Params,
) -> Vec<f64> {
    let n = nodes.len();
    let mut pos = vec![0.0; n];
    // 初始：每层从左紧排，再整体居中到最宽层。
    let mut widths = Vec::new();
    for l in layers {
        let mut x = 0.0;
        for (i, &v) in l.iter().enumerate() {
            if i > 0 {
                x += sep(nodes, l[i - 1], v, p);
            }
            pos[v] = x;
        }
        widths.push(x);
    }
    let max_w = widths.iter().copied().fold(0.0, f64::max);
    for (l, w) in layers.iter().zip(&widths) {
        for &v in l {
            pos[v] += (max_w - w) / 2.0;
        }
    }
    let sweep = |pos: &mut Vec<f64>, li: usize, use_up: bool, use_down: bool| {
        let l = &layers[li];
        let mut desired = Vec::with_capacity(l.len());
        let mut weight = Vec::with_capacity(l.len());
        for &v in l {
            let mut s = 0.0;
            let mut ws = 0.0;
            if use_up {
                for &u in &up[v] {
                    let w = edge_weight(nodes, u, v);
                    s += w * pos[u];
                    ws += w;
                }
            }
            if use_down {
                for &d in &down[v] {
                    let w = edge_weight(nodes, v, d);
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
        let placed = place_layer(l, &desired, &weight, &|a, b| sep(nodes, a, b, p));
        for (&v, x) in l.iter().zip(placed) {
            pos[v] = x;
        }
    };
    for _ in 0..6 {
        for li in 1..layers.len() {
            sweep(&mut pos, li, true, false);
        }
        for li in (0..layers.len().saturating_sub(1)).rev() {
            sweep(&mut pos, li, false, true);
        }
    }
    for li in 0..layers.len() {
        sweep(&mut pos, li, true, true);
    }
    // 平移到从 0 开始（左边界）。
    let min_left = (0..n)
        .map(|v| pos[v] - nodes[v].cross / 2.0)
        .fold(f64::INFINITY, f64::min);
    if min_left.is_finite() {
        for x in &mut pos {
            *x -= min_left;
        }
    }
    if p.grid {
        snap(nodes, layers, &mut pos, p);
    }
    pos
}

/// 字符格：左边界取整，再从左到右保证间距（取整后的间距向上取整）。
fn snap(nodes: &[LNode], layers: &[Vec<usize>], pos: &mut [f64], p: &Params) {
    for l in layers {
        let mut prev_right: Option<(usize, f64)> = None;
        for &v in l {
            let w = nodes[v].cross;
            let mut left = (pos[v] - w / 2.0).round();
            if let Some((u, right)) = prev_right {
                let gap = sep(nodes, u, v, p) - (nodes[u].cross + w) / 2.0;
                let min_left = (right + gap).ceil();
                if left < min_left {
                    left = min_left;
                }
            }
            pos[v] = left + w / 2.0;
            prev_right = Some((v, left + w));
        }
    }
}

/// 去环：优先用 DFS（[`break_cycles_dfs`]，环从先写的节点开始，读起来顺）；它反向的边明显比
/// 贪心（[`break_cycles_greedy`]）多时改用贪心。
///
/// 为什么要回退：DFS 不管反向边的数量。大图里随手连的回边多时，DFS 反向的边远多于必要，分层后
/// 长边与虚拟节点成倍增加，图更高更乱，复合布局也慢一个数量级（200 节点复合图的性能关卡）。
/// 作者写的小图（文档里的环）两者只差一两条，仍用 DFS。
///
/// 示例：`A→B→C→A` -> DFS（各反向 1 条）；200 个节点、60 条随机回边 -> 贪心。
fn break_cycles(n: usize, edges: &[LEdge]) -> Vec<bool> {
    let dfs = break_cycles_dfs(n, edges);
    let count = |v: &[bool]| v.iter().filter(|&&r| r).count();
    let d = count(&dfs);
    if d <= 2 {
        return dfs;
    }
    let greedy = break_cycles_greedy(n, edges);
    let g = count(&greedy);
    // 允许多反向 2 条或 25%（取大的）。
    if d <= g + (g / 4).max(2) { dfs } else { greedy }
}

/// 去环（Eades 贪心）：反复摘掉汇点（放末尾）与源点（放开头），都没有时摘出度减入度最大的节点；
/// 按得到的序列，指向前面的边反向。平手按输入顺序，结果确定。反向边数接近最少。
///
/// 示例：节点 0..3，边 `0→1, 1→2, 2→0` -> 反向其中一条。
fn break_cycles_greedy(n: usize, edges: &[LEdge]) -> Vec<bool> {
    let mut out_e: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    let mut in_e: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (i, e) in edges.iter().enumerate() {
        if e.from != e.to {
            out_e[e.from].push((e.to, i));
            in_e[e.to].push((e.from, i));
        }
    }
    let mut outdeg: Vec<i64> = out_e.iter().map(|v| v.len() as i64).collect();
    let mut indeg: Vec<i64> = in_e.iter().map(|v| v.len() as i64).collect();
    let mut removed = vec![false; n];
    let mut head: Vec<usize> = Vec::with_capacity(n);
    let mut tail: Vec<usize> = Vec::with_capacity(n);
    let mut left = n;
    let remove =
        |v: usize, removed: &mut Vec<bool>, outdeg: &mut Vec<i64>, indeg: &mut Vec<i64>| {
            removed[v] = true;
            for &(w, _) in &out_e[v] {
                indeg[w] -= 1;
            }
            for &(u, _) in &in_e[v] {
                outdeg[u] -= 1;
            }
        };
    while left > 0 {
        let mut progress = true;
        while progress {
            progress = false;
            for v in 0..n {
                if !removed[v] && outdeg[v] == 0 {
                    remove(v, &mut removed, &mut outdeg, &mut indeg);
                    tail.push(v);
                    left -= 1;
                    progress = true;
                }
            }
            for v in 0..n {
                if !removed[v] && indeg[v] == 0 {
                    remove(v, &mut removed, &mut outdeg, &mut indeg);
                    head.push(v);
                    left -= 1;
                    progress = true;
                }
            }
        }
        if left == 0 {
            break;
        }
        let v = (0..n)
            .filter(|&v| !removed[v])
            .max_by_key(|&v| (outdeg[v] - indeg[v], std::cmp::Reverse(v)))
            .expect("还有节点");
        remove(v, &mut removed, &mut outdeg, &mut indeg);
        head.push(v);
        left -= 1;
    }
    let mut order = vec![0usize; n];
    for (i, &v) in head.iter().chain(tail.iter().rev()).enumerate() {
        order[v] = i;
    }
    edges
        .iter()
        .map(|e| e.from != e.to && order[e.from] > order[e.to])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real(c: f64) -> LNode {
        LNode {
            cross: c,
            rank: 3.0,
            kind: Kind::Real,
            group: None,
        }
    }

    fn edge(a: usize, b: usize) -> LEdge {
        LEdge {
            from: a,
            to: b,
            minlen: 2,
            label: None,
            groups: (None, None),
        }
    }

    fn params() -> Params {
        Params {
            node_sep: 2.0,
            dummy_sep: 1.0,
            grid: true,
            order_iters: 24,
        }
    }

    #[test]
    fn cycles_are_broken_and_ranks_follow_edges() {
        let nodes = vec![real(5.0), real(5.0), real(5.0)];
        let edges = vec![edge(0, 1), edge(1, 2), edge(2, 0)];
        let l = layout(nodes, &edges, &[], &params(), 1000).unwrap();
        assert!(l.rank[0] < l.rank[1] && l.rank[1] < l.rank[2]);
        assert!(l.chains[2].reversed);
    }

    #[test]
    fn long_edges_get_dummies_and_labels_sit_in_the_middle() {
        let nodes = vec![real(5.0), real(5.0), real(5.0)];
        let mut e = vec![edge(0, 1), edge(1, 2), edge(0, 2)];
        e[2].label = Some((4.0, 1.0));
        let l = layout(nodes, &e, &[], &params(), 1000).unwrap();
        let chain = &l.chains[2];
        assert_eq!(chain.nodes.len(), 5);
        let label = chain.label.unwrap();
        assert_eq!(l.rank[label], 2);
    }

    #[test]
    fn nodes_in_a_layer_do_not_overlap() {
        let nodes: Vec<LNode> = (0..6).map(|_| real(7.0)).collect();
        let edges = vec![edge(0, 1), edge(0, 2), edge(0, 3), edge(0, 4), edge(0, 5)];
        let l = layout(nodes, &edges, &[], &params(), 1000).unwrap();
        for layer in &l.layers {
            for w in layer.windows(2) {
                let (a, b) = (w[0], w[1]);
                let gap = (l.pos[b] - l.nodes[b].cross / 2.0) - (l.pos[a] + l.nodes[a].cross / 2.0);
                assert!(gap >= 1.0 - 1e-9, "gap {gap}");
            }
        }
    }

    #[test]
    fn crossing_minimisation_untangles_a_swap() {
        // 0→3, 1→2 画成两层时交叉；排序后应为 0 交叉。
        let nodes: Vec<LNode> = (0..4).map(|_| real(3.0)).collect();
        let edges = vec![edge(0, 3), edge(1, 2), edge(0, 2)];
        let l = layout(nodes, &edges, &[], &params(), 1000).unwrap();
        let mut pos_of = vec![0; l.nodes.len()];
        refresh_pos(&l.layers, &mut pos_of);
        let (_, down) = adjacency(l.nodes.len(), &l.chains);
        assert_eq!(total_crossings(&l.layers, &down, &pos_of), 0);
    }

    #[test]
    fn pav_respects_order() {
        let y = pav(&[3.0, 1.0, 2.0], &[1.0, 1.0, 1.0]);
        assert!(y[0] <= y[1] && y[1] <= y[2]);
        assert!((y[0] - 2.0).abs() < 1e-9);
    }
}
