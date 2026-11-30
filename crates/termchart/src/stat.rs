//! 统计与降采样：M4、LTTB、核密度、指数移动平均。思路参考 malevich `src/stat`（MIT OR Apache-2.0）。

/// M4 降采样：按 x 均分 `buckets` 个桶，每桶保留首、末、最小、最大四个点（按原顺序）。
/// 折线在像素列上的外观与原数据一致。
pub fn m4(
    rows: &[u32],
    x: impl Fn(u32) -> f64,
    y: impl Fn(u32) -> f64,
    buckets: usize,
) -> Vec<u32> {
    m4_by(rows, x, |r| [y(r)], buckets)
}

/// 多条边的 M4：每桶保留首、末，以及每条边（`ys` 返回的每个分量）的最小、最大点（按原顺序）。
/// 面积图用上下两条边，两条边在像素列上的外观都与原数据一致。
pub fn m4_by<const E: usize>(
    rows: &[u32],
    x: impl Fn(u32) -> f64,
    ys: impl Fn(u32) -> [f64; E],
    buckets: usize,
) -> Vec<u32> {
    if rows.len() <= buckets.max(1) * 4 {
        return rows.to_vec();
    }
    let (x0, x1) = rows
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &r| {
            let v = x(r);
            if v.is_nan() {
                (a, b)
            } else {
                (a.min(v), b.max(v))
            }
        });
    if !x0.is_finite() || x1 <= x0 {
        return rows
            .iter()
            .copied()
            .step_by((rows.len() / (buckets * 4)).max(1))
            .collect();
    }
    let n = buckets.max(1);
    // 每桶记录（在 rows 中的位置，y）：首、末，每条边的最小、最大。位置用来恢复原顺序，不需要额外的表。
    #[derive(Clone, Copy)]
    struct Bucket<const E: usize> {
        first: Option<usize>,
        last: usize,
        min: [Option<(usize, f64)>; E],
        max: [Option<(usize, f64)>; E],
    }
    let mut picks = vec![
        Bucket::<E> {
            first: None,
            last: 0,
            min: [None; E],
            max: [None; E],
        };
        n
    ];
    let scale = n as f64 / (x1 - x0);
    for (pos, &r) in rows.iter().enumerate() {
        let xv = x(r);
        if xv.is_nan() {
            continue;
        }
        let yv = ys(r);
        let b = (((xv - x0) * scale) as usize).min(n - 1);
        let p = &mut picks[b];
        if p.first.is_none() {
            p.first = Some(pos);
        }
        p.last = pos;
        for e in 0..E {
            if p.min[e].is_none_or(|(_, v)| yv[e] < v) {
                p.min[e] = Some((pos, yv[e]));
            }
            if p.max[e].is_none_or(|(_, v)| yv[e] > v) {
                p.max[e] = Some((pos, yv[e]));
            }
        }
    }
    let mut out: Vec<u32> = Vec::with_capacity(n * (2 + 2 * E));
    let mut bucket: Vec<usize> = Vec::with_capacity(2 + 2 * E);
    for p in picks {
        let Some(first) = p.first else { continue };
        bucket.clear();
        bucket.push(first);
        bucket.push(p.last);
        bucket.extend(p.min.iter().chain(&p.max).flatten().map(|(pos, _)| *pos));
        bucket.sort_unstable();
        bucket.dedup();
        out.extend(bucket.iter().map(|&pos| rows[pos]));
    }
    out
}

/// M4 金字塔：x 有序序列上的多级最小 / 最大（每条边按 64 行一块建线段树）。O(n) 建一次，之后
/// 任意 x 区间、任意桶数的 M4 都是 O(桶数 · (log n + 块长)) 查询，不再扫描全部数据（缩放、平移时
/// 直接查）。
///
/// [`M4Pyramid::query`] 的结果与对该 x 区间内的行调用 [`m4`] / [`m4_by`] 逐行相同（同样的桶边界、
/// 同样的并列与 NaN 规则）。x 为 NaN 的行在建立时丢弃（[`m4`] 也不把它们分进任何桶）。
pub struct M4Pyramid<const E: usize = 1> {
    rows: Vec<u32>,
    xs: Vec<f64>,
    /// 每块第一行的 x（找桶边界时先在这张小表上定位到块，少碰大数组）。
    block_x: Vec<f64>,
    edges: [Edge; E],
}

/// 金字塔的块长：块内直接顺序扫描（连续内存，很快），块之上是线段树。
const M4_BLOCK: usize = 64;

/// 一条边：最小 / 最大键（NaN 分别记为 +∞ / -∞），以及按块建的线段树（节点内联键与位置，
/// 查询时不再随机访问键数组）。
struct Edge {
    min_key: Vec<f64>,
    max_key: Vec<f64>,
    min_tree: Vec<(f64, u32)>,
    max_tree: Vec<(f64, u32)>,
}

fn is_less(a: f64, b: f64) -> bool {
    a < b
}

fn is_greater(a: f64, b: f64) -> bool {
    a > b
}

/// `a`、`b` 中键更优的一个；键相等时取靠前的（与 [`m4`] 的严格比较一致：先出现的保留）。
#[inline]
fn pick<B: Fn(f64, f64) -> bool>(a: (f64, u32), b: (f64, u32), better: B) -> (f64, u32) {
    if better(b.0, a.0) {
        b
    } else if better(a.0, b.0) || a.1 < b.1 {
        a
    } else {
        b
    }
}

/// 顺序扫描 `[a, z)`（非空）：严格更优才替换，即并列取最靠前的。
#[inline]
fn scan<B: Fn(f64, f64) -> bool>(keys: &[f64], a: usize, z: usize, better: B) -> (f64, u32) {
    let mut best = (keys[a], a as u32);
    for (p, &k) in keys[a + 1..z].iter().enumerate() {
        if better(k, best.0) {
            best = (k, (a + 1 + p) as u32);
        }
    }
    best
}

/// 块上的线段树：叶子 `nb + b` 是块 `b` 的最优，内部节点 `i` 合并 `2i`、`2i + 1`。O(n) 建。
fn block_tree<B: Fn(f64, f64) -> bool + Copy>(keys: &[f64], better: B) -> Vec<(f64, u32)> {
    let n = keys.len();
    let nb = n.div_ceil(M4_BLOCK).max(1);
    let mut tree = vec![(0.0, 0); 2 * nb];
    for b in 0..nb {
        let (a, z) = (b * M4_BLOCK, ((b + 1) * M4_BLOCK).min(n));
        if a < z {
            tree[nb + b] = scan(keys, a, z, better);
        }
    }
    for i in (1..nb).rev() {
        tree[i] = pick(tree[2 * i], tree[2 * i + 1], better);
    }
    tree
}

impl Edge {
    fn new(min_key: Vec<f64>, max_key: Vec<f64>) -> Edge {
        Edge {
            min_tree: block_tree(&min_key, is_less),
            max_tree: block_tree(&max_key, is_greater),
            min_key,
            max_key,
        }
    }

    /// 位置区间 `[a, z)`（非空）内键最优的位置，并列取最靠前的。两端不满一块的部分顺序扫描，
    /// 中间整块查线段树：O(块长 + log(n / 块长))。
    fn query<B: Fn(f64, f64) -> bool + Copy>(
        tree: &[(f64, u32)],
        keys: &[f64],
        a: usize,
        z: usize,
        better: B,
    ) -> u32 {
        let (ba, bz) = (a / M4_BLOCK, (z - 1) / M4_BLOCK);
        if bz <= ba + 1 {
            return scan(keys, a, z, better).1;
        }
        let mut best = scan(keys, a, (ba + 1) * M4_BLOCK, better);
        let nb = tree.len() / 2;
        let (mut l, mut r) = (ba + 1 + nb, bz + nb);
        while l < r {
            if l & 1 == 1 {
                best = pick(best, tree[l], better);
                l += 1;
            }
            if r & 1 == 1 {
                r -= 1;
                best = pick(best, tree[r], better);
            }
            l >>= 1;
            r >>= 1;
        }
        pick(best, scan(keys, bz * M4_BLOCK, z, better), better).1
    }
}

impl M4Pyramid<1> {
    /// 单条边（折线）。`rows` 中 x 非 NaN 的行必须按 x 非递减排列，否则返回 `None`。
    pub fn new(rows: &[u32], x: impl Fn(u32) -> f64, y: impl Fn(u32) -> f64) -> Option<Self> {
        Self::new_by(rows, x, |r| [y(r)])
    }
}

impl<const E: usize> M4Pyramid<E> {
    /// 多条边（面积图的上下边，与 [`m4_by`] 对应）。`rows` 中 x 非 NaN 的行必须按 x 非递减排列，
    /// 否则返回 `None`。O(n · E)。
    pub fn new_by(
        rows: &[u32],
        x: impl Fn(u32) -> f64,
        ys: impl Fn(u32) -> [f64; E],
    ) -> Option<Self> {
        assert!(rows.len() < u32::MAX as usize, "M4Pyramid: 行数超出 u32");
        let mut kept = Vec::with_capacity(rows.len());
        let mut xs = Vec::with_capacity(rows.len());
        let mut keys: [(Vec<f64>, Vec<f64>); E] = std::array::from_fn(|_| {
            (
                Vec::with_capacity(rows.len()),
                Vec::with_capacity(rows.len()),
            )
        });
        for &r in rows {
            let xv = x(r);
            if xv.is_nan() {
                continue;
            }
            if xs.last().is_some_and(|&p: &f64| p > xv) {
                return None;
            }
            kept.push(r);
            xs.push(xv);
            let yv = ys(r);
            for (e, (mins, maxs)) in keys.iter_mut().enumerate() {
                let v = yv[e];
                mins.push(if v.is_nan() { f64::INFINITY } else { v });
                maxs.push(if v.is_nan() { f64::NEG_INFINITY } else { v });
            }
        }
        Some(M4Pyramid {
            rows: kept,
            block_x: xs.iter().copied().step_by(M4_BLOCK).collect(),
            xs,
            edges: keys.map(|(mins, maxs)| Edge::new(mins, maxs)),
        })
    }

    /// 行数（不含 x 为 NaN 的行）。
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// 没有行。
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// 全部行的 M4（与对建立时的行调用 [`m4_by`] 相同）。
    pub fn query_all(&self, buckets: usize) -> Vec<u32> {
        self.query_positions(0, self.rows.len(), buckets)
    }

    /// x 在 `[x0, x1]` 内的行的 M4：与对这些行（按原顺序）调用 [`m4`] / [`m4_by`] 的结果相同。
    /// 定位区间 O(log n)，每个非空桶 O(log n)。
    pub fn query(&self, x0: f64, x1: f64, buckets: usize) -> Vec<u32> {
        let a = self.xs.partition_point(|&v| v < x0);
        let z = self.xs.partition_point(|&v| v <= x1).max(a);
        self.query_positions(a, z, buckets)
    }

    fn query_positions(&self, a: usize, z: usize, buckets: usize) -> Vec<u32> {
        let rows = &self.rows[a..z];
        if rows.len() <= buckets.max(1) * 4 {
            return rows.to_vec();
        }
        let n = buckets.max(1);
        let (x0, x1) = (self.xs[a], self.xs[z - 1]);
        if !x0.is_finite() || x1 <= x0 {
            return rows
                .iter()
                .copied()
                .step_by((rows.len() / (n * 4)).max(1))
                .collect();
        }
        // 与 m4 完全相同的桶号公式；x 有序时它随位置单调不减，所以每个桶是连续的一段位置。
        let scale = n as f64 / (x1 - x0);
        let bucket = |xv: f64| (((xv - x0) * scale) as usize).min(n - 1);
        let mut out: Vec<u32> = Vec::with_capacity(n * (2 + 2 * E));
        let mut picks: Vec<u32> = Vec::with_capacity(2 + 2 * E);
        let mut pos = a;
        while pos < z {
            let b = bucket(self.xs[pos]);
            // 找桶的结尾：先在块首 x 表上倍增 + 二分找到第一个桶号更大的块 K，再在块 K - 1
            // 里二分。O(log 桶长)，只碰 x 数组的一块。
            let kz = z.div_ceil(M4_BLOCK);
            let (mut lo_k, mut hi_k, mut step) = (pos / M4_BLOCK + 1, pos / M4_BLOCK + 1, 1);
            while hi_k < kz && bucket(self.block_x[hi_k]) <= b {
                lo_k = hi_k + 1;
                hi_k = (hi_k + step).min(kz);
                step <<= 1;
            }
            let k = lo_k + self.block_x[lo_k..hi_k].partition_point(|&v| bucket(v) <= b);
            let lo = pos.max((k - 1) * M4_BLOCK);
            let hi = (k * M4_BLOCK).min(z);
            let end = lo + 1 + self.xs[lo + 1..hi].partition_point(|&v| bucket(v) <= b);
            picks.clear();
            picks.push(pos as u32);
            picks.push((end - 1) as u32);
            for edge in &self.edges {
                // m4：桶内第一行的 y 为 NaN 时，最小 / 最大都停在第一行（之后的比较都为假）。
                if edge.min_key[pos] == f64::INFINITY && edge.max_key[pos] == f64::NEG_INFINITY {
                    continue;
                }
                picks.push(Edge::query(
                    &edge.min_tree,
                    &edge.min_key,
                    pos,
                    end,
                    is_less,
                ));
            }
            for edge in &self.edges {
                if edge.min_key[pos] == f64::INFINITY && edge.max_key[pos] == f64::NEG_INFINITY {
                    continue;
                }
                picks.push(Edge::query(
                    &edge.max_tree,
                    &edge.max_key,
                    pos,
                    end,
                    is_greater,
                ));
            }
            picks.sort_unstable();
            picks.dedup();
            out.extend(picks.iter().map(|&p| self.rows[p as usize]));
            pos = end;
        }
        out
    }
}

/// LTTB（Largest-Triangle-Three-Buckets）降采样到 `threshold` 个点。
pub fn lttb(
    rows: &[u32],
    x: impl Fn(u32) -> f64,
    y: impl Fn(u32) -> f64,
    threshold: usize,
) -> Vec<u32> {
    let n = rows.len();
    if threshold >= n || threshold < 3 {
        return rows.to_vec();
    }
    let mut out = Vec::with_capacity(threshold);
    out.push(rows[0]);
    let every = (n - 2) as f64 / (threshold - 2) as f64;
    let mut a = 0usize;
    for i in 0..threshold - 2 {
        let avg_start = ((i + 1) as f64 * every).floor() as usize + 1;
        let avg_end = (((i + 2) as f64 * every).floor() as usize + 1).min(n);
        let span = (avg_end - avg_start).max(1) as f64;
        let (ax, ay) = rows[avg_start..avg_end]
            .iter()
            .fold((0.0, 0.0), |(sx, sy), &r| (sx + x(r), sy + y(r)));
        let (avg_x, avg_y) = (ax / span, ay / span);
        let start = (i as f64 * every).floor() as usize + 1;
        let end = ((i + 1) as f64 * every).floor() as usize + 1;
        let (px, py) = (x(rows[a]), y(rows[a]));
        let mut best = start;
        let mut best_area = -1.0;
        for j in start..end.min(n) {
            let area = ((px - avg_x) * (y(rows[j]) - py) - (px - x(rows[j])) * (avg_y - py)).abs();
            if area > best_area {
                best_area = area;
                best = j;
            }
        }
        out.push(rows[best]);
        a = best;
    }
    out.push(rows[n - 1]);
    out
}

/// 高斯核密度估计：在 `points` 处求值，`bandwidth` 为 None 时用 Silverman 规则。
pub fn kde(values: &[f64], points: &[f64], bandwidth: Option<f64>) -> Vec<f64> {
    let v: Vec<f64> = values.iter().copied().filter(|x| !x.is_nan()).collect();
    let n = v.len() as f64;
    if n == 0.0 {
        return vec![0.0; points.len()];
    }
    let mean = v.iter().sum::<f64>() / n;
    let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0).max(1.0)).sqrt();
    let h = bandwidth.unwrap_or_else(|| (1.06 * sd * n.powf(-0.2)).max(1e-9));
    let k = 1.0 / ((2.0 * std::f64::consts::PI).sqrt() * h * n);
    points
        .iter()
        .map(|&p| {
            v.iter()
                .map(|&x| (-0.5 * ((p - x) / h).powi(2)).exp())
                .sum::<f64>()
                * k
        })
        .collect()
}

/// G2 `kde` 数据变换用的 pdfast 估计（三角核，按桶的前缀差分累加）：在 `[min, max]` 上等距取
/// `size` 个点，返回（x，密度）且密度之和为 1。没给 `min` / `max` 时取数据范围并向外放宽
/// `2 × width` 个步长，曲线两端收到 0（小提琴图的尖尾）；`width` 是核半宽（桶数）。
/// 例：`pdfast(&[1.0, 2.0, 3.0], 10, 2, None, None)` → 10 个点，x 从 1 − 8/9 到 3 + 8/9，和为 1。
pub fn pdfast(
    values: &[f64],
    size: usize,
    width: usize,
    min: Option<f64>,
    max: Option<f64>,
) -> Vec<(f64, f64)> {
    let arr: Vec<f64> = values.iter().copied().filter(|x| x.is_finite()).collect();
    if arr.is_empty() {
        return Vec::new();
    }
    let size = size.max(2);
    let w = width.max(1) as i64;
    let data_min = arr.iter().copied().fold(f64::INFINITY, f64::min);
    let data_max = arr.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let (mut lo, mut hi) = (min.unwrap_or(data_min), max.unwrap_or(data_max));
    let relax = 2.0 * w as f64 * (hi - lo) / (size - 1) as f64;
    if min.is_none() {
        lo -= relax;
    }
    if max.is_none() {
        hi += relax;
    }
    let range = hi - lo;
    let step = range / (size - 1) as f64;
    if range == 0.0 || !step.is_finite() {
        return vec![(lo, 1.0)];
    }
    let n = size as i64;
    // 三角核在 -w..=w 上的前缀和（pdfast `generatePartialAreas`）。
    let partial = |i: i64| -> f64 {
        if i < -w || i > w {
            return 0.0;
        }
        (-w..=i)
            .map(|k| 1.0 - (k as f64 / w as f64).abs())
            .sum()
    };
    let full = partial(w);
    let c = if w >= 2 {
        partial(w - 1) - partial(w - 2)
    } else {
        partial(0) - partial(-1)
    };
    let mut grad = vec![0.0; size];
    let mut initial = 0.0;
    let inside = |i: i64| (0..n).contains(&i);
    for &x in &arr {
        let bucket = ((x - lo) / step).floor() as i64;
        if bucket + w < 0 || bucket - w >= n {
            continue;
        }
        let start = (bucket - w).max(0);
        let end = (bucket + w).min(n - 1);
        let left = start - (bucket - w);
        let right = (bucket + w) - end;
        // 核伸到区间外的部分按比例补回（pdfast 的 spilled area）。
        let spilled = |blocks: i64| {
            if blocks > 0 {
                partial(-w - 1 + blocks)
            } else {
                0.0
            }
        };
        let weight = full / (full - spilled(left) - spilled(right));
        if left > 0 {
            initial += weight * (left - 1) as f64 * c;
        }
        let start_grad = (bucket - w + 1).max(0);
        if inside(start_grad) {
            grad[start_grad as usize] += weight * c;
        }
        if inside(bucket + 1) {
            grad[(bucket + 1) as usize] -= weight * 2.0 * c;
        }
        if inside(end + 1) {
            grad[(end + 1) as usize] += weight * c;
        }
    }
    let (mut acc, mut g, mut area) = (initial, 0.0, 0.0);
    let mut out: Vec<(f64, f64)> = grad
        .iter()
        .enumerate()
        .map(|(i, d)| {
            g += d;
            acc += g;
            area += acc;
            (lo + i as f64 * step, acc)
        })
        .collect();
    if area > 0.0 {
        for p in &mut out {
            p.1 /= area;
        }
    }
    out
}

/// 指数移动平均。
pub fn ewma(values: &[f64], alpha: f64) -> Vec<f64> {
    let mut out = Vec::with_capacity(values.len());
    let mut acc = f64::NAN;
    for &v in values {
        acc = if acc.is_nan() {
            v
        } else if v.is_nan() {
            acc
        } else {
            alpha * v + (1.0 - alpha) * acc
        };
        out.push(acc);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m4_keeps_extremes_per_bucket() {
        let rows: Vec<u32> = (0..1000).collect();
        let y = |r: u32| if r == 500 { 100.0 } else { (r % 7) as f64 };
        let picked = m4(&rows, f64::from, y, 10);
        assert!(picked.len() <= 40);
        assert!(picked.contains(&500), "峰值必须保留");
        assert!(picked.windows(2).all(|w| w[0] < w[1]), "保持原顺序");
    }

    #[test]
    fn m4_by_keeps_extremes_of_both_area_edges() {
        let rows: Vec<u32> = (0..1000).collect();
        // 上边在 300 处有尖峰，下边在 700 处有低谷：两条边的极值都要保留。
        let ys = |r: u32| {
            let top = if r == 300 {
                100.0
            } else {
                10.0 + (r % 5) as f64
            };
            let bottom = if r == 700 { -50.0 } else { (r % 3) as f64 };
            [top, bottom]
        };
        let picked = m4_by(&rows, f64::from, ys, 10);
        assert!(picked.len() <= 60);
        assert!(picked.contains(&300) && picked.contains(&700));
        assert!(picked.windows(2).all(|w| w[0] < w[1]), "保持原顺序");
        // 单条边时与 m4 相同。
        let y = |r: u32| ((r * 37) % 11) as f64;
        assert_eq!(
            m4(&rows, f64::from, y, 10),
            m4_by(&rows, f64::from, |r| [y(r)], 10)
        );
    }

    /// 确定性的伪随机数（xorshift64*）。
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
        fn unit(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// 随机的有序 x（大量重复值、偶尔 NaN）与带 NaN / ±∞ / ±0 的 y。
    fn random_series(rng: &mut Rng, n: usize) -> (Vec<f64>, Vec<[f64; 2]>) {
        let mut x = rng.unit() * 10.0 - 5.0;
        let mut xs = Vec::with_capacity(n);
        let mut ys = Vec::with_capacity(n);
        let y = |rng: &mut Rng| match rng.below(40) {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            3 => -0.0,
            4 => 0.0,
            // 粗量化：制造大量并列的极值。
            5..=20 => (rng.below(7) as f64) - 3.0,
            _ => rng.unit() * 100.0 - 50.0,
        };
        for _ in 0..n {
            match rng.below(10) {
                0..=2 => {}
                3 => x += rng.unit() * 50.0,
                _ => x += rng.unit(),
            }
            xs.push(if rng.below(50) == 0 { f64::NAN } else { x });
            ys.push([y(rng), y(rng)]);
        }
        (xs, ys)
    }

    #[test]
    fn m4_pyramid_matches_m4_on_random_sorted_data() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for round in 0..300 {
            let n = match round % 4 {
                0 => rng.below(40) as usize,
                1 => rng.below(400) as usize,
                _ => 1000 + rng.below(4000) as usize,
            };
            let (xs, ys) = random_series(&mut rng, n);
            // 行号打乱成非连续值，确认返回的是行号而不是位置。
            let rows: Vec<u32> = (0..n as u32).map(|i| i * 3 + 1).collect();
            let xf = |r: u32| xs[(r / 3) as usize];
            let y0 = |r: u32| ys[(r / 3) as usize][0];
            let y2 = |r: u32| ys[(r / 3) as usize];
            let one = M4Pyramid::new(&rows, xf, y0).expect("有序");
            let two = M4Pyramid::new_by(&rows, xf, y2).expect("有序");
            let finite: Vec<f64> = xs.iter().copied().filter(|v| !v.is_nan()).collect();
            for _ in 0..8 {
                let buckets = 1 + rng.below(300) as usize;
                let (x0, x1) = if finite.is_empty() || rng.below(4) == 0 {
                    (f64::NEG_INFINITY, f64::INFINITY)
                } else {
                    let a = finite[rng.below(finite.len() as u64) as usize];
                    let b = finite[rng.below(finite.len() as u64) as usize];
                    (a.min(b), a.max(b))
                };
                let sub: Vec<u32> = rows
                    .iter()
                    .copied()
                    .filter(|&r| {
                        let v = xf(r);
                        v >= x0 && v <= x1
                    })
                    .collect();
                assert_eq!(
                    one.query(x0, x1, buckets),
                    m4(&sub, xf, y0, buckets),
                    "round {round} n {n} buckets {buckets} [{x0}, {x1}]"
                );
                assert_eq!(
                    two.query(x0, x1, buckets),
                    m4_by(&sub, xf, y2, buckets),
                    "round {round} n {n} buckets {buckets} [{x0}, {x1}] (两条边)"
                );
            }
        }
    }

    #[test]
    fn m4_pyramid_matches_m4_on_whole_series_and_degenerate_x() {
        let rows: Vec<u32> = (0..10_000).collect();
        let y = |r: u32| ((r * 7919) % 1013) as f64;
        // 均匀 x、全部相同的 x（退化为等距抽样）、含 -∞ 的 x。
        let cases: [&dyn Fn(u32) -> f64; 3] = [&|r| f64::from(r) * 0.37, &|_| 2.0, &|r| {
            if r == 0 {
                f64::NEG_INFINITY
            } else {
                f64::from(r)
            }
        }];
        for x in cases {
            let pyramid = M4Pyramid::new(&rows, x, y).unwrap();
            for buckets in [1, 3, 64, 640, 2499, 2500, 5000] {
                assert_eq!(
                    pyramid.query_all(buckets),
                    m4(&rows, x, y, buckets),
                    "{buckets}"
                );
            }
        }
    }

    #[test]
    fn m4_pyramid_rejects_unsorted_x() {
        let rows: Vec<u32> = (0..10).collect();
        assert!(M4Pyramid::new(&rows, |r| f64::from(10 - r), f64::from).is_none());
        // NaN 不参与有序检查。
        let x = |r: u32| if r == 4 { f64::NAN } else { f64::from(r) };
        let pyramid = M4Pyramid::new(&rows, x, f64::from).unwrap();
        assert_eq!(pyramid.len(), 9);
    }

    #[test]
    fn lttb_keeps_endpoints_and_count() {
        let rows: Vec<u32> = (0..100).collect();
        let picked = lttb(&rows, f64::from, |r| f64::from(r % 10), 20);
        assert_eq!(picked.len(), 20);
        assert_eq!((picked[0], picked[19]), (0, 99));
    }

    #[test]
    fn kde_integrates_to_about_one() {
        let values = [1.0, 2.0, 2.5, 3.0, 4.0];
        let points: Vec<f64> = (0..=400).map(|i| -5.0 + i as f64 * 0.05).collect();
        let density = kde(&values, &points, None);
        let integral: f64 = density.iter().sum::<f64>() * 0.05;
        assert!((integral - 1.0).abs() < 0.02, "{integral}");
    }
}
