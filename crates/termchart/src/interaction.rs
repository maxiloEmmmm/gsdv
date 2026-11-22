//! 交互控制器：把抽象输入翻译成 [`Action`]（G2 `src/interaction` 的终端版）。
//!
//! 控制器是纯函数：读取布局结果、上一帧画布（命中表）和当前状态，不修改任何东西。
//! 宿主在事件处理函数里 `state.apply(action)`，再请求重绘。
//!
//! 默认开启（与 G2 一致）：tooltip、legendFilter。spec 的 `interaction` 可以开启：
//! elementHighlight / elementHighlightByColor / elementHighlightByX、elementSelect（及 ByColor/ByX）、
//! legendHighlight、brushXFilter / brushYFilter / brushFilter / brushHighlight、
//! sliderWheel（滚轮缩放 x）、以及终端扩展的 keyboard（方向键在图元间移动焦点）。
//! elementPointMove、elementHoverScale、chartIndex、fisheye 在 [`crate::pointer`]。

use crate::layout::Plan;
use crate::model::Element;
use crate::opts::Opt;
use crate::raster::Raster;
use crate::state::{Action, ChartState};
use std::collections::HashSet;
use std::sync::Arc;

/// 抽象输入（与终端库无关）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// 指针移动。
    Move(u16, u16),
    /// 指针离开。
    Leave,
    /// 左键单击。
    Click(u16, u16),
    /// 开始拖动。
    DragStart(u16, u16),
    /// 拖动中。
    Drag(u16, u16),
    /// 结束拖动。
    DragEnd(u16, u16),
    /// 滚轮：正数向上（放大）。
    Wheel(u16, u16, i8),
    /// 按键。
    Key(Key),
}

/// 交互用到的按键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// ←
    Left,
    /// →
    Right,
    /// ↑
    Up,
    /// ↓
    Down,
    /// 回车（选中焦点图元）。
    Enter,
    /// Esc（清除焦点、选中、视口）。
    Escape,
    /// +（放大）。
    ZoomIn,
    /// -（缩小）。
    ZoomOut,
}

pub(crate) fn enabled(interaction: &Opt, name: &str, default: bool) -> bool {
    match interaction.get(name) {
        Opt::Bool(b) => *b,
        Opt::Null => default,
        _ => true,
    }
}

/// 某个视图的交互配置。
pub(crate) fn view_interaction(plan: &Plan, vi: usize) -> Opt {
    plan.marks
        .get(vi)
        .and_then(|m| m.first())
        .map(|(_, o, _)| o.get("interaction").clone())
        .unwrap_or_default()
}

pub(crate) fn view_at(plan: &Plan, x: u16, y: u16) -> Option<usize> {
    plan.views.iter().position(|v| {
        let (vx, vy, vw, vh) = v.rect;
        let (x, y) = (i32::from(x), i32::from(y));
        x >= vx && x < vx + vw && y >= vy && y < vy + vh
    })
}

pub(crate) fn element_at<'a>(
    plan: &'a Plan,
    raster: &Raster,
    x: u16,
    y: u16,
) -> Option<&'a Element> {
    raster
        .hit(x, y)
        .and_then(|id| plan.elements.get(id as usize))
}

/// 与某图元同组的图元 key（按颜色或按 x）。
fn group_keys(plan: &Plan, el: &Element, by: &str) -> HashSet<Arc<str>> {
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

/// slider / scrollbar：点击或拖动轨道移动窗口（slider 点在手柄附近时只移动那一端），
/// 滚轮在控件上缩放窗口。返回 `None` 表示不在控件上。
fn widget_action(plan: &Plan, x: u16, y: u16, wheel: Option<i32>) -> Option<Action> {
    let (x, y) = (i32::from(x), i32::from(y));
    for (vi, view) in plan.views.iter().enumerate() {
        for wdg in &view.widgets {
            let (rx, ry, rw, rh) = wdg.rect;
            if x < rx || x >= rx + rw || y < ry || y >= ry + rh {
                continue;
            }
            let (len, at) = if wdg.vertical {
                (rh, y - ry)
            } else {
                (rw, x - rx)
            };
            let len = f64::from(len.max(1));
            let t = (f64::from(at) + 0.5) / len;
            let (a, b) = wdg.window;
            let d = b - a;
            let (na, nb) = match wheel {
                Some(delta) => {
                    let factor = if delta > 0 { 0.8 } else { 1.25 };
                    let c = (a + b) / 2.0;
                    let half = (d / 2.0 * factor).max(0.01);
                    ((c - half).max(0.0), (c + half).min(1.0))
                }
                None => {
                    let cell = |v: f64| (v * len).floor();
                    let here = f64::from(at);
                    if wdg.slider && (here - cell(a)).abs() <= 1.0 {
                        (t.min(b - 0.02).max(0.0), b)
                    } else if wdg.slider && (here - cell(b) + 1.0).abs() <= 1.0 {
                        (a, t.max(a + 0.02).min(1.0))
                    } else {
                        let na = (t - d / 2.0).clamp(0.0, 1.0 - d);
                        (na, na + d)
                    }
                }
            };
            // 竖向控件从上往下画，y 通道的值从下往上：翻回数据方向。
            let (na, nb) = if wdg.reversed {
                (1.0 - nb, 1.0 - na)
            } else {
                (na, nb)
            };
            let window = (na > 1e-9 || nb < 1.0 - 1e-9).then_some((na, nb));
            return Some(if wdg.channel == "x" {
                Action::ViewportX(vi, window)
            } else {
                Action::ViewportY(vi, window)
            });
        }
    }
    None
}

/// 3D 视图的拖动旋转：横向一格转 3°（向右拖，场景向右转），纵向一行转 6°（向下拖，从更高处看）。
fn orbit(plan: &Plan, state: &ChartState, input: Input) -> Option<Vec<Action>> {
    match input {
        Input::DragStart(x, y) => {
            let vi = view_at(plan, x, y)?;
            let view = &plan.views[vi];
            let (px, py, pw, ph) = view.plot;
            let inside =
                (px..px + pw).contains(&f64::from(x)) && (py..py + ph).contains(&f64::from(y));
            (view.kind.three && inside).then(|| vec![Action::Orbit(Some((vi, x, y)))])
        }
        Input::Drag(x, y) => {
            let (vi, ax, ay) = state.orbit?;
            let (dx, dy) = (f64::from(x) - f64::from(ax), f64::from(y) - f64::from(ay));
            Some(vec![
                Action::Rotate3D(vi, -3.0 * dx, 6.0 * dy),
                Action::Orbit(Some((vi, x, y))),
            ])
        }
        Input::DragEnd(..) => state.orbit.map(|_| vec![Action::Orbit(None)]),
        _ => None,
    }
}

/// 处理输入，返回动作。
pub fn handle(plan: &Plan, raster: &Raster, state: &ChartState, input: Input) -> Vec<Action> {
    // elementPointMove / elementHoverScale / chartIndex / fisheye 见 `pointer` 模块。
    let mut out = crate::pointer::handle(plan, raster, state, input);
    // cartesian3D：在绘图区里拖动旋转相机（G 的 orbit 控件）。
    if let Some(actions) = orbit(plan, state, input) {
        out.extend(actions);
        return out;
    }
    let widget = match input {
        Input::Click(x, y) | Input::DragStart(x, y) => widget_action(plan, x, y, None),
        Input::Drag(x, y) if state.brush.is_none() => widget_action(plan, x, y, None),
        Input::Wheel(x, y, delta) => widget_action(plan, x, y, Some(i32::from(delta))),
        _ => None,
    };
    if let Some(a) = widget {
        out.push(a);
        return out;
    }
    match input {
        Input::Move(x, y) => {
            out.push(Action::Pointer(Some((x, y))));
            let Some(vi) = view_at(plan, x, y) else {
                return out;
            };
            let inter = view_interaction(plan, vi);
            // 图例悬停高亮。
            if enabled(&inter, "legendHighlight", false) {
                let hit = legend_item_at(plan, vi, x, y);
                let scale_key = plan.views[vi]
                    .legends
                    .first()
                    .map(|l| plan.views[vi].scales[l.scale].key.clone());
                if let Some(key) = scale_key {
                    out.push(Action::LegendActive(vi, key, hit.map(|(_, v)| v)));
                }
            }
            let el = element_at(plan, raster, x, y);
            for (name, by) in [
                ("elementHighlight", "self"),
                ("elementHighlightByColor", "color"),
                ("elementHighlightByX", "x"),
            ] {
                if enabled(&inter, name, false) {
                    let set = el.map(|e| group_keys(plan, e, by)).unwrap_or_default();
                    if set != state.active {
                        out.push(Action::SetActive(set));
                    }
                }
            }
            if state.brush.is_some() {
                // 拖动中由 Drag 处理。
            }
        }
        Input::Leave => {
            out.push(Action::Pointer(None));
            if !state.active.is_empty() {
                out.push(Action::SetActive(HashSet::new()));
            }
        }
        Input::Click(x, y) => {
            let Some(vi) = view_at(plan, x, y) else {
                return out;
            };
            let inter = view_interaction(plan, vi);
            if let Some((scale_key, value)) = legend_item_at(plan, vi, x, y) {
                if enabled(&inter, "legendFilter", true) {
                    out.push(Action::ToggleLegend(vi, scale_key, value.clone()));
                }
                out.push(Action::Emit("legend:click".into(), Some(value)));
                return out;
            }
            let el = element_at(plan, raster, x, y);
            for (name, by) in [
                ("elementSelect", "self"),
                ("elementSelectByColor", "color"),
                ("elementSelectByX", "x"),
            ] {
                if enabled(&inter, name, false) {
                    match el {
                        Some(e) => {
                            for k in group_keys(plan, e, by) {
                                out.push(Action::ToggleSelect(k));
                            }
                        }
                        None => out.push(Action::ClearSelect),
                    }
                }
            }
            if let Some(e) = el {
                out.push(Action::Emit("element:click".into(), Some(e.key.clone())));
            }
            if enabled(&inter, "tooltip", true)
                && inter.at("tooltip.clickLock").bool() == Some(true)
            {
                out.push(Action::Lock(!state.locked));
            }
        }
        Input::DragStart(x, y) => {
            if brush_kind(plan, x, y).is_some() {
                out.push(Action::Brush(Some(((x, y), (x, y)))));
            }
        }
        Input::Drag(x, y) => {
            if let Some((a, _)) = state.brush {
                out.push(Action::Brush(Some((a, (x, y)))));
            }
        }
        Input::DragEnd(x, y) => {
            if let Some((a, _)) = state.brush {
                out.push(Action::Brush(None));
                if let Some((vi, kind)) = brush_kind(plan, a.0, a.1) {
                    out.extend(brush_actions(plan, vi, &kind, a, (x, y)));
                }
            }
        }
        Input::Wheel(x, y, delta) => {
            let Some(vi) = view_at(plan, x, y) else {
                return out;
            };
            let inter = view_interaction(plan, vi);
            if enabled(&inter, "sliderWheel", false) || enabled(&inter, "wheelZoom", false) {
                let view = &plan.views[vi];
                let (px, _, pw, _) = view.plot;
                let focus = ((f64::from(x) - px) / pw).clamp(0.0, 1.0);
                let (a, b) = state.viewport_x.get(&vi).copied().unwrap_or((0.0, 1.0));
                let factor = if delta > 0 { 0.8 } else { 1.25 };
                let center = a + (b - a) * focus;
                let (na, nb) = (
                    center - (center - a) * factor,
                    center + (b - center) * factor,
                );
                let (na, nb) = (na.max(0.0), nb.min(1.0));
                out.push(Action::ViewportX(
                    vi,
                    if na <= 0.0 && nb >= 1.0 {
                        None
                    } else {
                        Some((na, nb))
                    },
                ));
            }
        }
        Input::Key(key) => out.extend(keyboard(plan, state, key)),
    }
    out
}

fn legend_item_at(plan: &Plan, vi: usize, x: u16, y: u16) -> Option<(Arc<str>, Arc<str>)> {
    let view = &plan.views[vi];
    for l in &view.legends {
        for it in &l.items {
            if i32::from(y) == it.y && i32::from(x) >= it.x && i32::from(x) < it.x + it.width {
                return Some((view.scales[l.scale].key.clone(), it.value.to_key()));
            }
        }
    }
    None
}

/// 视图开启的框选类型：`brushXFilter`、`brushYFilter`、`brushFilter`、`brushXHighlight`…
pub(crate) fn brush_kind(plan: &Plan, x: u16, y: u16) -> Option<(usize, String)> {
    let vi = view_at(plan, x, y)?;
    let inter = view_interaction(plan, vi);
    [
        "brushXFilter",
        "brushYFilter",
        "brushFilter",
        "brushXHighlight",
        "brushYHighlight",
        "brushHighlight",
    ]
    .into_iter()
    .find(|n| enabled(&inter, n, false))
    .map(|n| (vi, n.to_string()))
}

fn brush_actions(plan: &Plan, vi: usize, kind: &str, a: (u16, u16), b: (u16, u16)) -> Vec<Action> {
    let view = &plan.views[vi];
    let (px, py, pw, ph) = view.plot;
    let nx = |x: u16| ((f64::from(x) - px) / pw).clamp(0.0, 1.0);
    let ny = |y: u16| ((f64::from(y) - py) / ph).clamp(0.0, 1.0);
    let (x0, x1) = (nx(a.0.min(b.0)), nx(a.0.max(b.0) + 1));
    let (y0, y1) = (ny(a.1.min(b.1)), ny(a.1.max(b.1) + 1));
    if kind.ends_with("Filter") {
        let mut out = Vec::new();
        let compose = |cur: Option<(f64, f64)>, lo: f64, hi: f64| {
            let (ca, cb) = cur.unwrap_or((0.0, 1.0));
            (ca + (cb - ca) * lo, ca + (cb - ca) * hi)
        };
        if kind != "brushYFilter" && x1 - x0 > 0.01 {
            out.push(Action::ViewportX(vi, Some(compose(None, x0, x1))));
        }
        if kind != "brushXFilter" && y1 - y0 > 0.01 {
            // y 轴值域是 [1,0]：屏幕上方是大值。
            out.push(Action::ViewportY(
                vi,
                Some(compose(None, 1.0 - y1, 1.0 - y0)),
            ));
        }
        out
    } else {
        let (sx0, sx1) = (f64::from(a.0.min(b.0)), f64::from(a.0.max(b.0)) + 1.0);
        let (sy0, sy1) = (f64::from(a.1.min(b.1)), f64::from(a.1.max(b.1)) + 1.0);
        let set: HashSet<Arc<str>> = plan
            .elements
            .iter()
            .filter(|e| e.view == vi)
            .filter(|e| {
                let x_ok = kind == "brushYHighlight" || (e.bbox.2 >= sx0 && e.bbox.0 < sx1);
                let y_ok = kind == "brushXHighlight" || (e.bbox.3 >= sy0 && e.bbox.1 < sy1);
                x_ok && y_ok
            })
            .map(|e| e.key.clone())
            .collect();
        vec![Action::SetActive(set)]
    }
}

/// 键盘：←→ 沿 x 在图元间移动，↑↓ 在系列（颜色）间切换，Enter 选中，Esc 清除，+/- 缩放。
fn keyboard(plan: &Plan, state: &ChartState, key: Key) -> Vec<Action> {
    let order: Vec<&Element> = {
        let mut v: Vec<&Element> = plan
            .elements
            .iter()
            .filter(|e| !e.items.is_empty() || !e.title.is_empty())
            .collect();
        v.sort_by(|a, b| {
            a.view
                .cmp(&b.view)
                .then(a.bbox.0.total_cmp(&b.bbox.0))
                .then(a.bbox.1.total_cmp(&b.bbox.1))
        });
        v
    };
    if order.is_empty() {
        return Vec::new();
    }
    let current = state
        .focus
        .as_ref()
        .and_then(|k| order.iter().position(|e| &e.key == k));
    match key {
        Key::Left | Key::Right => {
            let next = match (current, key) {
                (None, _) => 0,
                (Some(i), Key::Left) => i.saturating_sub(1),
                (Some(i), _) => (i + 1).min(order.len() - 1),
            };
            vec![Action::Focus(Some(order[next].key.clone()))]
        }
        Key::Up | Key::Down => {
            let Some(i) = current else {
                return vec![Action::Focus(Some(order[0].key.clone()))];
            };
            let cur = order[i];
            // 同一 x 位置的其他系列。
            let mut same: Vec<&Element> = order
                .iter()
                .copied()
                .filter(|e| e.view == cur.view && (e.bbox.0 - cur.bbox.0).abs() < 1.0)
                .collect();
            same.sort_by(|a, b| a.bbox.1.total_cmp(&b.bbox.1));
            let pos = same.iter().position(|e| e.key == cur.key).unwrap_or(0);
            let next = if key == Key::Up {
                pos.saturating_sub(1)
            } else {
                (pos + 1).min(same.len() - 1)
            };
            vec![Action::Focus(Some(same[next].key.clone()))]
        }
        Key::Enter => state
            .focus
            .clone()
            .map(Action::ToggleSelect)
            .into_iter()
            .collect(),
        Key::Escape => {
            let mut out = vec![
                Action::Focus(None),
                Action::ClearSelect,
                Action::Lock(false),
            ];
            for &vi in state.viewport_x.keys() {
                out.push(Action::ViewportX(vi, None));
            }
            for &vi in state.viewport_y.keys() {
                out.push(Action::ViewportY(vi, None));
            }
            out
        }
        Key::ZoomIn | Key::ZoomOut => {
            let vi = current.map_or(0, |i| order[i].view);
            let (a, b) = state.viewport_x.get(&vi).copied().unwrap_or((0.0, 1.0));
            let c = (a + b) / 2.0;
            let half = (b - a) / 2.0 * if key == Key::ZoomIn { 0.8 } else { 1.25 };
            let (na, nb) = ((c - half).max(0.0), (c + half).min(1.0));
            vec![Action::ViewportX(
                vi,
                if na <= 0.0 && nb >= 1.0 {
                    None
                } else {
                    Some((na, nb))
                },
            )]
        }
    }
}
