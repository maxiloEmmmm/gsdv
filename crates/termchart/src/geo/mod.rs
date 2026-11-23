//! 地图：G2 `geoView` / `geoPath` 组合（`src/composition/{geoView,geoPath}.ts`，MIT）在终端里的实现。
//!
//! - 投影：移植 d3-geo（ISC）的投影原函数、球面裁剪（反子午线切割、小圆裁剪）、自适应重采样、
//!   矩形裁剪与 `albersUsa` 复合投影，见 [`projection`]。
//! - 数据：`feature` / `mesh`（TopoJSON 解码，移植 topojson-client，ISC）、`sphere`、
//!   `graticule10`；`join` 数据变换把外部行按键连接到要素上。
//! - 组合展开：`geoView` 展开成普通 `view`，`geoPath` 子节点变成内部 mark `geoPathMark`，
//!   其余子 mark（point、text、link…）的 x/y 通道按经纬度投影（[`mark::GeoWrap`]）。
//!
//! 要素属性拍平成 `properties.name` 这样的字段（表达式 `d.properties.name` 可以直接读取），
//! 另有内部列 `__geo` 指向要素几何。

mod clip;
mod feature;
mod mark;
mod math;
pub mod projection;
mod rect;
mod stream;
mod topojson;

pub use feature::Feature;
pub use stream::{Geometry, Part};

/// topojson-client 的 `feature(topology, topology.objects[name]).features`：把 TopoJSON 对象解码成
/// GeoJSON 要素数组（坐标已按 `transform` 还原）。宿主或注册闭包改写数据时用（G2 示例里的
/// `custom` 数据回调）；spec 里直接写 `{type: 'feature', name}` 数据变换即可。
pub fn topojson_features(topology: &Opt, name: &str) -> Option<Vec<Opt>> {
    let topo = topojson::Topology::parse(topology)?;
    let features = topo.features(name, topology.get("transform"))?;
    Some(features.iter().map(feature_to_geojson).collect())
}

fn feature_to_geojson(f: &Feature) -> Opt {
    let mut props = Opt::obj();
    for (k, v) in &f.props {
        let key = k.strip_prefix("properties.").unwrap_or(k);
        props.obj_mut().set(key, crate::opts::opt_of_value(v));
    }
    let mut out = Opt::obj();
    out.obj_mut().set("type", Opt::from("Feature"));
    if !matches!(f.id, Value::Null) {
        out.obj_mut().set("id", crate::opts::opt_of_value(&f.id));
    }
    out.obj_mut().set("properties", props);
    out.obj_mut().set(
        "geometry",
        f.geometry.as_ref().map_or(Opt::Null, geometry_to_geojson),
    );
    out
}

fn geometry_to_geojson(g: &Geometry) -> Opt {
    let pt = |p: &stream::P2| Opt::Arr(vec![Opt::Num(p[0]), Opt::Num(p[1])]);
    let line = |l: &[stream::P2]| Opt::Arr(l.iter().map(pt).collect());
    let poly = |p: &[Vec<stream::P2>]| Opt::Arr(p.iter().map(|r| line(r)).collect());
    let (kind, coords) = match g {
        Geometry::Sphere => ("Sphere", Opt::Null),
        Geometry::Point(p) => ("Point", pt(p)),
        Geometry::MultiPoint(ps) => ("MultiPoint", line(ps)),
        Geometry::LineString(l) => ("LineString", line(l)),
        Geometry::MultiLineString(ls) => ("MultiLineString", poly(ls)),
        Geometry::Polygon(p) => ("Polygon", poly(p)),
        Geometry::MultiPolygon(ps) => (
            "MultiPolygon",
            Opt::Arr(ps.iter().map(|p| poly(p)).collect()),
        ),
        Geometry::Collection(gs) => {
            let mut o = Opt::obj();
            o.obj_mut().set("type", Opt::from("GeometryCollection"));
            o.obj_mut().set(
                "geometries",
                Opt::Arr(gs.iter().map(geometry_to_geojson).collect()),
            );
            return o;
        }
    };
    let mut o = Opt::obj();
    o.obj_mut().set("type", Opt::from(kind));
    if !coords.is_null() {
        o.obj_mut().set("coordinates", coords);
    }
    o
}

use crate::data::{Column, Row, Table, Value};
use crate::expr::{Expr, RowScope};
use crate::mark::Registry;
use crate::model::MarkPrep;
use crate::opts::{Opt, table_of};
use crate::prepare::SpecError;
use projection::Projection;
use std::collections::HashMap;
use std::sync::Arc;

/// 内部 mark 名：geoView 里的 `geoPath` 子节点展开成它。
pub const GEO_PATH_MARK: &str = "geoPathMark";

fn err(path: &str, message: impl Into<String>) -> SpecError {
    SpecError {
        path: path.to_string(),
        message: message.into(),
    }
}

/// 注册地理 mark。
pub fn register(r: &mut Registry) {
    r.register(GEO_PATH_MARK, mark::GeoPath);
}

/// 是否是地理组合（`geoView` / `geoPath`）。
pub fn is_composition(ty: &str) -> bool {
    matches!(ty, "geoView" | "geoPath")
}

/// geoView 里的非 geoPath mark：包装成按经纬度投影的版本。
pub fn wrap(mut m: MarkPrep) -> MarkPrep {
    if !m.state.opts.get("__geo").is_null() && &*m.kind != GEO_PATH_MARK {
        m.mark = Arc::new(mark::GeoWrap {
            inner: m.mark.clone(),
        });
    }
    m
}

fn merge_data(child: &Opt, parent: &Opt) -> Opt {
    if child.is_null() {
        parent.clone()
    } else {
        child.clone()
    }
}

/// G2 `GeoPath` 组合：`{type: geoPath, …}` → `{type: geoView, children: [{type: geoPath, …}]}`。
fn geo_path_to_view(node: &Opt) -> Opt {
    const CHILD_KEYS: [&str; 10] = [
        "data", "scale", "encode", "style", "animate", "key", "state", "tooltip", "labels",
        "terminal",
    ];
    let mut view = Opt::obj();
    let mut child = Opt::obj().with("type", "geoPath");
    if let Some(o) = node.as_obj() {
        for (k, v) in o.iter() {
            if k == "type" {
                continue;
            }
            if CHILD_KEYS.contains(&k) {
                child.obj_mut().set(k, v.clone());
            } else {
                view.obj_mut().set(k, v.clone());
            }
        }
    }
    view.obj_mut().set("type", Opt::from("geoView"));
    view.obj_mut().set("children", Opt::Arr(vec![child]));
    view
}

/// geoPath 子节点的要素。
struct Layer {
    features: Vec<Feature>,
    /// 留给 prepare 的表格数据变换（join、filter…）。
    rest: Vec<Opt>,
    sphere: bool,
}

/// 读取 geoPath 的数据：数组、`{type: graticule10}`、`{type: sphere}`、`{value, transform}`；
/// `feature` / `mesh` 变换在这里先做（TopoJSON 不能转成表）。
fn load_layer(data: &Opt, path: &str) -> Result<Layer, SpecError> {
    let mut layer = Layer {
        features: Vec::new(),
        rest: Vec::new(),
        sphere: false,
    };
    let (value, transforms) = match data {
        Opt::Arr(_) => (data.clone(), Vec::new()),
        Opt::Obj(_) => match data.get("type").str() {
            Some("graticule10" | "graticule") => {
                layer.features.push(Feature {
                    id: Value::Null,
                    props: Vec::new(),
                    geometry: Some(feature::graticule10()),
                });
                (Opt::Null, data.get("transform").arr().to_vec())
            }
            Some("sphere") => {
                layer.sphere = true;
                layer.features.push(Feature {
                    id: Value::Null,
                    props: Vec::new(),
                    geometry: Some(Geometry::Sphere),
                });
                (Opt::Null, data.get("transform").arr().to_vec())
            }
            _ => (
                data.get("value").clone(),
                data.get("transform").arr().to_vec(),
            ),
        },
        _ => (Opt::Null, Vec::new()),
    };
    let mut decoded = false;
    for (i, t) in transforms.iter().enumerate() {
        match t.get("type").str() {
            Some(kind @ ("feature" | "mesh")) => {
                let topo = topojson::Topology::parse(&value).ok_or_else(|| {
                    err(
                        &format!("{path}.data.transform[{i}]"),
                        format!("{kind} 变换需要 TopoJSON 数据"),
                    )
                })?;
                let name = t.get("name").str().or_else(|| t.get("object").str());
                if kind == "mesh" {
                    layer.features.push(topo.mesh(name));
                } else {
                    let name = name.ok_or_else(|| {
                        err(&format!("{path}.data.transform[{i}].name"), "缺少对象名")
                    })?;
                    let feats = topo.features(name, value.get("transform")).ok_or_else(|| {
                        err(
                            &format!("{path}.data.transform[{i}].name"),
                            format!("TopoJSON 里没有对象 {name:?}"),
                        )
                    })?;
                    layer.features.extend(feats);
                }
                decoded = true;
            }
            _ => layer.rest.push(t.clone()),
        }
    }
    if !decoded && !value.is_null() {
        if value.get("type").str() == Some("Topology") {
            return Err(err(
                &format!("{path}.data"),
                "TopoJSON 需要先用 {type: 'feature', name} 变换成要素",
            ));
        }
        feature::features_of(&value, &mut layer.features);
    }
    Ok(layer)
}

/// 投影后的图层：要素表 + 路径表。
fn layer_tables(projection: &Projection, layer: &Layer) -> (Table, Table, Table, Table, Vec<Part>) {
    let mut rows: Vec<Vec<(String, Value)>> = Vec::with_capacity(layer.features.len());
    let (mut p0, mut p1) = (Vec::new(), Vec::new());
    let (mut v0, mut v1, mut closed) = (Vec::new(), Vec::new(), Vec::new());
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    let mut all_parts = Vec::new();
    for (i, f) in layer.features.iter().enumerate() {
        let mut row: Vec<(String, Value)> = Vec::with_capacity(f.props.len() + 2);
        row.push(("__geo".into(), Value::Num(i as f64)));
        if !f.id.is_null() {
            row.push(("id".into(), f.id.clone()));
        }
        row.extend(f.props.iter().cloned());
        rows.push(row);
        p0.push(v0.len() as f64);
        if let Some(g) = &f.geometry {
            for part in projection.path(g) {
                v0.push(xs.len() as f64);
                for p in &part.points {
                    xs.push(p[0]);
                    ys.push(p[1]);
                }
                v1.push(xs.len() as f64);
                closed.push(if part.closed { 1.0 } else { 0.0 });
                all_parts.push(part);
            }
        }
        p1.push(v0.len() as f64);
    }
    let table = Table::from_rows(rows);
    let mut feats = Table::new();
    feats.set_column("p0", Column::Num(p0));
    feats.set_column("p1", Column::Num(p1));
    let mut parts = Table::new();
    parts.set_column("v0", Column::Num(v0));
    parts.set_column("v1", Column::Num(v1));
    parts.set_column("closed", Column::Num(closed));
    let mut verts = Table::new();
    verts.set_column("x", Column::Num(xs));
    verts.set_column("y", Column::Num(ys));
    (table, feats, parts, verts, all_parts)
}

/// 默认 tooltip：标题为 `properties.name`（没有则 id），项为颜色通道与其余属性。
fn default_tooltip(table: &Table, encode: &Opt) -> Opt {
    let title = ["properties.name", "id"]
        .into_iter()
        .find(|f| table.column(f).is_some());
    let mut items = Vec::new();
    if let Some(field) = encode.get("color").str() {
        items.push(Opt::obj().with("channel", "color").with("name", field));
    }
    for name in table.names() {
        if Some(&**name) == title || !name.starts_with("properties.") || items.len() >= 5 {
            continue;
        }
        let short = name.trim_start_matches("properties.");
        items.push(Opt::obj().with("field", &**name).with("name", short));
    }
    let mut o = Opt::obj();
    if let Some(t) = title {
        o = o.with("title", t);
    }
    o.with("items", Opt::Arr(items))
}

fn has_unsupported_fn(o: &Opt) -> bool {
    match o {
        Opt::Obj(obj) => obj
            .iter()
            .any(|(k, v)| k == "__unsupported_fn" || has_unsupported_fn(v)),
        Opt::Arr(a) => a.iter().any(has_unsupported_fn),
        _ => false,
    }
}

/// 把 `geoView` / `geoPath` 节点展开成普通 `view`（G2 `GeoView` 组合）。
pub fn to_view(node: &Opt, parent_data: &Opt, path: &str) -> Result<Opt, SpecError> {
    let node = if node.get("type").str() == Some("geoPath") {
        geo_path_to_view(node)
    } else {
        node.clone()
    };
    let coordinate = node.get("coordinate").clone();
    let mut projection = Projection::from_opt(&coordinate);
    projection.set_scale(150.0);
    projection.set_translate(0.0, 0.0);
    let view_data = merge_data(node.get("data"), parent_data);
    let mut children = Vec::new();
    let mut outline: Option<[f64; 4]> = None;
    let mut sphere = false;
    // 经纬网是参考线：先画，免得盲文线把后面填充的陆地格子整格盖掉（终端一格只能有一种字形）。
    let mut order: Vec<(usize, &Opt)> = node.get("children").arr().iter().enumerate().collect();
    order.sort_by_key(|(_, c)| {
        !matches!(c.at("data.type").str(), Some("graticule10" | "graticule"))
    });
    for (i, child) in order {
        let child_path = format!("{path}.children[{i}]");
        let data = merge_data(child.get("data"), &view_data);
        let mut c = child.clone();
        if child.get("type").str() != Some("geoPath") {
            // 编码里有无法执行的 JS 函数时整层跳过，地图其余部分照常绘制。
            if has_unsupported_fn(child.get("encode")) {
                continue;
            }
            c.obj_mut().set("data", data);
            children.push(c);
            continue;
        }
        let layer = load_layer(&data, &child_path)?;
        let (table, feats, parts, verts, projected) = layer_tables(&projection, &layer);
        if layer.sphere {
            sphere = true;
        } else if let Some(b) = stream::bounds(&projected) {
            outline = Some(match outline {
                Some(o) => [
                    o[0].min(b[0]),
                    o[1].min(b[1]),
                    o[2].max(b[2]),
                    o[3].max(b[3]),
                ],
                None => b,
            });
        }
        let lines_only = layer.features.iter().all(|f| {
            matches!(
                f.geometry,
                Some(
                    Geometry::LineString(_)
                        | Geometry::MultiLineString(_)
                        | Geometry::Point(_)
                        | Geometry::MultiPoint(_)
                ) | None
            )
        });
        // 球面默认只画轮廓（G2 会用默认色填满整个球面并盖住下面的图层，终端里没有意义）。
        let fill = child.at("style.fill").str();
        let hollow = fill == Some("none")
            || child.at("encode.shape").str() == Some("hollow")
            || lines_only
            || (layer.sphere && fill.is_none());
        let o = c.obj_mut();
        o.set("type", Opt::from(GEO_PATH_MARK));
        let mut d = Opt::obj().with("value", Opt::Table(Arc::new(table.clone())));
        d.obj_mut().set("transform", Opt::Arr(layer.rest));
        o.set("data", d);
        o.set("__geo_features", Opt::from(feats));
        o.set("__geo_parts", Opt::from(parts));
        o.set("__geo_verts", Opt::from(verts));
        if child.get("tooltip").is_null() {
            o.set("tooltip", default_tooltip(&table, child.get("encode")));
        }
        if hollow && child.at("encode.shape").is_null() {
            let mut enc = child.get("encode").clone();
            enc.obj_mut().set("shape", Opt::from("hollow"));
            o.set("encode", enc);
        }
        children.push(c);
    }
    let bounds = if sphere {
        stream::bounds(&projection.path(&Geometry::Sphere))
    } else {
        outline
    }
    .unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let geo = Opt::obj()
        .with("coordinate", coordinate)
        .with("bounds", bounds.to_vec());
    for c in &mut children {
        c.obj_mut().set("__geo", geo.clone());
    }
    let mut view = node.clone();
    let o = view.obj_mut();
    o.set("type", Opt::from("view"));
    o.remove("coordinate");
    o.set("data", view_data);
    o.set(
        "scale",
        Opt::obj()
            .with("x", Opt::obj().with("type", "identity"))
            .with("y", Opt::obj().with("type", "identity"))
            .merged(node.get("scale")),
    );
    o.set("axis", Opt::Bool(false));
    o.set("children", Opt::Arr(children));
    Ok(view)
}

/// 连接键：字段名或 `{expr}`。
enum Key {
    Field(String),
    Expr(Expr),
}

impl Key {
    fn parse(o: &Opt, path: &str) -> Result<Key, SpecError> {
        match o {
            Opt::Str(s) => Ok(Key::Field(s.to_string())),
            Opt::Obj(_) => {
                let src = o
                    .get("expr")
                    .str()
                    .ok_or_else(|| err(path, "连接键应为字段名或 {expr}"))?;
                Expr::parse(src)
                    .map(Key::Expr)
                    .map_err(|e| err(path, e.to_string()))
            }
            _ => Err(err(path, "连接键应为字段名或 {expr}")),
        }
    }

    fn get(&self, table: &Table, r: usize) -> Value {
        match self {
            Key::Field(f) => table.get(r, f),
            Key::Expr(e) => e.eval(&RowScope {
                row: Row { table, index: r },
                value: None,
            }),
        }
    }
}

/// G2 `join` 数据变换：`{join: 行, on: [key, fromKey], select, as, unknown}`，取第一条匹配行。
pub fn join(table: Arc<Table>, spec: &Opt, path: &str) -> Result<Arc<Table>, SpecError> {
    let other = table_of(spec.get("join")).unwrap_or_else(|| Arc::new(Table::new()));
    let on = spec.get("on").arr();
    if on.len() != 2 {
        return Err(err(&format!("{path}.on"), "on 应为 [key, fromKey]"));
    }
    let key = Key::parse(&on[0], &format!("{path}.on[0]"))?;
    let from_key = Key::parse(&on[1], &format!("{path}.on[1]"))?;
    let mut index: HashMap<Arc<str>, usize> = HashMap::new();
    for r in 0..other.len() {
        let k = from_key.get(&other, r);
        if !k.is_null() {
            index.entry(k.to_key()).or_insert(r);
        }
    }
    let select: Vec<String> = spec
        .get("select")
        .arr()
        .iter()
        .filter_map(|s| s.str().map(str::to_string))
        .collect();
    let as_names: Vec<String> = match spec.get("as").arr() {
        a if a.len() == select.len() => a
            .iter()
            .map(|s| s.str().unwrap_or_default().to_string())
            .collect(),
        _ => select.clone(),
    };
    let unknown = spec.get("unknown").to_value();
    let matched: Vec<Option<usize>> = (0..table.len())
        .map(|r| {
            let k = key.get(&table, r);
            (!k.is_null())
                .then(|| index.get(&k.to_key()).copied())
                .flatten()
        })
        .collect();
    let mut out = (*table).clone();
    for (s, a) in select.iter().zip(&as_names) {
        let values: Vec<Value> = matched
            .iter()
            .map(|m| m.map_or_else(|| unknown.clone(), |r| other.get(r, s)))
            .collect();
        out.set_column(a.as_str(), Column::from_values(values));
    }
    Ok(Arc::new(out))
}

#[cfg(test)]
#[path = "geo_test.rs"]
mod tests;
