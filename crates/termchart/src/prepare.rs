//! prepare 阶段（与尺寸无关，可在后台线程执行）：spec → 组合展开 → 数据变换 → mark 变换 →
//! 通道提取 → 按 scaleKey 分组推断比例尺。对应 G2 `plot.ts` 的 `initializeView` 前半段。

use crate::data::{Column, Row, Table, Value};
use crate::expr::{Expr, RowScope};
use crate::mark::Registry;
use crate::model::{Area, Channel, MarkPrep, MarkState, Prepared, ViewPrep};
use crate::opt;
use crate::opts::{Opt, table_of};
use crate::scale::{DomainBuilder, Kind, infer_kind};
use crate::theme::Theme;
use crate::transform;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

/// spec 错误：带 JSON 路径。
#[derive(Debug, Clone, PartialEq)]
pub struct SpecError {
    /// 出错位置，例如 `$.children[0].encode.y`。
    pub path: String,
    /// 说明。
    pub message: String,
}

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

impl std::error::Error for SpecError {}

fn err(path: &str, message: impl Into<String>) -> SpecError {
    SpecError {
        path: path.to_string(),
        message: message.into(),
    }
}

/// 表达式解析错误：带上表达式原文，方便对照字符位置。
fn expr_err(path: &str, src: &str, e: &crate::expr::ExprError) -> SpecError {
    err(path, format!("{e}；表达式：{src}"))
}

/// 展开后的标准视图（尚未处理 mark）。
struct StdView {
    opts: Opt,
    marks: Vec<(Opt, String)>,
    area: Area,
}

// 末尾的 margin*、inset* 只有像素后端（eguichart）读，终端布局不用。
const VIEW_KEYS: [&str; 28] = [
    "viewStyle",
    "slider",
    "scrollbar",
    "coordinate",
    "axis",
    "legend",
    "title",
    "interaction",
    "theme",
    "padding",
    "paddingTop",
    "paddingBottom",
    "paddingLeft",
    "paddingRight",
    "labelTransform",
    "tooltip",
    "frame",
    "inset",
    "terminal",
    "margin",
    "marginTop",
    "marginBottom",
    "marginLeft",
    "marginRight",
    "insetTop",
    "insetBottom",
    "insetLeft",
    "insetRight",
];

/// 合并 data：子节点没有 data 时继承父节点的。
/// 子节点的 data 只有 `{transform}`（没有 value）时，沿用父节点的数据再追加这些变换（G2 mergeData）。
fn merge_data(child: &Opt, parent: &Opt) -> Opt {
    if child.is_null() {
        return parent.clone();
    }
    let transform_only = child.as_obj().is_some()
        && child.get("value").is_null()
        && !child.get("transform").is_null()
        && !parent.is_null();
    if !transform_only {
        return child.clone();
    }
    let mut merged = match parent {
        Opt::Obj(_) if !parent.get("value").is_null() => parent.clone(),
        other => opt! {"type" => "inline"}.with("value", other.clone()),
    };
    let mut transforms = merged.get("transform").arr().to_vec();
    transforms.extend(child.get("transform").arr().iter().cloned());
    merged.obj_mut().set("transform", Opt::Arr(transforms));
    merged
}

/// 坐标轴通道与图例通道（G2 `addGuideToScale`）。
/// facetRect 最多多少个格（每格一个视图）。
const MAX_FACET_CELLS: usize = 1024;

const AXIS_CHANNELS: [&str; 2] = ["x", "y"];
const LEGEND_CHANNELS: [&str; 4] = ["color", "size", "shape", "opacity"];

/// 显式 `null` 的组件选项按 G2 当作关闭：`axis: null`、`legend: null`、`axis.y: null`、
/// `axis.y.title: null`、`axis.y.grid: null`、`title: null`、`tooltip: null` 统一改成 `false`，
/// 之后的合并（`Opt::merge` 跳过 `Null`）就不会把它们当成缺省。
pub(crate) fn normalize_guides(o: &mut Opt) {
    let Some(obj) = o.as_obj() else { return };
    let explicit_null = |k: &str| matches!(obj.get(k), Some(Opt::Null));
    let off: Vec<&str> = ["axis", "legend", "title", "tooltip", "slider", "scrollbar"]
        .into_iter()
        .filter(|k| explicit_null(k))
        .collect();
    let o = o.obj_mut();
    for k in off {
        o.set(k, Opt::Bool(false));
    }
    for k in ["axis", "legend"] {
        let Some(Opt::Obj(guides)) = o.get(k).cloned() else {
            continue;
        };
        let mut guides = Opt::Obj(guides);
        let entries: Vec<String> = guides
            .as_obj()
            .map(|g| g.iter().map(|(k, _)| k.to_string()).collect())
            .unwrap_or_default();
        // 子选项里的 null 也是关闭；`axis.x` 是数组（一个比例尺多条坐标轴）时逐条处理。
        let fix_entry = |entry: Opt| -> Opt {
            match entry {
                Opt::Null => Opt::Bool(false),
                Opt::Obj(_) => {
                    let mut e = entry;
                    for sub in ["title", "grid", "line", "tick", "label"] {
                        if matches!(e.as_obj().and_then(|x| x.get(sub)), Some(Opt::Null)) {
                            e.obj_mut().set(sub, Opt::Bool(false));
                        }
                    }
                    e
                }
                other => other,
            }
        };
        for ch in entries {
            let entry = guides.get(&ch).clone();
            let fixed = match entry {
                Opt::Arr(items) => Opt::Arr(items.into_iter().map(fix_entry).collect()),
                other => fix_entry(other),
            };
            guides.obj_mut().set(&ch, fixed);
        }
        o.set(k, guides);
    }
}

/// G2 的组件选项按通道合并（`addGuideToScale` 之后 deepMix）：`false` 关闭该通道，
/// 对象在已关闭的通道上重新打开，缺省不改变。整体 `false` 关闭 `channels` 里的全部通道。
pub(crate) fn merge_guides(base: &Opt, over: &Opt, channels: &[&str]) -> Opt {
    match over {
        Opt::Null => base.clone(),
        Opt::Bool(false) => {
            // 整体关闭：保留 base 里非通道键（例如组件坐标轴 `y@right`）的设置。
            let mut out = Opt::obj();
            if let Some(b) = base.as_obj() {
                for (k, v) in b.iter() {
                    if !channels.contains(&k) {
                        out.obj_mut().set(k, v.clone());
                    }
                }
            }
            for ch in channels {
                out.obj_mut().set(ch, Opt::Bool(false));
            }
            out
        }
        Opt::Bool(true) => {
            let mut out = if base.is_false() {
                Opt::obj()
            } else {
                base.clone()
            };
            for ch in channels {
                if out.get(ch).is_false() {
                    out.obj_mut().set(ch, Opt::obj());
                }
            }
            out
        }
        Opt::Obj(o) => {
            let mut out = if base.is_false() {
                let mut off = Opt::obj();
                for ch in channels {
                    off.obj_mut().set(ch, Opt::Bool(false));
                }
                off
            } else if base.as_obj().is_some() {
                base.clone()
            } else {
                Opt::obj()
            };
            for (k, v) in o.iter() {
                let cur = out.get(k).clone();
                let next = match v {
                    Opt::Null => continue,
                    Opt::Bool(false) => Opt::Bool(false),
                    Opt::Bool(true) if cur.is_false() => Opt::obj(),
                    Opt::Bool(true) => cur,
                    _ if cur.is_false() || cur.is_null() => v.clone(),
                    _ => cur.merged(v),
                };
                out.obj_mut().set(k, next);
            }
            out
        }
        other => other.clone(),
    }
}

/// G2 View：把视图级的 data/scale/encode/transform/axis/legend 下发给子 mark。
fn inherit(view: &Opt, child: &Opt) -> Opt {
    let mut mark = child.clone();
    normalize_guides(&mut mark);
    let o = mark.obj_mut();
    o.set("data", merge_data(child.get("data"), view.get("data")));
    o.set("scale", view.get("scale").merged(child.get("scale")));
    o.set("encode", view.get("encode").merged(child.get("encode")));
    let mut transforms = view.get("transform").arr().to_vec();
    transforms.extend(child.get("transform").arr().iter().cloned());
    o.set("transform", Opt::Arr(transforms));
    // 只取组件选项规范化（视图可能带着大块内联数据，不整体克隆）。
    let mut guides = Opt::obj();
    for k in ["axis", "legend"] {
        if let Some(v) = view.as_obj().and_then(|o| o.get(k)) {
            guides.obj_mut().set(k, v.clone());
        }
    }
    normalize_guides(&mut guides);
    let axis = merge_guides(guides.get("axis"), mark.get("axis"), &AXIS_CHANNELS);
    let legend = merge_guides(guides.get("legend"), mark.get("legend"), &LEGEND_CHANNELS);
    let o = mark.obj_mut();
    o.set("axis", axis);
    o.set("legend", legend);
    mark
}

/// 组合展开（G2 composition）。
fn expand(
    node: &Opt,
    area: Area,
    data: &Opt,
    path: &str,
    registry: &Registry,
    out: &mut Vec<StdView>,
) -> Result<(), SpecError> {
    let ty = node
        .get("type")
        .str()
        .unwrap_or(if node.get("children").arr().is_empty() {
            ""
        } else {
            "view"
        });
    if crate::geo::is_composition(ty) {
        let view = crate::geo::to_view(node, data, path)?;
        return expand(&view, area, data, path, registry, out);
    }
    let data = merge_data(node.get("data"), data);
    if registry.has(ty) {
        let mut mark = node.clone();
        normalize_guides(&mut mark);
        mark.obj_mut().set("data", data.clone());
        let mut view = Opt::obj();
        for key in VIEW_KEYS {
            // 组件 mark 的 title 属于坐标轴或图例。
            if !mark.get(key).is_null() && !(key == "title" && crate::mark::is_component(ty)) {
                view.obj_mut().set(key, mark.get(key).clone());
            }
        }
        out.push(StdView {
            opts: view,
            marks: vec![(mark, path.to_string())],
            area,
        });
        return Ok(());
    }
    let children = node.get("children").arr();
    match ty {
        "view" => {
            let mut view = node.clone();
            view.obj_mut().set("data", data.clone());
            let mut marks = Vec::new();
            for (i, child) in children.iter().enumerate() {
                let child_path = format!("{path}.children[{i}]");
                let child_type = child.get("type").str().unwrap_or("");
                if registry.has(child_type) {
                    marks.push((inherit(&view, child), child_path));
                } else if child_type == "view"
                    || crate::geo::is_composition(child_type)
                    || !child.get("children").arr().is_empty()
                {
                    // 嵌套视图：与 spaceLayer 一样叠在同一区域。
                    let nested = inherit(&view, child);
                    expand(&nested, area, &data, &child_path, registry, out)?;
                } else if child_type.is_empty() {
                    return Err(missing_type(&child_path));
                } else {
                    return Err(crate::check::unknown_type(
                        &format!("{child_path}.type"),
                        child_type,
                        registry,
                    ));
                }
            }
            let mut opts = view;
            opts.obj_mut().remove("children");
            // 视图（复合节点）的 `style` 就是视图区域样式（G2 plot.ts `bubbleOptions`：
            // `style: viewStyle`，优先于子 mark 的 `viewStyle`）：`plotFill`、`mainStroke` 等。
            if let Some(style) = node.get("style").as_obj().filter(|o| !o.0.is_empty()) {
                let mut vs = opts.get("viewStyle").clone();
                if !matches!(vs, Opt::Obj(_)) {
                    vs = Opt::obj();
                }
                vs.merge(&Opt::Obj(style.clone()));
                opts.obj_mut().set("viewStyle", vs);
            }
            out.push(StdView { opts, marks, area });
        }
        "spaceLayer" => {
            // 子节点的 x / y / width / height（像素）按父节点的像素尺寸（默认 G2 画布 640×480）
            // 换算成比例：终端尺寸各不相同，按比例放比按每格像素数放更稳。
            let pw = node.get("width").num().unwrap_or(640.0).max(1.0);
            let ph = node.get("height").num().unwrap_or(480.0).max(1.0);
            for (i, child) in children.iter().enumerate() {
                let px = |k: &str| child.get(k).num();
                let sub = if ["x", "y", "width", "height"]
                    .iter()
                    .any(|k| px(k).is_some())
                {
                    let x = (px("x").unwrap_or(0.0) / pw).clamp(0.0, 1.0);
                    let y = (px("y").unwrap_or(0.0) / ph).clamp(0.0, 1.0);
                    let w = px("width").map_or(1.0 - x, |v| v / pw).clamp(0.0, 1.0 - x);
                    let h = px("height").map_or(1.0 - y, |v| v / ph).clamp(0.0, 1.0 - y);
                    area.sub(x, y, w, h)
                } else {
                    area
                };
                expand(
                    child,
                    sub,
                    &data,
                    &format!("{path}.children[{i}]"),
                    registry,
                    out,
                )?;
            }
        }
        "spaceFlex" => {
            let column = node.get("direction").str() == Some("col");
            let ratios: Vec<f64> = match node.get("ratio").arr() {
                r if r.len() == children.len() => {
                    r.iter().map(|v| v.num().unwrap_or(1.0)).collect()
                }
                _ => vec![1.0; children.len()],
            };
            let total: f64 = ratios.iter().sum::<f64>().max(1e-9);
            let mut start = 0.0;
            for (i, (child, ratio)) in children.iter().zip(&ratios).enumerate() {
                let share = ratio / total;
                let sub = if column {
                    area.sub(0.0, start, 1.0, share)
                } else {
                    area.sub(start, 0.0, share, 1.0)
                };
                start += share;
                expand(
                    child,
                    sub,
                    &data,
                    &format!("{path}.children[{i}]"),
                    registry,
                    out,
                )?;
            }
        }
        "facetRect" => facet_rect(node, area, &data, path, registry, out)?,
        "repeatMatrix" => repeat_matrix(node, area, &data, path, registry, out)?,
        "facetCircle" => {
            let layered = crate::facet_circle::rewrite(node, &data, path)?;
            expand(&layered, area, &data, path, registry, out)?;
        }
        // 静态展开只取第一个关键帧；播放由 `Chart` 的关键帧时钟负责（见 `keyframe` 模块）。
        "timingKeyframe" => {
            if let Some(first) = crate::keyframe::Timeline::frame_spec(node, 0) {
                expand(
                    &first,
                    area,
                    &data,
                    &format!("{path}.children[0]"),
                    registry,
                    out,
                )?;
            }
        }
        "" => return Err(missing_type(path)),
        other => {
            return Err(crate::check::unknown_type(
                &format!("{path}.type"),
                other,
                registry,
            ));
        }
    }
    Ok(())
}

/// 节点缺少 `type`。
fn missing_type(path: &str) -> SpecError {
    err(
        &format!("{path}.type"),
        "缺少 type；期望 mark 名（interval、line、area、point、text、cell…）或组合（view、spaceLayer、spaceFlex、facetRect…）",
    )
}

/// 分面类组合（facetRect、repeatMatrix）的框架视图：整体的标题与图例（G2 `inferColor`：
/// 颜色编码取子节点里最后出现的那个，图例只画一次）。返回整体的颜色定义域（子 mark 用它，
/// 保证各格的颜色与图例一致）。
fn facet_frame(
    node: &Opt,
    table: &Arc<Table>,
    group: usize,
    area: Area,
    path: &str,
    registry: &Registry,
    out: &mut Vec<StdView>,
) -> Result<Option<Opt>, SpecError> {
    let children = node.get("children").arr();
    // ---- 整个分面共用的颜色（G2 inferColor）----
    let mut color_encode = node.at("encode.color").clone();
    let mut color_scale = node.at("scale.color").clone();
    let mut legend_color = Opt::Null;
    let mut queue: Vec<&Opt> = children.iter().collect();
    while !queue.is_empty() {
        let n = queue.remove(0);
        if !n.at("encode.color").is_null() {
            color_encode = n.at("encode.color").clone();
        }
        if !n.at("scale.color").is_null() {
            color_scale = color_scale.merged(n.at("scale.color"));
        }
        if !n.at("legend.color").is_null() {
            legend_color = n.at("legend.color").clone();
        }
        queue.extend(n.get("children").arr());
    }
    let color_field = color_encode
        .str()
        .filter(|f| table.column(f).is_some())
        .map(str::to_string);
    let identity = color_scale.get("type").str() == Some("identity");
    // 回调 / 表达式的颜色编码（G2 `typeof encodeColor === 'function'`）：在整份数据上求值。
    let color_values: Option<Arc<Column>> =
        if color_field.is_none() && !identity && !matches!(color_encode, Opt::Null | Opt::Str(_)) {
            resolve_encode(
                "color",
                &color_encode,
                table,
                &format!("{path}.encode.color"),
            )
            .ok()
            .flatten()
            .filter(|c| !c.constant && !c.visual && c.field.is_none())
            .map(|c| c.column)
        } else {
            None
        };
    let color_domain: Option<Opt> = if !color_scale.get("domain").is_null() {
        Some(color_scale.get("domain").clone())
    } else if color_values.is_some() || color_field.is_some() && !identity {
        let mut distinct = crate::data::Distinct::default();
        for r in 0..table.len() {
            let v = match (&color_values, color_field.as_deref()) {
                (Some(c), _) => c.get(r),
                (None, Some(f)) => table.get(r, f),
                (None, None) => Value::Null,
            };
            if !v.is_null() {
                distinct.insert(v);
            }
        }
        let seen = distinct.values;
        // G2：字段时全是数才算连续；回调时有一个数就取范围（`values.some(d => typeof d === 'number')`）。
        let numeric = if color_values.is_some() {
            seen.iter().any(|v| matches!(v, Value::Num(_)))
        } else {
            seen.iter().all(|v| matches!(v, Value::Num(_)))
        };
        Some(if numeric && !seen.is_empty() {
            let (lo, hi) = seen
                .iter()
                .filter_map(Value::as_f64)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
                    (a.min(v), b.max(v))
                });
            Opt::Arr(vec![Opt::from(lo), Opt::from(hi)])
        } else {
            Opt::Arr(seen.iter().map(crate::facet_circle::value_opt).collect())
        })
    } else {
        None
    };
    // ---- 框架视图：标题 + 图例 ----
    let legend_off = matches!(
        node.as_obj().and_then(|o| o.get("legend")),
        Some(Opt::Null | Opt::Bool(false))
    );
    let mut frame_children = Vec::new();
    let legend_encode = match color_field.as_deref() {
        Some(f) => Some(Opt::from(f)),
        None => color_values.as_ref().map(|_| color_encode.clone()),
    };
    if let Some(enc) = legend_encode.filter(|_| !legend_off && !identity) {
        let mut scale = color_scale.clone();
        if let Some(d) = &color_domain {
            scale.obj_mut().set("domain", d.clone());
        }
        let mut legends = Opt::obj()
            .with("type", "legends")
            .with("data", Opt::Table(table.clone()))
            .with("encode", Opt::obj().with("color", enc));
        if scale.as_obj().is_some() {
            legends = legends.with("scale", Opt::obj().with("color", scale));
        }
        frame_children.push(legends);
    }
    let mut frame = Opt::obj()
        .with("type", "view")
        .with("_facetFrame", group)
        .with("children", Opt::Arr(frame_children));
    for key in ["title", "theme"] {
        if !node.get(key).is_null() {
            frame.obj_mut().set(key, node.get(key).clone());
        }
    }
    // 分面自己的 margin / padding：终端布局不用（它按格对齐），像素后端照 G2 用在框架视图上。
    let mut spacing = Opt::obj();
    for key in [
        "margin",
        "marginTop",
        "marginBottom",
        "marginLeft",
        "marginRight",
        "padding",
        "paddingTop",
        "paddingBottom",
        "paddingLeft",
        "paddingRight",
    ] {
        if !node.get(key).is_null() {
            spacing.obj_mut().set(key, node.get(key).clone());
        }
    }
    if spacing.as_obj().is_some_and(|o| !o.0.is_empty()) {
        frame.obj_mut().set("_facetSpacing", spacing);
    }
    let mut legend = node.get("legend").clone();
    if !legend_off && !legend_color.is_null() && legend.get("color").is_null() {
        legend.obj_mut().set("color", legend_color);
    }
    if !legend.is_null() {
        frame.obj_mut().set("legend", legend);
    }
    if !node.get("_facetParent").is_null() {
        frame
            .obj_mut()
            .set("_facetParent", node.get("_facetParent").clone());
    }
    expand(&frame, area, &Opt::Null, path, registry, out)?;
    Ok(color_domain)
}

/// 分面（G2 `facetRect`）：按 encode.x / encode.y 字段把数据切成网格。
///
/// 展开成：
/// - 一个框架视图（`_facetFrame`）：整个分面的标题和图例（G2 `inferColor`：颜色编码取子节点里
///   最后出现的那个，图例只画一次，按 `legend.color.position` 放）；
/// - 每格一个视图（`_facet`：分组、行列、列标题、行标题、行列权重），包含**全部**子 mark。
///   位置比例尺在同组分面之间同步（[`sync_facet_scales`]，`scale.y.facet: false` 的不同步），
///   绘图区在 layout 时按网格对齐（`layout::facet_plots`）。
///
/// 分面自己的 `scale.x` / `scale.y` 描述的是行列（定义域决定顺序），不会传给子 mark；
/// `scale.color` 等其他比例尺选项会传下去。嵌套的 facetRect 放进外层格子（`_facetParent`）。
fn facet_rect(
    node: &Opt,
    area: Area,
    data: &Opt,
    path: &str,
    registry: &Registry,
    out: &mut Vec<StdView>,
) -> Result<(), SpecError> {
    let mut table =
        table_of(data).ok_or_else(|| err(&format!("{path}.data"), "facetRect 需要数据"))?;
    for (i, t) in data.get("transform").arr().iter().enumerate() {
        table = data_transform(table, t, &format!("{path}.data.transform[{i}]"))?;
    }
    let fx = node.at("encode.x").str();
    let fy = node.at("encode.y").str();
    let values = |field: Option<&str>, channel: &str| -> Vec<Value> {
        let Some(f) = field else {
            return vec![Value::Null];
        };
        let explicit = node.at("scale").get(channel).get("domain").arr();
        if !explicit.is_empty() {
            return explicit.iter().map(Opt::to_value).collect();
        }
        let mut seen = crate::data::Distinct::default();
        for r in 0..table.len() {
            seen.insert(table.get(r, f));
        }
        seen.values
    };
    let (mut xs, mut ys) = (values(fx, "x"), values(fy, "y"));
    // 分面格数有上限：每个格是一个视图（各自布局），`encode.x` 指向几万个不同值的字段时只取前面的。
    xs.truncate(MAX_FACET_CELLS);
    ys.truncate((MAX_FACET_CELLS / xs.len().max(1)).max(1));
    // 一遍扫描把行按（列值, 行值）分桶：每个格不再各扫一遍数据。
    let key_of = |field: Option<&str>, r: usize| -> Option<Option<crate::data::ValueKey>> {
        match field {
            None => Some(None),
            Some(f) => table.get(r, f).hash_key().map(Some),
        }
    };
    type CellKey = (Option<crate::data::ValueKey>, Option<crate::data::ValueKey>);
    let mut buckets: HashMap<CellKey, Vec<u32>> = HashMap::new();
    let mut col_counts: HashMap<Option<crate::data::ValueKey>, usize> = HashMap::new();
    let mut row_counts: HashMap<Option<crate::data::ValueKey>, usize> = HashMap::new();
    for r in 0..table.len() {
        let (kx, ky) = (key_of(fx, r), key_of(fy, r));
        if let Some(kx) = &kx {
            *col_counts.entry(kx.clone()).or_default() += 1;
        }
        if let Some(ky) = &ky {
            *row_counts.entry(ky.clone()).or_default() += 1;
        }
        if let (Some(kx), Some(ky)) = (kx, ky) {
            buckets.entry((kx, ky)).or_default().push(r as u32);
        }
    }
    // 格里的值对应的键（没有字段时恒为 `None`；NaN 不匹配任何行）。
    let cell_key = |field: Option<&str>, v: &Value| -> Option<Option<crate::data::ValueKey>> {
        match field {
            None => Some(None),
            Some(_) => v.hash_key().map(Some),
        }
    };
    let children = node.get("children").arr();
    let group = out.len();
    // 分面自己的 axis：false 时不画行列标题（G2 的行列标题是分面 cell 的坐标轴）。
    let mut node_axis = node.get("axis").clone();
    if matches!(node.as_obj().and_then(|o| o.get("axis")), Some(Opt::Null)) {
        node_axis = Opt::Bool(false);
    }
    // `label: false`：嵌套分面不在外层网格边上的格子（见下面子分面的 axis），行列值不画。
    let titles_off = |ch: &str| {
        node_axis.is_false()
            || node_axis.get(ch).is_false()
            || node_axis.get(ch).get("label").is_false()
    };
    let color_domain = facet_frame(node, &table, group, area, path, registry, out)?;
    // ---- 行列（shareSize：按每行 / 列的数据量分配宽高）----
    let share_size = node.get("shareSize").bool() == Some(true);
    let weights = |vals: &[Value],
                   field: Option<&str>,
                   counts: &HashMap<Option<crate::data::ValueKey>, usize>|
     -> Vec<Opt> {
        vals.iter()
            .map(|v| {
                let n = match field {
                    Some(_) if share_size => cell_key(field, v)
                        .and_then(|k| counts.get(&k))
                        .copied()
                        .unwrap_or(0) as f64,
                    _ => 1.0,
                };
                Opt::from(n.max(1.0))
            })
            .collect()
    };
    let (col_weights, row_weights) = (weights(&xs, fx, &col_counts), weights(&ys, fy, &row_counts));
    let cell_rows = |xv: &Value, yv: &Value| -> Vec<u32> {
        match (cell_key(fx, xv), cell_key(fy, yv)) {
            (Some(kx), Some(ky)) => buckets.get(&(kx, ky)).cloned().unwrap_or_default(),
            _ => Vec::new(),
        }
    };
    let max_rows = if node.get("shareData").bool() == Some(true) {
        ys.iter()
            .flat_map(|yv| xs.iter().map(move |xv| (xv, yv)))
            .map(|(xv, yv)| cell_rows(xv, yv).len())
            .max()
    } else {
        None
    };
    // 传给子 mark 的比例尺选项：去掉描述行列的 x / y。
    let mut child_scale = node.get("scale").clone();
    if let Some(o) = child_scale.as_obj() {
        let kept: Vec<(Arc<str>, Opt)> =
            o.0.iter()
                .filter(|(k, _)| !matches!(&**k, "x" | "y"))
                .cloned()
                .collect();
        child_scale = Opt::Obj(crate::opts::Obj(kept));
    }
    let (nx, ny) = (xs.len(), ys.len());
    for (j, yv) in ys.iter().enumerate() {
        for (i, xv) in xs.iter().enumerate() {
            let sub = Arc::new(table.take(&cell_rows(xv, yv)));
            let cell_path = format!("{path}.children");
            let mut info = Opt::obj()
                .with("group", group)
                .with("col", i)
                .with("row", j)
                .with("cols", nx)
                .with("rows", ny)
                .with("colWeights", Opt::Arr(col_weights.clone()))
                .with("rowWeights", Opt::Arr(row_weights.clone()));
            // 行列标题的位置与格式：分面自己的 axis.x / axis.y（G2 里它们是分面 cell 的坐标轴，
            // 默认列标题在上、行标题在右）。
            let title_of = |ch: &str, v: &Value| -> String {
                crate::scale::parse_formatter(node_axis.get(ch).get("labelFormatter"))
                    .and_then(|f| f.apply(v, 0))
                    // 空值也是一个分面（G2 的标题是 `String(null)`）。
                    .unwrap_or_else(|| {
                        if v.is_null() {
                            "null".into()
                        } else {
                            v.to_string()
                        }
                    })
            };
            let col_bottom = node_axis.get("x").get("position").str() == Some("bottom");
            let row_left = node_axis.get("y").get("position").str() == Some("left");
            if fx.is_some() && !titles_off("x") && j == if col_bottom { ny - 1 } else { 0 } {
                info = info.with("colTitle", title_of("x", xv));
                if let Some(f) = fx.filter(|_| !node_axis.get("x").get("title").is_false()) {
                    // 像素后端的分面坐标轴标题（G2：分面 x 比例尺的字段名）。
                    info = info.with("colField", f);
                }
                if col_bottom {
                    info = info.with("colTitlePos", "bottom");
                }
            }
            if fy.is_some() && !titles_off("y") && i == if row_left { 0 } else { nx - 1 } {
                info = info.with("rowTitle", title_of("y", yv));
                if let Some(f) = fy.filter(|_| !node_axis.get("y").get("title").is_false()) {
                    info = info.with("rowField", f);
                }
                if row_left {
                    info = info.with("rowTitlePos", "left");
                }
            }
            // 子节点：mark 与普通 view 摊平进这一格；facetRect 等组合嵌套到这一格里。
            let mut marks: Vec<Opt> = Vec::new();
            let mut nested: Vec<Opt> = Vec::new();
            let mut cell_view = Opt::obj();
            let adapt = |c: &Opt| -> Opt {
                let mut c = c.clone();
                normalize_guides(&mut c);
                let in_facet = c.get("facet").bool() != Some(false);
                if c.get("data").is_null() {
                    let d = if in_facet || sub.is_empty() {
                        sub.clone()
                    } else {
                        table.clone()
                    };
                    c.obj_mut().set("data", Opt::Table(d));
                }
                let mut scale = child_scale.merged(c.get("scale"));
                if let Some(d) = &color_domain
                    && scale.get("color").get("type").str() != Some("identity")
                {
                    let mut sc = scale.get("color").clone();
                    sc.obj_mut().set("domain", d.clone());
                    scale.obj_mut().set("color", sc);
                }
                if scale.as_obj().is_some() {
                    c.obj_mut().set("scale", scale);
                }
                c.obj_mut().set("legend", Opt::Bool(false));
                c
            };
            // mark 上的 `frame`：G2 每个子 mark 自己画格子边框，全部 `frame: false` 时格子才没有边框。
            let mut mark_children = children
                .iter()
                .filter(|c| registry.has(c.get("type").str().unwrap_or("")))
                .peekable();
            if mark_children.peek().is_some()
                && mark_children.all(|c| c.get("frame").bool() == Some(false))
            {
                cell_view.obj_mut().set("frame", Opt::Bool(false));
            }
            for c in children {
                let ty = c.get("type").str().unwrap_or("");
                if registry.has(ty) {
                    // mark 上的视图区域样式（`viewStyle`）作用于它所在的分面格（G2 每格一个视图）。
                    if !c.get("viewStyle").is_null() {
                        let mut vs = cell_view.get("viewStyle").clone();
                        vs.merge(c.get("viewStyle"));
                        cell_view.obj_mut().set("viewStyle", vs);
                    }
                    marks.push(adapt(c));
                } else if ty == "view" {
                    // 普通 view：视图选项给这一格，子 mark 继承它（G2 嵌套视图的效果）。
                    let mut v = c.clone();
                    normalize_guides(&mut v);
                    for k in VIEW_KEYS {
                        if !v.get(k).is_null() && k != "title" {
                            cell_view.obj_mut().set(k, v.get(k).clone());
                        }
                    }
                    let mut vv = v.clone();
                    vv.obj_mut().remove("children");
                    for gc in v.get("children").arr() {
                        marks.push(adapt(&inherit(&vv, gc)));
                    }
                } else {
                    let mut n = adapt(c);
                    // 嵌套分面的行列标题就是它的坐标轴，同样只在外层网格的边上显示（G2 把
                    // createGuideX/YRect 套在每个子节点的 axis 上，子节点是 facetRect 也一样）：
                    // 不在最下行的不画列标题、不在最左列的不画行标题，标题只在右下 / 左上格。
                    // 否则每个外层格子里都重复一遍内层的行列标题和字段名。
                    let mut axis = n.get("axis").clone();
                    if !axis.is_false() {
                        for (ch, show, title) in
                            [("x", j + 1 == ny, i + 1 == nx), ("y", i == 0, j == 0)]
                        {
                            let a = axis.get(ch).clone();
                            if a.is_false() || (show && title) {
                                continue;
                            }
                            let hide = if show {
                                Opt::obj().with("title", false)
                            } else {
                                Opt::obj().with("title", false).with("label", false)
                            };
                            let a = if a.as_obj().is_some() {
                                hide.merged(&a)
                            } else {
                                hide
                            };
                            axis.obj_mut().set(ch, a);
                        }
                        n.obj_mut().set("axis", axis);
                    }
                    n.obj_mut().set(
                        "_facetParent",
                        Opt::obj()
                            .with("group", group)
                            .with("col", i)
                            .with("row", j),
                    );
                    nested.push(n);
                }
            }
            // 坐标轴：只有最左列画 y 轴、最下行画 x 轴；y 轴标题只在左上格、x 轴标题只在右下格
            // （G2 createGuideX/YRect）。内部分面的坐标轴只留网格线（G2 createInnerGuide：
            // 不画标题、刻度、标签），空格子连网格线也不画。
            // G2 `createGuide`：格子坐标轴写成回调 `(facet) => …` 时，返回值就是这一格的坐标轴，
            // 不再套上面的默认规则（例如只在第一行把 x 轴放到上方）。回调里 `d` 是格子信息。
            let facet_row = Table::from_rows([vec![
                ("columnField", fx.map_or(Value::Null, Value::from)),
                ("columnIndex", Value::Num(i as f64)),
                ("columnValue", xv.clone()),
                ("columnValuesLength", Value::Num(nx as f64)),
                ("rowField", fy.map_or(Value::Null, Value::from)),
                ("rowIndex", Value::Num(j as f64)),
                ("rowValue", yv.clone()),
                ("rowValuesLength", Value::Num(ny as f64)),
            ]]);
            for m in &mut marks {
                let mut axis = m.get("axis").clone();
                if axis.is_false() {
                    continue;
                }
                for (ch, show, title) in [("x", j + 1 == ny, i + 1 == nx), ("y", i == 0, j == 0)] {
                    let mut a = axis.get(ch).clone();
                    if is_callback(&a) {
                        let row = Row {
                            table: &facet_row,
                            index: 0,
                        };
                        let v = crate::opts::eval_object(&a, row);
                        // 回调返回 null（G2 不画这条轴）。
                        let v = if v.is_null() { Opt::Bool(false) } else { v };
                        axis.obj_mut().set(ch, v);
                        continue;
                    }
                    if a.is_false() || (show && title) {
                        continue;
                    }
                    if !show && sub.is_empty() {
                        a = Opt::Bool(false);
                    } else if !show {
                        let inner = Opt::obj()
                            .with("title", false)
                            .with("label", false)
                            .with("line", false)
                            .with("tick", false);
                        a = if a.as_obj().is_some() {
                            inner.merged(&a)
                        } else {
                            inner
                        };
                        a.obj_mut().set("title", Opt::Bool(false));
                    } else {
                        a.obj_mut().set("title", Opt::Bool(false));
                    }
                    axis.obj_mut().set(ch, a);
                }
                if !axis.is_null() {
                    m.obj_mut().set("axis", axis);
                }
            }
            let mut view = cell_view
                .with("type", "view")
                .with("facet", true)
                .with("_facet", info)
                .with("legend", false)
                .with("children", Opt::Arr(marks));
            if let Some(n) = max_rows {
                view = view.with("dataDomain", n);
            }
            let naive = area.sub(
                i as f64 / nx as f64,
                j as f64 / ny as f64,
                1.0 / nx as f64,
                1.0 / ny as f64,
            );
            expand(&view, naive, &Opt::Null, &cell_path, registry, out)?;
            for (k, n) in nested.iter().enumerate() {
                expand(
                    n,
                    naive,
                    &Opt::Null,
                    &format!("{cell_path}[{k}]"),
                    registry,
                    out,
                )?;
            }
        }
    }
    Ok(())
}

/// 重复矩阵（G2 `repeatMatrix`）：`encode: {x: [字段…], y: [字段…]}` 或 `encode: {position: [字段…]}`
/// （x 取 position、y 取倒序的 position），每个 (x, y) 组合一格，数据都是全部数据。
/// 与 facetRect 共用框架视图（整体图例）和网格布局；各格的位置比例尺不同步（字段不同），
/// 只有最左列画 y 轴、最下行画 x 轴，内部格子只留网格线。
fn repeat_matrix(
    node: &Opt,
    area: Area,
    data: &Opt,
    path: &str,
    registry: &Registry,
    out: &mut Vec<StdView>,
) -> Result<(), SpecError> {
    let list = |o: &Opt| -> Vec<Opt> {
        match o {
            Opt::Arr(a) => a.to_vec(),
            Opt::Null => Vec::new(),
            other => vec![other.clone()],
        }
    };
    let position = list(node.at("encode.position"));
    let mut xs = list(node.at("encode.x"));
    let mut ys = list(node.at("encode.y"));
    if xs.is_empty() {
        xs = position.clone();
    }
    if ys.is_empty() {
        ys = position.iter().rev().cloned().collect();
    }
    if xs.is_empty() {
        xs = vec![Opt::Null];
    }
    if ys.is_empty() {
        ys = vec![Opt::Null];
    }
    let mut table = table_of(data).unwrap_or_else(|| Arc::new(Table::new()));
    for (i, t) in data.get("transform").arr().iter().enumerate() {
        table = data_transform(table, t, &format!("{path}.data.transform[{i}]"))?;
    }
    let group = out.len();
    let color_domain = facet_frame(node, &table, group, area, path, registry, out)?;
    let (nx, ny) = (xs.len(), ys.len());
    for (j, yf) in ys.iter().enumerate() {
        for (i, xf) in xs.iter().enumerate() {
            let info = Opt::obj()
                .with("group", group)
                .with("col", i)
                .with("row", j)
                .with("cols", nx)
                .with("rows", ny);
            let mut marks = Vec::new();
            for child in node.get("children").arr() {
                let mut m = child.clone();
                normalize_guides(&mut m);
                let mut encode = m.get("encode").clone();
                if !xf.is_null() {
                    encode.obj_mut().set("x", xf.clone());
                }
                if !yf.is_null() {
                    encode.obj_mut().set("y", yf.clone());
                }
                m.obj_mut().set("encode", encode);
                if m.get("data").is_null() {
                    m.obj_mut().set("data", Opt::Table(table.clone()));
                }
                // 各格位置比例尺不同步；颜色用整体的定义域。
                let mut scale = m.get("scale").clone();
                for ch in ["x", "y"] {
                    let mut sc = scale.get(ch).clone();
                    if sc.get("facet").is_null() {
                        sc.obj_mut().set("facet", Opt::Bool(false));
                    }
                    scale.obj_mut().set(ch, sc);
                }
                if let Some(d) = &color_domain {
                    let mut sc = scale.get("color").clone();
                    sc.obj_mut().set("domain", d.clone());
                    scale.obj_mut().set("color", sc);
                }
                m.obj_mut().set("scale", scale);
                m.obj_mut().set("legend", Opt::Bool(false));
                let mut axis = m.get("axis").clone();
                if !axis.is_false() {
                    for (ch, show) in [("x", j + 1 == ny), ("y", i == 0)] {
                        let a = axis.get(ch).clone();
                        if a.is_false() || show {
                            continue;
                        }
                        let inner = Opt::obj()
                            .with("title", false)
                            .with("label", false)
                            .with("line", false);
                        axis.obj_mut()
                            .set(ch, inner.merged(&a).with("title", false));
                    }
                    // 注意不能写回显式的 Null（会被当成 `axis: null` 关闭）。
                    if !axis.is_null() {
                        m.obj_mut().set("axis", axis);
                    }
                }
                marks.push(m);
            }
            let view = Opt::obj()
                .with("type", "view")
                .with("facet", true)
                .with("_facet", info)
                .with("legend", false)
                .with("children", Opt::Arr(marks));
            expand(
                &view,
                area.sub(
                    i as f64 / nx as f64,
                    j as f64 / ny as f64,
                    1.0 / nx as f64,
                    1.0 / ny as f64,
                ),
                &Opt::Null,
                &format!("{path}.children[0]"),
                registry,
                out,
            )?;
        }
    }
    Ok(())
}

/// `custom` 数据回调是表达式、返回对象字面量数组时求出新数据：回调参数 `d` 是整份数据
/// （`d[k].x` 第 k 行的字段，`d.length` 行数）。不是这种形状时返回 `None`（数据原样传递）。
/// 例：`[{x1: d[0].x, x2: d[d.length - 1].x}]`、数据 `[{x: 'a'}, {x: 'b'}]` → 一行 `{x1: 'a', x2: 'b'}`。
fn custom_records(table: &Arc<Table>, callback: &Opt) -> Option<Arc<Table>> {
    /// 整份数据作为回调参数的作用域。
    struct Data<'a>(&'a Table);
    impl crate::expr::Scope for Data<'_> {
        fn field(&self, name: &str) -> Value {
            // `d.length`：参数是数组，`.length` 解析成字段；`d[0].x` 的下标是字面量时
            // 解析器把它折成字段 `0.x`（下标是表达式时走 `__data[k].x` → `row_field`）。
            if name == "length" {
                return Value::Num(self.0.len() as f64);
            }
            match name.split_once('.') {
                Some((k, rest)) => match k.parse::<usize>() {
                    Ok(k) => self.row_field(k, rest),
                    Err(_) => Value::Null,
                },
                None => Value::Null,
            }
        }
        fn row_field(&self, index: usize, name: &str) -> Value {
            if index < self.0.len() {
                self.0.get(index, name)
            } else {
                Value::Null
            }
        }
        fn row_count(&self) -> Option<usize> {
            Some(self.0.len())
        }
    }
    let expr = Expr::parse(callback.expr_src()?).ok()?;
    let records = expr.rename_var("d", "__data").eval_records(&Data(table))?;
    Some(Arc::new(Table::from_rows(records)))
}

/// 数据变换（G2 `src/data`）。
fn data_transform(table: Arc<Table>, spec: &Opt, path: &str) -> Result<Arc<Table>, SpecError> {
    let ty = spec.get("type").str().unwrap_or("");
    let expr = |key: &str| -> Result<Option<Expr>, SpecError> {
        match spec.get(key).expr_src() {
            Some(s) => Expr::parse(s)
                .map(Some)
                .map_err(|e| expr_err(&format!("{path}.{key}"), s, &e)),
            None => Ok(None),
        }
    };
    let rows_where = |keep: &dyn Fn(usize) -> bool| -> Arc<Table> {
        let rows: Vec<u32> = (0..table.len() as u32)
            .filter(|&r| keep(r as usize))
            .collect();
        Arc::new(table.take(&rows))
    };
    Ok(match ty {
        "filter" => {
            let e = expr("callback")?.or(expr("expr")?);
            match (e, spec.get("callback")) {
                (Some(e), _) => rows_where(&|r| {
                    e.eval(&RowScope {
                        row: Row {
                            table: &table,
                            index: r,
                        },
                        value: None,
                    })
                    .truthy()
                }),
                (None, Opt::Func(f)) => rows_where(&|r| {
                    f(
                        Row {
                            table: &table,
                            index: r,
                        },
                        None,
                    )
                    .truthy()
                }),
                _ => table,
            }
        }
        "slice" => {
            // JS `data.slice(start, end)`：负数从末尾数（`start: -5` 取最后 5 行）。
            let (start, end) = crate::data::js_slice_range(
                spec.get("start").num(),
                spec.get("end").num(),
                table.len(),
            );
            let rows: Vec<u32> = (start as u32..end as u32).collect();
            Arc::new(table.take(&rows))
        }
        "sortBy" | "sort" => {
            let fields: Vec<(String, bool)> = match spec.get("fields") {
                Opt::Arr(a) => a
                    .iter()
                    .filter_map(|f| match f {
                        Opt::Str(s) => Some((s.to_string(), true)),
                        Opt::Arr(p) => Some((
                            p.first()?.str()?.to_string(),
                            p.get(1).and_then(Opt::bool).unwrap_or(true),
                        )),
                        _ => None,
                    })
                    .collect(),
                _ => spec
                    .get("by")
                    .str()
                    .map(|s| vec![(s.to_string(), true)])
                    .unwrap_or_default(),
            };
            let mut rows: Vec<u32> = (0..table.len() as u32).collect();
            let order = expr("callback")?;
            // G2 的 `callback` 是比较函数 `(a, b) => number`：表达式里写 `__data[a].x - __data[b].x`
            // （a、b 是行号）。只引用 `d` 的表达式按排序键处理（升序）。
            let comparator = order
                .as_ref()
                .is_some_and(|e| e.uses_var("a") && e.uses_var("b"));
            rows.sort_by(|&a, &b| {
                if let Some(e) = order.as_ref().filter(|_| comparator) {
                    let v = e.eval(&PairScope {
                        row: RowScope {
                            row: Row {
                                table: &table,
                                index: a as usize,
                            },
                            value: None,
                        },
                        a,
                        b,
                    });
                    let v = v.as_f64().unwrap_or(0.0);
                    return v.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal);
                }
                if let Some(e) = &order {
                    let va = e.eval(&RowScope {
                        row: Row {
                            table: &table,
                            index: a as usize,
                        },
                        value: None,
                    });
                    let vb = e.eval(&RowScope {
                        row: Row {
                            table: &table,
                            index: b as usize,
                        },
                        value: None,
                    });
                    return va
                        .as_f64()
                        .unwrap_or(0.0)
                        .total_cmp(&vb.as_f64().unwrap_or(0.0));
                }
                for (f, asc) in &fields {
                    let (va, vb) = (table.get(a as usize, f), table.get(b as usize, f));
                    let ord = match (va.as_f64(), vb.as_f64()) {
                        (Some(x), Some(y)) if !matches!(va, Value::Str(_)) => x.total_cmp(&y),
                        _ => va.to_key().cmp(&vb.to_key()),
                    };
                    let ord = if *asc { ord } else { ord.reverse() };
                    if ord != std::cmp::Ordering::Equal {
                        return ord;
                    }
                }
                std::cmp::Ordering::Equal
            });
            if spec.get("reverse").bool() == Some(true) {
                rows.reverse();
            }
            Arc::new(table.take(&rows))
        }
        "pick" => {
            let mut out = Table::new();
            for f in spec.get("fields").arr().iter().filter_map(Opt::str) {
                if let Some(c) = table.column(f) {
                    out.set_column(f, c.clone());
                }
            }
            Arc::new(out)
        }
        "rename" => {
            // G2：`{type: 'rename', old: 'new'}`；也接受 `{map: {old: 'new'}}`。
            let map = match spec.get("map") {
                Opt::Null => spec,
                m => m,
            };
            let mut out = Table::new();
            for name in table.names() {
                let new = match map.get(name).str() {
                    Some(n)
                        if name.as_ref() != "type" || map.get("type").str() != Some("rename") =>
                    {
                        n
                    }
                    _ => name,
                };
                out.set_column(new, table.column(name).cloned().expect("列存在"));
            }
            Arc::new(out)
        }
        "fold" => {
            let fields: Vec<String> = spec
                .get("fields")
                .arr()
                .iter()
                .filter_map(|f| f.str().map(str::to_string))
                .collect();
            let key = spec.get("key").str().unwrap_or("key").to_string();
            let value = spec.get("value").str().unwrap_or("value").to_string();
            let keep: Vec<Arc<str>> = table
                .names()
                .iter()
                .filter(|n| !fields.iter().any(|f| f == &***n))
                .cloned()
                .collect();
            let mut rows: Vec<Vec<(Arc<str>, Value)>> = Vec::new();
            for r in 0..table.len() {
                for f in &fields {
                    let mut row: Vec<(Arc<str>, Value)> =
                        keep.iter().map(|k| (k.clone(), table.get(r, k))).collect();
                    row.push((Arc::from(key.as_str()), Value::from(f.as_str())));
                    row.push((Arc::from(value.as_str()), table.get(r, f)));
                    rows.push(row);
                }
            }
            Arc::new(Table::from_rows(rows))
        }
        "map" => {
            // `{type:'map', callback: {字段: 表达式}}`：新增或覆盖字段。
            let callback = spec.get("callback");
            // 无法转换的 JS 回调：跳过这个变换（尽力渲染）。
            if !callback.get("__unsupported_fn").is_null() {
                return Ok(table);
            }
            // 解析器把 `(d) => ({...d, k: 表达式})` 转成 `{__object: {k: {expr}}, spread}`。
            let fields = callback
                .get("__object")
                .as_obj()
                .or_else(|| callback.as_obj())
                .or_else(|| spec.get("fields").as_obj());
            let spread =
                callback.get("__object").is_null() || callback.get("spread").bool() != Some(false);
            let mut out = if spread {
                (*table).clone()
            } else {
                Table::new()
            };
            if let Some(o) = fields {
                for (field, e) in o.iter() {
                    let Some(src) = e.expr_src() else { continue };
                    let e = Expr::parse(src)
                        .map_err(|x| expr_err(&format!("{path}.callback.{field}"), src, &x))?;
                    let values: Vec<Value> = (0..table.len())
                        .map(|r| {
                            e.eval(&RowScope {
                                row: Row {
                                    table: &table,
                                    index: r,
                                },
                                value: None,
                            })
                        })
                        .collect();
                    // 回调求值全部失败（未知变量、外部函数：转换工具没能还原的 JS）时保留原列，
                    // 不要把已有数据整列清空。
                    if values.iter().all(Value::is_null) && table.column(field).is_some() {
                        continue;
                    }
                    out.set_column(field, Column::from_values(values));
                }
            }
            Arc::new(out)
        }
        "ema" => {
            let field = spec.get("field").str().unwrap_or("y").to_string();
            let alpha = spec.get("alpha").num().unwrap_or(0.6);
            let values: Vec<f64> = (0..table.len())
                .map(|r| table.get(r, &field).as_f64().unwrap_or(f64::NAN))
                .collect();
            let mut out = (*table).clone();
            let name = spec.get("as").str().unwrap_or(&field).to_string();
            out.set_column(name, Column::Num(crate::stat::ewma(&values, 1.0 - alpha)));
            Arc::new(out)
        }
        "kde" => {
            let field = spec.get("field").str().unwrap_or("y").to_string();
            let group_by: Vec<String> = spec
                .get("groupBy")
                .arr()
                .iter()
                .filter_map(|g| g.str().map(str::to_string))
                .collect();
            // 采样点数默认 10（G2），夹到 4096。
            let size = (spec.get("size").num().unwrap_or(10.0) as usize).min(4096);
            let as_names: Vec<String> = spec
                .get("as")
                .arr()
                .iter()
                .filter_map(|g| g.str().map(str::to_string))
                .collect();
            let (yname, sname) = (
                as_names.first().cloned().unwrap_or("y".into()),
                as_names.get(1).cloned().unwrap_or("size".into()),
            );
            let mut groups: Vec<(Vec<Value>, Vec<f64>)> = Vec::new();
            // 组键 → 组下标（含 NaN 的键与任何键都不等，每行单独成组，与 `==` 一致）。
            let mut index: HashMap<Vec<crate::data::ValueKey>, usize> = HashMap::new();
            for r in 0..table.len() {
                let key: Vec<Value> = group_by.iter().map(|g| table.get(r, g)).collect();
                let v = table.get(r, &field).as_f64().unwrap_or(f64::NAN);
                let hashed: Option<Vec<crate::data::ValueKey>> =
                    key.iter().map(Value::hash_key).collect();
                let found = hashed.as_ref().and_then(|h| index.get(h)).copied();
                match found {
                    Some(i) => groups[i].1.push(v),
                    None => {
                        if let Some(h) = hashed {
                            index.insert(h, groups.len());
                        }
                        groups.push((key, vec![v]));
                    }
                }
            }
            // G2 用 pdfast：三角核、核半宽 `width`（默认 2 个桶）、范围向外放宽到曲线收尖，
            // 密度之和为 1（之前的高斯核在数据最小 / 最大值处截断，小提琴是平头）。
            let width = spec.get("width").num().map_or(2, |w| w.max(1.0) as usize);
            let (min, max) = (spec.get("min").num(), spec.get("max").num());
            let mut rows = Vec::new();
            for (key, values) in groups {
                for (p, d) in crate::stat::pdfast(&values, size, width, min, max) {
                    let mut row: Vec<(String, Value)> =
                        group_by.iter().cloned().zip(key.iter().cloned()).collect();
                    row.push((yname.clone(), Value::Num(p)));
                    row.push((sname.clone(), Value::Num(d)));
                    rows.push(row);
                }
            }
            Arc::new(Table::from_rows(rows))
        }
        "regression" => regression(&table, spec),
        "venn" => crate::venn::layout(&table, spec),
        "join" => crate::geo::join(table, spec, path)?,
        // `custom` 回调是表达式、结果是对象字面量数组（`(data) => [{x1: data[0].x, …}]`）时按整份数据
        // 求值；其他回调（任意 JS）不执行，数据原样传递。
        "custom" => custom_records(&table, spec.get("callback")).unwrap_or(table),
        "log" | "inline" | "" => table,
        other => {
            return Err(crate::check::unknown_data_transform(
                &format!("{path}.type"),
                other,
            ));
        }
    })
}

/// 回归拟合（对应 G2 示例里的 d3-regression）：输出拟合曲线上的点，字段 `"0"`、`"1"`
/// （与 d3-regression 返回的 `[x, y]` 元组一致）。输入取 `x`/`y` 字段，没有时取 `0`/`1`。
fn regression(table: &Table, spec: &Opt) -> Arc<Table> {
    let (fx, fy) = if table.column("x").is_some() {
        ("x", "y")
    } else {
        ("0", "1")
    };
    let pts: Vec<(f64, f64)> = (0..table.len())
        .map(|r| {
            (
                table.get(r, fx).as_f64().unwrap_or(f64::NAN),
                table.get(r, fy).as_f64().unwrap_or(f64::NAN),
            )
        })
        .filter(|p| p.0.is_finite() && p.1.is_finite())
        .collect();
    let method = spec.get("method").str().unwrap_or("linear");
    if pts.len() < 2 {
        return Arc::new(Table::new());
    }
    // d3-regression `.domain([a, b])`：曲线画到给定的 x 范围（可以超出数据）。
    let (lo, hi) = match spec.get("domain").arr() {
        [a, b] if a.num().is_some() && b.num().is_some() => {
            (a.num().unwrap_or(0.0), b.num().unwrap_or(0.0))
        }
        _ => pts
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                (a.min(p.0), b.max(p.0))
            }),
    };
    if method == "loess" {
        return Arc::new(Table::from_rows(
            loess(&pts, spec.get("bandwidth").num().unwrap_or(0.3))
                .into_iter()
                .map(|(x, y)| vec![("0", Value::Num(x)), ("1", Value::Num(y))]),
        ));
    }
    // 多项式最小二乘：解正规方程。
    let polyfit = |xs: &[f64], ys: &[f64], order: usize| -> Vec<f64> {
        let n = order + 1;
        let mut m = vec![vec![0.0; n + 1]; n];
        for (&x, &y) in xs.iter().zip(ys) {
            for i in 0..n {
                for j in 0..n {
                    m[i][j] += x.powi((i + j) as i32);
                }
                m[i][n] += y * x.powi(i as i32);
            }
        }
        for c in 0..n {
            let pivot = (c..n)
                .max_by(|&a, &b| m[a][c].abs().total_cmp(&m[b][c].abs()))
                .unwrap_or(c);
            m.swap(c, pivot);
            let d = m[c][c];
            if d.abs() < 1e-12 {
                continue;
            }
            for k in c..=n {
                m[c][k] /= d;
            }
            for r in 0..n {
                if r != c {
                    let f = m[r][c];
                    for k in c..=n {
                        m[r][k] -= f * m[c][k];
                    }
                }
            }
        }
        m.iter().map(|row| row[n]).collect()
    };
    let xs: Vec<f64> = pts.iter().map(|p| p.0).collect();
    let ys: Vec<f64> = pts.iter().map(|p| p.1).collect();
    let f: Box<dyn Fn(f64) -> f64> = match method {
        "exponential" => {
            let ly: Vec<f64> = ys.iter().map(|y| y.max(1e-12).ln()).collect();
            let c = polyfit(&xs, &ly, 1);
            Box::new(move |x| (c[0] + c[1] * x).exp())
        }
        "logarithmic" => {
            let lx: Vec<f64> = xs.iter().map(|x| x.max(1e-12).ln()).collect();
            let c = polyfit(&lx, &ys, 1);
            Box::new(move |x| c[0] + c[1] * x.max(1e-12).ln())
        }
        "power" => {
            let lx: Vec<f64> = xs.iter().map(|x| x.max(1e-12).ln()).collect();
            let ly: Vec<f64> = ys.iter().map(|y| y.max(1e-12).ln()).collect();
            let c = polyfit(&lx, &ly, 1);
            Box::new(move |x| (c[0] + c[1] * x.max(1e-12).ln()).exp())
        }
        "quadratic" | "polynomial" => {
            let order = if method == "quadratic" {
                2
            } else {
                // 阶数夹到 10：高阶最小二乘本来就病态，`order: 1e9` 会分配巨大的矩阵。
                spec.get("order").num().map_or(3, |o| (o as usize).min(10))
            };
            let c = polyfit(&xs, &ys, order);
            Box::new(move |x| {
                c.iter()
                    .enumerate()
                    .map(|(i, k)| k * x.powi(i as i32))
                    .sum()
            })
        }
        _ => {
            let c = polyfit(&xs, &ys, 1);
            Box::new(move |x| c[0] + c[1] * x)
        }
    };
    let steps = if method == "linear" { 1 } else { 64 };
    let rows = (0..=steps).map(|i| {
        let x = lo + (hi - lo) * i as f64 / steps as f64;
        vec![("0", Value::Num(x)), ("1", Value::Num(f(x)))]
    });
    Arc::new(Table::from_rows(rows))
}

/// d3-regression `regressionLoess`：每个数据点用最近的 `bandwidth · n` 个点做三次方权重的局部线性回归，
/// 外加两轮稳健性迭代（双平方权重压低离群点）。输出按 x 排序的拟合点。
fn loess(pts: &[(f64, f64)], bandwidth: f64) -> Vec<(f64, f64)> {
    let mut p = pts.to_vec();
    p.sort_by(|a, b| a.0.total_cmp(&b.0));
    let n = p.len();
    let k = ((bandwidth * n as f64).floor() as usize).clamp(2, n);
    let mut robust = vec![1.0; n];
    let mut fit = vec![0.0; n];
    for iter in 0..3 {
        for i in 0..n {
            let x = p[i].0;
            // 最近的 k 个点：窗口 [l, l + k) 向较近的一侧移动。
            let mut l = i.saturating_sub(k - 1).min(n - k);
            while l + k < n && (p[l + k].0 - x).abs() < (x - p[l].0).abs() {
                l += 1;
            }
            let window = &p[l..l + k];
            let max_d = window
                .iter()
                .map(|q| (q.0 - x).abs())
                .fold(0.0, f64::max)
                .max(1e-12);
            let (mut sw, mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for (j, q) in window.iter().enumerate() {
                let d = (q.0 - x).abs() / max_d;
                let w = (1.0 - d.powi(3)).max(0.0).powi(3) * robust[l + j];
                sw += w;
                sx += w * q.0;
                sy += w * q.1;
                sxx += w * q.0 * q.0;
                sxy += w * q.0 * q.1;
            }
            fit[i] = if sw <= 0.0 {
                p[i].1
            } else {
                let (mx, my) = (sx / sw, sy / sw);
                let var = sxx / sw - mx * mx;
                let slope = if var.abs() < 1e-12 {
                    0.0
                } else {
                    (sxy / sw - mx * my) / var
                };
                my + slope * (x - mx)
            };
        }
        if iter == 2 {
            break;
        }
        let mut res: Vec<f64> = (0..n).map(|i| (p[i].1 - fit[i]).abs()).collect();
        let mut sorted = res.clone();
        sorted.sort_by(f64::total_cmp);
        let median = sorted[n / 2];
        if median < 1e-12 {
            break;
        }
        for (r, w) in res.iter_mut().zip(&mut robust) {
            let u = *r / (6.0 * median);
            *w = if u < 1.0 { (1.0 - u * u).powi(2) } else { 0.0 };
        }
    }
    p.iter().zip(fit).map(|(q, y)| (q.0, y)).collect()
}

/// 字符串列的值都是数字（或空）时转成数值列；否则 None。
fn numeric_strings(column: &Column) -> Option<Column> {
    if !matches!(column, Column::Str(_)) {
        return None;
    }
    let values: Option<Vec<Value>> = (0..column.len())
        .map(|r| match column.get(r) {
            Value::Str(s) => s.trim().parse::<f64>().ok().map(Value::Num),
            v => Some(v),
        })
        .collect();
    values.map(Column::from_values)
}

/// 选项是不是转换来的回调对象（`{__pick, of}`、`{__object}` 或只有 `expr` 的对象），要按一行
/// 数据求值后才是真正的选项。
///
/// 例：`{"__pick": {"expr": "d.rowIndex == 0 ? 0 : 1"}, "of": [..]}` -> true；
/// `{"position": "top"}` -> false。
fn is_callback(o: &Opt) -> bool {
    o.as_obj().is_some_and(|obj| {
        obj.get("__pick").is_some()
            || obj.get("__object").is_some()
            || (obj.0.len() == 1 && obj.get("expr").is_some())
    })
}

/// 坐标轴的 `tickFilter` 是否按刻度序号挑选（表达式引用了变量 `i`）。Rust 闭包看不到源码，
/// 不算。
///
/// 例：`{"tickFilter": "i % 2 === 0"}` -> true；`{"tickFilter": "d > 3"}` -> false。
fn index_tick_filter(axis: &Opt) -> bool {
    axis.get("tickFilter")
        .expr_src()
        .and_then(|src| Expr::parse(src).ok())
        .is_some_and(|e| e.uses_var("i"))
}

/// 选项树里有没有字符串包含 `needle`（表达式源码）。
fn mentions(o: &Opt, needle: &str) -> bool {
    match o {
        Opt::Str(s) => s.contains(needle),
        Opt::Arr(items) => items.iter().any(|x| mentions(x, needle)),
        Opt::Obj(obj) => obj.iter().any(|(k, v)| k != "data" && mentions(v, needle)),
        _ => false,
    }
}

/// 把 encode 的一个值解析成通道列。
fn resolve_encode(
    name: &str,
    value: &Opt,
    data: &Arc<Table>,
    path: &str,
) -> Result<Option<Channel>, SpecError> {
    let len = data.len();
    // G2：位置通道的常量（`y: 1`）是普通的值列，与同名通道共用比例尺；其他通道的常量走 constant 比例尺。
    let position = crate::scale::is_position(name);
    let constant = |v: Value, visual: bool| Channel {
        name: Arc::from(name),
        column: Arc::new(Column::from_values(vec![v; len])),
        field: None,
        constant: !visual && !position,
        visual,
    };
    let from_expr = |e: &Expr| -> Channel {
        let values: Vec<Value> = (0..len)
            .map(|r| {
                e.eval(&RowScope {
                    row: Row {
                        table: data,
                        index: r,
                    },
                    value: None,
                })
            })
            .collect();
        Channel {
            name: Arc::from(name),
            column: Arc::new(Column::from_values(values)),
            field: None,
            constant: false,
            visual: false,
        }
    };
    let is_color = name.starts_with("color") || name == "fill" || name == "stroke";
    Ok(Some(match value {
        Opt::Null => return Ok(None),
        Opt::Str(field) => match data.column(field) {
            Some(c) => Channel {
                name: Arc::from(name),
                column: Arc::new(c.clone()),
                field: Some(field.clone()),
                constant: false,
                visual: false,
            },
            None => {
                let visual = is_color && crate::color::Rgb::parse(field).is_some();
                constant(Value::Str(field.clone()), visual)
            }
        },
        Opt::Num(n) => constant(Value::Num(*n), false),
        Opt::Bool(b) => constant(Value::Bool(*b), false),
        Opt::Func(f) => {
            let values: Vec<Value> = (0..len)
                .map(|r| {
                    f(
                        Row {
                            table: data,
                            index: r,
                        },
                        None,
                    )
                })
                .collect();
            Channel {
                name: Arc::from(name),
                column: Arc::new(Column::from_values(values)),
                field: None,
                constant: false,
                visual: false,
            }
        }
        Opt::Arr(items) => {
            let values: Vec<Value> = items.iter().map(Opt::to_value).collect();
            if values.len() != len {
                return Err(err(
                    path,
                    format!("列编码长度 {} 与数据行数 {len} 不一致", values.len()),
                ));
            }
            Channel {
                name: Arc::from(name),
                column: Arc::new(Column::from_values(values)),
                field: None,
                constant: false,
                visual: false,
            }
        }
        // 解析器无法转换的回调：当作没有这个编码（尽力渲染），而不是整张图失败。
        Opt::Obj(o) if o.get("__unsupported_fn").is_some() => return Ok(None),
        Opt::Obj(_) => {
            if let Some(src) = value.get("expr").str() {
                let e = Expr::parse(src).map_err(|x| expr_err(&format!("{path}.expr"), src, &x))?;
                from_expr(&e)
            } else {
                match value.get("type").str() {
                    Some("field") => return resolve_encode(name, value.get("value"), data, path),
                    Some("constant") => constant(value.get("value").to_value(), false),
                    Some("column") => {
                        return resolve_encode(
                            name,
                            &Opt::Arr(value.get("value").arr().to_vec()),
                            data,
                            path,
                        );
                    }
                    Some("transform") => match value.get("value") {
                        Opt::Str(s) => from_expr(
                            &Expr::parse(s)
                                .map_err(|x| expr_err(&format!("{path}.value"), s, &x))?,
                        ),
                        other => return resolve_encode(name, other, data, path),
                    },
                    _ => return Err(unknown_encode(value, path)),
                }
            }
        }
        Opt::Table(_) => return Err(err(path, "编码不能是表")),
    }))
}

/// 无法识别的对象编码：说明支持的写法；Vega-Lite 式的 `{field, type}` 给出对应的 G2 写法。
fn unknown_encode(value: &Opt, path: &str) -> SpecError {
    let keys: Vec<&str> = value
        .as_obj()
        .map(|o| o.iter().map(|(k, _)| k).collect())
        .unwrap_or_default();
    let mut message = format!(
        "无法识别的编码 {{{}}}；期望字段名（\"sales\"）、常量（数字 / 颜色）、{{\"expr\": \"d.a * 2\"}} 或 {{\"type\": \"field\" | \"constant\" | \"column\" | \"transform\", \"value\": ...}}",
        keys.join(", ")
    );
    if let Some(field) = value.get("field").str() {
        message.push_str(&format!(
            "。这是 Vega-Lite 写法：G2 直接写字段名 \"{field}\"，比例尺类型放在 \"scale\" 里"
        ));
    } else if let Some(ty) = value.get("type").str() {
        message.push_str(&format!(
            "。type \"{ty}\" 不是编码类型{}",
            crate::check::suggest(ty, ["field", "constant", "column", "transform"])
                .map_or_else(String::new, |s| format!("，是不是 \"{s}\"？"))
        ));
    }
    err(path, message)
}

/// G2 flatEncode：数组编码 `y: [a, b, c]`（都是字段名）展开成 y、y1、y2。
fn flat_encode(encode: &Opt, data: &Table) -> Vec<(String, Opt)> {
    let mut out = Vec::new();
    let Some(o) = encode.as_obj() else { return out };
    for (k, v) in o.iter() {
        match v {
            Opt::Arr(items)
                if !items.is_empty()
                    && (items
                        .iter()
                        .all(|i| i.str().is_some_and(|f| data.column(f).is_some()))
                        || (items.len() != data.len()
                            && items.iter().all(|i| matches!(i, Opt::Str(_) | Opt::Obj(_))))) =>
            {
                for (i, item) in items.iter().enumerate() {
                    let name = if i == 0 {
                        k.to_string()
                    } else {
                        format!("{k}{i}")
                    };
                    out.push((name, item.clone()));
                }
            }
            // 数组值字段（例如箱线图 `y: [min, q1, median, q3, max]`、区间 `[start, end]`）：
            // 载入时展开成 `y.0`…`y.n`，这里展开成 y、y1、y2…（与 G2 对数组值的处理一致）。
            Opt::Str(f)
                if data.column(&format!("{f}.1")).is_some()
                    && !k.starts_with("color")
                    && k != "series"
                    && k != "key" =>
            {
                let mut i = 0;
                while data.column(&format!("{f}.{i}")).is_some() {
                    let name = if i == 0 {
                        k.to_string()
                    } else {
                        format!("{k}{i}")
                    };
                    out.push((name, Opt::from(format!("{f}.{i}"))));
                    i += 1;
                }
            }
            // 返回数组的表达式（G2 `y: (d) => [0, d.value]`）：每个元素一个通道 y、y1…
            _ if v.expr_src().and_then(array_items).is_some() => {
                let items = v.expr_src().and_then(array_items).unwrap_or_default();
                for (i, item) in items.into_iter().enumerate() {
                    let name = if i == 0 {
                        k.to_string()
                    } else {
                        format!("{k}{i}")
                    };
                    let mut e = Opt::obj();
                    e.obj_mut().set("expr", Opt::from(item));
                    out.push((name, e));
                }
            }
            _ => out.push((k.to_string(), v.clone())),
        }
    }
    out
}

/// 顶层是数组字面量的表达式（`[0, d.value]`）按顶层逗号拆成元素源码；不是时返回 `None`。
fn array_items(src: &str) -> Option<Vec<String>> {
    let inner = src.trim().strip_prefix('[')?.strip_suffix(']')?;
    let mut items = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0usize);
    for (i, c) in inner.char_indices() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '\'' | '"' | '`') => quote = Some(c),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => {
                depth -= 1;
                // `[a][0]`、`[a].concat(b)` 之类不是单个数组字面量。
                if depth < 0 {
                    return None;
                }
            }
            (None, ',') if depth == 0 => {
                items.push(inner[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    items.push(inner[start..].trim().to_string());
    (items.len() >= 2 && items.iter().all(|s| !s.is_empty())).then_some(items)
}

/// 通道分组 key：`x1` → `x`，`y2` → `y`；独立通道用自身名字。
fn scale_key(name: &str, opts: &Opt) -> String {
    if let Some(k) = opts.at(&format!("scale.{name}")).get("key").str() {
        return k.to_string();
    }
    if opts.at(&format!("scale.{name}")).get("independent").bool() == Some(true) {
        return name.to_string();
    }
    let prefix = name.trim_end_matches(|c: char| c.is_ascii_digit());
    if prefix.is_empty() {
        name.to_string()
    } else {
        prefix.to_string()
    }
}

fn build_mark(
    mut mark_opts: Opt,
    path: &str,
    registry: &Registry,
    view_key: &str,
    mark_index: usize,
) -> Result<MarkPrep, SpecError> {
    let kind = mark_opts.get("type").str().unwrap_or("").to_string();
    let mark = registry
        .get(&kind)
        .ok_or_else(|| crate::check::unknown_type(&format!("{path}.type"), &kind, registry))?;
    let props = mark.props();
    // 数据与数据变换。
    let data_opt = mark_opts.get("data").clone();
    let mut table = table_of(&data_opt).unwrap_or_else(|| Arc::new(Table::new()));
    for (i, t) in data_opt.get("transform").arr().iter().enumerate() {
        table = data_transform(table, t, &format!("{path}.data.transform[{i}]"))?;
    }
    // `custom` 回调是任意 JS（数据 → 数据），不执行，数据原样传递；但位置通道引用的字段在数据里不存在时，
    // 说明这些字段本该由回调生成——此时按 G2 规则它们会变成常量字符串，污染共享比例尺。不画这个 mark。
    let custom_failed = data_opt.get("transform").arr().iter().any(|t| {
        // 回调（无论是否转成了表达式）都不执行。
        t.get("type").str() == Some("custom") && !t.get("callback").is_null()
    });
    if custom_failed && !table.is_empty() {
        let absent = |f: &str| table.column(f).is_none() && f.parse::<f64>().is_err();
        let missing = ["x", "y"].iter().any(|ch| {
            let enc = mark_opts.get("encode").get(ch);
            // 单个字段或字段数组（`x: ['x1', 'x2']`）。
            enc.str().is_some_and(absent) || enc.arr().iter().filter_map(Opt::str).any(absent)
        });
        // polygon 的顶点几乎总是由布局回调（voronoi、hexbin…）生成：原始数据画出来只是一团乱码。
        if missing || kind == "polygon" {
            table = Arc::new(Table::new());
        }
    }
    // 编码。
    let mut channels = Vec::new();
    // 字段引用检查：数据经过没能执行的回调（custom、转换不了的 JS）时字段不可信，不查；
    // 聚合变换会重写的通道（binX 的 `y: "count"`）里的常量字符串无所谓。
    let data_trusted = !data_opt.get("transform").arr().iter().any(|t| {
        t.get("type").str() == Some("custom") || !t.at("callback.__unsupported_fn").is_null()
    });
    let rewritten = |channel: &str| {
        mark_opts
            .get("transform")
            .arr()
            .iter()
            .any(|t| !t.get(channel).is_null())
    };
    let mut warnings = Vec::new();
    for (name, value) in flat_encode(mark_opts.get("encode"), &table) {
        let channel_path = format!("{path}.encode.{name}");
        if data_trusted && !rewritten(&name) {
            warnings.extend(crate::check::check_encode_field(
                &name,
                &value,
                &table,
                &channel_path,
            ));
        }
        if let Some(mut c) = resolve_encode(&name, &value, &table, &channel_path)? {
            // 显式的连续比例尺上，数字字符串按数值用（G2 的 linear 比例尺对输入做 `+x`）。
            let prefix = name.trim_end_matches(|ch: char| ch.is_ascii_digit());
            let scale_type = mark_opts.at("scale").get(prefix).get("type").str();
            if matches!(scale_type, Some("linear" | "log" | "pow" | "sqrt"))
                && let Some(col) = numeric_strings(&c.column)
            {
                c.column = Arc::new(col);
            }
            channels.push(c);
        }
    }
    // venn 数据变换的 `padding`（px）是绘图阶段的留白（G2 `scaleSolution`），数据节点下面就要删掉，
    // 先抄到 mark 上给 path mark 用。
    if let Some(pad) = mark_opts
        .get("data")
        .get("transform")
        .arr()
        .iter()
        .find(|t| t.get("type").str() == Some("venn"))
        .and_then(|t| t.get("padding").num())
    {
        mark_opts.obj_mut().set("_vennPadding", Opt::Num(pad));
    }
    mark_opts.obj_mut().remove("data");
    let mut state = MarkState {
        index: (0..table.len() as u32).collect(),
        data: table,
        channels,
        opts: mark_opts,
        domain_index: None,
    };
    // 推断变换 → 用户变换 → 推断变换。
    for t in &props.pre {
        transform::apply(&Opt::from(*t), &mut state).map_err(|e| err(path, e))?;
    }
    let user: Vec<Opt> = state.opts.get("transform").arr().to_vec();
    for (i, t) in user.iter().enumerate() {
        transform::apply(t, &mut state).map_err(|e| err(&format!("{path}.transform[{i}]"), e))?;
    }
    for t in &props.post {
        transform::apply(&Opt::from(*t), &mut state).map_err(|e| err(path, e))?;
    }
    // 回调读 `channel.y[i]`（G2 回调的第四个参数）：把变换后的通道列写进数据表。
    if mentions(&state.opts, "channel.") {
        let len = state.data.len();
        let mut table = (*state.data).clone();
        for c in &state.channels {
            if c.column.len() == len {
                table.set_column(format!("channel.{}", c.name), (*c.column).clone());
            }
        }
        state.data = Arc::new(table);
    }
    for c in &props.channels {
        // 平行坐标用 position 通道代替 x / y。
        let parallel = state.channel("position").is_some() && matches!(c.name, "x" | "y");
        if c.required && state.channel(c.name).is_none() && !parallel {
            let fields: Vec<&str> = state.data.names().iter().map(|n| &**n).collect();
            return Err(err(
                &format!("{path}.encode.{}", c.name),
                format!(
                    "{kind} 需要 {} 通道：在 encode 里加 \"{}\": \"<字段名>\"；数据字段：{}",
                    c.name,
                    c.name,
                    if fields.is_empty() {
                        "（没有数据）".to_string()
                    } else {
                        fields.join(", ")
                    }
                ),
            ));
        }
    }
    let key: Arc<str> = state
        .opts
        .get("key")
        .arc_str()
        .unwrap_or_else(|| Arc::from(format!("{view_key}/{mark_index}:{kind}")));
    Ok(MarkPrep {
        kind: Arc::from(kind),
        mark,
        key,
        state,
        scale_of: Vec::new(),
        warnings,
    })
}

/// G2 `computeRoughPlotSize`：视图尺寸减去 margin（默认 16）、padding（`'auto'` 按 20，没写按 0）
/// 与 inset。复合 mark 在推断组件之前按它布局（G2 把它作为 `context.width / height` 传给复合 mark）。
fn rough_plot_size(opts: &Opt, width: f64, height: f64) -> (f64, f64) {
    let side = |prefix: &str, s: &str, default: f64| -> f64 {
        let v = opts.get(&format!("{prefix}{s}"));
        let v = if v.is_null() { opts.get(prefix) } else { v };
        match v {
            Opt::Str(t) if &**t == "auto" => 20.0,
            o => o.num().unwrap_or(default),
        }
    };
    let total = |s1: &str, s2: &str| {
        ["margin", "padding", "inset"]
            .iter()
            .map(|p| {
                let d = if *p == "margin" { 16.0 } else { 0.0 };
                side(p, s1, d) + side(p, s2, d)
            })
            .sum::<f64>()
    };
    (
        (width - total("Left", "Right")).max(1.0),
        (height - total("Top", "Bottom")).max(1.0),
    )
}

fn uses_rough_size(m: &Opt, registry: &Registry) -> bool {
    m.get("type")
        .str()
        .is_some_and(|t| matches!(t, "pack" | "chord") && registry.has(t))
}

/// 把一个标准视图准备好：mark 变换 + 比例尺推断。
fn prepare_view(
    view: StdView,
    index: usize,
    registry: &Registry,
    root_theme: &Theme,
    canvas: (f64, f64),
) -> Result<ViewPrep, SpecError> {
    let rough = rough_plot_size(&view.opts, view.area.w * canvas.0, view.area.h * canvas.1);
    let key: Arc<str> = view
        .opts
        .get("key")
        .arc_str()
        .unwrap_or_else(|| Arc::from(format!("view{index}")));
    // 复合 mark 展开（前序遍历，G2 `transformMarks`）。
    let mut queue: Vec<(Opt, String)> = view.marks;
    let mut flat: Vec<(Opt, String)> = Vec::new();
    let mut guard = 0;
    while let Some((m, p)) = (!queue.is_empty()).then(|| queue.remove(0)) {
        guard += 1;
        if guard > 10_000 {
            return Err(err(&p, "复合 mark 展开过深"));
        }
        let ty = m.get("type").str().unwrap_or("");
        let impl_ = registry
            .get(ty)
            .ok_or_else(|| crate::check::unknown_type(&format!("{p}.type"), ty, registry))?;
        // 复合 mark 按 G2 的粗略绘图区尺寸布局（pack 的 `layout.size`、chord 的外半径）。
        let mut m = m;
        if uses_rough_size(&m, registry) && m.get("_roughSize").is_null() {
            m.obj_mut()
                .set("_roughSize", Opt::from(vec![rough.0, rough.1]));
        }
        // 树：视图在深度方向两端（转置时左右，否则上下）写了 margin / padding，就是作者给根和
        // 叶子的标签留了地方（G2 的树不留，标签伸进这些留白）；树自己不再留，否则树被压窄两次。
        if m.get("type").str() == Some("tree") && m.get("_depthSpacing").is_null() {
            let coordinate = match m.get("coordinate") {
                Opt::Null => view.opts.get("coordinate"),
                c => c,
            };
            let transposed = crate::coord::parse(coordinate).1.transposed;
            let sides: [&str; 2] = if transposed {
                ["Left", "Right"]
            } else {
                ["Top", "Bottom"]
            };
            let explicit = ["margin", "padding"].iter().any(|k| {
                !view.opts.get(k).is_null()
                    || sides
                        .iter()
                        .any(|s| !view.opts.get(&format!("{k}{s}")).is_null())
            });
            m.obj_mut().set("_depthSpacing", Opt::Bool(explicit));
        }
        let mut children = impl_.expand(&m);
        // 复合 mark（boxplot 等）在展开时读数据：先执行数据变换（filter、sortBy…），
        // 否则展开用的是原始数据（G2 的 boxplot 是普通 mark，数据变换总会生效）。
        // 变换后的表放回 `data`，子 mark 继承它，不会再变换一次。
        if !children.is_empty() && !m.get("data").get("transform").arr().is_empty() {
            let data_opt = m.get("data").clone();
            let mut table = table_of(&data_opt).unwrap_or_else(|| Arc::new(Table::new()));
            for (i, t) in data_opt.get("transform").arr().iter().enumerate() {
                table = data_transform(table, t, &format!("{p}.data.transform[{i}]"))?;
            }
            m.obj_mut().set("data", Opt::Table(table));
            children = impl_.expand(&m);
        }
        if children.is_empty() {
            flat.push((m, p));
        } else {
            for (i, c) in children.into_iter().enumerate().rev() {
                // 子 mark 继承复合 mark 的 data（如果自己没有）。
                let mut c = c;
                if c.get("data").is_null() {
                    c.obj_mut().set("data", m.get("data").clone());
                }
                queue.insert(0, (c, format!("{p}/{i}")));
            }
        }
    }
    let mut marks = Vec::new();
    for (i, (m, p)) in flat.into_iter().enumerate() {
        marks.push(crate::geo::wrap(build_mark(m, &p, registry, &key, i)?));
    }
    // 视图选项：mark 上的 coordinate / interaction / axis / legend 合并到视图（G2 bubbleOptions）。
    let mut opts = view.opts;
    normalize_guides(&mut opts);
    // 位置通道的比例尺 key：独立比例尺（`scale.y.independent`）各自一个 key（G2 用 Symbol），
    // 但没有共享比例尺时，第一个独立比例尺当主比例尺（左侧 / 下方坐标轴）。
    let keys: Vec<HashMap<&'static str, String>> = position_keys(&marks);
    let key_of = |mi: usize, name: &str| -> Option<&String> {
        let prefix = name.trim_end_matches(|c: char| c.is_ascii_digit());
        keys[mi].get(prefix)
    };
    // 坐标系：G2 `[...markCoordinates, viewCoordinate].reduceRight(deepMix)`——mark 覆盖视图，
    // 靠前的 mark 覆盖靠后的。
    for m in marks.iter().rev() {
        let mv = m.state.opts.get("coordinate");
        if mv.is_null() {
            continue;
        }
        let merged = if mv.is_false() || opts.get("coordinate").is_false() {
            Opt::Bool(false)
        } else {
            opts.get("coordinate").merged(mv)
        };
        opts.obj_mut().set("coordinate", merged);
    }
    // 视图区域样式：G2 `[...markViewStyles, viewStyle].reduce(deepMix)`——靠后的 mark 覆盖靠前的，
    // 视图自己的 `style`（展开时已放进 `viewStyle`）最后覆盖。视图里写了 children 时 mark 的
    // `viewStyle` 不会在展开时提到视图上，不合并就只剩视图自己的那几项。
    let mut vs = Opt::obj();
    for m in &marks {
        let mv = m.state.opts.get("viewStyle");
        if mv.as_obj().is_some() {
            vs.merge(mv);
        }
    }
    if vs.as_obj().is_some_and(|o| !o.0.is_empty()) {
        if opts.get("viewStyle").as_obj().is_some() {
            vs.merge(opts.get("viewStyle"));
        }
        opts.obj_mut().set("viewStyle", vs);
    }
    for (mi, m) in marks.iter().enumerate() {
        for k in [
            "interaction",
            "labelTransform",
            "title",
            "tooltip",
            "theme",
            "slider",
            "scrollbar",
        ] {
            let mv = m.state.opts.get(k);
            if mv.is_null() {
                continue;
            }
            // mark 上的 tooltip / title 关闭只影响这个 mark（G2 不冒泡 false）。
            if mv.is_false() && matches!(k, "tooltip" | "title") {
                continue;
            }
            let merged = if mv.is_false() || opts.get(k).is_false() {
                Opt::Bool(false)
            } else {
                opts.get(k).merged(mv)
            };
            opts.obj_mut().set(k, merged);
        }
        // 坐标轴、图例按通道合并（G2 `addGuideToScale` + 比例尺选项 deepMix）：mark 只影响自己
        // 有的、落在主比例尺上的通道；独立比例尺的坐标轴选项留给那个比例尺（见下面的 guide）。
        // 组件 mark（axisX / legends）没有数据时也照常生效。
        let component = !m.state.opts.get("__component").is_null();
        for (k, channels) in [
            ("axis", &AXIS_CHANNELS[..]),
            ("legend", &LEGEND_CHANNELS[..]),
        ] {
            let mut mv = m.state.opts.get(k).clone();
            if mv.is_null() {
                continue;
            }
            let applies = |ch: &str| {
                component
                    || (m
                        .state
                        .channels
                        .iter()
                        .any(|c| c.name.trim_end_matches(|d: char| d.is_ascii_digit()) == ch)
                        && key_of(mi, ch).is_none_or(|key| key == ch))
            };
            mv = match mv {
                Opt::Bool(b) => {
                    let mut o = Opt::obj();
                    for ch in channels.iter().filter(|ch| applies(ch)) {
                        o.obj_mut().set(ch, Opt::Bool(b));
                    }
                    o
                }
                Opt::Obj(o) => Opt::Obj(crate::opts::Obj(
                    o.0.into_iter()
                        .filter(|(ch, _)| !channels.contains(&&**ch) || applies(ch))
                        .collect(),
                )),
                other => other,
            };
            let merged = merge_guides(opts.get(k), &mv, channels);
            opts.obj_mut().set(k, merged);
        }
    }
    let theme = if opts.get("theme").is_null() {
        root_theme.clone()
    } else {
        Theme::from_opt(opts.get("theme"))
    };
    // 比例尺分组。
    struct Group {
        name: Arc<str>,
        opts: Opt,
        descriptor: Option<Kind>,
        builder: DomainBuilder,
        fields: Vec<Arc<str>>,
        constant: bool,
        visual: bool,
        members: Vec<(usize, Arc<str>)>,
        guide: Opt,
        /// 提供标题字段的 mark（第一个有字段的）。
        title_mark: Option<usize>,
    }
    let mut groups: Vec<(String, Group)> = Vec::new();
    for (mi, m) in marks.iter().enumerate() {
        let props = m.mark.props();
        for c in &m.state.channels {
            let independent = props
                .channels
                .iter()
                .any(|d| d.independent && c.name.starts_with(d.name));
            let key = if c.constant || c.visual {
                format!("{}#{mi}", c.name)
            } else if independent {
                // 独立通道（position、position1…）各自一个比例尺（G2 `independent`）。
                c.name.to_string()
            } else if let Some(k) = key_of(mi, &c.name) {
                k.clone()
            } else {
                scale_key(&c.name, &m.state.opts)
            };
            let prefix = key.trim_end_matches(|ch: char| ch.is_ascii_digit());
            let descriptor = props
                .channels
                .iter()
                .find(|d| d.name == prefix || d.name == &*c.name)
                .and_then(|d| d.scale);
            let scale_opts = view_scale_opts(&opts, &m.state.opts, &c.name);
            let pos = match groups.iter().position(|(k, _)| *k == key) {
                Some(p) => p,
                None => {
                    let quantile = scale_opts.get("type").str() == Some("quantile");
                    groups.push((
                        key.clone(),
                        Group {
                            name: c.name.clone(),
                            opts: Opt::obj(),
                            descriptor: None,
                            builder: DomainBuilder::new(quantile),
                            fields: Vec::new(),
                            constant: c.constant,
                            visual: c.visual,
                            members: Vec::new(),
                            guide: Opt::Null,
                            title_mark: None,
                        },
                    ));
                    groups.len() - 1
                }
            };
            let g = &mut groups[pos].1;
            g.opts.merge(&scale_opts);
            // 这个比例尺自己的坐标轴 / 图例选项（按 mark 顺序 G2 式合并）。
            let prefix = c.name.trim_end_matches(|ch: char| ch.is_ascii_digit());
            let guide_kind = if AXIS_CHANNELS.contains(&prefix) {
                Some("axis")
            } else if LEGEND_CHANNELS.contains(&prefix) {
                Some("legend")
            } else {
                None
            };
            if let Some(gk) = guide_kind
                && !g.members.iter().any(|(gm, _)| *gm == mi)
            {
                let mv = m.state.opts.get(gk);
                let entry = if mv.is_false() {
                    Opt::Bool(false)
                } else {
                    mv.get(prefix).clone()
                };
                g.guide = match entry {
                    Opt::Null => g.guide.clone(),
                    Opt::Bool(false) => Opt::Bool(false),
                    Opt::Bool(true) => Opt::obj(),
                    e if g.guide.is_false() || g.guide.is_null() => e,
                    e => g.guide.merged(&e),
                };
            }
            if g.descriptor.is_none() {
                g.descriptor = descriptor;
            }
            // 数组值字段展开出来的 `y.0`、`y.1` 在标题里收回成 `y`。
            // G2 只用第一个 mark 的通道字段作标题（plot.ts "Use the fields of the first channel"）：
            // 后面的 mark（groupY 的 `min of x` 等）不追加。
            // 第一个 mark 的通道没有字段（表达式、常量数组）时，坐标轴就没有标题——不往后找有
            // 字段的 mark（incomeLinkAnnotation：前面的 link 用表达式，散点的 `m` / `f` 不当标题）。
            if g.title_mark.is_none() {
                g.title_mark = Some(mi);
            }
            let first_mark = g.title_mark == Some(mi);
            if let Some(f) = c.field.as_ref().filter(|_| first_mark) {
                let base: Arc<str> = match f.rsplit_once('.') {
                    Some((head, tail))
                        if tail.chars().all(|ch| ch.is_ascii_digit()) && !head.is_empty() =>
                    {
                        Arc::from(head)
                    }
                    _ => f.clone(),
                };
                if !g.fields.contains(&base) {
                    g.fields.push(base);
                }
            }
            g.builder.add(
                &c.column,
                m.state.domain_index.as_ref().unwrap_or(&m.state.index),
            );
            g.members.push((mi, c.name.clone()));
        }
    }
    // 极坐标里转置后的 y 是角度（theta 饼图、radial 径向条）：不取整，否则饼合不拢。
    let (_, coord_kind) = crate::coord::parse(opts.get("coordinate"));
    let angular_y = coord_kind.polar && coord_kind.transposed;
    let mut scales = Vec::new();
    // 不画 y 轴时（迷你图 `axis: false`）没有刻度要对齐，取整只会在上下留空行。
    let y_axis_off = opts.get("axis").is_false() || opts.get("axis").get("y").is_false();
    for (key, mut g) in groups {
        if (angular_y || y_axis_off) && g.name.starts_with('y') && g.opts.get("nice").is_null() {
            g.opts.obj_mut().set("nice", Opt::Bool(false));
        }
        let kind = if g.visual {
            Kind::Identity
        } else if g.constant {
            Kind::Constant
        } else {
            let kind = infer_kind(&g.name, &g.builder, &g.opts, g.descriptor);
            // 日期字符串的位置通道默认当时间轴；但坐标轴的 tickFilter 按序号 `i` 挑刻度时
            // （G2 示例 `data[index].showLabel`），作者假定一个数据一个刻度——G2 里 JSON 日期
            // 本来就是分类。时间轴的刻度是整齐的日期，序号对不上数据行（只剩第一个刻度、还不是
            // 想标的那天），所以这时按分类（point / band）。显式写了 `type` 的不动。
            if kind == Kind::Time
                && crate::scale::is_position(&g.name)
                && g.opts.get("type").is_null()
                && index_tick_filter(opts.get("axis").get(key.as_str()))
            {
                crate::scale::ordinal_kind(&g.name, &g.opts)
            } else {
                kind
            }
        };
        let temporal = g.builder.is_temporal();
        if matches!(kind, Kind::Ordinal | Kind::Band | Kind::Point) {
            g.builder.keep_null();
        }
        let domain = g.builder.finish(kind);
        let idx = scales.len();
        // G2 `inferPadding`：theta 坐标系（饼、环）的带比例尺没有间距，否则扇形在圆心留洞。
        let mut scale_opts = g.opts;
        if kind == Kind::Band
            && opts.at("coordinate.type").str() == Some("theta")
            && scale_opts.get("defaultPadding").is_null()
        {
            scale_opts = scale_opts.with("defaultPadding", 0.0);
        }
        for (mi, ch) in &g.members {
            marks[*mi].scale_of.push((ch.clone(), idx));
        }
        scales.push(crate::scale::ScaleDesc {
            name: g.name,
            key: Arc::from(key),
            kind,
            domain,
            opts: scale_opts,
            fields: g.fields,
            temporal,
            pinned: Vec::new(),
            guide: g.guide,
        });
    }
    Ok(ViewPrep {
        key,
        area: view.area,
        opts,
        marks,
        scales,
        theme,
    })
}

/// 每个 mark 的 x / y 比例尺 key（只记录与默认 `x` / `y` 不同、或需要确定的那些）。
/// - `scale.y.key` 显式给出：用它；
/// - `scale.y.independent`：`y~<mark 序号>`，各自一个比例尺；但如果没有任何 mark 用共享的 `y`，
///   第一个独立的 mark 用 `y`（成为主坐标轴）。
fn position_keys(marks: &[MarkPrep]) -> Vec<HashMap<&'static str, String>> {
    let mut out: Vec<HashMap<&'static str, String>> = vec![HashMap::new(); marks.len()];
    for prefix in AXIS_CHANNELS {
        let has = |m: &MarkPrep| {
            m.state.channels.iter().any(|c| {
                !c.constant
                    && !c.visual
                    && c.name.trim_end_matches(|d: char| d.is_ascii_digit()) == prefix
            })
        };
        let scale = |m: &MarkPrep| m.state.opts.at("scale").get(prefix).clone();
        let independent = |m: &MarkPrep| {
            let s = scale(m);
            s.get("key").is_null() && s.get("independent").bool() == Some(true)
        };
        let shared = marks.iter().any(|m| {
            has(m) && !independent(m) && scale(m).get("key").str().is_none_or(|k| k == prefix)
        });
        let mut main_taken = shared;
        for (mi, m) in marks.iter().enumerate() {
            if !has(m) {
                continue;
            }
            if let Some(k) = scale(m).get("key").str() {
                out[mi].insert(prefix, k.to_string());
            } else if independent(m) {
                let key = if main_taken {
                    format!("{prefix}~{mi}")
                } else {
                    prefix.to_string()
                };
                main_taken = true;
                out[mi].insert(prefix, key);
            }
        }
    }
    out
}

/// 合并视图与 mark 上某通道的比例尺选项。
fn view_scale_opts(view: &Opt, mark: &Opt, channel: &str) -> Opt {
    let prefix = channel.trim_end_matches(|c: char| c.is_ascii_digit());
    let mut o = view
        .at("scale")
        .get(prefix)
        .merged(mark.at("scale").get(prefix));
    if prefix != channel {
        o.merge(mark.at("scale").get(channel));
    }
    // G2 axisBreaks 预处理：坐标轴上的 `breaks` 写进比例尺；`tickMethod` 同样可以写在坐标轴上。
    // `axis.x` 可以是数组（一个比例尺多条坐标轴，例如上下各一条）：取第一条写了的。
    let axis_key = |axis: &Opt, key: &str| -> Opt {
        match axis {
            Opt::Arr(items) => items
                .iter()
                .map(|a| a.get(key))
                .find(|v| !v.is_null())
                .cloned()
                .unwrap_or(Opt::Null),
            a => a.get(key).clone(),
        }
    };
    for key in ["breaks", "tickMethod"] {
        if o.get(key).is_null() {
            let mut from_axis = axis_key(mark.at("axis").get(prefix), key);
            if from_axis.is_null() {
                from_axis = axis_key(view.at("axis").get(prefix), key);
            }
            if !from_axis.is_null() {
                o.obj_mut().set(key, from_axis);
            }
        }
    }
    o
}

/// prepare 入口。
pub fn prepare(root: &Opt, registry: &Registry) -> Result<Prepared, SpecError> {
    let theme = Theme::from_opt(root.get("theme"));
    let mut views = Vec::new();
    let templated;
    let spec = if has_templates(root, true) {
        templated = with_templates(root, true);
        &templated
    } else {
        root
    };
    check_tree(spec, "$")?;
    expand(spec, Area::FULL, &Opt::Null, "$", registry, &mut views)?;
    // text 的 px 位置、偏移、换行宽度按 G2 画布尺寸（`width` / `height`，默认 640×480，
    // 与 spaceLayer 的换算一致）折算成绘图区的比例：视图在画布里占多大，就按多大的像素算。
    let (cw, ch) = (
        spec.get("width").num().unwrap_or(640.0).max(1.0),
        spec.get("height").num().unwrap_or(480.0).max(1.0),
    );
    let mut prepared = Vec::with_capacity(views.len());
    for (i, v) in views.into_iter().enumerate() {
        prepared.push(prepare_view(v, i, registry, &theme, (cw, ch))?);
    }
    sync_facet_scales(&mut prepared);
    for v in &mut prepared {
        // cartesian3D：相机、光源、深度与画布宽（深度按画布宽折算）在根节点上（G2 的 Chart 选项与
        // G 相机调用，转换工具记录成 `camera` / `light` / `depth`）。
        if v.opts.at("coordinate.type").str() == Some("cartesian3D") {
            let mut three = Opt::obj();
            for k in ["camera", "light", "depth", "width", "height"] {
                let o = if v.opts.get(k).is_null() {
                    spec.get(k)
                } else {
                    v.opts.get(k)
                };
                if !o.is_null() {
                    three.obj_mut().set(k, o.clone());
                }
            }
            v.opts.obj_mut().set("_three", three);
        }
        // 显式写了 G2 `padding`（数字或 paddingLeft…）时，px 坐标相对的是去掉留白后的绘图区
        // （messi 的球场：700×500 画布、padding 50，球场 600×400 正好铺满绘图区）。
        let whole = v.area.w >= 1.0 - 1e-9 && v.area.h >= 1.0 - 1e-9;
        let pad = |side: &str| {
            let key = format!("padding{side}");
            let of = |o: &Opt| o.get(&key).num().or_else(|| o.get("padding").num());
            of(&v.opts)
                .or_else(|| whole.then(|| of(spec)).flatten())
                .unwrap_or(0.0)
                .max(0.0)
        };
        let pw = (cw * v.area.w - pad("Left") - pad("Right")).max(1.0);
        let ph = (ch * v.area.h - pad("Top") - pad("Bottom")).max(1.0);
        let size = Opt::Arr(vec![Opt::Num(pw), Opt::Num(ph)]);
        for m in v
            .marks
            .iter_mut()
            .filter(|m| matches!(&*m.kind, "text" | "shape" | "interval"))
        {
            m.state.opts.obj_mut().set("_chartSize", size.clone());
        }
    }
    Ok(Prepared {
        views: prepared,
        theme,
        root: root.clone(),
    })
}

/// 检查用户写的节点树（每个节点的结构与名字，见 [`crate::check::check_node`]）。
fn check_tree(node: &Opt, path: &str) -> Result<(), SpecError> {
    crate::check::check_node(node, path)?;
    for (i, child) in node.get("children").arr().iter().enumerate() {
        check_tree(child, &format!("{path}.children[{i}]"))?;
    }
    Ok(())
}

/// G2 spec 模式的 `{…}` 模板表达式（`utils/expr.ts` parseOptionsExpr）只在这些键下面求值；
/// `children` 里的子节点按根节点同样处理。
const TEMPLATE_KEYS: [&str; 4] = ["style", "encode", "labels", "children"];

fn template_src(o: &Opt) -> Option<&str> {
    let s = o.str()?.trim();
    (s.len() >= 2 && s.starts_with('{') && s.ends_with('}')).then(|| &s[1..s.len() - 1])
}

/// 是否有 `{…}` 模板（只看 G2 会求值的键，不碰数据）。
fn has_templates(o: &Opt, root: bool) -> bool {
    match o {
        Opt::Arr(a) => a.iter().any(|x| has_templates(x, root)),
        Opt::Obj(obj) => obj.iter().any(|(k, v)| {
            if root {
                TEMPLATE_KEYS.contains(&k) && has_templates(v, k == "children")
            } else {
                has_templates(v, false)
            }
        }),
        o => !root && template_src(o).is_some(),
    }
}

/// 把 `{…}` 模板换成 termchart 表达式 `{expr: …}`。
fn with_templates(o: &Opt, root: bool) -> Opt {
    match o {
        Opt::Arr(a) => Opt::Arr(a.iter().map(|x| with_templates(x, root)).collect()),
        Opt::Obj(obj) => {
            let mut out = Opt::obj();
            for (k, v) in obj.iter() {
                let v = if !root {
                    with_templates(v, false)
                } else if TEMPLATE_KEYS.contains(&k) {
                    with_templates(v, k == "children")
                } else {
                    v.clone()
                };
                out.obj_mut().set(k, v);
            }
            out
        }
        o if !root => match template_src(o) {
            Some(src) => Opt::obj().with("expr", template_expr(src)),
            None => o.clone(),
        },
        o => o.clone(),
    }
}

/// G2 模板的参数按位置命名 a、b、c…（回调的 datum、index、data）：换成 termchart 表达式的
/// `d`、`i`；`c.length`（数据行数）换成 `__rows`。字符串字面量和属性名（`.` 之后）不改。
pub(crate) fn template_expr(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if matches!(c, '"' | '\'' | '`') {
            // 字符串字面量原样复制（含转义）。
            out.push(c);
            i += 1;
            while i < chars.len() {
                let ch = chars[i];
                out.push(ch);
                i += 1;
                if ch == '\\' && i < chars.len() {
                    out.push(chars[i]);
                    i += 1;
                } else if ch == c {
                    break;
                }
            }
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || matches!(chars[i], '_' | '$')) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let member = chars[..start]
                .iter()
                .rev()
                .find(|c| !c.is_whitespace())
                .is_some_and(|&p| p == '.');
            let rest: String = chars[i..].iter().collect();
            let after = rest.trim_start();
            match word.as_str() {
                "a" if !member => out.push('d'),
                "b" if !member => out.push('i'),
                "c" if !member && after.starts_with(".length") => {
                    out.push_str("__rows");
                    i += rest.len() - after.len() + ".length".len();
                }
                _ => out.push_str(&word),
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// 同一组分面之间同步 x / y 比例尺的定义域（G2 `syncFacetsScales`）：连续的取并集范围，
/// 离散的按出现顺序合并；`scale.y.facet: false` 的不参与。facetRect 按 `_facet.group` 分组，
/// facetCircle 的分面（只有 `facet: true`）算一组。
fn sync_facet_scales(views: &mut [ViewPrep]) {
    let group_of = |v: &ViewPrep| -> Option<i64> {
        if v.opts.get("facet").bool() != Some(true) {
            return None;
        }
        Some(v.opts.at("_facet.group").num().map_or(-1, |g| g as i64))
    };
    let mut groups: Vec<i64> = views.iter().filter_map(group_of).collect();
    groups.sort_unstable();
    groups.dedup();
    for g in groups {
        let members: Vec<usize> = (0..views.len())
            .filter(|&i| group_of(&views[i]) == Some(g))
            .collect();
        if members.len() < 2 {
            continue;
        }
        let synced = |s: &crate::scale::ScaleDesc| {
            matches!(&*s.key, "x" | "y") && s.opts.get("facet").bool() != Some(false)
        };
        let mut merged: HashMap<Arc<str>, crate::scale::Domain> = HashMap::new();
        for &i in &members {
            for s in views[i].scales.iter().filter(|s| synced(s)) {
                let entry = merged
                    .entry(s.key.clone())
                    .or_insert(crate::scale::Domain::Empty);
                *entry = match (
                    std::mem::replace(entry, crate::scale::Domain::Empty),
                    &s.domain,
                ) {
                    (crate::scale::Domain::Empty, d) => d.clone(),
                    (crate::scale::Domain::Num(a, b), crate::scale::Domain::Num(c, d)) => {
                        crate::scale::Domain::Num(a.min(*c), b.max(*d))
                    }
                    (crate::scale::Domain::Cat(mut a), crate::scale::Domain::Cat(b)) => {
                        for v in b {
                            if !a.contains(v) {
                                a.push(v.clone());
                            }
                        }
                        crate::scale::Domain::Cat(a)
                    }
                    (a, _) => a,
                };
            }
        }
        for &i in &members {
            for s in views[i].scales.iter_mut().filter(|s| synced(s)) {
                if let Some(d) = merged.get(&s.key) {
                    s.domain = d.clone();
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "prepare_test.rs"]
mod tests;

/// 比较函数的作用域：`a`、`b` 是两行的行号，其余同 `RowScope`（`d` 是 a 行）。
struct PairScope<'t> {
    row: RowScope<'t>,
    a: u32,
    b: u32,
}

impl crate::expr::Scope for PairScope<'_> {
    fn field(&self, name: &str) -> Value {
        self.row.field(name)
    }

    fn var(&self, name: &str) -> Option<Value> {
        match name {
            "a" => Some(Value::Num(self.a as f64)),
            "b" => Some(Value::Num(self.b as f64)),
            _ => self.row.var(name),
        }
    }

    fn row_field(&self, index: usize, name: &str) -> Value {
        self.row.row_field(index, name)
    }

    fn row_count(&self) -> Option<usize> {
        self.row.row_count()
    }
}
