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
