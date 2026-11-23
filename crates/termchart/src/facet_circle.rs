//! facetCircle 组合：按 `encode.position` 字段把数据切成若干份，每份一个视图，沿圆周排成一圈。
//!
//! 移植自 AntV G2（MIT）`src/composition/facetCircle.ts`。G2 用外圈的极坐标给每个分面分一个扇形，
//! 分面放在扇形的内切圆里（`subLayoutFacetCircle`），外圈 x 比例尺画 axisArc。
//! 终端版：prepare 时把节点改写成 spaceLayer（外圈视图 + 每个分面一个视图），
//! layout 时外圈视图先布局，分面再按它的坐标系计算扇形内切圆的外接矩形（[`place`]）。
//! 与 G2 的差别：分面取内切圆的外接正方形（G2 取内接正方形），终端格子太粗，要尽量大。

use crate::data::Value;
use crate::model::{Area, ViewPlan, ViewPrep};
use crate::opts::{Opt, table_of};
use crate::prepare::SpecError;
use std::sync::Arc;

/// 把 facetCircle 节点改写成 spaceLayer。
pub(crate) fn rewrite(node: &Opt, data: &Opt, path: &str) -> Result<Opt, SpecError> {
    let table = table_of(data).ok_or_else(|| SpecError {
        path: format!("{path}.data"),
        message: "facetCircle 需要数据".into(),
    })?;
    let field = node.at("encode.position").str().ok_or_else(|| SpecError {
        path: format!("{path}.encode.position"),
        message: "facetCircle 需要 encode.position 字段".into(),
    })?;
    let mut distinct = crate::data::Distinct::default();
    for r in 0..table.len() {
        distinct.insert(table.get(r, field));
    }
    // 每个扇形一个视图：与 facetRect 一样最多 1024 个。
    let mut values = distinct.values;
    values.truncate(1024);
    // 一遍扫描按值分桶（每个扇形不再各扫一遍数据）。
    let mut buckets: std::collections::HashMap<crate::data::ValueKey, Vec<u32>> =
        std::collections::HashMap::new();
    for r in 0..table.len() {
        if let Some(k) = table.get(r, field).hash_key() {
            buckets.entry(k).or_default().push(r as u32);
        }
    }
    let n = values.len();
    let child = node
        .get("children")
        .arr()
        .first()
        .cloned()
        .unwrap_or_default();
    // 外圈：极坐标 + 只有 x 的 axisX（扇形标签），以及按子 mark 颜色字段的图例。
    let mut frame_children = vec![
        Opt::obj()
            .with("type", "axisX")
            .with("title", false)
            .with("grid", false),
    ];
    if let Some(color) = child.at("encode.color").str() {
        frame_children.push(
            Opt::obj()
                .with("type", "legends")
                .with("data", Opt::Table(table.clone()))
                .with("encode", Opt::obj().with("color", color)),
        );
    }
    let mut frame = Opt::obj()
        .with("type", "view")
        .with("_facetCircleFrame", true)
        .with("coordinate", Opt::obj().with("type", "polar"))
        .with(
            "scale",
            Opt::obj().with(
                "x",
                Opt::obj()
                    .with("type", "band")
                    .with("domain", Opt::Arr(values.iter().map(value_opt).collect()))
                    .with("paddingInner", 0.1)
                    .with("paddingOuter", 0.0),
            ),
        )
        .with("children", Opt::Arr(frame_children));
    for key in ["title", "theme", "padding", "legend"] {
        if !node.get(key).is_null() {
            frame.obj_mut().set(key, node.get(key).clone());
        }
    }
    let mut layers = vec![frame];
    for (i, v) in values.iter().enumerate() {
        let rows: Vec<u32> = v
            .hash_key()
            .and_then(|k| buckets.get(&k).cloned())
            .unwrap_or_default();
        let mut mark = child.clone();
        // 分面继承 facetCircle 的比例尺选项。
        let o = mark.obj_mut();
        o.set("data", Opt::Table(Arc::new(table.take(&rows))));
        if !node.get("scale").is_null() {
            o.set("scale", node.get("scale").merged(child.get("scale")));
        }
        let mut view = Opt::obj()
            .with("type", "view")
            .with("facet", true)
            .with("_facetCircle", Opt::obj().with("index", i).with("count", n))
            .with("axis", false)
            .with("legend", false)
            .with("children", Opt::Arr(vec![mark]));
        // 分面沿用子节点的坐标系（G2：没写时是直角坐标，每格一组柱子）。
        let coord = child.get("coordinate");
        if !coord.is_null() {
            view.obj_mut().set("coordinate", coord.clone());
        }
        if !node.get("theme").is_null() {
            view.obj_mut().set("theme", node.get("theme").clone());
        }
        layers.push(view);
    }
    Ok(Opt::obj()
        .with("type", "spaceLayer")
        .with("children", Opt::Arr(layers)))
}

pub(crate) fn value_opt(v: &Value) -> Opt {
    match v {
        Value::Num(n) => Opt::from(*n),
        Value::Bool(b) => Opt::from(*b),
        Value::Null => Opt::Null,
        other => Opt::from(other.to_string()),
    }
}

/// 分面视图：按最近的外圈视图的极坐标计算所在扇形的内切圆，返回放好位置的视图。
pub(crate) fn place(
    view: &ViewPrep,
    before: &[ViewPrep],
    plans: &[ViewPlan],
    w: u16,
    h: u16,
    aspect: f64,
) -> Option<ViewPrep> {
    let cell = view.opts.get("_facetCircle");
    let index = cell.get("index").num()?;
    let count = cell.get("count").num()?.max(1.0);
    let frame = before
        .iter()
        .rposition(|v| v.opts.get("_facetCircleFrame").bool() == Some(true))?;
    let coord = &plans.get(frame)?.coord;
    let ((cx, cy), radius) = coord.center();
    // 扇形张角（band 的 paddingInner 0.1）与内切圆半径：r = R·sin(θ/2) / (1 + sin(θ/2))。
    let half = std::f64::consts::PI * 0.9 / count;
    let sin = half.sin();
    let ir = radius * sin / (1.0 + sin);
    let (mx, my) = coord.map(((index + 0.5) / count, 0.0));
    // 视觉空间（行高按宽高比换算）里沿扇形中线从圆心走 R - r。
    let (dx, dy) = (mx - cx, (my - cy) / aspect);
    let len = (dx * dx + dy * dy).sqrt().max(1e-9);
    let k = (radius - ir) / len;
    let (ccx, ccy) = (cx + dx * k, cy + dy * k * aspect);
    let (rw, rh) = (2.0 * ir, 2.0 * ir * aspect);
    let (w, h) = (f64::from(w), f64::from(h));
    let mut out = view.clone();
    out.area = Area {
        x: (ccx - rw / 2.0) / w,
        y: (ccy - rh / 2.0) / h,
        w: rw / w,
        h: rh / h,
    };
    Some(out)
}
