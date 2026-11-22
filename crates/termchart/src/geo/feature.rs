//! GeoJSON 要素：从 spec 读取（Feature / FeatureCollection / 几何）、属性拍平、经纬网与球面。
//! 对应 G2 `geoView.ts` 的 `normalizeGeoJSON` / `normalizeDataSource`，经纬网移植自 d3-geo
//! （ISC）`src/graticule.js`。

use super::math::EPSILON;
use super::stream::{Geometry, P2};
use crate::data::Value;
use crate::opts::Opt;

/// 一个要素：id、拍平后的属性（`properties.name` 这样的点分字段名）、几何。
#[derive(Debug, Clone, PartialEq)]
pub struct Feature {
    /// 要素 id。
    pub id: Value,
    /// 属性（字段名带 `properties.` 前缀）。
    pub props: Vec<(String, Value)>,
    /// 几何；`None` 表示空几何。
    pub geometry: Option<Geometry>,
}

/// 把 `properties` 对象拍平为 `properties.a`、`properties.a.b` 字段。
pub fn props_of(o: &Opt) -> Vec<(String, Value)> {
    fn go(o: &Opt, prefix: &str, out: &mut Vec<(String, Value)>) {
        match o {
            Opt::Obj(obj) => {
                for (k, v) in obj.iter() {
                    go(v, &format!("{prefix}.{k}"), out);
                }
            }
            Opt::Arr(_) | Opt::Func(_) | Opt::Table(_) | Opt::Null => {}
            Opt::Str(s) => out.push((prefix.to_string(), Value::Str(s.clone()))),
            other => out.push((prefix.to_string(), other.to_value())),
        }
    }
    let mut out = Vec::new();
    go(o, "properties", &mut out);
    out
}

fn point(o: &Opt) -> Option<P2> {
    let a = o.arr();
    let (x, y) = (a.first()?.num()?, a.get(1)?.num()?);
    Some([x, y])
}

fn line(o: &Opt) -> Vec<P2> {
    o.arr().iter().filter_map(point).collect()
}

fn lines(o: &Opt) -> Vec<Vec<P2>> {
    o.arr().iter().map(line).collect()
}

/// GeoJSON 几何对象 → [`Geometry`]。
pub fn geometry_of(o: &Opt) -> Option<Geometry> {
    let c = o.get("coordinates");
    Some(match o.get("type").str()? {
        "Sphere" => Geometry::Sphere,
        "Point" => Geometry::Point(point(c)?),
        "MultiPoint" => Geometry::MultiPoint(line(c)),
        "LineString" => Geometry::LineString(line(c)),
        "MultiLineString" => Geometry::MultiLineString(lines(c)),
        "Polygon" => Geometry::Polygon(lines(c)),
        "MultiPolygon" => Geometry::MultiPolygon(c.arr().iter().map(lines).collect()),
        "GeometryCollection" => Geometry::Collection(
            o.get("geometries")
                .arr()
                .iter()
                .filter_map(geometry_of)
                .collect(),
        ),
        _ => return None,
    })
}

fn id_of(o: &Opt) -> Value {
    match o {
        Opt::Str(s) => Value::Str(s.clone()),
        other => other.to_value(),
    }
}

/// G2 `normalizeGeoJSON`：FeatureCollection / Feature / 几何 → 要素列表；数组逐个展开。
pub fn features_of(value: &Opt, out: &mut Vec<Feature>) {
    match value {
        Opt::Arr(items) => items.iter().for_each(|v| features_of(v, out)),
        Opt::Obj(_) => match value.get("type").str() {
            Some("FeatureCollection") => value
                .get("features")
                .arr()
                .iter()
                .for_each(|f| features_of(f, out)),
            Some("Feature") => out.push(Feature {
                id: id_of(value.get("id")),
                props: props_of(value.get("properties")),
                geometry: geometry_of(value.get("geometry")),
            }),
            Some(_) => {
                if let Some(g) = geometry_of(value) {
                    out.push(Feature {
                        id: Value::Null,
                        props: Vec::new(),
                        geometry: Some(g),
                    });
                }
            }
            None => {}
        },
        _ => {}
    }
}

/// `start..stop`（步长 step，不含 stop），同 d3-array `range`。
fn range(start: f64, stop: f64, step: f64) -> Vec<f64> {
    let n = ((stop - start) / step).ceil().max(0.0) as usize;
    (0..n).map(|i| start + i as f64 * step).collect()
}

/// d3 `geoGraticule10()`：每 10° 一条经纬线（主线到 ±90°，次线到 ±80°），精度 2.5°。
pub fn graticule10() -> Geometry {
    let (big_x0, big_x1, big_y0, big_y1) = (-180.0, 180.0, -90.0 + EPSILON, 90.0 - EPSILON);
    let (x0, x1, y0, y1) = (-180.0, 180.0, -80.0 - EPSILON, 80.0 + EPSILON);
    let (dx, dy, big_dx, big_dy, precision) = (10.0, 10.0, 90.0, 360.0, 2.5);
    let meridian = |ya: f64, yb: f64, step: f64| {
        let mut ys = range(ya, yb - EPSILON, step);
        ys.push(yb);
        move |x: f64| ys.iter().map(|&y| [x, y]).collect::<Vec<P2>>()
    };
    let parallel = |xa: f64, xb: f64, step: f64| {
        let mut xs = range(xa, xb - EPSILON, step);
        xs.push(xb);
        move |y: f64| xs.iter().map(|&x| [x, y]).collect::<Vec<P2>>()
    };
    let minor_x = meridian(y0, y1, 90.0);
    let minor_y = parallel(x0, x1, precision);
    let major_x = meridian(big_y0, big_y1, 90.0);
    let major_y = parallel(big_x0, big_x1, precision);
    let mut out: Vec<Vec<P2>> = Vec::new();
    out.extend(
        range((big_x0 / big_dx).ceil() * big_dx, big_x1, big_dx)
            .into_iter()
            .map(&major_x),
    );
    out.extend(
        range((big_y0 / big_dy).ceil() * big_dy, big_y1, big_dy)
            .into_iter()
            .map(&major_y),
    );
    out.extend(
        range((x0 / dx).ceil() * dx, x1, dx)
            .into_iter()
            .filter(|x| (x % big_dx).abs() > EPSILON)
            .map(&minor_x),
    );
    out.extend(
        range((y0 / dy).ceil() * dy, y1, dy)
            .into_iter()
            .filter(|y| (y % big_dy).abs() > EPSILON)
            .map(&minor_y),
    );
    Geometry::MultiLineString(out)
}
