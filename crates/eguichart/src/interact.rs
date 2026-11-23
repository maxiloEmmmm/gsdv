//! 交互：egui 输入 → termchart 的 [`Action`]（G2 `src/interaction` 的像素版）。
//!
//! 与终端后端共用 `ChartState` / `Action` / `apply`；这里只做像素命中。默认开启（与 G2 一致）：
//! tooltip、legendFilter。spec 的 `interaction` 可开启 elementHighlight(ByColor/ByX)、
//! elementSelect(ByColor/ByX)、legendHighlight、brushXFilter / brushYFilter / brushFilter /
//! brushHighlight、sliderWheel（滚轮缩放）、以及 slider / scrollbar 的拖动。

use crate::plan::{CompKind, Hit, Plan, ViewPlan};
use egui::{Pos2, Rect, Vec2, pos2};
use std::collections::HashSet;
use std::sync::Arc;
use termchart::interaction::{Input, Key};
use termchart::model::Element;
use termchart::opts::Opt;
use termchart::state::{Action, ChartState};

fn enabled(interaction: &Opt, name: &str, default: bool) -> bool {
    match interaction.get(name) {
        Opt::Bool(b) => *b,
        Opt::Null => default,
        _ => true,
    }
}

fn view_interaction(plan: &Plan, vi: usize) -> Opt {
    plan.marks
        .get(vi)
        .and_then(|m| m.first())
        .map(|(_, o, _)| o.get("interaction").clone())
        .unwrap_or_default()
}

/// 指针所在视图（最上层的视图优先）。
pub fn view_at(plan: &Plan, p: Pos2) -> Option<usize> {
    (0..plan.views.len())
        .rev()
        .find(|&i| plan.views[i].rect.contains(p))
}

fn dist_seg(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(1e-9)).clamp(0.0, 1.0);
    (a + ab * t - p).length()
}

pub(crate) fn in_poly(p: Pos2, poly: &[Pos2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y + 1e-12) + a.x
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn px(p: (f64, f64)) -> Pos2 {
    pos2(p.0 as f32, p.1 as f32)
}

/// 图元的命中多边形（像素）。
pub fn outline(el: &Element, view: &ViewPlan) -> Vec<Pos2> {
    if view.kind.polar && el.norm.len() >= 3 {
        view.coord
            .map_polygon(&el.norm)
            .into_iter()
            .map(px)
            .collect()
    } else {
        el.points.iter().map(|&p| px(p)).collect()
    }
}

/// 像素处命中的图元（最上层优先）。计划带空间索引（大图）时查索引，否则逐个扫描。
pub fn pick(plan: &Plan, p: Pos2) -> Option<std::borrow::Cow<'_, Element>> {
    plan.hit_element(pick_hit(plan, p)?)
}

/// 像素处命中的图元或列式项（最上层优先）。
pub fn pick_hit(plan: &Plan, p: Pos2) -> Option<Hit> {
    let mut last = plan.last_pick.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((q, h)) = *last
        && q == p
    {
        return h;
    }
    let h = match plan.index.as_deref() {
        Some(ix) => ix.pick(plan, p),
        None => pick_linear(plan, p),
    };
    *last = Some((p, h));
    h
}

/// 逐个扫描视图里的全部图元与列式项（mark 倒序、项倒序）：[`pick_hit`] 的参照实现。
pub fn pick_linear(plan: &Plan, p: Pos2) -> Option<Hit> {
    pick_view_linear(plan, view_at(plan, p)?, p)
}

pub(crate) fn pick_view_linear(plan: &Plan, vi: usize, p: Pos2) -> Option<Hit> {
    let view = &plan.views[vi];
    for (mi, range) in view.marks.iter().enumerate().rev() {
        if let Some(ci) = plan.column_of(vi, mi) {
            let cm = &plan.columns[ci];
            if let Some(i) = (0..cm.cols.len()).rev().find(|&i| cm.hit(i, p)) {
                return Some(Hit::Column(ci as u32, i as u32));
            }
            continue;
        }
        let kind = mark_kind(plan, vi, mi);
        for id in range.clone().rev() {
            let el = &plan.elements[id as usize];
            if hit(el, kind, view, p, line_tol(plan, id)) {
                return Some(Hit::Element(id));
            }
        }
    }
    None
}

/// 视图第 `mi` 个 mark 的类型名（没有时为空）。
pub(crate) fn mark_kind(plan: &Plan, vi: usize, mi: usize) -> &str {
    plan.marks
        .get(vi)
        .and_then(|m| m.get(mi))
        .map_or("", |m| &*m.2)
}

/// 按圆心距离命中的 mark（只看第一个点）。
pub(crate) fn is_point_kind(kind: &str) -> bool {
    matches!(kind, "point" | "beeswarm" | "text")
}

/// 按折线距离命中的 mark。
pub(crate) fn is_line_kind(kind: &str) -> bool {
    matches!(
        kind,
        "line" | "link" | "lineX" | "lineY" | "connector" | "vector" | "trail"
    )
}

/// 线类的命中半径：至少 4 px，粗线按线宽的一半 + 1 px（精确到画出来的线）。
pub(crate) fn line_tol(plan: &Plan, id: u32) -> f32 {
    plan.styles
        .get(id as usize)
        .map_or(4.0, |s| (s.line_width / 2.0 + 1.0).max(4.0))
}

/// 图元是否在 `p` 处命中（点类：圆心距离 ≤ `size + 3`；线类：折线距离 ≤ `tol`（[`line_tol`]：
/// 至少 4，粗线按线宽）；三点以上：点在多边形内（面积、多边形、扇形的外轮廓）；两点：线段距离 ≤ 4；一点：距离 ≤ 4）。
pub(crate) fn hit(el: &Element, kind: &str, view: &ViewPlan, p: Pos2, tol: f32) -> bool {
    if is_point_kind(kind) && !(view.kind.polar && el.norm.len() >= 3) {
        // 与 `outline(..).first()` 相同，但不分配。
        return el
            .points
            .first()
            .is_some_and(|&c| (px(c) - p).length() <= el.size as f32 + 3.0);
    }
    let pts = outline(el, view);
    match kind {
        k if is_point_kind(k) => pts
            .first()
            .is_some_and(|c| (*c - p).length() <= el.size as f32 + 3.0),
        k if is_line_kind(k) => pts
            .windows(2)
            .any(|w| w[0].x.is_finite() && w[1].x.is_finite() && dist_seg(p, w[0], w[1]) <= tol),
        _ if pts.len() >= 3 => in_poly(p, &pts),
        _ if pts.len() == 2 => dist_seg(p, pts[0], pts[1]) <= 4.0,
        _ => pts.first().is_some_and(|c| (*c - p).length() <= 4.0),
    }
}

/// 命中项的 key（图元的 key；列式项是 `{mark key}/#{行号}`）。
pub fn hit_key(plan: &Plan, h: Hit) -> Arc<str> {
    match h {
        Hit::Element(id) => plan.elements[id as usize].key.clone(),
        Hit::Column(ci, i) => plan.columns[ci as usize].key(i as usize),
    }
}

fn group_keys(plan: &Plan, el: &Element, by: &str) -> HashSet<Arc<str>> {
    if by == "key" {
        // 列式项不在 `plan.elements` 里；按 key 分组就是它自己。
        return HashSet::from([el.key.clone()]);
    }
    plan.elements
        .iter()
        .filter(|e| e.view == el.view)
        .filter(|e| match by {
            "color" => e.color_value == el.color_value,
            "x" => e.x_value == el.x_value,
            _ => e.key == el.key,
        })
        .map(|e| e.key.clone())
        .collect()
}

fn u(p: Pos2) -> (u16, u16) {
    (
        p.x.clamp(0.0, 65535.0) as u16,
        p.y.clamp(0.0, 65535.0) as u16,
    )
}

fn pos(x: u16, y: u16) -> Pos2 {
    pos2(f32::from(x), f32::from(y))
}

/// 图例项命中：（视图，比例尺 key，值）。
fn legend_hit(plan: &Plan, p: Pos2) -> Option<(usize, Arc<str>, Arc<str>)> {
    for (vi, view) in plan.views.iter().enumerate() {
        for c in view
            .comps
            .iter()
            .filter(|c| c.kind == CompKind::LegendCategory)
        {
            if let Some(it) = crate::legend::item_at(c, p) {
                let key = view.scales.get(c.scales[0])?.key.clone();
                return Some((vi, key, it.value.to_key()));
            }
        }
    }
    None
}

/// slider / scrollbar：点在控件上时的新窗口。
fn widget_window(plan: &Plan, p: Pos2, wheel: Option<i8>) -> Option<Action> {
    for (vi, view) in plan.views.iter().enumerate() {
        for c in view
            .comps
            .iter()
            .filter(|c| matches!(c.kind, CompKind::Slider | CompKind::Scrollbar))
        {
            if !c.bbox.expand(4.0).contains(p) {
                continue;
            }
            let horizontal = c.side.horizontal();
            let b = c.bbox;
            let t = if horizontal {
                ((p.x - b.min.x) / b.width().max(1.0)) as f64
            } else {
                ((b.max.y - p.y) / b.height().max(1.0)) as f64
            };
            let (a, bb) = c.window;
            let d = bb - a;
            let (na, nb) = match wheel {
                Some(delta) => {
                    let f = if delta > 0 { 0.8 } else { 1.25 };
                    let cen = (a + bb) / 2.0;
                    let half = (d / 2.0 * f).max(0.01);
                    ((cen - half).max(0.0), (cen + half).min(1.0))
                }
                None => {
                    let near = |v: f64| {
                        (v - t).abs() * f64::from(if horizontal { b.width() } else { b.height() })
                            <= 8.0
                    };
                    if c.kind == CompKind::Slider && near(a) {
                        (t.min(bb - 0.01).max(0.0), bb)
                    } else if c.kind == CompKind::Slider && near(bb) {
                        (a, t.max(a + 0.01).min(1.0))
                    } else {
                        let na = (t - d / 2.0).clamp(0.0, 1.0 - d);
                        (na, na + d)
                    }
                }
            };
            let w = (na > 1e-9 || nb < 1.0 - 1e-9).then_some((na, nb));
            return Some(if c.channel == "x" {
                Action::ViewportX(vi, w)
            } else {
                Action::ViewportY(vi, w)
            });
        }
    }
    None
}

/// 处理抽象输入（像素坐标，相对图表左上角）。
pub fn handle(plan: &Plan, state: &ChartState, input: Input) -> Vec<Action> {
    let mut out = Vec::new();
    match input {
        Input::Move(x, y) => {
            let p = pos(x, y);
            out.push(Action::Pointer(Some((x, y))));
            let vi = view_at(plan, p);
            let inter = vi.map(|v| view_interaction(plan, v)).unwrap_or_default();
            // 图例高亮。
            if let Some((v, key, value)) = legend_hit(plan, p) {
                if enabled(&view_interaction(plan, v), "legendHighlight", false) {
                    out.push(Action::LegendActive(v, key, Some(value)));
                }
            } else if !state.legend_active.is_empty() {
                for (v, k) in state.legend_active.keys() {
                    out.push(Action::LegendActive(*v, k.clone(), None));
                }
            }
            let by = if enabled(&inter, "elementHighlightByColor", false) {
                Some("color")
            } else if enabled(&inter, "elementHighlightByX", false) {
                Some("x")
            } else if enabled(&inter, "elementHighlight", false) {
                Some("key")
            } else {
                None
            };
            if let Some(by) = by {
                // 按 key 高亮只要命中项的 key：不把列式项实例化成完整图元（tooltip 文字等）。
                let set = if by == "key" {
                    pick_hit(plan, p)
                        .map(|h| HashSet::from([hit_key(plan, h)]))
                        .unwrap_or_default()
                } else {
                    pick(plan, p)
                        .map(|el| group_keys(plan, &el, by))
                        .unwrap_or_default()
                };
                if set != state.active {
                    out.push(Action::SetActive(set));
                }
            }
            if let Some((start, _)) = state.brush {
                out.push(Action::Brush(Some((start, (x, y)))));
            }
        }
        Input::Leave => {
            out.push(Action::Pointer(None));
            if !state.active.is_empty() {
                out.push(Action::SetActive(HashSet::new()));
            }
            if state.active_region.is_some() {
                out.push(Action::SetActiveRegion(None));
            }
            for (v, k) in state.legend_active.keys() {
                out.push(Action::LegendActive(*v, k.clone(), None));
            }
        }
        Input::Click(x, y) => {
            let p = pos(x, y);
            if let Some((v, key, value)) = legend_hit(plan, p) {
                if enabled(&view_interaction(plan, v), "legendFilter", true) {
                    out.push(Action::ToggleLegend(v, key, value));
                }
                return out;
            }
            if let Some(a) = widget_window(plan, p, None) {
                out.push(a);
                return out;
            }
            let Some(vi) = view_at(plan, p) else {
                return out;
            };
            let inter = view_interaction(plan, vi);
            let by = if enabled(&inter, "elementSelectByColor", false) {
                Some("color")
            } else if enabled(&inter, "elementSelectByX", false) {
                Some("x")
            } else if enabled(&inter, "elementSelect", false) {
                Some("key")
            } else {
                None
            };
            if let Some(by) = by {
                match pick(plan, p) {
                    Some(el) => {
                        let keys = group_keys(plan, &el, by);
                        let all_selected = keys.iter().all(|k| state.selected.contains(k));
                        if !enabled(inter.get("elementSelect"), "multiple", false) && !all_selected
                        {
                            out.push(Action::ClearSelect);
                        }
                        for k in keys {
                            out.push(Action::ToggleSelect(k));
                        }
                    }
                    None => out.push(Action::ClearSelect),
                }
            } else if enabled(&inter, "tooltip", true) {
                out.push(Action::Lock(!state.locked));
            }
        }
        Input::DragStart(x, y) => {
            let p = pos(x, y);
            if let Some(a) = widget_window(plan, p, None) {
                out.push(a);
                return out;
            }
            if let Some(vi) = view_at(plan, p) {
                let inter = view_interaction(plan, vi);
                if [
                    "brushFilter",
                    "brushXFilter",
                    "brushYFilter",
                    "brushHighlight",
                    "brushXHighlight",
                    "brushYHighlight",
                ]
                .iter()
                .any(|n| enabled(&inter, n, false))
                {
                    out.push(Action::Brush(Some(((x, y), (x, y)))));
                    if state.active_region.is_some() {
                        out.push(Action::SetActiveRegion(None));
                    }
                }
            }
        }
        Input::Drag(x, y) => {
            let p = pos(x, y);
            if let Some((start, _)) = state.brush {
                out.push(Action::Brush(Some((start, (x, y)))));
                // brushHighlight：框内图元高亮。
                if let Some(vi) = view_at(plan, pos(start.0, start.1)) {
                    let inter = view_interaction(plan, vi);
                    if enabled(&inter, "brushHighlight", false)
                        || enabled(&inter, "brushXHighlight", false)
                        || enabled(&inter, "brushYHighlight", false)
                    {
                        // 框内的图元（外框中心在框里）高亮：交给区域高亮（两条路径都在绘制时逐图元判断，
                        // GPU 路径在 shader 里），不把框里的 key 放进集合（大图每帧几万个 key）。
                        let r = brush_rect(plan, vi, &inter, pos(start.0, start.1), p);
                        out.push(Action::SetActiveRegion(Some((
                            vi,
                            [r.min.x, r.min.y, r.max.x, r.max.y],
                        ))));
                    }
                }
            } else if let Some(a) = widget_window(plan, p, None) {
                out.push(a);
            }
        }
        Input::DragEnd(x, y) => {
            if let Some((start, _)) = state.brush {
                out.push(Action::Brush(None));
                let Some(vi) = view_at(plan, pos(start.0, start.1)) else {
                    return out;
                };
                let inter = view_interaction(plan, vi);
                let filter_x =
                    enabled(&inter, "brushXFilter", false) || enabled(&inter, "brushFilter", false);
                let filter_y =
                    enabled(&inter, "brushYFilter", false) || enabled(&inter, "brushFilter", false);
                if filter_x || filter_y {
                    let view = &plan.views[vi];
                    let (a, b) = (pos(start.0, start.1), pos(x, y));
                    let na = view.coord.invert((f64::from(a.x), f64::from(a.y)));
                    let nb = view.coord.invert((f64::from(b.x), f64::from(b.y)));
                    let (cx, cy) = current(state, vi);
                    let span = |c: (f64, f64), u: f64, v: f64| {
                        let (lo, hi) = (u.min(v).clamp(0.0, 1.0), u.max(v).clamp(0.0, 1.0));
                        (c.0 + (c.1 - c.0) * lo, c.0 + (c.1 - c.0) * hi)
                    };
                    let (ux, vx, uy, vy) = if view.kind.transposed {
                        (na.1, nb.1, na.0, nb.0)
                    } else {
                        (na.0, nb.0, 1.0 - na.1, 1.0 - nb.1)
                    };
                    if filter_x && (ux - vx).abs() > 0.01 {
                        out.push(Action::ViewportX(vi, Some(span(cx, ux, vx))));
                    }
                    if filter_y && (uy - vy).abs() > 0.01 {
                        out.push(Action::ViewportY(vi, Some(span(cy, uy, vy))));
                    }
                }
            }
        }
        Input::Wheel(x, y, delta) => {
            let p = pos(x, y);
            if let Some(a) = widget_window(plan, p, Some(delta)) {
                out.push(a);
                return out;
            }
            if let Some(vi) = view_at(plan, p) {
                let inter = view_interaction(plan, vi);
                if enabled(&inter, "sliderWheel", false) || enabled(&inter, "zoom", false) {
                    let view = &plan.views[vi];
                    let n = view.coord.invert((f64::from(p.x), f64::from(p.y)));
                    let at = if view.kind.transposed { 1.0 - n.1 } else { n.0 };
                    let (a, b) = current(state, vi).0;
                    let f = if delta > 0 { 0.8 } else { 1.25 };
                    let c = a + (b - a) * at.clamp(0.0, 1.0);
                    let (na, nb) = ((c - (c - a) * f).max(0.0), (c + (b - c) * f).min(1.0));
                    let w = (na > 1e-9 || nb < 1.0 - 1e-9).then_some((na, nb));
                    out.push(Action::ViewportX(vi, w));
                }
            }
        }
        Input::Key(k) => keyboard(plan, state, k, &mut out),
    }
    out
}

fn current(state: &ChartState, vi: usize) -> ((f64, f64), (f64, f64)) {
    (
        state.viewport_x.get(&vi).copied().unwrap_or((0.0, 1.0)),
        state.viewport_y.get(&vi).copied().unwrap_or((0.0, 1.0)),
    )
}

/// 区域查询：视图 `vi` 里外框中心落在 `r`（局部 px，含边）里的图元与列式项（按 [`hit_order`] 排序）。
/// 计划带空间索引时查索引（只看矩形覆盖的格），否则逐个扫描；两者结果相同。
pub fn brushed(plan: &Plan, vi: usize, r: Rect) -> Vec<Hit> {
    match plan.index.as_deref() {
        Some(ix) => ix.query_rect(plan, vi, r),
        None => brushed_linear(plan, vi, r),
    }
}

/// [`brushed`] 的参照实现（逐个扫描）。
pub fn brushed_linear(plan: &Plan, vi: usize, r: Rect) -> Vec<Hit> {
    let mut out = Vec::new();
    let Some(view) = plan.views.get(vi) else {
        return out;
    };
    for (mi, range) in view.marks.iter().enumerate() {
        if let Some(ci) = plan.column_of(vi, mi) {
            let cols = &plan.columns[ci].cols;
            out.extend(
                (0..cols.len())
                    .filter(|&i| center_in(crate::paint::item_center(cols, i), r))
                    .map(|i| Hit::Column(ci as u32, i as u32)),
            );
            continue;
        }
        out.extend(
            range
                .clone()
                .filter(|&id| center_in(element_center(&plan.elements[id as usize]), r))
                .map(Hit::Element),
        );
    }
    out.sort_unstable_by_key(hit_order);
    out
}

/// 区域查询结果的顺序：图元在前（按 id），列式项按（mark，项号）。
pub fn hit_order(h: &Hit) -> (u32, u32, u32) {
    match *h {
        Hit::Element(id) => (0, id, 0),
        Hit::Column(ci, i) => (1, ci, i),
    }
}

/// 图元外框中心（区域高亮、区域查询的判据）。
pub(crate) fn element_center(el: &Element) -> (f32, f32) {
    (
        ((el.bbox.0 + el.bbox.2) / 2.0) as f32,
        ((el.bbox.1 + el.bbox.3) / 2.0) as f32,
    )
}

pub(crate) fn center_in(c: (f32, f32), r: Rect) -> bool {
    c.0 >= r.min.x && c.0 <= r.max.x && c.1 >= r.min.y && c.1 <= r.max.y
}

/// 框选区域：brushX 铺满纵向、brushY 铺满横向。
pub fn brush_rect(plan: &Plan, vi: usize, inter: &Opt, a: Pos2, b: Pos2) -> Rect {
    let plot = plan.views[vi].plot;
    let r = Rect::from_two_pos(a, b);
    let only_x = enabled(inter, "brushXFilter", false) || enabled(inter, "brushXHighlight", false);
    let only_y = enabled(inter, "brushYFilter", false) || enabled(inter, "brushYHighlight", false);
    if only_x {
        Rect::from_min_max(pos2(r.min.x, plot.min.y), pos2(r.max.x, plot.max.y))
    } else if only_y {
        Rect::from_min_max(pos2(plot.min.x, r.min.y), pos2(plot.max.x, r.max.y))
    } else {
        r.intersect(plot)
    }
}

fn keyboard(plan: &Plan, state: &ChartState, k: Key, out: &mut Vec<Action>) {
    let n = plan.elements.len();
    if n == 0 {
        return;
    }
    let idx = state
        .focus
        .as_ref()
        .and_then(|f| plan.elements.iter().position(|e| e.key == *f));
    match k {
        Key::Left | Key::Up => {
            let i = idx.map_or(0, |i| (i + n - 1) % n);
            out.push(Action::Focus(Some(plan.elements[i].key.clone())));
        }
        Key::Right | Key::Down => {
            let i = idx.map_or(0, |i| (i + 1) % n);
            out.push(Action::Focus(Some(plan.elements[i].key.clone())));
        }
        Key::Enter => {
            if let Some(i) = idx {
                out.push(Action::ToggleSelect(plan.elements[i].key.clone()));
            }
        }
        Key::Escape => {
            out.push(Action::Focus(None));
            out.push(Action::ClearSelect);
            for vi in 0..plan.views.len() {
                out.push(Action::ViewportX(vi, None));
                out.push(Action::ViewportY(vi, None));
            }
        }
        Key::ZoomIn | Key::ZoomOut => {
            let (a, b) = current(state, 0).0;
            let c = (a + b) / 2.0;
            let f = if k == Key::ZoomIn { 0.8 } else { 1.25 };
            let half = ((b - a) / 2.0 * f).clamp(0.01, 0.5);
            let w = ((c - half).max(0.0), (c + half).min(1.0));
            out.push(Action::ViewportX(
                0,
                (w.0 > 1e-9 || w.1 < 1.0 - 1e-9).then_some(w),
            ));
        }
    }
}

/// egui 响应 → 动作（坐标换成相对图表左上角）。
pub fn from_egui(
    plan: &Plan,
    state: &ChartState,
    response: &egui::Response,
    rect: Rect,
    ui: &egui::Ui,
) -> Vec<Action> {
    let mut out = Vec::new();
    let local = |p: Pos2| u(pos2(p.x - rect.min.x, p.y - rect.min.y));
    if response.drag_started()
        && let Some(p) = response.interact_pointer_pos()
    {
        let (x, y) = local(p);
        out.extend(handle(plan, state, Input::DragStart(x, y)));
    } else if response.dragged()
        && let Some(p) = response.interact_pointer_pos()
    {
        let (x, y) = local(p);
        out.extend(handle(plan, state, Input::Drag(x, y)));
    }
    if response.drag_stopped()
        && let Some(p) = response.interact_pointer_pos()
    {
        let (x, y) = local(p);
        out.extend(handle(plan, state, Input::DragEnd(x, y)));
    }
    if response.clicked()
        && let Some(p) = response.interact_pointer_pos()
    {
        let (x, y) = local(p);
        out.extend(handle(plan, state, Input::Click(x, y)));
    }
    match response.hover_pos() {
        Some(p) => {
            let lp = local(p);
            if state.pointer != Some(lp) {
                out.extend(handle(plan, state, Input::Move(lp.0, lp.1)));
            }
            // 滚轮缩放只在图表有焦点（滚轮）或按住 Ctrl / ⌘（egui 的 zoom_delta）时生效，
            // 否则滚轮留给外层滚动区（例如 Markdown 预览）。
            let focused = response.has_focus();
            let wheel = ui.input(|i| {
                let zoom = i.zoom_delta();
                if (zoom - 1.0).abs() > 1e-3 {
                    Some(if zoom > 1.0 { 1 } else { -1 })
                } else if focused && i.smooth_scroll_delta.y.abs() > 0.5 {
                    Some(if i.smooth_scroll_delta.y > 0.0 { 1 } else { -1 })
                } else {
                    None
                }
            });
            if let Some(d) = wheel {
                let actions = handle(plan, state, Input::Wheel(lp.0, lp.1, d));
                if !actions.is_empty() && focused {
                    // 图表用掉了这次滚动：外层滚动区不再滚。
                    ui.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
                }
                out.extend(actions);
            }
        }
        None => {
            if state.pointer.is_some() {
                out.extend(handle(plan, state, Input::Leave));
            }
        }
    }
    if response.has_focus() {
        let keys = ui.input(|i| {
            [
                (egui::Key::ArrowLeft, Key::Left),
                (egui::Key::ArrowRight, Key::Right),
                (egui::Key::ArrowUp, Key::Up),
                (egui::Key::ArrowDown, Key::Down),
                (egui::Key::Enter, Key::Enter),
                (egui::Key::Escape, Key::Escape),
                (egui::Key::Plus, Key::ZoomIn),
                (egui::Key::Minus, Key::ZoomOut),
            ]
            .into_iter()
            .filter(|(k, _)| i.key_pressed(*k))
            .map(|(_, k)| k)
            .collect::<Vec<_>>()
        });
        for k in keys {
            out.extend(handle(plan, state, Input::Key(k)));
        }
    }
    let _ = Vec2::ZERO;
    out
}
