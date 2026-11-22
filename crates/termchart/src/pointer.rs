//! 指针类交互：elementPointMove、elementHoverScale、chartIndex、fisheye 的终端版。
//!
//! 移植自 AntV G2（MIT）`src/interaction/{elementPointMove,elementHoverScale,chartIndex,fisheye}.ts`。
//! 与 G2 不同：G2 直接改图形节点或重绘视图，这里控制器只产生 [`Action`]，状态归宿主所有；
//! 渲染时把状态当作样式或几何覆盖叠加上去（悬停放大、拖动预览），
//! chartIndex 与 fisheye 改变比例尺或坐标系，所以进入 `layout_key`，在布局时生效。

use crate::coord::CoordKind;
use crate::data::{Column, Value};
use crate::interaction::{element_at, enabled, view_at, view_interaction};
use crate::layout::Plan;
use crate::model::{Element, ViewPlan, ViewPrep};
use crate::opts::Opt;
use crate::raster::{Raster, Style, attr};
use crate::scale::{Domain, Scale};
use crate::state::{Action, ChartState, PointMove};
use crate::theme::Theme;
use std::collections::HashSet;
use std::sync::Arc;

/// 处理输入（在 `interaction::handle` 开头调用）。
pub(crate) fn handle(
    plan: &Plan,
    raster: &Raster,
    state: &ChartState,
    input: crate::interaction::Input,
) -> Vec<Action> {
    use crate::interaction::Input;
    let mut out = Vec::new();
    match input {
        Input::Move(x, y) => {
            let vi = view_at(plan, x, y);
            let inter = vi.map(|v| view_interaction(plan, v)).unwrap_or_default();
            // elementHoverScale。
            if vi.is_some() && enabled(&inter, "elementHoverScale", false) {
                let o = inter.get("elementHoverScale");
                let set = element_at(plan, raster, x, y)
                    .filter(|e| !e.items.is_empty() || !e.title.is_empty() || e.text.is_none())
                    .map(|e| hover_group(plan, e, o))
                    .unwrap_or_default();
                if set != state.hover {
                    out.push(Action::Hover(set));
                }
            } else if !state.hover.is_empty() {
                out.push(Action::Hover(HashSet::new()));
            }
            // chartIndex：指针所在 x 的数据值。
            let index = vi
                .filter(|_| enabled(&inter, "chartIndex", false))
                .and_then(|v| chart_index_at(plan, v, x, y));
            if index != state.chart_index {
                out.push(Action::ChartIndex(index));
            }
            // fisheye：焦点为绘图区内的归一化位置。
            let focus = vi
                .filter(|_| enabled(&inter, "fisheye", false))
                .and_then(|v| {
                    let view = &plan.views[v];
                    in_plot(view, x, y).then(|| {
                        let (px, py, pw, ph) = view.plot;
                        (
                            v,
                            ((f64::from(x) + 0.5 - px) / pw.max(1.0)).clamp(0.0, 1.0),
                            ((f64::from(y) + 0.5 - py) / ph.max(1.0)).clamp(0.0, 1.0),
                        )
                    })
                });
            if focus != state.fisheye {
                out.push(Action::Fisheye(focus));
            }
        }
        Input::Leave => {
            if !state.hover.is_empty() {
                out.push(Action::Hover(HashSet::new()));
            }
            if state.chart_index.is_some() {
                out.push(Action::ChartIndex(None));
            }
            if state.fisheye.is_some() {
                out.push(Action::Fisheye(None));
            }
        }
        Input::DragStart(x, y) => {
            let Some(vi) = view_at(plan, x, y) else {
                return out;
            };
            let inter = view_interaction(plan, vi);
            if !enabled(&inter, "elementPointMove", false) {
                return out;
            }
            // 折线、点很细：没正中时取 2 格内最近的数据点所在图元。
            let el = element_at(plan, raster, x, y).or_else(|| nearest_point(plan, vi, x, y));
            if let Some(el) = el
                && let Some(m) = point_move(plan, el, None, (x, y), inter.get("elementPointMove"))
            {
                out.push(Action::PointMove(Some(m)));
            }
        }
        Input::Drag(x, y) => {
            if let Some(m) = &state.point_move
                && let Some(el) = plan.element(&m.key)
            {
                let inter = view_interaction(plan, m.view);
                if let Some(next) =
                    point_move(plan, el, Some(m), (x, y), inter.get("elementPointMove"))
                {
                    out.push(Action::PointMove(Some(next)));
                }
            }
        }
        Input::DragEnd(x, y) => {
            if let Some(m) = &state.point_move {
                out.push(Action::PointMove(None));
                let inter = view_interaction(plan, m.view);
                let done = plan
                    .element(&m.key)
                    .and_then(|el| {
                        point_move(plan, el, Some(m), (x, y), inter.get("elementPointMove"))
                    })
                    .unwrap_or_else(|| m.clone());
                out.push(Action::PointMoved(done));
            }
        }
        _ => {}
    }
    out
}

fn nearest_point(plan: &Plan, vi: usize, x: u16, y: u16) -> Option<&Element> {
    let (cx, cy) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
    plan.views
        .get(vi)?
        .marks
        .iter()
        .flat_map(|r| &plan.elements[r.start as usize..r.end as usize])
        .flat_map(|e| {
            let n = if e.series.is_empty() {
                e.points.len()
            } else {
                e.series.len()
            };
            e.points.iter().take(n).map(move |p| (e, p))
        })
        .map(|(e, p)| (e, (p.0 - cx).abs().max((p.1 - cy).abs())))
        .filter(|(_, d)| d.is_finite() && *d <= 2.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(e, _)| e)
}

fn in_plot(view: &ViewPlan, x: u16, y: u16) -> bool {
    let (px, py, pw, ph) = view.plot;
    let (x, y) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
    x >= px && x <= px + pw && y >= py && y <= py + ph
}

/// 悬停放大的分组：默认只有自己；`groupBy: "color" | "x"` 或 G2 的 `createGroup`（函数无法序列化，
/// 示例里都是按颜色字段分组）按组放大。
fn hover_group(plan: &Plan, el: &Element, o: &Opt) -> HashSet<Arc<str>> {
    let by = match o.get("groupBy").str() {
        Some(b) => b,
        None if !o.get("createGroup").is_null() => "color",
        None => "self",
    };
    plan.elements
        .iter()
        .filter(|e| e.view == el.view && e.mark == el.mark)
        .filter(|e| match by {
            "color" => e.color_value == el.color_value,
            "x" => e.x_value == el.x_value,
            _ => e.key == el.key,
        })
        .map(|e| e.key.clone())
        .collect()
}

fn x_scale(view: &ViewPlan) -> Option<&Scale> {
    view.scale_by_name.get("x").map(|&i| &view.scales[i])
}

fn y_scale(view: &ViewPlan) -> Option<&Scale> {
    view.scale_by_name.get("y").map(|&i| &view.scales[i])
}

fn chart_index_at(plan: &Plan, vi: usize, x: u16, y: u16) -> Option<(usize, f64)> {
    let view = &plan.views[vi];
    if !in_plot(view, x, y) {
        return None;
    }
    let s = x_scale(view).filter(|s| s.kind.is_continuous())?;
    let (nx, _) = view.coord.invert((f64::from(x) + 0.5, f64::from(y) + 0.5));
    // 吸附到最近的数据点（G2 用 bisectCenter 找最近的日期）。
    let snapped = view
        .marks
        .iter()
        .flat_map(|r| &plan.elements[r.start as usize..r.end as usize])
        .filter(|e| !e.series.is_empty())
        .flat_map(|e| e.norm.iter().take(e.series.len()).map(|p| p.0))
        .filter(|v| !v.is_nan())
        .min_by(|a, b| (a - nx).abs().total_cmp(&(b - nx).abs()))
        .unwrap_or(nx);
    s.invert(snapped.clamp(0.0, 1.0)).as_f64().map(|v| (vi, v))
}

/// 拖动某格时的点：`prev` 为拖动中的状态（第一次为 `None`，按命中位置选点）。
fn point_move(
    plan: &Plan,
    el: &Element,
    prev: Option<&PointMove>,
    cell: (u16, u16),
    o: &Opt,
) -> Option<PointMove> {
    let view = plan.views.get(el.view)?;
    let ys = y_scale(view).filter(|s| s.kind.is_continuous())?;
    let (_, ny) = view
        .coord
        .invert((f64::from(cell.0) + 0.5, f64::from(cell.1) + 0.5));
    let (row, top, base) = anchor(el, prev.map(|p| p.row), cell)?;
    let base_value = base.map_or(0.0, |b| ys.invert(b).as_f64().unwrap_or(0.0));
    let precision = o.get("precision").num().unwrap_or(2.0).clamp(0.0, 12.0) as i32;
    let round = |v: f64| {
        let f = 10f64.powi(precision);
        (v * f).round() / f
    };
    let value_at = |n: f64| ys.invert(n).as_f64().map(|v| round(v - base_value));
    let from = match prev {
        Some(p) => p.from,
        None => value_at(top)?,
    };
    let value = if prev.is_some() { value_at(ny)? } else { from };
    let field = plan
        .marks
        .get(el.view)
        .and_then(|m| m.get(el.mark))
        .and_then(|(_, opts, _)| opts.at("encode.y").arc_str())
        .unwrap_or_else(|| Arc::from("y"));
    Some(PointMove {
        view: el.view,
        key: el.key.clone(),
        row,
        field,
        from,
        value,
        cell,
    })
}

/// 图元上被拖动的点：（数据行，点的归一化值坐标，基线归一化值坐标）。
/// 柱子拖顶边（基线是堆叠起点）；折线、面积取离指针最近的点（面积基线是下边）。
fn anchor(el: &Element, row: Option<u32>, cell: (u16, u16)) -> Option<(u32, f64, Option<f64>)> {
    if el.series.is_empty() {
        return match el.norm.len() {
            4 => Some((el.index, el.norm[0].1, Some(el.norm[3].1))),
            n if n > 0 => Some((el.index, el.norm[0].1, None)),
            _ => None,
        };
    }
    let n = el.series.len();
    let i = match row.and_then(|r| el.series.iter().position(|&s| s == r)) {
        Some(i) => i,
        None => {
            let (cx, cy) = (f64::from(cell.0) + 0.5, f64::from(cell.1) + 0.5);
            (0..n.min(el.points.len()))
                .filter(|&i| !el.points[i].0.is_nan())
                .min_by(|&a, &b| {
                    let d = |i: usize| {
                        let p = el.points[i];
                        (p.0 - cx).powi(2) + ((p.1 - cy) * 2.0).powi(2)
                    };
                    d(a).total_cmp(&d(b))
                })?
        }
    };
    let base = (el.norm.len() == 2 * n).then(|| el.norm[n + i].1);
    Some((el.series[i], el.norm.get(i)?.1, base))
}

/// 渲染时的几何覆盖：拖动预览与悬停放大。没有变化时返回 `None`。
pub(crate) fn adjust(el: &Element, state: &ChartState, view: &ViewPlan) -> Option<Element> {
    let mut out: Option<Element> = None;
    if let Some(m) = &state.point_move
        && m.key == el.key
    {
        let (_, ny) = view
            .coord
            .invert((f64::from(m.cell.0) + 0.5, f64::from(m.cell.1) + 0.5));
        let mut e = el.clone();
        if e.series.is_empty() {
            if e.norm.len() == 4 {
                e.norm[0].1 = ny;
                e.norm[1].1 = ny;
            } else if let Some(p) = e.norm.first_mut() {
                p.1 = ny;
            }
        } else if let Some(i) = e.series.iter().position(|&r| r == m.row)
            && let Some(p) = e.norm.get_mut(i)
        {
            p.1 = ny;
        }
        out = Some(e);
    }
    if state.hover.contains(&el.key) && view.kind.polar {
        // 极坐标的扇形按圆心向外放大（G2 默认 1.04，示例常用 1.08；终端里至少要能看出来）。
        let factor = 1.08;
        let ((cx, cy), _) = view.coord.center();
        let mut e = out.unwrap_or_else(|| el.clone());
        e.norm = e
            .norm
            .iter()
            .map(|&p| {
                let (x, y) = view.coord.map(p);
                view.coord
                    .invert((cx + (x - cx) * factor, cy + (y - cy) * factor))
            })
            .collect();
        // 反算角度可能跨过起点：保持与原坐标同一圈。
        for (n, o) in e.norm.iter_mut().zip(&el.norm) {
            if (n.0 - o.0).abs() > 0.5 {
                n.0 = o.0;
            }
            if (n.1 - o.1).abs() > 0.5 && !view.kind.theta {
                n.1 = o.1;
            }
        }
        out = Some(e);
    }
    out
}

/// 悬停放大的样式：加粗、提亮、提高优先级（不让其他图元变暗）。
pub(crate) fn emphasize(
    el: &Element,
    state: &ChartState,
    color: &mut crate::color::Rgb,
    attrs: &mut u8,
    priority: &mut u16,
) {
    if state.hover.contains(&el.key) {
        *color = color.lerp(crate::color::Rgb(255, 255, 255), 0.2);
        *attrs |= attr::BOLD;
        *priority += 2;
    }
}

/// 覆盖层：elementPointMove 的拖动柄与数值、chartIndex 的竖线与 x 标签。
pub(crate) fn draw_overlay(plan: &Plan, state: &ChartState, raster: &mut Raster) {
    if let Some(m) = &state.point_move
        && let Some(view) = plan.views.get(m.view)
    {
        let theme = plan.themes.get(m.view).cloned().unwrap_or_default();
        draw_point_move(plan, m, view, &theme, raster);
    }
    if let Some((vi, x)) = state.chart_index
        && let Some(view) = plan.views.get(vi)
        && let Some(s) = x_scale(view)
    {
        let theme = plan.themes.get(vi).cloned().unwrap_or_default();
        let nx = s.map(&if s.kind == crate::scale::Kind::Time {
            Value::Time(x as i64)
        } else {
            Value::Num(x)
        });
        if nx.is_nan() {
            return;
        }
        let col = view.coord.map((nx, 0.0)).0.floor() as i32;
        let (_, py, _, ph) = view.plot;
        let (top, bottom) = (py as i32, (py + ph) as i32);
        for y in top..bottom {
            let c = raster.cell(col.max(0) as u16, y.max(0) as u16);
            if c.ch == ' ' || c.ch == theme.grid_h || c.ch == theme.grid_v {
                raster.put(col, y, '│', theme.axis);
            }
        }
        let label = s.format_full(&if s.kind == crate::scale::Kind::Time {
            Value::Time(x as i64)
        } else {
            Value::Num(x)
        });
        let w = unicode_width::UnicodeWidthStr::width(label.as_str()) as i32;
        let (vx, _, vw, _) = view.rect;
        let lx = (col + 1).min(vx + vw - w).max(vx);
        raster.text(lx, top, &label, theme.text.with(attr::BOLD), vx + vw);
    }
}

fn draw_point_move(
    plan: &Plan,
    m: &PointMove,
    view: &ViewPlan,
    theme: &Theme,
    raster: &mut Raster,
) {
    let Some(el) = plan.element(&m.key) else {
        return;
    };
    let (cx, cy) = (i32::from(m.cell.0), i32::from(m.cell.1));
    let kind: CoordKind = view.kind;
    let style = Style {
        fg: Some(el.color),
        bg: None,
        attrs: attr::BOLD,
    };
    // 原位置 → 新位置的虚线（直角坐标）。
    if !kind.polar
        && let Some((_, top, _)) = anchor(el, Some(m.row), m.cell)
    {
        let along = if el.series.is_empty() {
            let xs: Vec<f64> = el.norm.iter().map(|p| p.0).collect();
            (xs.iter().copied().fold(f64::INFINITY, f64::min)
                + xs.iter().copied().fold(f64::NEG_INFINITY, f64::max))
                / 2.0
        } else {
            el.series
                .iter()
                .position(|&r| r == m.row)
                .and_then(|i| el.norm.get(i))
                .map_or(0.5, |p| p.0)
        };
        let (ax, ay) = view.coord.map((along, top));
        let (bx, by) = view.coord.map((
            along,
            view.coord
                .invert((f64::from(cx) + 0.5, f64::from(cy) + 0.5))
                .1,
        ));
        let dim = Style {
            fg: theme.axis.fg,
            bg: None,
            attrs: 0,
        };
        if kind.transposed {
            let row = ay.floor() as i32;
            let (a, b) = (ax.min(bx).floor() as i32, ax.max(bx).floor() as i32);
            for x in a..=b {
                raster.put(x, row, '┄', dim);
            }
            raster.put(bx.floor() as i32, row, '◆', style);
        } else {
            let col = ax.floor() as i32;
            let (a, b) = (ay.min(by).floor() as i32, ay.max(by).floor() as i32);
            for y in a..=b {
                raster.put(col, y, '┆', dim);
            }
            raster.put(col, by.floor() as i32, '◆', style);
        }
    } else {
        raster.put(cx, cy, '◆', style);
    }
    let label = crate::format::shortest(m.value);
    let w = unicode_width::UnicodeWidthStr::width(label.as_str()) as i32;
    let (vx, _, vw, _) = view.rect;
    let lx = (cx + 2).min(vx + vw - w).max(vx);
    raster.text(
        lx,
        cy,
        &label,
        Style {
            fg: theme.tooltip.fg.or(theme.text.fg),
            bg: theme.tooltip.bg.or(theme.background),
            attrs: attr::BOLD,
        },
        vx + vw,
    );
}

fn view_enabled(view: &ViewPrep, name: &str) -> bool {
    enabled(view.opts.get("interaction"), name, false)
        || view
            .marks
            .iter()
            .any(|m| enabled(m.state.opts.get("interaction"), name, false))
}

/// fisheye：开启且有焦点时返回追加了 fisheye 变换的坐标系选项。
pub(crate) fn fisheye_coordinate(view: &ViewPrep, vi: usize, state: &ChartState) -> Option<Opt> {
    let (v, fx, fy) = state.fisheye?;
    if v != vi || !view_enabled(view, "fisheye") {
        return None;
    }
    let mut coord = view.opts.get("coordinate").clone();
    if coord.is_null() {
        coord = Opt::obj();
    }
    let mut transforms: Vec<Opt> = coord
        .get("transform")
        .arr()
        .iter()
        .filter(|t| t.get("type").str() != Some("fisheye"))
        .cloned()
        .collect();
    let existing = coord
        .get("transform")
        .arr()
        .iter()
        .find(|t| t.get("type").str() == Some("fisheye"))
        .cloned()
        .unwrap_or_else(|| Opt::obj().with("type", "fisheye"));
    transforms.push(existing.with("focusX", fx).with("focusY", fy));
    coord.obj_mut().set("transform", Opt::Arr(transforms));
    Some(coord)
}

/// chartIndex：以指针 x 处的值为基准，把每条折线归一化（G2 用 normalizeY 的 basis 重绘），
/// y 定义域取 `[1/k, k]`，k 为各系列最大值与最小值之比的最大者。
///
/// 指针还没进来时以第一个 x 为基准（G2 渲染后先 `updateBasisByRerender([0, 0])`）。
pub(crate) fn chart_index_view(view: &ViewPrep, vi: usize, state: &ChartState) -> Option<ViewPrep> {
    if !view_enabled(view, "chartIndex") {
        return None;
    }
    let pointer = match state.chart_index {
        Some((v, _)) if v != vi => return None,
        other => other.map(|(_, f)| f),
    };
    let mi = view.marks.iter().position(|m| &*m.kind == "line")?;
    let mut out = view.clone();
    let mark = &mut out.marks[mi];
    let st = &mark.state;
    let (xc, yc) = (st.channel("x")?, st.channel("y")?);
    let focus = pointer.unwrap_or_else(|| {
        st.index
            .iter()
            .map(|&r| xc.column.num(r as usize))
            .filter(|x| x.is_finite())
            .fold(f64::INFINITY, f64::min)
    });
    let key = st.channel("series").or_else(|| st.channel("color"));
    let mut groups: Vec<(Arc<str>, Vec<u32>)> = Vec::new();
    for &r in &st.index {
        let k = key.map_or_else(|| Arc::from(""), |c| c.column.get(r as usize).to_key());
        match groups.iter_mut().find(|(g, _)| *g == k) {
            Some((_, rows)) => rows.push(r),
            None => groups.push((k, vec![r])),
        }
    }
    let mut ys: Vec<f64> = (0..st.data.len()).map(|r| yc.column.num(r)).collect();
    let mut k: f64 = 1.0;
    for (_, rows) in &groups {
        let Some(&basis_row) = rows.iter().min_by(|&&a, &&b| {
            (xc.column.num(a as usize) - focus)
                .abs()
                .total_cmp(&(xc.column.num(b as usize) - focus).abs())
        }) else {
            continue;
        };
        let basis = yc.column.num(basis_row as usize);
        if !(basis.is_finite() && basis != 0.0) {
            continue;
        }
        let (lo, hi) = rows
            .iter()
            .map(|&r| yc.column.num(r as usize))
            .filter(|v| v.is_finite() && *v > 0.0)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                (a.min(v), b.max(v))
            });
        if lo.is_finite() && hi.is_finite() {
            k = k.max(hi / lo);
        }
        for &r in rows {
            ys[r as usize] /= basis;
        }
    }
    let name = yc.name.clone();
    let field = yc.field.clone();
    mark.state.set_channel(crate::model::Channel {
        name,
        column: Arc::new(Column::Num(ys)),
        field,
        constant: false,
        visual: false,
    });
    let si = mark.scale_of.iter().find(|(n, _)| &**n == "y")?.1;
    let desc = &mut out.scales[si];
    desc.domain = Domain::Num(1.0 / k, k);
    let o = desc.opts.obj_mut();
    for key in ["domain", "domainMin", "domainMax", "zero"] {
        o.remove(key);
    }
    o.set("nice", Opt::Bool(false));
    if o.get("labelFormatter").is_none() {
        o.set("labelFormatter", Opt::from("~g"));
    }
    // tooltip 显示原值：变换过的列不再对应字段。
    Some(out)
}

#[cfg(test)]
#[path = "pointer_test.rs"]
mod tests;
