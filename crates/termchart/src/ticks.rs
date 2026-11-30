//! 刻度生成。
//!
//! 数值刻度用 Extended Wilkinson 算法（Talbot, Lin, Hanrahan, "An Extension of
//! Wilkinson's Algorithm for Positioning Tick Labels on Axes", InfoVis 2010），
//! 在简洁、覆盖、密度三个目标之间打分取最优。思路参考 malevich `src/scale/ticks.rs`
//! （MIT OR Apache-2.0），实现按论文重写。

use crate::time::{self, Unit};

const Q: [f64; 6] = [1.0, 5.0, 2.0, 2.5, 4.0, 3.0];
const W: [f64; 4] = [0.25, 0.2, 0.5, 0.05];
const EPS: f64 = 1e-10;

/// 一组数值刻度。
#[derive(Debug, Clone, PartialEq)]
pub struct Ticks {
    /// 刻度值（升序）。
    pub values: Vec<f64>,
    /// 步长。
    pub step: f64,
    /// 覆盖范围下界（loose 模式下可能小于数据最小值）。
    pub min: f64,
    /// 覆盖范围上界。
    pub max: f64,
}

fn simplicity(qi: usize, j: f64, lmin: f64, lmax: f64, lstep: f64) -> f64 {
    let n = Q.len() as f64;
    let rem = lmin.rem_euclid(lstep);
    let has_zero = (rem < EPS || lstep - rem < EPS) && lmin <= 0.0 && lmax >= 0.0;
    1.0 - qi as f64 / (n - 1.0) - j + f64::from(u8::from(has_zero))
}

fn simplicity_max(qi: usize, j: f64) -> f64 {
    let n = Q.len() as f64;
    1.0 - qi as f64 / (n - 1.0) - j + 1.0
}

fn coverage(dmin: f64, dmax: f64, lmin: f64, lmax: f64) -> f64 {
    let range = dmax - dmin;
    1.0 - 0.5 * ((dmax - lmax).powi(2) + (dmin - lmin).powi(2)) / (0.1 * range).powi(2)
}

fn coverage_max(dmin: f64, dmax: f64, span: f64) -> f64 {
    let range = dmax - dmin;
    if span > range {
        let half = (span - range) / 2.0;
        1.0 - 0.5 * (2.0 * half * half) / (0.1 * range).powi(2)
    } else {
        1.0
    }
}

fn density(k: f64, m: f64, dmin: f64, dmax: f64, lmin: f64, lmax: f64) -> f64 {
    let r = (k - 1.0) / (lmax - lmin);
    let rt = (m - 1.0) / (lmax.max(dmax) - dmin.min(lmin));
    2.0 - (r / rt).max(rt / r)
}

fn density_max(k: f64, m: f64) -> f64 {
    if k >= m {
        2.0 - (k - 1.0) / (m - 1.0)
    } else {
        1.0
    }
}

/// 数值刻度：在 `[min, max]` 上取大约 `target` 个刻度。
///
/// `loose` 为 true 时刻度范围覆盖整个数据范围（用于 nice 定义域）；否则刻度都落在数据范围内。
pub fn linear(min: f64, max: f64, target: usize, loose: bool) -> Ticks {
    let target = target.max(2) as f64;
    if !min.is_finite() || !max.is_finite() {
        return Ticks {
            values: Vec::new(),
            step: 1.0,
            min,
            max,
        };
    }
    let (min, max) = if min > max { (max, min) } else { (min, max) };
    if max - min < EPS * min.abs().max(1.0) {
        // 退化范围：围绕该值展开一个单位。
        let center = min;
        let span = if center == 0.0 {
            1.0
        } else {
            10f64.powf(center.abs().log10().floor())
        };
        return linear(center - span, center + span, target as usize, loose);
    }
    let mut best = -2.0;
    let mut best_label = (min, max, (max - min) / (target - 1.0));
    let mut j = 1.0;
    'outer: while j < 50.0 {
        for (qi, &q) in Q.iter().enumerate() {
            let sm = simplicity_max(qi, j);
            if W[0] * sm + W[1] + W[2] + W[3] < best {
                break 'outer;
            }
            let mut k = 2.0;
            while k < 200.0 {
                let dm = density_max(k, target);
                if W[0] * sm + W[1] + W[2] * dm + W[3] < best {
                    break;
                }
                let delta = (max - min) / (k + 1.0) / j / q;
                let mut z = delta.log10().ceil();
                let mut z_iterations = 0;
                while z_iterations < 40 {
                    z_iterations += 1;
                    let step = j * q * 10f64.powf(z);
                    let cm = coverage_max(min, max, step * (k - 1.0));
                    if W[0] * sm + W[1] * cm + W[2] * dm + W[3] < best {
                        break;
                    }
                    let min_start = (max / step).floor() * j - (k - 1.0) * j;
                    let max_start = (min / step).ceil() * j;
                    if min_start > max_start {
                        z += 1.0;
                        continue;
                    }
                    let mut start = min_start;
                    while start <= max_start {
                        let lmin = start * (step / j);
                        let lmax = lmin + step * (k - 1.0);
                        let s = simplicity(qi, j, lmin, lmax, step);
                        let c = coverage(min, max, lmin, lmax);
                        let g = density(k, target, min, max, lmin, lmax);
                        let score = W[0] * s + W[1] * c + W[2] * g + W[3];
                        let fits = if loose {
                            lmin <= min + EPS * step && lmax >= max - EPS * step
                        } else {
                            lmin >= min - EPS * step && lmax <= max + EPS * step
                        };
                        if score > best && fits {
                            best = score;
                            best_label = (lmin, lmax, step);
                        }
                        start += 1.0;
                    }
                    z += 1.0;
                }
                k += 1.0;
            }
        }
        j += 1.0;
    }
    let (lmin, lmax, step) = best_label;
    let decimals = decimals_of(step);
    let round = |v: f64| {
        let factor = 10f64.powi(decimals.min(15) as i32);
        let r = (v * factor).round() / factor;
        if r == 0.0 { 0.0 } else { r }
    };
    let count = ((lmax - lmin) / step).round() as usize + 1;
    let values: Vec<f64> = (0..count)
        .map(|i| round(lmin + i as f64 * step))
        .filter(|&v| loose || (v >= min - EPS * step && v <= max + EPS * step))
        .collect();
    Ticks {
        min: lmin.min(min),
        max: lmax.max(max),
        values,
        step,
    }
}

/// 步长需要的小数位数。
pub fn decimals_of(step: f64) -> usize {
    if step <= 0.0 || !step.is_finite() {
        return 0;
    }
    let mut decimals = 0;
    let mut scaled = step;
    while decimals < 15 && (scaled - scaled.round()).abs() > 1e-9 * scaled.abs().max(1.0) {
        scaled *= 10.0;
        decimals += 1;
    }
    decimals
}

/// 对数底数的合法范围 `(1, 1e6]`：不在范围里（含 NaN、≤ 1）时用 10，过大的夹到 1e6。
/// spec 里的 `base: 1e20` 会让 d3 的逐倍数循环停不下来，`1.0000001` 会产生几亿个数量级。
pub fn log_base(base: f64) -> f64 {
    if base.is_finite() && base > 1.0 {
        base.min(1e6)
    } else {
        10.0
    }
}

/// 一次最多产生多少个刻度。
const MAX_TICKS: usize = 1000;

/// `tickCount: -1` 在对数比例尺上的含义（@antv/scale `d3Log`：`n === -1` 时每个数量级一个刻度）。
/// 刻度数是 `usize`，-1 存成这个哨兵值；只有对数比例尺保留它，其他比例尺实例化时换成 1。
pub const EVERY_DECADE: usize = usize::MAX;

/// 坐标轴 / 比例尺选项 `tickCount` 换成刻度数：-1 → [`EVERY_DECADE`]，其余按
/// [`vizcomp::axis::tick_count`]（至少 1，向零取整）。
/// 例：`tick_count(-1.0) -> EVERY_DECADE`；`tick_count(5.7) -> 5`
pub fn tick_count(n: f64) -> usize {
    if n == -1.0 {
        EVERY_DECADE
    } else {
        vizcomp::axis::tick_count(n)
    }
}

/// 对数刻度：10 的幂；太少时补 2、5 倍。
pub fn log(min: f64, max: f64, target: usize, base: f64) -> Vec<f64> {
    if min <= 0.0 || max <= 0.0 || !min.is_finite() || !max.is_finite() {
        return Vec::new();
    }
    let base = log_base(base);
    let (lo, hi) = (min.min(max), min.max(max));
    let (a, b) = (lo.log(base).floor() as i32, hi.log(base).ceil() as i32);
    // 数量级太多（底数接近 1）时按步长取，不逐个生成。
    let stride = (i64::from(b) - i64::from(a)).max(0) as usize / MAX_TICKS + 1;
    let mut values: Vec<f64> = (a..=b)
        .step_by(stride)
        .map(|e| base.powi(e))
        .filter(|v| *v >= lo * (1.0 - 1e-9) && *v <= hi * (1.0 + 1e-9))
        .collect();
    // `tickCount: -1`：只要每个数量级一个，不补 2、5 倍、不抽稀。
    if target == EVERY_DECADE {
        return values;
    }
    if values.len() < target / 2 + 1 && base == 10.0 {
        let mut more: Vec<f64> = (a..=b)
            .flat_map(|e| [1.0, 2.0, 5.0].map(|m| m * 10f64.powi(e)))
            .filter(|v| *v >= lo * (1.0 - 1e-9) && *v <= hi * (1.0 + 1e-9))
            .collect();
        more.dedup();
        values = more;
    }
    if values.len() > target.max(2) * 2 {
        let stride = values.len().div_ceil(target.max(2));
        values = values.into_iter().step_by(stride).collect();
    }
    values
}

/// 时间刻度的间隔候选：（单位，倍数，近似毫秒数）。
const TIME_INTERVALS: [(Unit, i64, i64); 22] = [
    (Unit::Second, 1, 1_000),
    (Unit::Second, 5, 5_000),
    (Unit::Second, 15, 15_000),
    (Unit::Second, 30, 30_000),
    (Unit::Minute, 1, 60_000),
    (Unit::Minute, 5, 300_000),
    (Unit::Minute, 15, 900_000),
    (Unit::Minute, 30, 1_800_000),
    (Unit::Hour, 1, 3_600_000),
    (Unit::Hour, 3, 10_800_000),
    (Unit::Hour, 6, 21_600_000),
    (Unit::Hour, 12, 43_200_000),
    (Unit::Day, 1, 86_400_000),
    (Unit::Day, 2, 172_800_000),
    (Unit::Week, 1, 604_800_000),
    (Unit::Month, 1, 2_592_000_000),
    (Unit::Month, 3, 7_776_000_000),
    (Unit::Month, 6, 15_552_000_000),
    (Unit::Year, 1, 31_536_000_000),
    (Unit::Year, 2, 63_072_000_000),
    (Unit::Year, 5, 157_680_000_000),
    (Unit::Year, 10, 315_360_000_000),
];

/// 时间刻度结果。
#[derive(Debug, Clone, PartialEq)]
pub struct TimeTicks {
    /// 刻度（毫秒）。
    pub values: Vec<i64>,
    /// 刻度单位（决定标签格式）。
    pub unit: Unit,
    /// 单位倍数。
    pub step: i64,
}

/// 时间刻度：选择让刻度数最接近 `target` 的日历间隔。跨度小于 1 秒时退回毫秒数值刻度。
pub fn time(min: i64, max: i64, target: usize, offset_ms: i64) -> TimeTicks {
    let (lo, hi) = (min.min(max), min.max(max));
    let span = (hi - lo).max(1);
    let target = target.max(2) as i64;
    if span < 2_000 {
        // 毫秒是最小单位：跨度只有几毫秒时步长不能小于 1ms（否则取整后刻度重复）。
        // 相对时间戳本身跨度太小（几毫秒 / 1.6e12），按退化范围处理；先减去起点再取刻度。
        let base = lo - lo.rem_euclid(1_000);
        let ticks = linear(
            (lo - base) as f64,
            (hi - base) as f64,
            target.min(span) as usize,
            false,
        );
        let step = (ticks.step.round() as i64).max(1);
        let mut values: Vec<i64> = ticks
            .values
            .iter()
            .map(|v| base + v.round() as i64)
            .collect();
        values.dedup();
        return TimeTicks {
            values,
            unit: Unit::Millisecond,
            step,
        };
    }
    let ideal = span / target;
    let (unit, step, _) = TIME_INTERVALS
        .iter()
        .copied()
        .min_by_key(|&(_, _, size)| {
            (size as f64 / ideal as f64).ln().abs().mul_add(1000.0, 0.0) as i64
        })
        .unwrap_or((Unit::Year, 1, 0));
    // 年份跨度很大时用整数年步长。
    let (unit, step) = if unit == Unit::Year && span / 31_536_000_000 > target * 10 {
        let years = linear(0.0, (span / 31_536_000_000) as f64, target as usize, false).step;
        (Unit::Year, years.max(1.0) as i64)
    } else {
        (unit, step)
    };
    let mut values = Vec::new();
    let mut t = time::floor(lo, unit, step, offset_ms);
    if t < lo {
        t = time::add(t, unit, step, offset_ms);
    }
    while t <= hi && values.len() < 1000 {
        values.push(t);
        t = time::add(t, unit, step, offset_ms);
    }
    TimeTicks { values, unit, step }
}

// ---- d3 / @antv/scale 刻度（像素后端的 G2 策略用）----

/// d3-time `tickInterval` 的候选（没有 6 个月、多年：跨度超过一年时按 `tickStep` 取整年）。
const D3_TIME_INTERVALS: [(Unit, i64, i64); 18] = [
    (Unit::Second, 1, 1_000),
    (Unit::Second, 5, 5_000),
    (Unit::Second, 15, 15_000),
    (Unit::Second, 30, 30_000),
    (Unit::Minute, 1, 60_000),
    (Unit::Minute, 5, 300_000),
    (Unit::Minute, 15, 900_000),
    (Unit::Minute, 30, 1_800_000),
    (Unit::Hour, 1, 3_600_000),
    (Unit::Hour, 3, 10_800_000),
    (Unit::Hour, 6, 21_600_000),
    (Unit::Hour, 12, 43_200_000),
    (Unit::Day, 1, 86_400_000),
    (Unit::Day, 2, 172_800_000),
    (Unit::Week, 1, 604_800_000),
    (Unit::Month, 1, 2_592_000_000),
    (Unit::Month, 3, 7_776_000_000),
    (Unit::Year, 1, 31_536_000_000),
];

/// d3 `tickStep`（正的步长）。
fn d3_tick_step(start: f64, stop: f64, count: f64) -> f64 {
    let inc = d3_tick_increment(start.min(stop), start.max(stop), count);
    if inc > 0.0 { inc } else { -1.0 / inc }
}

/// d3-time / @antv/scale `d3Time` 刻度（G2 时间比例尺）：间隔按 `tickInterval` 选（目标步长落在两个
/// 候选之间时取比值更近的那个），刻度是 `[min, max]` 内对齐到该间隔的时刻。
pub fn d3_time(min: i64, max: i64, count: usize, offset_ms: i64) -> TimeTicks {
    let (lo, hi) = (min.min(max), min.max(max));
    let count = count.max(1) as f64;
    let target = (hi - lo) as f64 / count;
    let i = D3_TIME_INTERVALS.partition_point(|&(_, _, size)| (size as f64) <= target);
    if i == 0 {
        return time(lo, hi, count as usize, offset_ms);
    }
    let (unit, step) = if i == D3_TIME_INTERVALS.len() {
        const YEAR: f64 = 31_536_000_000.0;
        let years = d3_tick_step(lo as f64 / YEAR, hi as f64 / YEAR, count).floor();
        (Unit::Year, years.max(1.0) as i64)
    } else {
        let (prev, next) = (D3_TIME_INTERVALS[i - 1], D3_TIME_INTERVALS[i]);
        let pick = if target / (prev.2 as f64) < next.2 as f64 / target {
            prev
        } else {
            next
        };
        (pick.0, pick.1)
    };
    let mut values = Vec::new();
    let mut t = time::floor(lo, unit, step, offset_ms);
    if t < lo {
        t = time::add(t, unit, step, offset_ms);
    }
    while t <= hi && values.len() < 1000 {
        values.push(t);
        t = time::add(t, unit, step, offset_ms);
    }
    TimeTicks { values, unit, step }
}
// 移植自 d3-array `ticks.js`（ISC）与 @antv/scale `tick-methods/d3-ticks.ts`（MIT）。

const E10: f64 = 7.0710678118654755; // sqrt(50)
const E5: f64 = 3.1622776601683795; // sqrt(10)
const E2: f64 = std::f64::consts::SQRT_2;

/// d3 `tickIncrement`：正数是步长，负数是步长倒数的相反数（小于 1 的步长用倒数表示，避免浮点误差）。
pub fn d3_tick_increment(start: f64, stop: f64, count: f64) -> f64 {
    let step = (stop - start) / count.max(0.0);
    let power = step.log10().floor();
    let error = step / 10f64.powf(power);
    let factor = if error >= E10 {
        10.0
    } else if error >= E5 {
        5.0
    } else if error >= E2 {
        2.0
    } else {
        1.0
    };
    if power >= 0.0 {
        factor * 10f64.powf(power)
    } else {
        -(10f64.powf(-power)) / factor
    }
}

/// @antv/scale `d3Ticks`：在 `[begin, end]` 内取大约 `count` 个整齐刻度（G2 默认 5 个）。
pub fn d3_ticks(begin: f64, end: f64, count: usize) -> Vec<f64> {
    if !begin.is_finite() || !end.is_finite() {
        return Vec::new();
    }
    if begin == end && count > 0 {
        return vec![begin];
    }
    let reverse = end < begin;
    let (start, stop) = if reverse { (end, begin) } else { (begin, end) };
    let step = d3_tick_increment(start, stop, count as f64);
    if step == 0.0 || !step.is_finite() {
        return Vec::new();
    }
    let mut ticks: Vec<f64> = if step > 0.0 {
        let (s, e) = ((start / step).ceil(), (stop / step).floor());
        let n = (e - s + 1.0).ceil().max(0.0) as usize;
        (0..n.min(10_000)).map(|i| (s + i as f64) * step).collect()
    } else {
        let step = -step;
        let (s, e) = ((start * step).ceil(), (stop * step).floor());
        let n = (e - s + 1.0).ceil().max(0.0) as usize;
        (0..n.min(10_000)).map(|i| (s + i as f64) / step).collect()
    };
    if reverse {
        ticks.reverse();
    }
    ticks
}

/// d3 `linear.nice(count)`：把定义域两端扩到刻度步长的整数倍（最多迭代 10 次直到步长稳定）。
pub fn d3_nice(d0: f64, d1: f64, count: usize) -> (f64, f64) {
    let reverse = d1 < d0;
    let (mut start, mut stop) = if reverse { (d1, d0) } else { (d0, d1) };
    if !start.is_finite() || !stop.is_finite() || start == stop {
        return (d0, d1);
    }
    let mut prestep = f64::NAN;
    for _ in 0..10 {
        let step = d3_tick_increment(start, stop, count as f64);
        if step == prestep {
            break;
        } else if step > 0.0 {
            start = (start / step).floor() * step;
            stop = (stop / step).ceil() * step;
        } else if step < 0.0 {
            start = (start * step).ceil() / step;
            stop = (stop * step).floor() / step;
        } else {
            break;
        }
        prestep = step;
    }
    if reverse {
        (stop, start)
    } else {
        (start, stop)
    }
}

/// d3 `log.ticks(count)`：整数底数且跨度不超过 `count` 个数量级时取每个数量级的 1..base 倍，
/// 太少时退回线性刻度；跨度大时按数量级取整齐刻度。
pub fn d3_log_ticks(d0: f64, d1: f64, count: usize, base: f64) -> Vec<f64> {
    let (mut u, mut v) = (d0, d1);
    let reverse = v < u;
    if reverse {
        std::mem::swap(&mut u, &mut v);
    }
    // NaN 也要拒绝（`u > 0.0` 对 NaN 为 false）。
    if u.is_nan() || u <= 0.0 || !v.is_finite() {
        return Vec::new();
    }
    let base = log_base(base);
    // d3 / @antv/scale 的 `logs`：底数 10、2 用 log10 / log2（精确的整数幂），否则 ln 相除
    // （ln(0.001) / ln(10) = -2.9999999999999996，ceil 之后会丢掉 0.001 这个刻度）。
    let logs = |x: f64| {
        if base == 10.0 {
            x.log10()
        } else if base == 2.0 {
            x.log2()
        } else {
            x.ln() / base.ln()
        }
    };
    let pows = |x: f64| base.powf(x);
    let (mut i, mut j) = (logs(u), logs(v));
    // @antv/scale：`n === -1` 时不走逐倍数分支，按数量级取 `j - i` 个。
    let every = count == EVERY_DECADE;
    let n = if every { j - i } else { count as f64 };
    let mut z: Vec<f64> = Vec::new();
    if !every && base.fract() == 0.0 && j - i < n {
        i = i.floor();
        j = j.ceil();
        let mut e = i;
        'outer: while e <= j {
            let mut k = 1.0;
            while k < base {
                let t = if e < 0.0 { k / pows(-e) } else { k * pows(e) };
                k += 1.0;
                if t < u {
                    continue;
                }
                if t > v || z.len() >= MAX_TICKS {
                    break 'outer;
                }
                z.push(t);
            }
            e += 1.0;
        }
        if (z.len() as f64) * 2.0 < n {
            z = d3_ticks(u, v, count);
        }
    } else {
        // 每个数量级一个时数量级差按最近的整数算：log10(0.001) 是 -2.9999999999999996，
        // 截断成 2 会隔一个数量级取一个（JS 把小数个数直接交给 tickIncrement，步长仍是 1）。
        let count = if every {
            (j - i).round()
        } else {
            (j - i).min(n)
        };
        z = d3_ticks(i, j, count.max(1.0) as usize)
            .into_iter()
            .map(pows)
            .collect();
    }
    if reverse {
        z.reverse();
    }
    z
}

#[cfg(test)]
#[path = "ticks_test.rs"]
mod tests;
