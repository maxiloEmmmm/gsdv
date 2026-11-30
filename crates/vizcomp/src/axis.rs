//! 坐标轴标签布局：抽稀、隐藏重叠、旋转后的包围盒、放不下的判定、首尾伸出量、标签框位置；
//! 刻度数目标（[`tick_target`]）与终端为坐标轴预留的格数（[`side_axis_width`] 等）。
//! 刻度值与文字（比例尺、格式化）由图表给出；标签宽高经 vizshape `Metrics` 量好后传进来。
//!
//! 终端（格）按整数格判定，egui 按 `f32` 像素判定；同一种避让（按步长隐藏）共用 [`min_stride`]。

/// 坐标轴选项 `tickCount` 换成刻度数：至少 1，小数向零取整（G2 `createScale` 里坐标轴的
/// tickCount 优先于比例尺；两个后端相同）。
///
/// 例：`tick_count(5.7) -> 5`；`tick_count(0.0) -> 1`
pub fn tick_count(n: f64) -> usize {
    n.max(1.0) as usize
}

/// 终端轴上能放几个刻度：有 `tickCount` 时用它（[`tick_count`]），否则每 `per` 格一个，夹在 2..=10。
/// 横轴每 10 格、竖轴每 3 行一个。
///
/// 例：`tick_target(None, 60, 10) -> 6`；`tick_target(None, 4, 3) -> 2`；`tick_target(Some(3.0), 60, 10) -> 3`
pub fn tick_target(count: Option<f64>, len: i32, per: i32) -> usize {
    match count {
        Some(n) => tick_count(n),
        None => (len / per.max(1)).clamp(2, 10) as usize,
    }
}

/// 终端竖向副坐标轴（画在右侧，多条并排）占的宽：轴线 + 空格 + 标签宽 + 1 格间隔。
///
/// 例：`side_axis_width(5) -> 8`
pub fn side_axis_width(label_w: i32) -> i32 {
    label_w + 3
}

/// 终端横向副坐标轴（画在上方）占的行：轴线 + 标签行，有标题再加一行。
///
/// 例：`side_axis_height(true) -> 3`
pub fn side_axis_height(title: bool) -> i32 {
    2 + i32::from(title)
}

/// 终端平行坐标为轴标题与标签预留的格数（四边，`0` 表示这一边不要求）。调用方与已有留白取较大者。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ParallelReserve {
    /// 左（转置时放标题）。
    pub left: i32,
    /// 上（竖排时放标题）。
    pub top: i32,
    /// 右（竖排时最后一条轴的标签）。
    pub right: i32,
    /// 下（转置时最后一条轴线与标签）。
    pub bottom: i32,
}

/// 终端平行坐标的预留：竖排（轴竖着、横向排开）时标题在上——标题比轴间距窄占一行，否则两行（错开）；
/// 标签在轴线右侧，右边留最宽的标签 + 1。转置时标题在左（不超过宽的 1/4，再加 1 格），
/// 最后一个维度的轴线落在绘图区下边界的下一行、标签再下一行，下边留 2。
/// `labels` 只在竖排时求值（要实例化各维度的比例尺）。
///
/// 例：`parallel_reserve(false, 4, 5, 80, || 6) -> { top: 1, right: 7, .. }`（轴间距 (80 − 8) / 3 = 24）；
/// `parallel_reserve(true, 4, 30, 80, || 6) -> { left: 21, bottom: 2, .. }`
pub fn parallel_reserve(
    transposed: bool,
    dims: usize,
    max_title: i32,
    width: i32,
    labels: impl FnOnce() -> i32,
) -> ParallelReserve {
    if transposed {
        ParallelReserve {
            left: max_title.min(width / 4) + 1,
            bottom: 2,
            ..ParallelReserve::default()
        }
    } else {
        let n = dims.max(2) as i32;
        let spacing = (width - 8) / (n - 1);
        ParallelReserve {
            top: if max_title < spacing { 1 } else { 2 },
            right: labels() + 1,
            ..ParallelReserve::default()
        }
    }
}

/// 最小步长：从 1 起逐个试，直到 `ok(stride)` 成立或步长到了 `n`（只剩一个）。
/// 之后 `i % stride == 0` 的刻度显示（[`show`]）。
///
/// 例：`min_stride(10, |s| s >= 3) -> 3`；`min_stride(2, |_| false) -> 2`
pub fn min_stride(n: usize, mut ok: impl FnMut(usize) -> bool) -> usize {
    let mut stride = 1;
    while stride < n && !ok(stride) {
        stride += 1;
    }
    stride
}

/// 按步长显示：第 `i` 个刻度是否显示。
///
/// 例：`show(4, 2) -> true`，`show(3, 2) -> false`
pub fn show(i: usize, stride: usize) -> bool {
    i.is_multiple_of(stride)
}

/// 终端横轴：按步长取出的标签（中心位置、宽度，格）相邻至少空 `gap` 格。
///
/// 例：`spaced([(2.0, 2.0), (5.0, 2.0)], 1.0) -> true`（1..3、4..6）；`spaced([(2.0, 2.0), (4.0, 2.0)], 1.0) -> false`
pub fn spaced(labels: impl IntoIterator<Item = (f64, f64)>, gap: f64) -> bool {
    let mut last_end = f64::NEG_INFINITY;
    for (pos, w) in labels {
        let start = pos - w / 2.0;
        if start < last_end + gap {
            return false;
        }
        last_end = start + w;
    }
    true
}

/// 终端竖轴：按步长取出的刻度所在行（向下取整）两两不同。
///
/// 例：`distinct_rows([0.2, 1.7, 3.0]) -> true`；`distinct_rows([0.2, 0.9]) -> false`
pub fn distinct_rows(positions: impl IntoIterator<Item = f64>) -> bool {
    let rows: Vec<i64> = positions.into_iter().map(|p| p.floor() as i64).collect();
    rows.windows(2).all(|w| w[0] != w[1])
}

/// 终端离散竖轴：逐个贪心，同一行只留第一个。返回每个刻度是否显示。
///
/// 例：`first_per_row([0.2, 0.9, 1.5]) -> [true, false, true]`
pub fn first_per_row(positions: impl IntoIterator<Item = f64>) -> Vec<bool> {
    let mut last_row = i64::MIN;
    positions
        .into_iter()
        .map(|p| {
            let row = p.floor() as i64;
            let show = row != last_row;
            if show {
                last_row = row;
            }
            show
        })
        .collect()
}

/// 相邻刻度至少相隔的像素：比它更密时才抽稀（G2 给离散轴的每个分类都画刻度，30 万根柱子的
/// 1px 刻度线会叠成实心粗线）。
pub const MIN_TICK_PITCH: f32 = 2.0;
/// 抽稀后相邻刻度至少相隔的像素（一根 1px 刻度线留 3px 空）。
pub const THIN_TICK_PITCH: f32 = 4.0;

/// 刻度抽稀步长（像素后端）：`n` 个刻度、首末相距 `span`。平均间距不到 [`MIN_TICK_PITCH`] 时，
/// 取 1、2、5×10ⁿ 中让间距不小于 [`THIN_TICK_PITCH`] 的最小步长（留下的分类序号整齐），否则 1。
///
/// 例：`thin_stride(900.0, 300_000) -> 2000`；`thin_stride(600.0, 50) -> 1`；`thin_stride(0.0, 4) -> 4`
pub fn thin_stride(span: f32, n: usize) -> usize {
    if n < 3 {
        return 1;
    }
    let pitch = span / (n - 1) as f32;
    if !pitch.is_finite() || pitch >= MIN_TICK_PITCH {
        return 1;
    }
    let need = if pitch > 0.0 {
        (THIN_TICK_PITCH / pitch).ceil() as usize
    } else {
        n
    };
    let mut base = 1usize;
    loop {
        for m in [1, 2, 5] {
            let k = base.saturating_mul(m);
            if k >= need || k >= n {
                return k.min(n).max(1);
            }
        }
        base = base.saturating_mul(10);
    }
}

/// 像素后端的标签框 `(x, y, w, h)`：`at` 是刻度外侧的起点，`normal` 指向外侧，`(w, h)` 是文字尺寸。
/// 旋转（只有横轴会转 90°）时文字从锚点沿法向写出去，框的宽高互换。
///
/// 例：`label_box((50.0, 100.0), (20.0, 10.0), (0.0, 1.0), 0.0) -> (40.0, 100.0, 20.0, 10.0)`；
/// `label_box((50.0, 100.0), (20.0, 10.0), (0.0, 1.0), 1.57) -> (45.0, 100.0, 10.0, 20.0)`
pub fn label_box(
    (ax, ay): (f32, f32),
    (w, h): (f32, f32),
    (nx, ny): (f32, f32),
    rotate: f32,
) -> (f32, f32, f32, f32) {
    if rotate.abs() > 1e-3 {
        return if ny > 0.0 {
            (ax - h / 2.0, ay, h, w)
        } else {
            (ax - h / 2.0, ay - w, h, w)
        };
    }
    if ny > 0.0 {
        (ax - w / 2.0, ay, w, h)
    } else if ny < 0.0 {
        (ax - w / 2.0, ay - h, w, h)
    } else if nx < 0.0 {
        (ax - w, ay - h / 2.0, w, h)
    } else {
        (ax, ay - h / 2.0, w, h)
    }
}

/// 等步长隐藏重叠标签（@antv/component overlap `hide`）的步长：`spans` 是当前显示的标签沿轴的
/// 区间 `(min, max)`。横轴（`horizontal`）贴边也算相撞（容差向外 1e-3），竖轴要真正交叠（容差向内）。
///
/// 例：`hide_stride(&[(0.0, 10.0), (8.0, 18.0), (16.0, 26.0)], true) -> 2`
pub fn hide_stride(spans: &[(f32, f32)], horizontal: bool) -> usize {
    if spans.len() < 2 {
        return 1;
    }
    let overlaps = |a: (f32, f32), b: (f32, f32)| {
        if horizontal {
            a.1 > b.0 - 1e-3 && b.1 > a.0 - 1e-3
        } else {
            a.1 > b.0 + 1e-3 && b.1 > a.0 + 1e-3
        }
    };
    let mut stride = 1;
    while stride < spans.len() {
        let picked: Vec<(f32, f32)> = spans.iter().copied().step_by(stride).collect();
        if picked.windows(2).all(|w| !overlaps(w[0], w[1])) {
            break;
        }
        stride += 1;
    }
    stride
}

/// 旋转 `rot` 弧度后的包围盒（宽、高）。
///
/// 例：`rotated_extent((20.0, 10.0), 0.0) -> (20.0, 10.0)`；转 90° 约为 `(10.0, 20.0)`
pub fn rotated_extent((w, h): (f32, f32), rot: f32) -> (f32, f32) {
    let (s, c) = rot.sin_cos();
    ((w * c).abs() + (h * s).abs(), (w * s).abs() + (h * c).abs())
}

/// G2 overflowX：横排的标签（沿轴归一化位置、宽度）放在长 `cross` 的轴上是否放不下——总宽超出、
/// 相邻相撞，或（给了 `edges = (左, 右)` 留白时）首尾伸出 `[-左, cross + 右]`。位置按从左到右排序后判定
/// （G2 把比例尺 range 换成 `[0, crossSize]` 再量，反向比例尺也一样）；`reversed` 时位置取 `1 - t`。
///
/// 例：`overflow(&[(0.25, 30.0), (0.75, 30.0)], 100.0, false, None) -> true`（12.5 + 15 > 75 − 15）
pub fn overflow(
    labels: &[(f32, f32)],
    cross: f32,
    reversed: bool,
    edges: Option<(f32, f32)>,
) -> bool {
    let total: f32 = labels.iter().map(|l| l.1).sum();
    if total > cross {
        return true;
    }
    let mut xs: Vec<(f32, f32)> = labels
        .iter()
        .map(|&(t, w)| {
            let a = if reversed { 1.0 - t } else { t };
            (a * cross, w)
        })
        .collect();
    xs.sort_by(|a, b| a.0.total_cmp(&b.0));
    for i in 0..xs.len() {
        let (x, w) = xs[i];
        let (x0, x1) = (x - w / 2.0, x + w / 2.0);
        if let Some(cp) = edges
            && (x0 < -cp.0 || x1 > cross + cp.1)
        {
            return true;
        }
        if let Some(&(y, wy)) = xs.get(i + 1)
            && x1 > y - wy / 2.0
        {
            return true;
        }
    }
    false
}

/// 不转的横轴标签（归一化位置、宽度）在宽 `width` 的绘图区里首尾伸出多少（左、右，不小于 0）。
///
/// 例：`overhang(&[(0.0, 40.0), (1.0, 40.0)], 600.0, false) -> (20.0, 20.0)`
pub fn overhang(labels: &[(f32, f32)], width: f32, reversed: bool) -> (f32, f32) {
    let (mut left, mut right) = (0.0f32, 0.0f32);
    for &(t, w) in labels {
        let a = if reversed { 1.0 - t } else { t };
        let half = w / 2.0;
        left = left.max(half - a * width);
        right = right.max(a * width + half - width);
    }
    (left, right)
}
