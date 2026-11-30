//! 分面网格（G2 `facetRect` / `repeatMatrix`）的像素布局。
//!
//! termchart 的 prepare 把分面展开成一个框架视图（`_facetFrame`：标题、图例）和每格一个视图
//! （`_facet`：行列、权重、行列标题）。G2 里框架是一个 `cell` mark：x / y 是分面值上的 band
//! 比例尺（`paddingInner: 0.1`、`paddingOuter: 0`，只有一个值时 `paddingInner: 0`），facetRect 的
//! 分面坐标轴在上方（x）和右侧（y），标题是字段名；每格放在框架绘图区里对应的 band 上，
//! `margin: 0`、`padding: 0`、有数据时 `frame: true`（主区域描边 1px #000），内层坐标轴只在
//! 最外侧的格子显示（由 prepare 处理）。

use egui::{Rect, pos2};
use std::sync::Arc;
use termchart::data::Value;
use termchart::model::ViewPrep;
use termchart::opts::Opt;
use termchart::scale::{Domain, Kind, ScaleDesc};

fn info(v: &ViewPrep) -> &Opt {
    v.opts.get("_facet")
}

fn count(v: &ViewPrep, k: &str) -> usize {
    info(v).get(k).num().unwrap_or(1.0).max(1.0) as usize
}

/// 某一维的分面值标签（按列 / 行下标），没有标题时为空。
fn titles(members: &[&ViewPrep], index_key: &str, n: usize, title_key: &str) -> Vec<String> {
    let mut out = vec![String::new(); n];
    for v in members {
        let o = info(v);
        let i = o.get(index_key).num().unwrap_or(0.0) as usize;
        if let (Some(t), Some(slot)) = (o.get(title_key).str(), out.get_mut(i)) {
            *slot = t.to_string();
        }
    }
    out
}

fn field(members: &[&ViewPrep], key: &str) -> Option<Arc<str>> {
    members
        .iter()
        .find_map(|v| info(v).get(key).str().map(Arc::from))
}

/// 框架视图：加上分面坐标轴（facetRect：列在上、行在右，标题为字段名）。
pub fn frame_view(view: &ViewPrep, members: &[&ViewPrep]) -> ViewPrep {
    let mut fv = view.clone();
    if let Some(o) = view.opts.get("_facetSpacing").as_obj() {
        for (k, v) in &o.0 {
            fv.opts.obj_mut().set(k, v.clone());
        }
    }
    let Some(first) = members.first() else {
        return fv;
    };
    let (cols, rows) = (count(first, "cols"), count(first, "rows"));
    let mut axis = Opt::obj();
    for (ch, n, idx, title_key, field_key, pos_key, default_pos, alt) in [
        (
            "x",
            cols,
            "col",
            "colTitle",
            "colField",
            "colTitlePos",
            "top",
            "bottom",
        ),
        (
            "y",
            rows,
            "row",
            "rowTitle",
            "rowField",
            "rowTitlePos",
            "right",
            "left",
        ),
    ] {
        let f = field(members, field_key);
        let labels = titles(members, idx, n, title_key);
        if labels.iter().all(String::is_empty) {
            continue;
        }
        let pos = if members
            .iter()
            .any(|v| info(v).get(pos_key).str() == Some(alt))
        {
            alt
        } else {
            default_pos
        };
        let key: Arc<str> = Arc::from(format!("{ch}@{pos}"));
        let mut opts = Opt::obj()
            .with("paddingOuter", 0.0)
            .with("paddingInner", if n > 1 { 0.1 } else { 0.0 });
        if ch == "y" {
            opts = opts.with("range", Opt::Arr(vec![Opt::from(0.0), Opt::from(1.0)]));
        }
        // shareSize：格子按数据量分宽高（[`cell_rects`]），行列标题也要对着加权后的格子
        // （G2 facetRect 的 `flex`），否则标签停在等分位置、与格子错开。
        let w = info(first).get(if ch == "x" {
            "colWeights"
        } else {
            "rowWeights"
        });
        if w.arr().len() == n && w.arr().iter().any(|v| v.num() != w.arr()[0].num()) {
            opts = opts.with("flex", w.clone());
        }
        fv.scales.push(ScaleDesc {
            name: Arc::from(ch),
            key: key.clone(),
            kind: Kind::Band,
            domain: Domain::Cat(labels.into_iter().map(Value::from).collect()),
            opts,
            fields: f.iter().cloned().collect(),
            temporal: false,
            pinned: Vec::new(),
            guide: Opt::Null,
        });
        axis.obj_mut().set(
            &key,
            Opt::obj()
                .with("position", pos)
                .with("title", f.as_deref().map_or(Opt::Bool(false), Opt::from)),
        );
    }
    if axis.as_obj().is_some_and(|o| !o.0.is_empty()) {
        fv.opts.obj_mut().set("axis", axis);
    }
    fv
}

/// 分成 `n` 段的 band（`paddingInner` 0.1、`paddingOuter` 0，按权重分宽度）：（起点，长度）。
fn bands(total: f32, weights: &[f64]) -> Vec<(f32, f32)> {
    let n = weights.len().max(1);
    if n == 1 {
        return vec![(0.0, total)];
    }
    let step = total / (n as f32 - 0.1);
    let gap = step * 0.1;
    let room = total - gap * (n as f32 - 1.0);
    let sum: f64 = weights.iter().sum::<f64>().max(1e-9);
    let mut at = 0.0;
    weights
        .iter()
        .map(|w| {
            let len = room * (*w / sum) as f32;
            let b = (at, len);
            at += len + gap;
            b
        })
        .collect()
}

/// 每一格的视图区域（= 绘图区，格子没有 margin / padding）。
pub fn cell_rects(members: &[(usize, &ViewPrep)], plot: Rect) -> Vec<(usize, Rect)> {
    let Some((_, first)) = members.first() else {
        return Vec::new();
    };
    let (cols, rows) = (count(first, "cols"), count(first, "rows"));
    let weights = |k: &str, n: usize| -> Vec<f64> {
        let w: Vec<f64> = info(first)
            .get(k)
            .arr()
            .iter()
            .map(|v| v.num().unwrap_or(1.0).max(1e-9))
            .collect();
        if w.len() == n { w } else { vec![1.0; n] }
    };
    let xs = bands(plot.width(), &weights("colWeights", cols));
    let ys = bands(plot.height(), &weights("rowWeights", rows));
    members
        .iter()
        .map(|(vi, v)| {
            let o = info(v);
            let c = (o.get("col").num().unwrap_or(0.0) as usize).min(cols - 1);
            let r = (o.get("row").num().unwrap_or(0.0) as usize).min(rows - 1);
            let (x, w) = xs[c];
            let (y, h) = ys[r];
            let min = pos2(plot.min.x + x, plot.min.y + y);
            (*vi, Rect::from_min_size(min, egui::vec2(w, h)))
        })
        .collect()
}

/// 嵌套分面的框架视图：放进外层格子时与格子视图一样 `margin: 0`、绘图区占满格子，行列标题
/// 坐标轴按 auto 量尺寸、画在格子外（G2 里内层分面的绘图区就是外层那一格，`sex` 这类标题
/// 离开标签一段距离，而不是挤在默认 45px 的组件里）。
/// `{margin: 16}` -> `{margin: 0, _facetCell: true}`。
pub fn nested_frame(view: &ViewPrep) -> ViewPrep {
    let mut fv = view.clone();
    let o = fv.opts.obj_mut();
    o.set("margin", Opt::from(0.0));
    o.set("_facetCell", Opt::Bool(true));
    fv
}

/// 格子视图：`margin: 0`、`padding: 0`（坐标轴按 auto 量尺寸、画在格子外，占框架的留白）。
pub fn cell_view(view: &ViewPrep) -> ViewPrep {
    let mut cv = view.clone();
    let o = cv.opts.obj_mut();
    o.set("margin", Opt::from(0.0));
    o.set("_facetCell", Opt::Bool(true));
    for k in [
        "padding",
        "marginLeft",
        "marginRight",
        "marginTop",
        "marginBottom",
        "paddingLeft",
        "paddingRight",
        "paddingTop",
        "paddingBottom",
    ] {
        o.remove(k);
    }
    cv
}

/// facetCircle 的一格（`_facetCircle: {index, count}`）：外圈视图（极坐标，x 是分面值上的 band，
/// `paddingInner 0.1`、`paddingOuter 0`）里第 `index` 个扇形的内切圆，取其内接正方形（G2
/// `subLayoutFacetCircle`）。
pub fn circle_cell(view: &ViewPrep, frame: &termchart::coord::Coordinate) -> Option<Rect> {
    let cell = view.opts.get("_facetCircle");
    let index = cell.get("index").num()?;
    let count = cell.get("count").num()?.max(1.0);
    let ((cx, cy), _) = frame.center();
    // x：band（paddingInner 0.1、paddingOuter 0）；y：只有一个值的 band，d3 的 step = 1 / max(1, n - 0.1)，
    // 所以扇形径向是 [0.05, 0.95]（不是整个半径）。
    let step = 1.0 / (count - 0.1).max(1.0);
    let band = step * 0.9;
    let x0 = index * step;
    let x1 = x0 + band;
    let dist = |p: (f64, f64)| (p.0 - cx).hypot(p.1 - cy);
    let (ya, yb) = (0.05, 0.95);
    let (y_in, y_out) = if dist(frame.map((x0, ya))) <= dist(frame.map((x0, yb))) {
        (ya, yb)
    } else {
        (yb, ya)
    };
    // G2 interval 的四个点：p0 / p1 外沿，p2 / p3 内沿（p3 与 p0 同在 x0 一侧）。
    let p0 = frame.map((x0, y_out));
    let p1 = frame.map((x1, y_out));
    let p2 = frame.map((x1, y_in));
    let p3 = frame.map((x0, y_in));
    let v0 = (p0.0 - p3.0, p0.1 - p3.1);
    let v1 = (p1.0 - p2.0, p1.1 - p2.1);
    let (l0, l1) = (v0.0.hypot(v0.1), v1.0.hypot(v1.1));
    if !(l0 > 1e-9 && l1 > 1e-9) {
        return None;
    }
    let cos = ((v0.0 * v1.0 + v0.1 * v1.1) / (l0 * l1)).clamp(-1.0, 1.0);
    let half = cos.acos() / 2.0;
    if half <= 1e-9 {
        return None;
    }
    // 扇形内切圆（G2 subLayoutFacetCircle 原样：从 p2 沿两边的角平分线走 d）。
    let t = 1.0 / half.sin();
    let ir = l0 / (1.0 + t);
    let d = ir * t;
    let (bx, by) = (v0.0 / l0 + v1.0 / l1, v0.1 / l0 + v1.1 / l1);
    let bl = bx.hypot(by).max(1e-12);
    let center = pos2((p2.0 + d * bx / bl) as f32, (p2.1 + d * by / bl) as f32);
    let side = (ir * std::f64::consts::SQRT_2) as f32;
    Some(Rect::from_center_size(center, egui::vec2(side, side)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facet_bands_leave_a_tenth_step_between_cells_and_none_outside() {
        let b = bands(290.0, &[1.0, 1.0, 1.0]);
        let step = 290.0 / 2.9;
        assert!((b[0].0 - 0.0).abs() < 1e-3);
        assert!((b[0].1 - step * 0.9).abs() < 1e-3);
        assert!((b[1].0 - step).abs() < 1e-3);
        assert!((b[2].0 + b[2].1 - 290.0).abs() < 1e-3);
        assert_eq!(bands(100.0, &[1.0]), vec![(0.0, 100.0)]);
    }

    #[test]
    fn facet_bands_split_by_weight() {
        let b = bands(210.0, &[1.0, 2.0]);
        assert!((b[1].1 / b[0].1 - 2.0).abs() < 1e-3);
        assert!((b[1].0 + b[1].1 - 210.0).abs() < 1e-3);
    }
}
