use super::*;
use crate::{Chart, ChartState};
use std::time::Instant;

fn json(text: &str) -> Opt {
    Opt::from_json(&serde_json::from_str(text).expect("json"))
}

/// topojson-client README 里的小拓扑（node 里 `topojson.feature` 的结果作对照）。
const TOPO: &str = r#"{"type":"Topology","transform":{"scale":[1,1],"translate":[0,0]},
 "objects":{"example":{"type":"GeometryCollection","geometries":[
   {"type":"Polygon","id":"a","properties":{"name":"A"},"arcs":[[0,1]]},
   {"type":"LineString","arcs":[-2]}]}},
 "arcs":[[[0,0],[1,0],[0,1]],[[1,1],[-1,0],[0,-1]]]}"#;

#[test]
fn topojson_feature_decodes_delta_arcs_like_topojson_client() {
    let topo = json(TOPO);
    let t = topojson::Topology::parse(&topo).expect("拓扑");
    let fs = t.features("example", topo.get("transform")).expect("对象");
    assert_eq!(fs.len(), 2);
    assert_eq!(fs[0].id, Value::Str("a".into()));
    assert_eq!(
        fs[0].props,
        vec![("properties.name".to_string(), Value::Str("A".into()))]
    );
    assert_eq!(
        fs[0].geometry,
        Some(Geometry::Polygon(vec![vec![
            [0.0, 0.0],
            [1.0, 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
            [0.0, 0.0]
        ]]))
    );
    // 负弧号表示反向。
    assert_eq!(
        fs[1].geometry,
        Some(Geometry::LineString(vec![
            [0.0, 0.0],
            [0.0, 1.0],
            [1.0, 1.0]
        ]))
    );
    assert!(t.features("missing", topo.get("transform")).is_none());
}

#[test]
fn topojson_mesh_takes_each_arc_once() {
    let topo = json(TOPO);
    let t = topojson::Topology::parse(&topo).unwrap();
    let Some(Geometry::MultiLineString(lines)) = t.mesh(Some("example")).geometry else {
        panic!("应为 MultiLineString");
    };
    assert_eq!(lines.len(), 2);
}

#[test]
fn geojson_features_flatten_properties() {
    let mut out = Vec::new();
    feature::features_of(
        &json(
            r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","id":"716","properties":{"name":"Zimbabwe","meta":{"pop":1}},
             "geometry":{"type":"Point","coordinates":[30,-20]}}]}"#,
        ),
        &mut out,
    );
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].id, Value::Str("716".into()));
    assert!(
        out[0]
            .props
            .contains(&("properties.meta.pop".to_string(), Value::Num(1.0)))
    );
    assert_eq!(out[0].geometry, Some(Geometry::Point([30.0, -20.0])));
}

#[test]
fn join_attaches_first_matching_row_and_expression_keys() {
    let mut t = Table::new();
    t.set_column(
        "properties.name",
        Column::from_values(vec![Value::from("A"), Value::from("B"), Value::from("C")]),
    );
    let spec = json(
        r#"{"type":"join","join":[{"name":"A","v":1},{"name":"B","v":2},{"name":"A","v":9}],
            "on":[{"expr":"d.properties.name"},"name"],"select":["v"],"as":["value"]}"#,
    );
    let out = join(Arc::new(t), &spec, "$").expect("join");
    assert_eq!(out.get(0, "value"), Value::Num(1.0));
    assert_eq!(out.get(1, "value"), Value::Num(2.0));
    assert!(out.get(2, "value").is_null());
}

#[test]
fn geo_path_composition_expands_to_view_with_geo_marks() {
    let node = json(
        r#"{"type":"geoPath","coordinate":{"type":"equirectangular"},"legend":false,
            "data":[{"type":"Feature","id":1,"properties":{"name":"box"},
              "geometry":{"type":"Polygon","coordinates":[[[0,0],[0,10],[10,10],[10,0],[0,0]]]}}],
            "encode":{"color":"properties.name"}}"#,
    );
    let view = to_view(&node, &Opt::Null, "$").expect("展开");
    assert_eq!(view.get("type").str(), Some("view"));
    assert!(view.get("legend").is_false());
    let child = &view.get("children").arr()[0];
    assert_eq!(child.get("type").str(), Some(GEO_PATH_MARK));
    assert_eq!(child.at("encode.color").str(), Some("properties.name"));
    assert_eq!(child.at("tooltip.title").str(), Some("properties.name"));
    let b: Vec<f64> = child
        .at("__geo.bounds")
        .arr()
        .iter()
        .filter_map(Opt::num)
        .collect();
    assert_eq!(b.len(), 4);
    assert!(b[2] > b[0] && b[3] > b[1]);
}

fn render(spec: &str, w: u16, h: u16) -> String {
    let mut chart = Chart::from_json(spec).expect("spec");
    chart
        .render(w, h, &ChartState::default(), Instant::now())
        .to_plain()
}

#[test]
fn geo_view_renders_land_sphere_and_projected_points() {
    let spec = r#"{"type":"geoView","coordinate":{"type":"equirectangular"},"children":[
        {"type":"geoPath","data":{"type":"sphere"},"style":{"stroke":"black"}},
        {"type":"geoPath","data":[{"type":"Feature","properties":{},
          "geometry":{"type":"Polygon","coordinates":[[[-150,-60],[-150,-10],[-10,-10],[-10,-60],[-150,-60]]]}}]},
        {"type":"point","data":[{"lon":90,"lat":45}],"encode":{"x":"lon","y":"lat","shape":"point"},
         "style":{"r":8}}]}"#;
    let text = render(spec, 40, 20);
    // 等距圆柱投影 2:1，终端格子 1:2：40×20 里地图占 40×10（上下居中）。
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 10, "{text}");
    // 左下的多边形填充成方块，且只在左半边。
    let fill_rows: Vec<usize> = (0..lines.len())
        .filter(|&i| lines[i].contains('█'))
        .collect();
    assert!(fill_rows.len() >= 3 && fill_rows[0] >= 5, "{text}");
    for &i in &fill_rows {
        let col = lines[i].chars().position(|c| c == '█').unwrap();
        assert!(col < 20, "填充应在左半边：\n{text}");
    }
    // 球面轮廓：四边是盲文线。
    assert!(
        lines[0]
            .chars()
            .all(|c| ('\u{2800}'..='\u{28FF}').contains(&c))
    );
    // (90°E, 45°N) 投影到右上方：第 2 行、约 3/4 宽处。
    let row: Vec<char> = lines[2].chars().collect();
    assert!(row[26..33].iter().any(|c| *c != ' '), "{text}");
}

#[test]
fn choropleth_with_topojson_feature_and_join() {
    let spec = format!(
        r#"{{"type":"geoPath","coordinate":{{"type":"mercator"}},
            "data":{{"type":"inline","value":{TOPO},
              "transform":[{{"type":"feature","name":"example"}},
                {{"type":"join","join":[{{"id":"a","rate":5}}],"on":["id","id"],"select":["rate"]}}]}},
            "encode":{{"color":"rate"}}}}"#
    );
    let mut chart = Chart::from_json(&spec).expect("spec");
    chart.render(30, 12, &ChartState::default(), Instant::now());
    let plan = chart.plan().expect("plan");
    assert_eq!(plan.elements.len(), 2);
    assert_eq!(plan.elements[0].title, "A");
}

#[test]
fn topology_without_feature_transform_is_a_spec_error() {
    let spec = format!(r#"{{"type":"geoPath","data":{{"value":{TOPO}}}}}"#);
    let err = Chart::from_json(&spec).err().expect("应报错");
    assert!(err.message.contains("feature"), "{err}");
}
