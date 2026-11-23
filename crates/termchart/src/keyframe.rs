//! timingKeyframe 组合：把子视图当作关键帧依次播放，相邻关键帧之间做 update 过渡（morph）。
//!
//! 移植自 AntV G2（MIT）`src/composition/timingKeyframe.ts`：`duration`（每帧，默认 1000ms）、
//! `iterationCount`（数字或 `"infinite"`）、`direction`（normal / reverse / alternate /
//! reverse-alternate）、`easing` 的含义与 G2 相同；所有关键帧共用第一个子节点的 key。
//!
//! 终端版的时间线：第 0 帧静止显示一个 `duration`（G2 在这段时间播放 enter 动画），
//! 第 s 帧在 `[s·d, (s+1)·d)` 内从上一帧过渡过来。时钟归宿主：[`crate::Chart::render`] 传入的
//! `now` 推进时间线，[`crate::Chart::next_frame`] 在序列结束前一直返回下一帧时间。
//!
//! 图元配对：先按 key；找不到时按 G2 的 `groupKey` 做一对多 / 多对一配对（例如柱子散开成点）。
//! 两帧坐标系不同（分面 → 单视图、极坐标 → 直角坐标）时，旧图元先按屏幕位置换算到新坐标系。

use crate::layout::Plan;
use crate::model::{Element, Prepared};
use crate::opts::Opt;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 无限循环时预先展开的最多步数。
const MAX_STEPS: usize = 100_000;

/// 关键帧时间线（与时钟无关）。
#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    /// 关键帧（子节点）数量。
    pub frames: usize,
    /// 播放顺序：每一步显示的关键帧下标（已去掉换向时相邻重复的帧）。
    pub sequence: Vec<usize>,
    /// 每一步的时长。
    pub duration: Duration,
    /// 缓动（G2 默认 `ease-in-out-sine`）。
    pub easing: Arc<str>,
}

/// 时间线上的位置。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    /// 第几步（`sequence` 下标）。
    pub step: usize,
    /// 显示的关键帧下标。
    pub frame: usize,
    /// 这一步过渡的开始时间（相对时间线起点）。
    pub start: Duration,
    /// 过渡进度 0..=1；1 表示静止。
    pub progress: f64,
    /// 序列已经结束。
    pub finished: bool,
}

/// G2 `range`：某次迭代的下标区间（反向时为负数，取绝对值）。
fn range(direction: &str, iteration: usize, n: i64) -> (i64, i64) {
    let normal = (0, n);
    let reverse = (-n + 1, 1);
    match direction {
        "reverse" => reverse,
        "alternate" if !iteration.is_multiple_of(2) => reverse,
        "reverse-alternate" if iteration.is_multiple_of(2) => reverse,
        _ => normal,
    }
}

impl Timeline {
    /// 由 spec 创建；根节点不是 timingKeyframe 或没有子节点时返回 `None`。
    pub fn from_spec(spec: &Opt) -> Option<Timeline> {
        if spec.get("type").str() != Some("timingKeyframe") {
            return None;
        }
        let n = spec.get("children").arr().len();
        if n == 0 {
            return None;
        }
        let infinite = spec.get("iterationCount").str() == Some("infinite");
        let iterations = if infinite {
            usize::MAX
        } else {
            spec.get("iterationCount").num().unwrap_or(1.0).max(1.0) as usize
        };
        let direction = spec.get("direction").str().unwrap_or("normal");
        let mut sequence = Vec::new();
        let mut prev: Option<usize> = None;
        let mut iteration = 0;
        while iteration < iterations && sequence.len() < MAX_STEPS {
            let before = sequence.len();
            let (start, end) = range(direction, iteration, n as i64);
            for i in start..end {
                let index = i.unsigned_abs() as usize;
                if prev != Some(index) {
                    sequence.push(index);
                }
                prev = Some(index);
            }
            // 只有一个子节点时之后的迭代什么都不加（同一帧不重复）：`infinite` 也到此为止。
            if iteration > 0 && sequence.len() == before {
                break;
            }
            iteration += 1;
        }
        Some(Timeline {
            frames: n,
            sequence,
            duration: crate::animate::duration_ms(
                spec.get("duration")
                    .num()
                    .unwrap_or(1000.0)
                    .max(1.0)
                    .trunc(),
            ),
            easing: spec
                .get("easing")
                .arc_str()
                .unwrap_or_else(|| Arc::from("ease-in-out-sine")),
        })
    }

    /// 总时长。
    pub fn total(&self) -> Duration {
        self.duration * self.sequence.len() as u32
    }

    /// 某个时刻（相对起点）所在的位置。
    pub fn locate(&self, elapsed: Duration) -> Position {
        let m = self.sequence.len().max(1);
        let d = self.duration.as_secs_f64().max(1e-9);
        let t = elapsed.as_secs_f64();
        let finished = t >= d * m as f64;
        let step = ((t / d).floor() as usize).min(m - 1);
        let progress = if step == 0 || finished {
            1.0
        } else {
            ((t - d * step as f64) / d).clamp(0.0, 1.0)
        };
        Position {
            step,
            frame: self.sequence.get(step).copied().unwrap_or(0),
            start: self.duration * step as u32,
            progress,
            finished,
        }
    }

    /// 第 `index` 个关键帧的 spec：子节点继承根节点的 data 与 theme。
    pub fn frame_spec(spec: &Opt, index: usize) -> Option<Opt> {
        let mut child = spec.get("children").arr().get(index)?.clone();
        for key in ["data", "theme"] {
            if child.get(key).is_null() && !spec.get(key).is_null() {
                child.obj_mut().set(key, spec.get(key).clone());
            }
        }
        // G2 把 update 动画的时长与缓动下发给所有后代；这里只需要缓动（时长由时间线决定）。
        let easing = spec.get("easing").str().unwrap_or("quadInOut");
        let easing = match easing {
            "ease-in-out-sine" | "easeInOutSine" => "quadInOut",
            other => other,
        };
        set_easing(&mut child, easing);
        Some(child)
    }
}

fn set_easing(node: &mut Opt, easing: &str) {
    if node.at("animate.update.easing").is_null() && !node.get("animate").is_false() {
        let mut animate = node.get("animate").clone();
        if animate.is_null() {
            animate = Opt::obj();
        }
        let mut update = animate.get("update").clone();
        if update.is_null() {
            update = Opt::obj();
        }
        if update.as_obj().is_some() {
            update.obj_mut().set("easing", Opt::from(easing));
            animate.obj_mut().set("update", update);
            node.obj_mut().set("animate", animate);
        }
    }
    if let Some(children) = node.as_obj().and_then(|o| o.get("children")).cloned() {
        let mut list = children.arr().to_vec();
        for c in &mut list {
            set_easing(c, easing);
        }
        if !list.is_empty() {
            node.obj_mut().set("children", Opt::Arr(list));
        }
    }
}

/// 让所有关键帧的 mark key 一致（G2：所有子节点共用第一个子节点的 key）：
/// 没有显式 key 的 mark 用"视图内序号"作 key，跨帧、跨分面都能配对。
pub fn unify_keys(prepared: &mut Prepared) {
    for view in &mut prepared.views {
        for (mi, m) in view.marks.iter_mut().enumerate() {
            if m.state.opts.get("key").is_null() {
                m.key = Arc::from(format!("kf/{mi}"));
            }
        }
    }
}

/// 图元的配对标识：（key 通道值，groupKey 通道值）。
pub type Idents = (Option<Arc<str>>, Option<Arc<str>>);

/// 图元的（key，groupKey）通道值（eguichart 的 split / merge 配对也用它）。
pub fn idents(prep: &Prepared, el: &Element) -> Idents {
    let Some(m) = prep.views.get(el.view).and_then(|v| v.marks.get(el.mark)) else {
        return (None, None);
    };
    let value = |name: &str| {
        m.state
            .channel(name)
            .map(|c| c.column.get(el.index as usize).to_key())
    };
    (value("key"), value("groupKey"))
}

/// 构造过渡用的"上一帧"：对新一帧的每个图元找到上一帧里对应的图元（必要时合并、换算坐标、
/// 重采样点数），以新图元的 key 存放，交给 [`crate::render::Frame::previous`] 做 morph。
pub fn bridge(prev: &Plan, next: &Plan, prev_prep: &Prepared, next_prep: &Prepared) -> Plan {
    let by_key: HashMap<&str, &Element> = prev.elements.iter().map(|e| (&*e.key, e)).collect();
    let prev_ids: Vec<Idents> = prev.elements.iter().map(|e| idents(prev_prep, e)).collect();
    let mut out = prev.clone();
    out.elements.clear();
    for e in &next.elements {
        let matched: Vec<&Element> = match by_key.get(&*e.key) {
            Some(p) => vec![*p],
            None => {
                let (key, group) = idents(next_prep, e);
                prev.elements
                    .iter()
                    .zip(&prev_ids)
                    .filter(|(_, (pk, pg))| {
                        (key.is_some() && pg.is_some() && *pg == key)
                            || (group.is_some() && (*pk == group || *pg == group))
                    })
                    .map(|(p, _)| p)
                    .collect()
            }
        };
        let Some(first) = matched.first() else {
            continue;
        };
        let mut p = (*first).clone();
        let same_view = prev
            .views
            .get(p.view)
            .zip(next.views.get(e.view))
            .is_some_and(|(a, b)| a.coord == b.coord);
        if !same_view && let Some(view) = next.views.get(e.view) {
            p.norm = p.points.iter().map(|&pt| view.coord.invert(pt)).collect();
        }
        if matched.len() > 1 && matched.iter().all(|m| m.norm.len() == p.norm.len()) {
            // 多对一：取平均几何（例如分组的柱子合并成一根）。
            let views = next.views.get(e.view);
            let norms: Vec<Vec<(f64, f64)>> = matched
                .iter()
                .map(|m| match (same_view, views) {
                    (false, Some(v)) => m.points.iter().map(|&pt| v.coord.invert(pt)).collect(),
                    _ => m.norm.clone(),
                })
                .collect();
            let k = norms.len() as f64;
            for (i, q) in p.norm.iter_mut().enumerate() {
                *q = (
                    norms.iter().map(|n| n[i].0).sum::<f64>() / k,
                    norms.iter().map(|n| n[i].1).sum::<f64>() / k,
                );
            }
        }
        if p.norm.len() != e.norm.len() && e.series.is_empty() && !p.norm.is_empty() {
            p.norm = resample(&p.norm, e.norm.len());
            p.series.clear();
        }
        p.key = e.key.clone();
        out.elements.push(p);
    }
    out
}

/// 把点列重采样到 `n` 个点：收成一个点时取中心，从一个点展开时重复。
fn resample(points: &[(f64, f64)], n: usize) -> Vec<(f64, f64)> {
    let valid: Vec<&(f64, f64)> = points
        .iter()
        .filter(|p| !p.0.is_nan() && !p.1.is_nan())
        .collect();
    if n == 1 || valid.len() <= 1 {
        let k = valid.len().max(1) as f64;
        let c = (
            valid.iter().map(|p| p.0).sum::<f64>() / k,
            valid.iter().map(|p| p.1).sum::<f64>() / k,
        );
        return vec![c; n];
    }
    (0..n).map(|i| *valid[i * valid.len() / n]).collect()
}

/// 宿主时钟驱动的关键帧播放状态（`Chart` 内部使用）。
#[derive(Debug, Clone)]
pub(crate) struct Clock {
    pub timeline: Timeline,
    start: Option<Instant>,
    /// 当前显示的步。
    pub step: usize,
    /// 每个关键帧的 prepare 结果缓存。
    pub cache: Vec<Option<Arc<Prepared>>>,
    /// 上一帧的 prepare 结果（配对用）。
    pub previous: Option<Arc<Prepared>>,
    /// 等待布局时接上的过渡：开始时刻。
    pub transition: Option<Instant>,
}

impl Clock {
    pub fn new(spec: &Opt) -> Option<Clock> {
        let timeline = Timeline::from_spec(spec)?;
        Some(Clock {
            cache: vec![None; timeline.frames],
            timeline,
            start: None,
            step: 0,
            previous: None,
            transition: None,
        })
    }

    /// 当前关键帧下标。
    pub fn frame(&self) -> usize {
        self.timeline.sequence.get(self.step).copied().unwrap_or(0)
    }

    /// 推进到 `now`；换帧时返回 `true`（调用方要换 prepare 结果并准备过渡）。
    pub fn advance(&mut self, now: Instant) -> bool {
        let start = *self.start.get_or_insert(now);
        let pos = self.timeline.locate(now.saturating_duration_since(start));
        if pos.step == self.step {
            return false;
        }
        let changed = pos.frame != self.frame();
        self.step = pos.step;
        if changed {
            self.transition = start.checked_add(pos.start);
        }
        changed
    }

    /// 从头播放。
    pub fn restart(&mut self, now: Instant) {
        self.start = Some(now);
        self.step = 0;
        self.transition = None;
    }

    /// 下一次需要重绘的时间。
    pub fn next_frame(&self, now: Instant) -> Option<Instant> {
        let Some(start) = self.start else {
            return Some(now);
        };
        let pos = self.timeline.locate(now.saturating_duration_since(start));
        if pos.finished {
            return None;
        }
        if pos.step == 0 {
            // 第 0 帧静止：等到第一次过渡开始。
            return start.checked_add(self.timeline.duration);
        }
        Some(now + Duration::from_millis(16))
    }
}

#[cfg(test)]
#[path = "keyframe_test.rs"]
mod tests;
