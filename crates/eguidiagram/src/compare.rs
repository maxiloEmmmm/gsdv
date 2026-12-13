//! 与 mermaid 参考渲染对照的打分（feature `offscreen`；`examples/compare.rs` 用）。方法与 eguichart 的
//! G2 对照相同的两档：
//!
//! - **容差分（结构级）**：两边都抽成结构——框（节点 / 子图 / 参与者 / 便签 / 激活条 / 片段）、线（边 /
//!   消息 / 生命线，按画出来的曲线采样）、文字块（内容 + 位置）。先按两边内容外接框对齐，再用按内容
//!   配对的文字中心做每轴最小二乘（缩放 + 平移）对齐，然后逐类配对：文字按内容 + 距离，框按 IoU，
//!   线按倒角距离。每个元素的误差在 0..1（框 `1 − IoU`，文字 / 线 `min(1, 距离 / τ)`，τ 随图的尺寸），
//!   缺失或多余的元素算 1。分数 = 平均误差，越小越好。对整体缩放、字体度量的细小差异不敏感，
//!   对布局结构（层、顺序、子图位置、边走向）敏感。
//! - **严格分（像素级）**：两张图各自裁到墨迹外接框、左上对齐到同一画布，逐像素灰度差 / 墨迹量
//!   （eguichart 的严格分）。另给 2px 邻域的像素容差分作参考。

use crate::offscreen::Image;
use egui::Color32;
use vizshape::curve::ROUNDED_RADIUS;
use vizshape::geom::{Curve, Geometry, Prim, Role, ShapeKind};

/// 结构里的框。
#[derive(Debug, Clone, PartialEq)]
pub struct SBox {
    /// 种类：`node` `cluster` `actor` `note` `activation` `fragment`。
    pub kind: String,
    /// 外接矩形 `[x, y, w, h]`。
    pub rect: [f64; 4],
}

/// 结构里的线（采样点）。
#[derive(Debug, Clone, PartialEq)]
pub struct SLine {
    /// 种类：`edge` `message` `lifeline`。
    pub kind: String,
    /// 点。
    pub points: Vec<[f64; 2]>,
}

/// 结构里的文字块。
#[derive(Debug, Clone, PartialEq)]
pub struct SText {
    /// 内容（空白已合并）。
    pub text: String,
    /// 外接矩形 `[x, y, w, h]`。
    pub rect: [f64; 4],
}

/// 一张图的结构。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Structure {
    /// 框。
    pub boxes: Vec<SBox>,
    /// 线。
    pub lines: Vec<SLine>,
    /// 文字。
    pub texts: Vec<SText>,
}

/// 结构分的分项（都是平均误差，0..1，越小越好）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StructScore {
    /// 总分（全部元素的平均误差）。
    pub total: f64,
    /// 文字。
    pub text: f64,
    /// 框。
    pub boxes: f64,
    /// 线。
    pub lines: f64,
}

fn box_kind(kind: ShapeKind, role: Role) -> Option<&'static str> {
    Some(match (kind, role) {
        (ShapeKind::Node(_), Role::Participant { .. }) => "actor",
        // G6 的圆形 combo 用圆形节点的形状画，角色是子图。
        (ShapeKind::Node(_), Role::Cluster(_)) => "cluster",
        (ShapeKind::Node(_), _) => "node",
        (ShapeKind::Actor | ShapeKind::Boundary | ShapeKind::Control | ShapeKind::Entity, _) => {
            "actor"
        }
        (ShapeKind::Cluster, _) => "cluster",
        (ShapeKind::Note, _) => "note",
        (ShapeKind::Activation, _) => "activation",
        (ShapeKind::Fragment, _) => "fragment",
        _ => return None,
    })
}

/// 文字配对用的键：只留字母数字（小写），忽略空白、标点、`[条件]` 括号。
pub fn text_key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

impl Structure {
    /// 从我们的几何抽结构（`pad` 是渲染时的边距，坐标与离屏 PNG 一致）。边按几何的 `curve` 采样。
    pub fn from_geometry(geom: &Geometry, pad: f64) -> Structure {
        let mut s = Structure::default();
        // 生命线标号 -> （它在 `s.lines` 里的下标，第一段的起点）：断开的各段合回一条。
        let mut lifelines: std::collections::HashMap<usize, (usize, egui::Pos2)> =
            std::collections::HashMap::new();
        let sequence = geom
            .prims
            .iter()
            .any(|p| matches!(p.role(), Role::Participant { .. } | Role::Lifeline(_)));
        let badges: Vec<vizshape::geom::Rect> = geom
            .prims
            .iter()
            .filter_map(|p| match p {
                Prim::Shape {
                    rect,
                    kind: ShapeKind::NumberBadge,
                    ..
                } => Some(*rect),
                _ => None,
            })
            .collect();
        // 同一个节点的第二个及以后的形状（G6 的连接桩小圆）是附件，不算节点框（参考 SVG 只抽 key 形状）。
        let mut keyed: std::collections::HashSet<usize> = std::collections::HashSet::new();
        for p in &geom.prims {
            match p {
                Prim::Shape {
                    rect, kind, role, ..
                } => {
                    if let (Role::Node(i), ShapeKind::Node(_)) = (role, kind)
                        && !keyed.insert(*i)
                    {
                        continue;
                    }
                    if let Some(k) = box_kind(*kind, *role) {
                        // mermaid 的小人类参与者是一个 `<g>`，外接框包括下面的名字：并上同一角色的文字。
                        let mut r = *rect;
                        if matches!(
                            kind,
                            ShapeKind::Actor
                                | ShapeKind::Boundary
                                | ShapeKind::Control
                                | ShapeKind::Entity
                        ) {
                            for q in &geom.prims {
                                if let Prim::Text {
                                    rect: t, role: tr, ..
                                } = q
                                    && tr == role
                                {
                                    r = r.union(t);
                                }
                            }
                        }
                        s.boxes.push(SBox {
                            kind: k.into(),
                            rect: [r.x + pad, r.y + pad, r.w, r.h],
                        });
                    }
                }
                Prim::Path { points, role, .. } => {
                    let kind = match role {
                        Role::Edge(_) => "edge",
                        Role::Message(_) => "message",
                        Role::Lifeline(_) => "lifeline",
                        _ => continue,
                    };
                    let mut pts: Vec<egui::Pos2> = points
                        .iter()
                        .map(|q| egui::pos2((q.x + pad) as f32, (q.y + pad) as f32))
                        .collect();
                    // 生命线在消息标签处断成几段（标签不被竖线穿过）：结构上仍是一条线，合回从第一段起点
                    // 到这一段终点的一条，免得每段都算一条多余的线（mermaid 只有一条）。
                    let mut merge_into = None;
                    if let Role::Lifeline(i) = role {
                        if let (Some(&(slot, first)), Some(last)) = (lifelines.get(i), pts.last()) {
                            pts = vec![first, *last];
                            merge_into = Some(slot);
                        } else if let Some(first) = pts.first() {
                            lifelines.insert(*i, (s.lines.len(), *first));
                        }
                    }
                    let curve = if kind == "edge" {
                        crate::paint::edge_curve(geom, *role)
                    } else {
                        Curve::Linear
                    };
                    let sampled = crate::curve::sample(&pts, curve, ROUNDED_RADIUS as f32);
                    let line = SLine {
                        kind: kind.into(),
                        points: resample(
                            &sampled
                                .iter()
                                .map(|q| [f64::from(q.x), f64::from(q.y)])
                                .collect::<Vec<_>>(),
                            4.0,
                        ),
                    };
                    match merge_into {
                        Some(slot) => s.lines[slot] = line,
                        None => s.lines.push(line),
                    }
                }
                Prim::Text { rect, label, .. } => {
                    if badges.contains(rect) {
                        continue;
                    }
                    let lines: Vec<String> = label
                        .lines
                        .iter()
                        .map(|l| l.iter().map(|sp| sp.text.as_str()).collect::<String>())
                        .collect();
                    let norm = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
                    // mermaid 的序列图每行是一个 `<text>`；flowchart 的 HTML 标签是一整块。
                    if sequence && lines.len() > 1 {
                        let h = rect.h / lines.len() as f64;
                        for (i, l) in lines.iter().enumerate() {
                            let text = norm(l);
                            if !text.is_empty() {
                                s.texts.push(SText {
                                    text,
                                    rect: [rect.x + pad, rect.y + pad + h * i as f64, rect.w, h],
                                });
                            }
                        }
                        continue;
                    }
                    let text = norm(&lines.join(" "));
                    if text.is_empty() {
                        continue;
                    }
                    s.texts.push(SText {
                        text,
                        rect: [rect.x + pad, rect.y + pad, rect.w, rect.h],
                    });
                }
                // hull 轮廓是装饰（参考 SVG 的结构抽取也不算它）。
                Prim::Polygon { .. } => {}
            }
        }
        s
    }

    /// 全部元素的外接框 `[x0, y0, x1, y1]`。
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut add = |x: f64, y: f64| {
            b[0] = b[0].min(x);
            b[1] = b[1].min(y);
            b[2] = b[2].max(x);
            b[3] = b[3].max(y);
        };
        for r in self
            .boxes
            .iter()
            .map(|b| b.rect)
            .chain(self.texts.iter().map(|t| t.rect))
        {
            add(r[0], r[1]);
            add(r[0] + r[2], r[1] + r[3]);
        }
        for l in &self.lines {
            for p in &l.points {
                add(p[0], p[1]);
            }
        }
        (b[0] <= b[2]).then_some(b)
    }

    fn mapped(&self, t: &Affine) -> Structure {
        Structure {
            boxes: self
                .boxes
                .iter()
                .map(|b| SBox {
                    kind: b.kind.clone(),
                    rect: t.rect(b.rect),
                })
                .collect(),
            lines: self
                .lines
                .iter()
                .map(|l| SLine {
                    kind: l.kind.clone(),
                    points: l.points.iter().map(|p| t.pt(*p)).collect(),
                })
                .collect(),
            texts: self
                .texts
                .iter()
                .map(|x| SText {
                    text: x.text.clone(),
                    rect: t.rect(x.rect),
                })
                .collect(),
        }
    }
}

/// 折线按 `step` 重采样（结构分的线距离用）。
pub fn resample(pts: &[[f64; 2]], step: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let n = (len / step).ceil().clamp(1.0, 500.0) as usize;
        for k in 0..n {
            let t = k as f64 / n as f64;
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
    }
    if let Some(l) = pts.last() {
        out.push(*l);
    }
    out
}

/// 两条线段是否真正相交（端点相接、共线重叠不算）。
///
/// 示例：`((0,0),(2,2))` 与 `((0,2),(2,0))` -> `true`；`((0,0),(1,0))` 与 `((1,0),(2,0))` -> `false`。
fn segments_cross(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> bool {
    let orient = |p: [f64; 2], q: [f64; 2], r: [f64; 2]| {
        (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
    };
    let (o1, o2) = (orient(a, b, c), orient(a, b, d));
    let (o3, o4) = (orient(c, d, a), orient(c, d, b));
    o1 * o2 < 0.0 && o3 * o4 < 0.0
}

/// 被边穿过的子图标题数：标题文字实际占的框（按 `metrics` 量宽、按对齐放在文字区域里，四周
/// 放宽 2 单位）里有边的采样点（按画出来的曲线采样）就算一个。
///
/// 示例：TB 图里一条边竖直穿过子图标题 "BAPA" 的正中 -> 1；边从标题旁边进框 -> 0。
pub fn title_hits(geom: &Geometry, metrics: &dyn vizshape::metrics::Metrics) -> usize {
    let curves: Vec<Vec<egui::Pos2>> = geom
        .prims
        .iter()
        .filter_map(|p| match p {
            Prim::Path {
                points,
                role: role @ Role::Edge(_),
                ..
            } => {
                let pts: Vec<egui::Pos2> = points
                    .iter()
                    .map(|q| egui::pos2(q.x as f32, q.y as f32))
                    .collect();
                let sampled = crate::curve::sample(
                    &pts,
                    crate::paint::edge_curve(geom, *role),
                    ROUNDED_RADIUS as f32,
                );
                let flat: Vec<[f64; 2]> = sampled
                    .iter()
                    .map(|q| [f64::from(q.x), f64::from(q.y)])
                    .collect();
                Some(
                    resample(&flat, 1.0)
                        .iter()
                        .map(|q| egui::pos2(q[0] as f32, q[1] as f32))
                        .collect(),
                )
            }
            _ => None,
        })
        .collect();
    geom.prims
        .iter()
        .filter(|p| {
            let Prim::Text {
                rect,
                label,
                align,
                font,
                role: Role::Cluster(_),
                ..
            } = p
            else {
                return false;
            };
            let w = metrics.label_size(label, *font).w.min(rect.w);
            let x = match align {
                vizshape::geom::Align::Left => rect.x,
                vizshape::geom::Align::Right => rect.x + rect.w - w,
                _ => rect.x + (rect.w - w) / 2.0,
            };
            let (x0, x1, y0, y1) = (x - 2.0, x + w + 2.0, rect.y - 2.0, rect.y + rect.h + 2.0);
            curves.iter().flatten().any(|q| {
                let (qx, qy) = (f64::from(q.x), f64::from(q.y));
                qx >= x0 && qx <= x1 && qy >= y0 && qy <= y1
            })
        })
        .count()
}

/// 边与边的交叉数：有交点的边对数（flowchart 可读性的主要指标；只看 `edge` 线）。
///
/// 为什么跳过端点附近：同一节点进出的边在节点边框上会合（mermaid 收拢到一点，我们分散），
/// 那不是交叉；所以每条边去掉离首尾 `END_SKIP` 以内的部分再求交。点按约 12 单位抽稀，
/// 平滑曲线的形状不变，大图也在毫秒级。
///
/// 示例：一个 X 形（A→D、B→C 交叉）-> 1；一条链 A→B→C -> 0。
pub fn crossings(s: &Structure) -> usize {
    const END_SKIP: f64 = 10.0;
    let lines: Vec<(Vec<[f64; 2]>, [f64; 4])> = s
        .lines
        .iter()
        .filter(|l| l.kind == "edge" && l.points.len() >= 2)
        .filter_map(|l| {
            let pts = &l.points;
            let (first, last) = (pts[0], pts[pts.len() - 1]);
            let far = |p: &[f64; 2]| {
                let d = |q: [f64; 2]| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt();
                d(first) > END_SKIP && d(last) > END_SKIP
            };
            let mut kept: Vec<[f64; 2]> = Vec::new();
            for p in pts.iter().filter(|p| far(p)) {
                let thin = kept
                    .last()
                    .is_some_and(|q| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt() < 12.0);
                if !thin {
                    kept.push(*p);
                }
            }
            if let (Some(l), Some(p)) = (kept.last().copied(), pts.iter().rev().find(|p| far(p)))
                && l != *p
            {
                kept.push(*p);
            }
            if kept.len() < 2 {
                return None;
            }
            let mut bb = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
            for p in &kept {
                bb = [
                    bb[0].min(p[0]),
                    bb[1].min(p[1]),
                    bb[2].max(p[0]),
                    bb[3].max(p[1]),
                ];
            }
            Some((kept, bb))
        })
        .collect();
    let mut n = 0;
    for i in 0..lines.len() {
        for j in i + 1..lines.len() {
            let (a, ba) = &lines[i];
            let (b, bb) = &lines[j];
            if ba[2] < bb[0] || bb[2] < ba[0] || ba[3] < bb[1] || bb[3] < ba[1] {
                continue;
            }
            let hit = a
                .windows(2)
                .any(|s| b.windows(2).any(|t| segments_cross(s[0], s[1], t[0], t[1])));
            n += usize::from(hit);
        }
    }
    n
}

/// 每轴缩放 + 平移。
#[derive(Debug, Clone, Copy)]
struct Affine {
    sx: f64,
    tx: f64,
    sy: f64,
    ty: f64,
}

impl Affine {
    fn pt(&self, p: [f64; 2]) -> [f64; 2] {
        [p[0] * self.sx + self.tx, p[1] * self.sy + self.ty]
    }

    fn rect(&self, r: [f64; 4]) -> [f64; 4] {
        [
            r[0] * self.sx + self.tx,
            r[1] * self.sy + self.ty,
            r[2] * self.sx,
            r[3] * self.sy,
        ]
    }
}

fn center(r: [f64; 4]) -> [f64; 2] {
    [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]
}

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn iou(a: [f64; 4], b: [f64; 4]) -> f64 {
    let x0 = a[0].max(b[0]);
    let y0 = a[1].max(b[1]);
    let x1 = (a[0] + a[2]).min(b[0] + b[2]);
    let y1 = (a[1] + a[3]).min(b[1] + b[3]);
    let inter = (x1 - x0).max(0.0) * (y1 - y0).max(0.0);
    let union = a[2] * a[3] + b[2] * b[3] - inter;
    if union > 0.0 { inter / union } else { 0.0 }
}

/// 对称平均最近点距离（倒角距离）。
fn chamfer(a: &[[f64; 2]], b: &[[f64; 2]]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return f64::MAX;
    }
    let one = |a: &[[f64; 2]], b: &[[f64; 2]]| {
        a.iter()
            .map(|p| b.iter().map(|q| dist(*p, *q)).fold(f64::MAX, f64::min))
            .sum::<f64>()
            / a.len() as f64
    };
    (one(a, b) + one(b, a)) / 2.0
}

/// 贪心配对：代价从小到大取，各边每个元素最多用一次。返回（配对代价列表，未配对数）。
fn greedy(costs: Vec<(f64, usize, usize)>, na: usize, nb: usize, max: f64) -> (Vec<f64>, usize) {
    let mut costs: Vec<_> = costs.into_iter().filter(|c| c.0 < max).collect();
    costs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut ua, mut ub) = (vec![false; na], vec![false; nb]);
    let mut out = Vec::new();
    for (c, i, j) in costs {
        if !ua[i] && !ub[j] {
            ua[i] = true;
            ub[j] = true;
            out.push(c);
        }
    }
    let unmatched = na.max(nb) - out.len();
    (out, unmatched)
}

fn text_pairs(ours: &Structure, refs: &Structure) -> Vec<(f64, usize, usize)> {
    let mut costs = Vec::new();
    for (i, a) in ours.texts.iter().enumerate() {
        let ka = text_key(&a.text);
        for (j, b) in refs.texts.iter().enumerate() {
            if !ka.is_empty() && ka == text_key(&b.text) {
                costs.push((dist(center(a.rect), center(b.rect)), i, j));
            }
        }
    }
    costs
}

/// 每轴最小二乘（`xs` → `ys`），缩放限制在 0.5..2；点太少或没有展开时返回 `None`。
fn fit(pairs: &[(f64, f64)]) -> Option<(f64, f64)> {
    if pairs.len() < 3 {
        return None;
    }
    let n = pairs.len() as f64;
    let mx = pairs.iter().map(|p| p.0).sum::<f64>() / n;
    let my = pairs.iter().map(|p| p.1).sum::<f64>() / n;
    let sxx: f64 = pairs.iter().map(|p| (p.0 - mx).powi(2)).sum();
    let sxy: f64 = pairs.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    if sxx < 25.0 {
        return None;
    }
    let s = (sxy / sxx).clamp(0.5, 2.0);
    Some((s, my - s * mx))
}

/// 结构分：`ours` 对齐到 `refs` 后逐类配对。
pub fn structure_score(ours: &Structure, refs: &Structure) -> StructScore {
    if ours.bounds().is_none() && refs.bounds().is_none() {
        // 两边都是空图（`graph` 后面什么都没有）。
        return StructScore::default();
    }
    let (Some(bo), Some(br)) = (ours.bounds(), refs.bounds()) else {
        return StructScore {
            total: 1.0,
            text: 1.0,
            boxes: 1.0,
            lines: 1.0,
        };
    };
    // 1. 外接框对齐。
    let axis = |o0: f64, o1: f64, r0: f64, r1: f64| {
        let s = if o1 - o0 > 1.0 {
            ((r1 - r0) / (o1 - o0)).clamp(0.5, 2.0)
        } else {
            1.0
        };
        (s, (r0 + r1) / 2.0 - s * (o0 + o1) / 2.0)
    };
    let (sx, tx) = axis(bo[0], bo[2], br[0], br[2]);
    let (sy, ty) = axis(bo[1], bo[3], br[1], br[3]);
    let mut t = Affine { sx, tx, sy, ty };
    // 2. 按内容配对的文字中心做每轴最小二乘。
    let first = ours.mapped(&t);
    let (w, h) = (br[2] - br[0], br[3] - br[1]);
    let tau = (0.1 * (w * h).max(1.0).sqrt()).clamp(20.0, 120.0);
    let mut used_a = vec![false; ours.texts.len()];
    let mut used_b = vec![false; refs.texts.len()];
    let mut px = Vec::new();
    let mut py = Vec::new();
    let mut costs = text_pairs(&first, refs);
    costs.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, i, j) in costs {
        if !used_a[i] && !used_b[j] {
            used_a[i] = true;
            used_b[j] = true;
            let (a, b) = (center(ours.texts[i].rect), center(refs.texts[j].rect));
            px.push((a[0], b[0]));
            py.push((a[1], b[1]));
        }
    }
    if let Some((s, o)) = fit(&px) {
        t.sx = s;
        t.tx = o;
    }
    if let Some((s, o)) = fit(&py) {
        t.sy = s;
        t.ty = o;
    }
    let ours = ours.mapped(&t);
    // 3. 逐类配对。
    let (tp, tu) = greedy(
        text_pairs(&ours, refs),
        ours.texts.len(),
        refs.texts.len(),
        f64::MAX,
    );
    let text_err: f64 = tp.iter().map(|d| (d / tau).min(1.0)).sum::<f64>() + tu as f64;
    let text_n = ours.texts.len().max(refs.texts.len());
    let kinds = |v: &[SBox]| {
        let mut k: Vec<String> = v.iter().map(|b| b.kind.clone()).collect();
        k.sort();
        k.dedup();
        k
    };
    let mut box_kinds = kinds(&ours.boxes);
    box_kinds.extend(kinds(&refs.boxes));
    box_kinds.sort();
    box_kinds.dedup();
    let (mut box_err, mut box_n) = (0.0, 0usize);
    for k in &box_kinds {
        let a: Vec<&SBox> = ours.boxes.iter().filter(|b| &b.kind == k).collect();
        let b: Vec<&SBox> = refs.boxes.iter().filter(|b| &b.kind == k).collect();
        let mut costs = Vec::new();
        for (i, x) in a.iter().enumerate() {
            for (j, y) in b.iter().enumerate() {
                costs.push((1.0 - iou(x.rect, y.rect), i, j));
            }
        }
        let (pairs, un) = greedy(costs, a.len(), b.len(), 1.0);
        box_err += pairs.iter().sum::<f64>() + un as f64;
        box_n += a.len().max(b.len());
    }
    let (mut line_err, mut line_n) = (0.0, 0usize);
    for k in ["edge", "message", "lifeline"] {
        let a: Vec<&SLine> = ours.lines.iter().filter(|l| l.kind == k).collect();
        let b: Vec<&SLine> = refs.lines.iter().filter(|l| l.kind == k).collect();
        let mut costs = Vec::new();
        for (i, x) in a.iter().enumerate() {
            for (j, y) in b.iter().enumerate() {
                costs.push((chamfer(&x.points, &y.points) / tau, i, j));
            }
        }
        let (pairs, un) = greedy(costs, a.len(), b.len(), f64::MAX);
        line_err += pairs.iter().map(|c| c.min(1.0)).sum::<f64>() + un as f64;
        line_n += a.len().max(b.len());
    }
    let avg = |e: f64, n: usize| if n > 0 { e / n as f64 } else { 0.0 };
    let n = text_n + box_n + line_n;
    StructScore {
        total: avg(text_err + box_err + line_err, n),
        text: avg(text_err, text_n),
        boxes: avg(box_err, box_n),
        lines: avg(line_err, line_n),
    }
}

fn ink_of(p: [u8; 4]) -> f32 {
    let a = f32::from(p[3]) / 255.0;
    let lum = (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])) / 255.0;
    1.0 - (lum * a + (1.0 - a))
}

/// 墨迹外接框 `(x, y, w, h)`（墨迹 > 0.05 的像素）；全白时返回 `None`。
pub fn ink_bounds(img: &Image) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for y in 0..img.height {
        for x in 0..img.width {
            if ink_of(img.get(x, y)) > 0.05 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (x0 <= x1).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// 两张图各自裁到墨迹外接框（外扩 `margin`），左上对齐到同一尺寸的画布。
pub fn align_pair(a: &Image, b: &Image, margin: u32) -> (Image, Image) {
    let ba = ink_bounds(a).unwrap_or((0, 0, a.width, a.height));
    let bb = ink_bounds(b).unwrap_or((0, 0, b.width, b.height));
    let w = ba.2.max(bb.2) + 2 * margin;
    let h = ba.3.max(bb.3) + 2 * margin;
    let m = i64::from(margin);
    (
        a.crop(i64::from(ba.0) - m, i64::from(ba.1) - m, w, h),
        b.crop(i64::from(bb.0) - m, i64::from(bb.1) - m, w, h),
    )
}

fn dilate(ink: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut tmp = vec![0.0f32; ink.len()];
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (x.saturating_sub(r), (x + r).min(w - 1));
            tmp[y * w + x] = ink[y * w + a..=y * w + b]
                .iter()
                .copied()
                .fold(0.0, f32::max);
        }
    }
    let mut out = vec![0.0f32; ink.len()];
    for y in 0..h {
        let (a, b) = (y.saturating_sub(r), (y + r).min(h - 1));
        for x in 0..w {
            out[y * w + x] = (a..=b).map(|yy| tmp[yy * w + x]).fold(0.0, f32::max);
        }
    }
    out
}

/// 像素分（严格分，2px 容差分）：两张同尺寸图，口径与 eguichart 的 `offscreen::scores` 相同，越小越好。
pub fn pixel_scores(a: &Image, b: &Image) -> (f64, f64) {
    if a.width != b.width || a.height != b.height || a.width == 0 || a.height == 0 {
        return (1.0, 1.0);
    }
    let (w, h) = (a.width as usize, a.height as usize);
    let ia: Vec<f32> = a
        .rgba
        .chunks_exact(4)
        .map(|p| ink_of([p[0], p[1], p[2], p[3]]))
        .collect();
    let ib: Vec<f32> = b
        .rgba
        .chunks_exact(4)
        .map(|p| ink_of([p[0], p[1], p[2], p[3]]))
        .collect();
    let (mut diff, mut total) = (0.0f64, 0.0f64);
    for i in 0..ia.len() {
        diff += f64::from((ia[i] - ib[i]).abs());
        total += f64::from(ia[i].max(ib[i]));
    }
    let strict = if total > 0.0 { diff / total } else { 0.0 };
    let (da, db) = (dilate(&ia, w, h, 2), dilate(&ib, w, h, 2));
    let mut tdiff = 0.0f64;
    for i in 0..ia.len() {
        tdiff += f64::from((ia[i] - db[i]).max(0.0) + (ib[i] - da[i]).max(0.0));
    }
    let tolerant = if total > 0.0 {
        tdiff / total / 2.0
    } else {
        0.0
    };
    (strict, tolerant)
}

/// 拼图：参考 | 我们 | 叠加（参考品红、我们绿，重合处变深）。两张图应已 [`align_pair`] 对齐。
pub fn side_by_side(reference: &Image, ours: &Image) -> Image {
    let gap = 12;
    let (w, h) = (
        reference.width.max(ours.width),
        reference.height.max(ours.height),
    );
    let mut out = Image::filled(w * 3 + gap * 2, h, Color32::WHITE);
    let mut put = |ox: u32, x: u32, y: u32, p: [u8; 4]| {
        let i = ((y * out.width + ox + x) * 4) as usize;
        out.rgba[i..i + 4].copy_from_slice(&p);
    };
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (reference.get(x, y), ours.get(x, y));
            put(0, x, y, a);
            put(w + gap, x, y, b);
        }
    }
    // 叠加栏：参考 = 品红（绿通道减），我们 = 绿（红蓝通道减）。
    for y in 0..h {
        for x in 0..w {
            let (ia, ib) = (ink_of(reference.get(x, y)), ink_of(ours.get(x, y)));
            let r = (255.0 * (1.0 - ib)).round() as u8;
            let g = (255.0 * (1.0 - ia)).round() as u8;
            let b = (255.0 * (1.0 - ib)).round() as u8;
            let i = ((y * out.width + 2 * (w + gap) + x) * 4) as usize;
            out.rgba[i..i + 4].copy_from_slice(&[r, g, b, 255]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(texts: &[(&str, f64, f64)], boxes: &[(f64, f64)]) -> Structure {
        Structure {
            texts: texts
                .iter()
                .map(|(t, x, y)| SText {
                    text: (*t).into(),
                    rect: [*x, *y, 20.0, 10.0],
                })
                .collect(),
            boxes: boxes
                .iter()
                .map(|(x, y)| SBox {
                    kind: "node".into(),
                    rect: [*x - 10.0, *y - 5.0, 40.0, 20.0],
                })
                .collect(),
            lines: Vec::new(),
        }
    }

    #[test]
    fn identical_structures_score_zero_even_when_scaled() {
        let a = s(
            &[("A", 0.0, 0.0), ("B", 100.0, 0.0), ("C", 50.0, 80.0)],
            &[(0.0, 0.0), (100.0, 0.0), (50.0, 80.0)],
        );
        assert!(structure_score(&a, &a).total < 1e-9);
        // 整体放大 1.2 倍并平移：对齐后仍然接近 0。
        let b = a.mapped(&Affine {
            sx: 1.2,
            tx: 30.0,
            sy: 1.2,
            ty: 10.0,
        });
        assert!(
            structure_score(&b, &a).total < 0.1,
            "{:?}",
            structure_score(&b, &a)
        );
    }

    #[test]
    fn swapped_layout_and_missing_text_score_worse() {
        let a = s(
            &[("A", 0.0, 0.0), ("B", 100.0, 0.0), ("C", 50.0, 80.0)],
            &[(0.0, 0.0), (100.0, 0.0), (50.0, 80.0)],
        );
        let swapped = s(
            &[("B", 0.0, 0.0), ("A", 100.0, 0.0), ("C", 50.0, 80.0)],
            &[(0.0, 0.0), (100.0, 0.0), (50.0, 80.0)],
        );
        let missing = s(
            &[("A", 0.0, 0.0), ("B", 100.0, 0.0)],
            &[(0.0, 0.0), (100.0, 0.0)],
        );
        let sw = structure_score(&swapped, &a);
        let mi = structure_score(&missing, &a);
        assert!(sw.text > 0.3, "{sw:?}");
        assert!(mi.total > 0.2, "{mi:?}");
    }

    #[test]
    fn text_keys_ignore_brackets_and_case() {
        assert_eq!(text_key("[Is it OK?]"), "isitok");
        assert_eq!(text_key("line1<br>"), "line1br");
    }

    #[test]
    fn pixel_scores_are_zero_for_equal_images_and_tolerate_small_shifts() {
        let mut a = Image::filled(40, 40, Color32::WHITE);
        for x in 5..35 {
            let i = ((20 * 40 + x) * 4) as usize;
            a.rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
        }
        assert_eq!(pixel_scores(&a, &a), (0.0, 0.0));
        let b = a.crop(0, 1, 40, 40);
        let (strict, tol) = pixel_scores(&a, &b);
        assert!(strict > 0.9 && tol < 0.01, "{strict} {tol}");
    }
}
