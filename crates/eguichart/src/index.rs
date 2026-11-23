//! 拾取用的 CPU 空间索引（设计文档 §3.7）：`layout` 结束时建好（后台构建场景时就在后台），
//! 悬停、tooltip、点击的命中查询只测指针附近的图元，不再逐个扫描整个视图。
//!
//! 每个视图一张均匀网格，覆盖 `ViewPlan::rect`（局部 px）。图元按命中区域的外框（
//! [`interact::outline`] 的点框；点类扩 `size + 3`，线类与两点、单点扩 4 px，多边形不扩；再加
//! 1 px 余量）分三类：
//!
//! - 小：外框每个方向最多跨两格，只登记在外框左上角所在的格；查询看指针所在格及左、上、左上共 4 格；
//! - 中：登记到外框覆盖的每一格，查询看指针所在格；
//! - 大：覆盖超过网格的 1/4（系列折线、面积、大多边形），或坐标非有限、无法界定，每次都测。
//!
//! 每张表里 id 降序存放，查询时多路归并、按 id 从大到小调用 [`interact::hit`]，第一个命中即返回。
//! 同一视图的 mark 范围按 id 升序连续排列（`layout` 逐个 mark 追加图元），所以这与线性扫描
//! （mark 倒序、id 倒序）的结果完全一致；范围不满足这个条件的视图不建索引，退回线性扫描。

use crate::interact;
use crate::plan::{Hit, Plan, ViewPlan};
use egui::{Pos2, Rect, pos2};
use termchart::model::Element;

/// 图元总数超过它时 `layout` 才建索引（小图线性扫描已经足够快）。
pub const MIN_ELEMENTS: usize = 2000;

/// 外框余量（浮点舍入）。
const SLACK: f32 = 1.0;
/// 线类、两点、单点的命中半径（与 `interact::hit` 一致）。
const LINE_TOL: f32 = 4.0;
/// 每个视图的格数上限（超大画布时放大格子）。
const MAX_CELLS: f32 = 262_144.0;

/// 拾取用的空间索引（每个视图一张网格）。属于建它的那个 [`Plan`]，只能用同一个计划查询。
#[derive(Debug, Clone, Default)]
pub struct SpatialIndex {
    /// 每个视图的网格；`None` 表示该视图退回线性扫描。
    views: Vec<Option<ViewIndex>>,
}

impl SpatialIndex {
    /// 按计划建索引（px，布局之后）。
    pub fn build(plan: &Plan) -> SpatialIndex {
        SpatialIndex {
            views: (0..plan.views.len())
                .map(|vi| ViewIndex::build(plan, vi))
                .collect(),
        }
    }

    /// 像素处命中的图元（最上层优先），与 [`interact::pick_linear`] 结果相同。
    pub fn pick(&self, plan: &Plan, p: Pos2) -> Option<Hit> {
        let vi = interact::view_at(plan, p)?;
        match self.views.get(vi) {
            Some(Some(ix)) => ix.pick(plan, vi, p),
            _ => interact::pick_view_linear(plan, vi, p),
        }
    }

    /// 区域查询（[`interact::brushed`]）：视图 `vi` 里外框中心落在 `r` 里的图元与列式项，
    /// 与 [`interact::brushed_linear`] 结果相同。只看矩形覆盖的格（小图元登记在命中框左上角的格，
    /// 命中框最多跨两格，所以向左、向上多看两格）与"大"列表。
    pub fn query_rect(&self, plan: &Plan, vi: usize, r: Rect) -> Vec<crate::plan::Hit> {
        match self.views.get(vi) {
            Some(Some(ix)) => ix.query_rect(plan, r),
            _ => interact::brushed_linear(plan, vi, r),
        }
    }

    /// 登记项总数（小 + 中 + 大，统计用）。
    pub fn entries(&self) -> usize {
        self.views
            .iter()
            .flatten()
            .map(|v| v.small.ids.len() + v.spans.ids.len() + v.large.len())
            .sum()
    }
}

/// 压缩行存储：第 `c` 格的 id 是 `ids[starts[c]..starts[c + 1]]`（降序）。
#[derive(Debug, Clone, Default)]
struct Csr {
    starts: Vec<u32>,
    ids: Vec<u32>,
}

impl Csr {
    /// 由每格计数建空表，返回（表，每格写入游标）。
    fn with_counts(counts: &[u32]) -> (Csr, Vec<u32>) {
        let mut starts = Vec::with_capacity(counts.len() + 1);
        let mut acc = 0u32;
        starts.push(0);
        for &c in counts {
            acc += c;
            starts.push(acc);
        }
        let cursor = starts[..counts.len()].to_vec();
        (
            Csr {
                starts,
                ids: vec![0; acc as usize],
            },
            cursor,
        )
    }

    fn get(&self, c: usize) -> &[u32] {
        &self.ids[self.starts[c] as usize..self.starts[c + 1] as usize]
    }
}

/// 一个视图的网格。
#[derive(Debug, Clone)]
struct ViewIndex {
    origin: Pos2,
    /// 1 / 格边长。
    inv: f32,
    cols: u32,
    rows: u32,
    small: Csr,
    spans: Csr,
    /// 每次都测的图元（降序）。
    large: Vec<u32>,
    /// 序号段（按 `start` 升序）：网格里存的是视图内按绘制顺序编的序号，不是图元 id。
    segments: Vec<Segment>,
}

/// 一个 mark 的序号段：序号 `start..start + len` 对应图元 `first..` 或列式 mark 的第 `0..` 项。
#[derive(Debug, Clone)]
struct Segment {
    start: u32,
    mark: usize,
    source: Source,
}

#[derive(Debug, Clone, Copy)]
enum Source {
    /// 真实图元，第一个的 id。
    Elements(u32),
    /// 列式 mark（`plan.columns` 下标）。
    Column(u32),
}

/// 图元可能命中的范围。
enum Reach {
    /// 不可能命中。
    Never,
    /// 无法界定，每次都测。
    Always,
    /// 命中点一定落在这个框里（闭区间）。
    Box(Rect),
}

/// 命中多边形的点（极坐标的多边形先映射成 px；其余直接读 `points`，不分配）。
enum Pts<'a> {
    Px(Vec<Pos2>),
    Data(&'a [(f64, f64)]),
}

impl Pts<'_> {
    fn len(&self) -> usize {
        match self {
            Pts::Px(v) => v.len(),
            Pts::Data(v) => v.len(),
        }
    }

    fn at(&self, i: usize) -> Pos2 {
        match self {
            Pts::Px(v) => v[i],
            Pts::Data(v) => pos2(v[i].0 as f32, v[i].1 as f32),
        }
    }
}

fn expand(b: Rect, tol: f32) -> Rect {
    let m = b
        .min
        .x
        .abs()
        .max(b.max.x.abs())
        .max(b.min.y.abs())
        .max(b.max.y.abs());
    b.expand(tol + SLACK + m * 1e-4)
}

/// 图元的命中范围（与 `interact::hit` 的各分支一一对应）。
fn reach(el: &Element, kind: &str, view: &ViewPlan, tol: f32) -> Reach {
    let pts = if view.kind.polar && el.norm.len() >= 3 {
        Pts::Px(interact::outline(el, view))
    } else {
        Pts::Data(&el.points)
    };
    let n = pts.len();
    if interact::is_point_kind(kind) {
        if n == 0 {
            return Reach::Never;
        }
        let (c, r) = (pts.at(0), el.size as f32 + 3.0);
        return if r == f32::INFINITY {
            Reach::Always
        } else if r.is_nan() || r < 0.0 || !c.is_finite() {
            // 距离是非负数、无穷或 NaN，都不会 ≤ 有限的负数 / NaN。
            Reach::Never
        } else {
            Reach::Box(expand(Rect::from_center_size(c, egui::Vec2::ZERO), r))
        };
    }
    if interact::is_line_kind(kind) {
        let mut b = Rect::NOTHING;
        for i in 1..n {
            let (a, c) = (pts.at(i - 1), pts.at(i));
            if a.x.is_finite() && c.x.is_finite() {
                if !(a.y.is_finite() && c.y.is_finite()) {
                    return Reach::Always;
                }
                b.extend_with(a);
                b.extend_with(c);
            }
        }
        return if b.min.x <= b.max.x {
            Reach::Box(expand(b, tol.max(LINE_TOL)))
        } else {
            Reach::Never
        };
    }
    if n == 0 {
        return Reach::Never;
    }
    let mut b = Rect::NOTHING;
    for i in 0..n {
        let q = pts.at(i);
        if !q.is_finite() {
            // 单点：到非有限点的距离不会 ≤ 4；其余（多边形、线段）无法界定。
            return if n == 1 { Reach::Never } else { Reach::Always };
        }
        b.extend_with(q);
    }
    Reach::Box(expand(b, if n >= 3 { 0.0 } else { LINE_TOL }))
}

impl ViewIndex {
    fn build(plan: &Plan, vi: usize) -> Option<ViewIndex> {
        let view = &plan.views[vi];
        // mark 范围必须按 id 升序、互不重叠，归并顺序才与线性扫描一致。
        let mut prev = 0;
        for r in &view.marks {
            if r.start > r.end || r.start < prev || r.end as usize > plan.elements.len() {
                return None;
            }
            prev = r.end;
        }
        let rect = view.rect;
        if !rect.is_finite() || rect.width() < 0.0 || rect.height() < 0.0 {
            return None;
        }
        let mut boxes: Vec<(u32, Rect)> = Vec::new();
        let mut large = Vec::new();
        let mut segments = Vec::new();
        let mut order = 0u32;
        // 指针总在视图框内：与视图框不相交的图元不可能命中。
        let visible = |b: &Rect| {
            b.max.x >= rect.min.x
                && b.min.x <= rect.max.x
                && b.max.y >= rect.min.y
                && b.min.y <= rect.max.y
        };
        for (mi, r) in view.marks.iter().enumerate() {
            if let Some(ci) = plan.column_of(vi, mi) {
                let cm = &plan.columns[ci];
                segments.push(Segment {
                    start: order,
                    mark: mi,
                    source: Source::Column(ci as u32),
                });
                boxes.reserve(cm.cols.len());
                for i in 0..cm.cols.len() {
                    let reach = if cm.cols.stride != 1 {
                        // 多边形：外框；有非有限点时无法界定（与 `reach` 的三点以上分支相同）。
                        let mut b = Rect::NOTHING;
                        let mut finite = true;
                        for &(x, y) in cm.cols.item_points(i) {
                            let q = pos2(x, y);
                            finite &= q.is_finite();
                            b.extend_with(q);
                        }
                        if finite {
                            Reach::Box(expand(b, 0.0))
                        } else {
                            Reach::Always
                        }
                    } else {
                        let (c, r) = (cm.point(i), cm.cols.sizes[i] + 3.0);
                        if r == f32::INFINITY {
                            Reach::Always
                        } else if r.is_nan() || r < 0.0 || !c.is_finite() {
                            Reach::Never
                        } else {
                            Reach::Box(expand(Rect::from_center_size(c, egui::Vec2::ZERO), r))
                        }
                    };
                    match reach {
                        Reach::Never => {}
                        Reach::Always => large.push(order + i as u32),
                        Reach::Box(b) => {
                            if visible(&b) {
                                boxes.push((order + i as u32, b));
                            }
                        }
                    }
                }
                order += cm.cols.len() as u32;
                continue;
            }
            segments.push(Segment {
                start: order,
                mark: mi,
                source: Source::Elements(r.start),
            });
            let kind = interact::mark_kind(plan, vi, mi);
            for id in r.clone() {
                let o = order + (id - r.start);
                match reach(
                    &plan.elements[id as usize],
                    kind,
                    view,
                    interact::line_tol(plan, id),
                ) {
                    Reach::Never => {}
                    Reach::Always => large.push(o),
                    Reach::Box(b) => {
                        if visible(&b) {
                            boxes.push((o, b));
                        }
                    }
                }
            }
            order += r.end - r.start;
        }
        // 格边长：约 4 个图元一格，且不小于大多数图元的外框（让它们落进"小"类，只登记一次）。
        let area = rect.area().max(1.0);
        let target = (area * 4.0 / boxes.len().max(1) as f32).sqrt();
        let step = boxes.len() / 1024 + 1;
        let mut sample: Vec<f32> = boxes
            .iter()
            .step_by(step)
            .map(|(_, b)| b.width().max(b.height()))
            .collect();
        let typical = if sample.is_empty() {
            0.0
        } else {
            let k = sample.len() * 3 / 4;
            *sample.select_nth_unstable_by(k, f32::total_cmp).1
        };
        let cell = target
            .max(typical)
            .clamp(4.0, 64.0)
            .max((area / MAX_CELLS).sqrt());
        let inv = 1.0 / cell;
        let cols = (rect.width() * inv).floor() as u32 + 1;
        let rows = (rect.height() * inv).floor() as u32 + 1;
        let mut ix = ViewIndex {
            origin: rect.min,
            inv,
            cols,
            rows,
            small: Csr::default(),
            spans: Csr::default(),
            large: Vec::new(),
            segments,
        };
        let total = (cols * rows) as usize;
        let large_cells = (total / 4).max(64);
        let mut small_n = vec![0u32; total];
        let mut span_n = vec![0u32; total];
        // 0 小、1 中、2 大。
        let mut class = Vec::with_capacity(boxes.len());
        for &(id, b) in &boxes {
            let (x0, x1, y0, y1) = ix.cells(b);
            let c = if x1 - x0 <= 1 && y1 - y0 <= 1 {
                small_n[ix.at(x0, y0)] += 1;
                0u8
            } else if ((x1 - x0 + 1) * (y1 - y0 + 1)) as usize > large_cells {
                large.push(id);
                2
            } else {
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        span_n[ix.at(x, y)] += 1;
                    }
                }
                1
            };
            class.push(c);
        }
        let (mut small, mut small_cur) = Csr::with_counts(&small_n);
        let (mut spans, mut span_cur) = Csr::with_counts(&span_n);
        // 倒序写入：每格 id 降序。
        for (&(id, b), &c) in boxes.iter().zip(&class).rev() {
            let (x0, x1, y0, y1) = ix.cells(b);
            match c {
                0 => {
                    let cur = &mut small_cur[ix.at(x0, y0)];
                    small.ids[*cur as usize] = id;
                    *cur += 1;
                }
                1 => {
                    for y in y0..=y1 {
                        for x in x0..=x1 {
                            let cur = &mut span_cur[ix.at(x, y)];
                            spans.ids[*cur as usize] = id;
                            *cur += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        large.sort_unstable_by(|a, b| b.cmp(a));
        ix.small = small;
        ix.spans = spans;
        ix.large = large;
        Some(ix)
    }

    fn cx(&self, x: f32) -> u32 {
        ((x - self.origin.x) * self.inv)
            .floor()
            .clamp(0.0, (self.cols - 1) as f32) as u32
    }

    fn cy(&self, y: f32) -> u32 {
        ((y - self.origin.y) * self.inv)
            .floor()
            .clamp(0.0, (self.rows - 1) as f32) as u32
    }

    /// 外框覆盖的格（闭区间）：（x0，x1，y0，y1）。格号对坐标单调，命中点的格一定在其中。
    fn cells(&self, b: Rect) -> (u32, u32, u32, u32) {
        (
            self.cx(b.min.x),
            self.cx(b.max.x),
            self.cy(b.min.y),
            self.cy(b.max.y),
        )
    }

    fn at(&self, x: u32, y: u32) -> usize {
        (y * self.cols + x) as usize
    }

    fn query_rect(&self, plan: &Plan, r: Rect) -> Vec<Hit> {
        let mut seqs: Vec<u32> = Vec::new();
        if r.is_finite() && r.min.x <= r.max.x && r.min.y <= r.max.y {
            let (x0, x1, y0, y1) = self.cells(r);
            for y in y0.saturating_sub(2)..=y1 {
                for x in x0.saturating_sub(2)..=x1 {
                    seqs.extend_from_slice(self.small.get(self.at(x, y)));
                }
            }
            for y in y0..=y1 {
                for x in x0..=x1 {
                    seqs.extend_from_slice(self.spans.get(self.at(x, y)));
                }
            }
        }
        seqs.extend_from_slice(&self.large);
        seqs.sort_unstable();
        seqs.dedup();
        let mut out = Vec::new();
        for o in seqs {
            let si = self.segments.partition_point(|g| g.start <= o) - 1;
            let g = &self.segments[si];
            let off = o - g.start;
            match g.source {
                Source::Elements(first) => {
                    let id = first + off;
                    let el = &plan.elements[id as usize];
                    if interact::center_in(interact::element_center(el), r) {
                        out.push(Hit::Element(id));
                    }
                }
                Source::Column(ci) => {
                    let cols = &plan.columns[ci as usize].cols;
                    if interact::center_in(crate::paint::item_center(cols, off as usize), r) {
                        out.push(Hit::Column(ci, off));
                    }
                }
            }
        }
        out.sort_unstable_by_key(interact::hit_order);
        out
    }

    fn pick(&self, plan: &Plan, vi: usize, p: Pos2) -> Option<Hit> {
        let view = &plan.views[vi];
        let (cx, cy) = (self.cx(p.x), self.cy(p.y));
        let mut lists: [&[u32]; 6] = [&[]; 6];
        let mut k = 0;
        for y in cy.saturating_sub(1)..=cy {
            for x in cx.saturating_sub(1)..=cx {
                lists[k] = self.small.get(self.at(x, y));
                k += 1;
            }
        }
        lists[k] = self.spans.get(self.at(cx, cy));
        lists[k + 1] = &self.large;
        let lists = &mut lists[..k + 2];
        // 多路归并：每步取各表表头里最大的序号。
        let mut seg: Option<(usize, &str)> = None;
        loop {
            let mut best: Option<(usize, u32)> = None;
            for (j, l) in lists.iter().enumerate() {
                if let Some(&o) = l.first()
                    && best.is_none_or(|(_, b)| o > b)
                {
                    best = Some((j, o));
                }
            }
            let (j, o) = best?;
            lists[j] = &lists[j][1..];
            let (si, kind) = match seg {
                Some((si, kind))
                    if self.segments[si].start <= o
                        && self.segments.get(si + 1).is_none_or(|n| o < n.start) =>
                {
                    (si, kind)
                }
                _ => {
                    let si = self.segments.partition_point(|g| g.start <= o) - 1;
                    let kind = interact::mark_kind(plan, vi, self.segments[si].mark);
                    seg = Some((si, kind));
                    (si, kind)
                }
            };
            let g = &self.segments[si];
            let off = o - g.start;
            match g.source {
                Source::Elements(first) => {
                    let id = first + off;
                    if interact::hit(
                        &plan.elements[id as usize],
                        kind,
                        view,
                        p,
                        interact::line_tol(plan, id),
                    ) {
                        return Some(Hit::Element(id));
                    }
                }
                Source::Column(ci) => {
                    if plan.columns[ci as usize].hit(off as usize, p) {
                        return Some(Hit::Column(ci, off));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Chart, ChartState, Opt, Table, Value};
    use egui::{Pos2, vec2};
    use std::sync::Arc;
    use std::time::Instant;
    use termchart::Column;

    fn context() -> egui::Context {
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960.0, 540.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |_| {});
        out.textures_delta.clear();
        ctx
    }

    fn plan(spec: &str, table: Table) -> Arc<Plan> {
        let ctx = context();
        let mut c = Chart::new(Opt::from_json(&serde_json::from_str(spec).unwrap()));
        c.set_animate_enter(false);
        c.set_data(table);
        c.layout(
            vec2(960.0, 540.0),
            &ChartState::default(),
            &ctx,
            Instant::now(),
        )
        .expect("plan")
    }

    struct Rng(u64);

    impl Rng {
        fn f(&mut self) -> f32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }
    }

    /// 随机点（整个画布）与图元附近的点：索引与线性扫描给出同一个图元。
    fn assert_same(plan: &Plan, ix: &SpatialIndex, samples: usize) -> usize {
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        let mut hits = 0;
        for i in 0..samples {
            let p = if i % 2 == 0 || plan.elements.is_empty() {
                pos2(rng.f() * plan.size.x, rng.f() * plan.size.y)
            } else {
                let el = &plan.elements[(rng.f() * plan.elements.len() as f32) as usize];
                let q = el.points.get((rng.f() * el.points.len() as f32) as usize);
                let q = q.map_or(Pos2::ZERO, |q| pos2(q.0 as f32, q.1 as f32));
                q + vec2(rng.f() * 16.0 - 8.0, rng.f() * 16.0 - 8.0)
            };
            let a = interact::pick_linear(plan, p);
            let b = ix.pick(plan, p);
            assert_eq!(a, b, "{p:?}");
            hits += usize::from(a.is_some());
        }
        hits
    }

    fn scatter(n: usize) -> Table {
        let mut t = Table::new();
        t.set_column(
            "x",
            Column::Num((0..n).map(|i| ((i * 7919) % 10_007) as f64).collect()),
        );
        t.set_column(
            "y",
            Column::Num(
                (0..n)
                    .map(|i| ((i as f64) * 0.013).sin() * 100.0 + ((i * 31) % 41) as f64)
                    .collect(),
            ),
        );
        t.set_column(
            "s",
            Column::Num((0..n).map(|i| ((i * 13) % 7) as f64).collect()),
        );
        t
    }

    #[test]
    fn index_pick_matches_linear_scan_on_20k_scatter() {
        let plan = plan(
            r#"{"type":"point","encode":{"x":"x","y":"y","size":"s"},"animate":false}"#,
            scatter(20_000),
        );
        let ix = plan.index.as_deref().expect("大计划在布局时建索引");
        let hits = assert_same(&plan, ix, 4000);
        assert!(hits > 500, "{hits}");
    }

    #[test]
    fn index_pick_matches_linear_scan_on_multi_series_line_with_points() {
        let rows = (0..600).map(|i| {
            vec![
                ("t", Value::Num((i / 6) as f64)),
                ("s", Value::from(["a", "b", "c", "d", "e", "f"][i % 6])),
                (
                    "v",
                    Value::Num(((i * 37) % 101) as f64 + (i % 6) as f64 * 20.0),
                ),
            ]
        });
        let plan = plan(
            r#"{"type":"view","encode":{"x":"t","y":"v","color":"s"},"animate":false,
                "children":[{"type":"line"},{"type":"point"}]}"#,
            Table::from_rows(rows),
        );
        // 小计划不自动建索引：显式建。
        assert!(plan.index.is_none());
        let ix = SpatialIndex::build(&plan);
        let hits = assert_same(&plan, &ix, 4000);
        assert!(hits > 500, "{hits}");
    }

    #[test]
    fn index_pick_matches_linear_scan_on_stacked_intervals() {
        let rows = (0..3000).map(|i| {
            vec![
                ("g", Value::from(format!("c{:04}", i / 3).as_str())),
                ("v", Value::Num(((i * 37) % 101) as f64 + 1.0)),
                ("s", Value::from(["a", "b", "c"][i % 3])),
            ]
        });
        let plan = plan(
            r#"{"type":"interval","encode":{"x":"g","y":"v","color":"s"},
                "transform":[{"type":"stackY"}],"axis":false,"animate":false}"#,
            Table::from_rows(rows),
        );
        let ix = plan.index.as_deref().expect("索引");
        let hits = assert_same(&plan, ix, 4000);
        assert!(hits > 500, "{hits}");
    }

    #[test]
    fn index_pick_matches_linear_scan_on_pie() {
        let rows = (0..40).map(|i| {
            vec![
                ("k", Value::from(format!("k{i}").as_str())),
                ("v", Value::Num((i % 7 + 1) as f64)),
            ]
        });
        let plan = plan(
            r#"{"type":"interval","encode":{"y":"v","color":"k"},"transform":[{"type":"stackY"}],
                "coordinate":{"type":"theta"},"legend":false,"animate":false}"#,
            Table::from_rows(rows),
        );
        let ix = SpatialIndex::build(&plan);
        let hits = assert_same(&plan, &ix, 400);
        assert!(hits > 40, "{hits}");
    }

    /// 随机矩形：索引的区域查询与逐个扫描给出同样的图元 / 列式项。
    fn assert_same_region(plan: &Plan, ix: &SpatialIndex, samples: usize) -> usize {
        let mut rng = Rng(0x2545_f491_4f6c_dd1d);
        let mut total = 0;
        for _ in 0..samples {
            let (a, b) = (
                pos2(rng.f() * plan.size.x, rng.f() * plan.size.y),
                pos2(rng.f() * plan.size.x, rng.f() * plan.size.y),
            );
            let r = Rect::from_two_pos(a, b);
            for vi in 0..plan.views.len() {
                let want = interact::brushed_linear(plan, vi, r);
                let got = ix.query_rect(plan, vi, r);
                assert_eq!(want, got, "{r:?}");
                total += got.len();
            }
        }
        total
    }

    #[test]
    fn region_query_matches_linear_scan() {
        // 列式散点（2 万点）、逐个图元的散点 + 折线、堆叠柱、饼。
        let columnar = plan(
            r#"{"type":"point","encode":{"x":"x","y":"y","size":"s"},"animate":false}"#,
            scatter(20_000),
        );
        assert!(!columnar.columns.is_empty());
        let n = assert_same_region(&columnar, columnar.index.as_deref().expect("索引"), 200);
        assert!(n > 10_000, "{n}");
        let rows = (0..3000).map(|i| {
            vec![
                ("g", Value::from(format!("c{:04}", i / 3).as_str())),
                ("v", Value::Num(((i * 37) % 101) as f64 + 1.0)),
                ("s", Value::from(["a", "b", "c"][i % 3])),
            ]
        });
        let stacked = plan(
            r#"{"type":"interval","encode":{"x":"g","y":"v","color":"s"},
                "transform":[{"type":"stackY"}],"axis":false,"animate":false}"#,
            Table::from_rows(rows),
        );
        let n = assert_same_region(&stacked, &SpatialIndex::build(&stacked), 200);
        assert!(n > 1000, "{n}");
        let rows = (0..600).map(|i| {
            vec![
                ("t", Value::Num((i / 6) as f64)),
                ("s", Value::from(["a", "b", "c", "d", "e", "f"][i % 6])),
                ("v", Value::Num(((i * 37) % 101) as f64)),
            ]
        });
        let lines = plan(
            r#"{"type":"view","encode":{"x":"t","y":"v","color":"s"},"animate":false,
                "children":[{"type":"line"},{"type":"point"}]}"#,
            Table::from_rows(rows),
        );
        let n = assert_same_region(&lines, &SpatialIndex::build(&lines), 200);
        assert!(n > 100, "{n}");
    }

    #[test]
    fn thick_lines_hit_across_their_drawn_width() {
        let rows = (0..400).map(|i| {
            vec![
                ("t", Value::Num((i / 4) as f64)),
                ("s", Value::from(["a", "b", "c", "d"][i % 4])),
                (
                    "v",
                    Value::Num((i % 4) as f64 * 30.0 + ((i * 7) % 5) as f64),
                ),
            ]
        });
        let plan = plan(
            r#"{"type":"line","encode":{"x":"t","y":"v","color":"s"},"style":{"lineWidth":14},
                "animate":false}"#,
            Table::from_rows(rows),
        );
        // 线宽 14：离折线 6 px 仍在画出来的线上（以前的 4 px 半径会漏掉）。
        let el = &plan.elements[0];
        let (a, b) = (el.points[10], el.points[11]);
        let mid = pos2(((a.0 + b.0) / 2.0) as f32, ((a.1 + b.1) / 2.0) as f32);
        let d = egui::vec2((b.1 - a.1) as f32, (a.0 - b.0) as f32).normalized() * 6.0;
        assert_eq!(interact::pick_linear(&plan, mid + d), Some(Hit::Element(0)));
        let ix = SpatialIndex::build(&plan);
        assert_eq!(ix.pick(&plan, mid + d), Some(Hit::Element(0)));
        let hits = assert_same(&plan, &ix, 3000);
        assert!(hits > 300, "{hits}");
    }

    #[test]
    fn small_plans_keep_the_linear_path() {
        let plan = plan(
            r#"{"type":"point","encode":{"x":"x","y":"y"},"animate":false}"#,
            scatter(500),
        );
        assert!(plan.index.is_none());
    }
}
