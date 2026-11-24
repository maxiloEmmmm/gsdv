use crate::Chart;
use crate::model::ViewPlan;
use crate::state::ChartState;
use std::time::Instant;

#[test]
fn facet_with_many_distinct_values_is_capped_and_fast() {
    let started = Instant::now();
    let rows: Vec<String> = (0..20_000)
        .map(|i| format!(r#"{{"a": {i}, "b": {}, "v": {i}}}"#, i % 300))
        .collect();
    let spec = format!(
        r#"{{"type": "facetRect", "data": [{}], "encode": {{"x": "a", "y": "b"}},
            "children": [{{"type": "point", "encode": {{"x": "v", "y": "v"}}}}]}}"#,
        rows.join(",")
    );
    let mut c = Chart::from_json(&spec).expect("spec");
    c.render(80, 20, &ChartState::default(), Instant::now());
    assert!(c.plan().is_some_and(|p| p.views.len() <= 1100));
    assert!(started.elapsed() < std::time::Duration::from_secs(30));
}

#[test]
fn distinct_matches_vec_contains_semantics() {
    use crate::data::{Distinct, Value};
    let mut d = Distinct::default();
    for v in [
        Value::from(1.0),
        Value::from(-0.0),
        Value::from(0.0),
        Value::from(f64::NAN),
        Value::from(f64::NAN),
        Value::from("1"),
        Value::from(1.0),
        Value::Null,
        Value::Null,
    ] {
        d.insert(v);
    }
    assert_eq!(d.values.len(), 6);
}

#[test]
fn slice_data_transform_follows_js_negative_indices() {
    use crate::data::js_slice_range;
    assert_eq!(js_slice_range(Some(-5.0), None, 8), (3, 8));
    assert_eq!(js_slice_range(Some(1.0), Some(-1.0), 8), (1, 7));
    assert_eq!(js_slice_range(Some(-100.0), Some(2.0), 8), (0, 2));
    assert_eq!(js_slice_range(Some(6.0), Some(2.0), 8), (6, 6));
    assert_eq!(js_slice_range(None, Some(1e300), 8), (0, 8));
    let spec = r#"{"type": "interval", "encode": {"x": "k", "y": "v"},
        "data": {"type": "inline", "value": [{"k": "a", "v": 1}, {"k": "b", "v": 2},
                 {"k": "c", "v": 3}, {"k": "d", "v": 4}],
                 "transform": [{"type": "slice", "start": -2}]}}"#;
    let (c, _) = render(spec, 30, 8);
    assert_eq!(c.plan().map(|p| p.elements.len()), Some(2));
}

#[test]
fn huge_counts_in_specs_are_clamped() {
    let started = Instant::now();
    let rows = (1..=20).map(|i| {
        vec![
            ("x", crate::data::Value::from(f64::from(i))),
            ("y", crate::data::Value::from(f64::from(i * i % 7))),
        ]
    });
    let table = crate::data::Table::from_rows(rows);
    let spec = crate::opt! {"type" => "regression", "method" => "polynomial", "order" => 1e9};
    let _ = super::regression(&table, &spec);
    let data = r#"[{"x": 1, "y": 2}, {"x": 2, "y": 3}, {"x": 3, "y": 1}]"#;
    let specs = [
        format!(
            r#"{{"type": "area", "data": {{"type": "inline", "value": {data},
                "transform": [{{"type": "kde", "field": "y", "size": 1e9}}]}},
                "encode": {{"x": "y", "y": "size"}}}}"#
        ),
        format!(
            r#"{{"type": "cell", "data": {data}, "encode": {{"x": "x", "y": "y", "color": "y"}},
                "scale": {{"color": {{"type": "quantize", "count": 1e9}}}}}}"#
        ),
        format!(
            r#"{{"type": "point", "data": {data}, "encode": {{"x": "x", "y": "y", "size": "y"}},
                "scale": {{"size": {{"type": "quantile", "count": 1e9}}}}}}"#
        ),
        r#"{"type": "sankey", "layout": {"iterations": 1e12},
            "data": [{"source": "a", "target": "b", "value": 1},
                     {"source": "b", "target": "c", "value": 2}]}"#
            .to_string(),
    ];
    for spec in specs {
        let _ = render(&spec, 40, 10);
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

fn render(json: &str, w: u16, h: u16) -> (Chart, String) {
    let mut c = Chart::from_json(json).expect("spec");
    let text = c
        .render(w, h, &ChartState::default(), Instant::now())
        .to_plain();
    (c, text)
}

/// 分面数据：series 1..4（第 4 个的 y 最大），每个 3 个点，另有 kind 两类。
fn rows4() -> String {
    let mut rows = Vec::new();
    for s in 1..=4 {
        for (x, y, k) in [(1, 2, "a"), (5, 7, "b"), (9, 4 * s, "a")] {
            rows.push(format!(
                r#"{{"series": {s}, "x": {x}, "y": {y}, "kind": "{k}", "g": "{}"}}"#,
                if s % 2 == 0 { "even" } else { "odd" }
            ));
        }
    }
    format!("[{}]", rows.join(","))
}

/// 分面格子（有 `_facet` 的视图）按出现顺序。
fn cells(c: &mut Chart) -> Vec<ViewPlan> {
    let prep = c.prepare().expect("prepared").clone();
    c.plan()
        .expect("plan")
        .views
        .iter()
        .enumerate()
        .filter(|(i, _)| !prep.views[*i].opts.get("_facet").is_null())
        .map(|(_, v)| v.clone())
        .collect()
}

#[test]
fn facet_rect_syncs_position_scales_and_aligns_plots() {
    let spec = format!(
        r#"{{"type": "facetRect", "data": {}, "encode": {{"x": "series"}},
            "children": [{{"type": "point", "encode": {{"x": "x", "y": "y"}}}}]}}"#,
        rows4()
    );
    let (mut c, text) = render(&spec, 80, 16);
    let cells = cells(&mut c);
    assert_eq!(cells.len(), 4);
    // 定义域同步：每格的 y 都到 16（第 4 格的最大值）。
    for v in &cells {
        let y = v.scales.iter().find(|s| &*s.key == "y").expect("y");
        assert!(y.d1 >= 16.0, "{text}");
    }
    // 同一行的绘图区上下对齐、宽度相同；只有第一列画 y 轴，四格都画 x 轴。
    assert!(cells.iter().all(|v| v.plot.1 == cells[0].plot.1));
    assert!(cells.iter().all(|v| v.plot.2 == cells[0].plot.2));
    assert!(
        cells[0]
            .axes
            .iter()
            .any(|a| a.position == "left" && a.ticks.iter().any(|t| t.show))
    );
    for v in &cells[1..] {
        // 内部分面的 y 轴只留网格线，不画标签。
        assert!(
            v.axes
                .iter()
                .filter(|a| a.position == "left")
                .all(|a| a.ticks.iter().all(|t| !t.show))
        );
        assert!(v.plot.0 > cells[0].plot.0);
    }
    assert!(
        cells
            .iter()
            .all(|v| v.axes.iter().any(|a| a.position == "bottom"))
    );
    // 列标题在绘图区上方，不和顶部网格线同一行。
    for v in &cells {
        let (_, y, _, _) = v.captions[0];
        assert!(y < v.plot.1 as i32 - 1 || y < v.plot.1 as i32, "{text}");
    }
    assert!(
        text.lines().next().unwrap().contains('1') && text.contains('4'),
        "{text}"
    );
}

#[test]
fn facet_rect_keeps_all_children_and_facet_false_child_sees_all_data() {
    let spec = format!(
        r#"{{"type": "facetRect", "data": {}, "encode": {{"x": "series"}},
            "children": [
              {{"type": "point", "facet": false, "encode": {{"x": "x", "y": "y"}}}},
              {{"type": "line", "encode": {{"x": "x", "y": "y"}}}}]}}"#,
        rows4()
    );
    let (mut c, _) = render(&spec, 80, 16);
    let prep = c.prepare().unwrap().clone();
    let cell = prep
        .views
        .iter()
        .find(|v| !v.opts.get("_facet").is_null())
        .unwrap();
    assert_eq!(cell.marks.len(), 2);
    assert_eq!(
        cell.marks[0].state.data.len(),
        12,
        "facet: false 用全部数据"
    );
    assert_eq!(cell.marks[1].state.data.len(), 3, "分面数据");
}

#[test]
fn facet_rect_order_follows_scale_domain_and_facet_scale_does_not_leak() {
    // 分面的 scale.x.domain 决定列顺序；它描述的是列，不能变成子 mark 的 x 定义域。
    let spec = format!(
        r#"{{"type": "facetRect", "data": {}, "encode": {{"x": "g"}},
            "scale": {{"x": {{"domain": ["even", "odd"]}}}},
            "children": [{{"type": "interval", "encode": {{"x": "kind", "y": "y"}}}}]}}"#,
        rows4()
    );
    let (mut c, text) = render(&spec, 60, 14);
    let cells = cells(&mut c);
    assert_eq!(cells.len(), 2);
    assert_eq!(cells[0].captions[0].3, "even");
    assert_eq!(cells[1].captions[0].3, "odd");
    let x = cells[0].scales.iter().find(|s| &*s.key == "x").unwrap();
    assert_eq!(x.cats.len(), 2, "子 mark 的 x 是 kind（a、b）");
    assert!(c.plan().unwrap().elements.len() >= 6, "{text}");
}

#[test]
fn facet_rect_draws_one_legend_at_requested_position_and_row_titles_on_right() {
    let spec = format!(
        r#"{{"type": "facetRect", "data": {}, "encode": {{"y": "g"}},
            "legend": {{"color": {{"position": "right"}}}},
            "children": [{{"type": "point", "encode": {{"x": "x", "y": "y", "color": "kind"}}}}]}}"#,
        rows4()
    );
    let (mut c, text) = render(&spec, 70, 20);
    let cells = cells(&mut c);
    let plan = c.plan().unwrap();
    let legends: Vec<_> = plan.views.iter().flat_map(|v| &v.legends).collect();
    assert_eq!(legends.len(), 1, "{text}");
    assert_eq!(cells.len(), 2);
    // 竖排图例在所有绘图区右边，行标题在每行右侧。
    let max_right = cells
        .iter()
        .map(|v| (v.plot.0 + v.plot.2) as i32)
        .max()
        .unwrap();
    assert!(legends[0].items.iter().all(|it| it.x > max_right), "{text}");
    assert!(legends[0].items[0].y != legends[0].items[1].y, "竖排");
    for v in &cells {
        let (x, y, _, t) = &v.captions[0];
        assert!(*x >= (v.plot.0 + v.plot.2) as i32, "{text}");
        assert!(*y >= v.plot.1 as i32 && *y < (v.plot.1 + v.plot.3) as i32);
        assert!(t == "odd" || t == "even");
    }
}

#[test]
fn facet_rect_share_size_gives_bigger_groups_more_room() {
    let mut rows = Vec::new();
    for i in 0..9 {
        rows.push(format!(r#"{{"c": "big", "v": {i}}}"#));
    }
    rows.push(r#"{"c": "small", "v": 1}"#.to_string());
    let spec = format!(
        r#"{{"type": "facetRect", "data": [{}], "encode": {{"x": "c"}}, "shareSize": true,
            "children": [{{"type": "point", "encode": {{"x": "v", "y": "v"}}, "axis": false}}]}}"#,
        rows.join(",")
    );
    let (mut c, _) = render(&spec, 60, 12);
    let cells = cells(&mut c);
    assert!(cells[0].plot.2 > cells[1].plot.2 * 3.0);
}

#[test]
fn nested_facet_rect_lays_inner_grid_inside_outer_cell() {
    let spec = format!(
        r#"{{"type": "facetRect", "data": {}, "encode": {{"y": "g"}},
            "children": [{{"type": "facetRect", "encode": {{"x": "kind"}},
              "children": [{{"type": "point", "encode": {{"x": "x", "y": "y"}}, "axis": false}}]}}]}}"#,
        rows4()
    );
    let (mut c, text) = render(&spec, 70, 20);
    let prep = c.prepare().unwrap().clone();
    let plan = c.plan().unwrap();
    let outer: Vec<usize> = (0..prep.views.len())
        .filter(|&i| prep.views[i].opts.at("_facet.group").num() == Some(0.0))
        .collect();
    let inner: Vec<usize> = (0..prep.views.len())
        .filter(|&i| {
            prep.views[i]
                .opts
                .at("_facet.group")
                .num()
                .is_some_and(|g| g > 0.0)
        })
        .collect();
    assert_eq!(outer.len(), 2);
    assert_eq!(inner.len(), 4, "两个外层格子各有 a、b 两列");
    // 内层格子落在某个外层格子的绘图区里。
    for &i in &inner {
        let (x, y, w, h) = plan.views[i].rect;
        assert!(
            outer.iter().any(|&o| {
                let (ox, oy, ow, oh) = plan.views[o].plot;
                f64::from(x) >= ox
                    && f64::from(y) >= oy
                    && f64::from(x + w) <= ox + ow + 0.5
                    && f64::from(y + h) <= oy + oh + 0.5
            }),
            "{text}"
        );
    }
}

#[test]
fn theta_pie_angle_scale_is_not_niced_so_the_pie_closes() {
    let spec = r#"{"type": "interval", "data": [{"k": "a", "v": 37}, {"k": "b", "v": 26}],
        "encode": {"y": "v", "color": "k"}, "transform": [{"type": "stackY"}],
        "coordinate": {"type": "theta"}}"#;
    let (c, _) = render(spec, 40, 16);
    let view = &c.plan().unwrap().views[0];
    let y = view.scales.iter().find(|s| &*s.key == "y").unwrap();
    assert_eq!(y.d1, 63.0);
}

#[test]
fn constant_position_encode_joins_shared_scale() {
    // G2：位置通道的常量是普通的值列（y: 100 的背景条与 y: v 共用比例尺）。
    let spec = r#"{"type": "view", "data": [{"k": "a", "v": 40}, {"k": "b", "v": 60}], "children": [
        {"type": "interval", "encode": {"x": "k", "y": 100}},
        {"type": "interval", "encode": {"x": "k", "y": "v"}}]}"#;
    let (c, _) = render(spec, 40, 16);
    let view = &c.plan().unwrap().views[0];
    let ys: Vec<_> = view
        .scales
        .iter()
        .filter(|s| s.name.starts_with('y'))
        .collect();
    assert_eq!(ys.len(), 1);
    assert!(ys[0].d1 >= 100.0);
}

#[test]
fn space_layer_child_pixel_box_becomes_a_proportional_area() {
    let spec = r#"{"type": "spaceLayer", "data": [{"k": "a", "v": 1}, {"k": "b", "v": 2}],
        "children": [
          {"type": "interval", "encode": {"x": "k", "y": "v"}},
          {"type": "interval", "x": 320, "y": 0, "width": 320, "height": 240,
           "encode": {"y": "v", "color": "k"}, "transform": [{"type": "stackY"}],
           "coordinate": {"type": "theta"}, "legend": false}]}"#;
    let (c, _) = render(spec, 80, 24);
    let views = &c.plan().unwrap().views;
    assert_eq!(views[0].rect, (0, 0, 80, 24));
    assert_eq!(views[1].rect, (40, 0, 40, 12), "右上四分之一");
}

#[test]
fn repeat_matrix_position_builds_square_matrix_with_outer_axes() {
    let spec = r#"{"type": "repeatMatrix",
        "data": [{"a": 1, "b": 5, "c": 9}, {"a": 2, "b": 3, "c": 7}, {"a": 3, "b": 4, "c": 8}],
        "encode": {"position": ["a", "b", "c"]},
        "children": [{"type": "point"}]}"#;
    let (mut c, text) = render(spec, 90, 30);
    let cells = cells(&mut c);
    assert_eq!(cells.len(), 9, "{text}");
    // 第一行的 y 是倒序的最后一个字段 c，第一列的 x 是 a。
    let y0 = cells[0].scales.iter().find(|s| &*s.key == "y").unwrap();
    let x0 = cells[0].scales.iter().find(|s| &*s.key == "x").unwrap();
    assert!(y0.d1 >= 9.0 && x0.d1 <= 3.5, "{text}");
    // 各格不同步：右上格的 x 是 c（7..9）。
    let x2 = cells[2].scales.iter().find(|s| &*s.key == "x").unwrap();
    assert!(x2.d0 >= 6.0, "{text}");
    // 只有最下行有 x 轴标签、最左列有 y 轴标签。
    let labelled = |v: &ViewPlan, pos: &str| {
        v.axes
            .iter()
            .any(|a| a.position == pos && a.ticks.iter().any(|t| t.show))
    };
    assert!(labelled(&cells[0], "left") && !labelled(&cells[1], "left"));
    assert!(labelled(&cells[6], "bottom") && !labelled(&cells[0], "bottom"));
    assert_eq!(text.matches('○').count(), 27, "{text}");
}

#[test]
fn threshold_colour_scales_get_one_legend_item_per_bucket() {
    let spec = r##"{"type": "cell", "data": [{"x": "a", "v": 5}, {"x": "b", "v": 50}, {"x": "c", "v": 500}],
        "encode": {"x": "x", "color": "v"},
        "scale": {"color": {"type": "threshold", "domain": [10, 100], "range": ["#eee", "pink", "red"]}}}"##;
    let (c, text) = render(spec, 60, 12);
    let legend = &c.plan().unwrap().views[0].legends[0];
    let labels: Vec<&str> = legend.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, vec!["< 10", "10–100", "≥ 100"], "{text}");
    assert_ne!(legend.items[0].color, legend.items[2].color);
}

#[test]
fn boxplot_axis_titles_use_the_original_fields() {
    let mut rows = Vec::new();
    for (g, base) in [("a", 10), ("b", 20)] {
        for i in 0..8 {
            rows.push(format!(r#"{{"grp": "{g}", "speed": {}}}"#, base + i));
        }
    }
    let spec = format!(
        r#"{{"type": "boxplot", "data": [{}], "encode": {{"x": "grp", "y": "speed"}}}}"#,
        rows.join(",")
    );
    let (c, text) = render(&spec, 60, 16);
    let titles: Vec<Option<String>> = c.plan().unwrap().views[0]
        .axes
        .iter()
        .map(|a| a.title.clone())
        .collect();
    assert!(titles.contains(&Some("speed".into())), "{text}");
    assert!(titles.contains(&Some("grp".into())), "{text}");
}

#[test]
fn column_data_connector_turns_columns_into_rows() {
    let spec = r#"{"type": "interval", "data": {"type": "column", "value": {"k": ["a", "b"], "v": [1, 2]}},
        "encode": {"x": "k", "y": "v"}}"#;
    let (c, _) = render(spec, 40, 12);
    assert_eq!(c.plan().unwrap().elements.len(), 2);
}

#[test]
fn sort_transform_callback_can_be_a_g2_comparator() {
    let spec = r#"{"type": "interval", "data": {"type": "inline",
        "value": [{"k": "a", "v": 3}, {"k": "b", "v": 1}, {"k": "c", "v": 2}],
        "transform": [{"type": "sort", "callback": {"expr": "__data[b].v - __data[a].v"}}]},
        "encode": {"x": "k", "y": "v"}}"#;
    let (c, _) = render(spec, 40, 12);
    // x 是带比例尺，类别按数据顺序：a(3)、c(2)、b(1) 从左到右。
    let mut bars: Vec<(f64, f64)> = c
        .plan()
        .unwrap()
        .elements
        .iter()
        .map(|e| (e.bbox.0, e.bbox.3 - e.bbox.1))
        .collect();
    bars.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(bars[0].1 > bars[1].1 && bars[1].1 > bars[2].1, "{bars:?}");
}

#[test]
fn rename_transform_takes_g2_top_level_pairs_and_map() {
    for t in [
        r#"{"type": "rename", "a": "k", "b": "v"}"#,
        r#"{"type": "rename", "map": {"a": "k", "b": "v"}}"#,
    ] {
        let spec = format!(
            r#"{{"type": "interval", "data": {{"type": "inline", "value": [{{"a": "x", "b": 1}}, {{"a": "y", "b": 2}}],
            "transform": [{t}]}}, "encode": {{"x": "k", "y": "v"}}}}"#
        );
        let (c, _) = render(&spec, 40, 12);
        assert_eq!(c.plan().unwrap().elements.len(), 2, "{t}");
    }
}

#[test]
fn g2_template_parameters_become_datum_and_index() {
    use super::template_expr;
    assert_eq!(
        template_expr("a.value > 10 ? 'a' : b"),
        "d.value > 10 ? 'a' : i"
    );
    assert_eq!(template_expr(r#""*" + a.name"#), r#""*" + d.name"#);
    assert_eq!(
        template_expr("b < c.length - 3 ? a.value : \"\""),
        "i < __rows - 3 ? d.value : \"\""
    );
    // 属性名、字符串里的 a / b 不改。
    assert_eq!(template_expr("a.b + \"a b\""), "d.b + \"a b\"");
}

#[test]
fn g2_template_strings_in_labels_and_encode_are_evaluated() {
    let spec = r#"{"type": "interval", "data": [{"k": "x", "v": 3}, {"k": "y", "v": 5}],
        "encode": {"x": "k", "y": "{a.v * 2}"},
        "labels": [{"text": "{'#' + a.k + b}"}],
        "axis": false, "legend": false}"#;
    let (c, text) = render(spec, 30, 10);
    let labels: Vec<String> = c.plan().unwrap().views[0]
        .labels
        .iter()
        .map(|l| l.text.clone())
        .collect();
    assert_eq!(labels, vec!["#x0", "#y1"], "{text}");
    let ys: Vec<f64> = c
        .plan()
        .unwrap()
        .elements
        .iter()
        .map(|e| e.bbox.1)
        .collect();
    assert!(ys[1] < ys[0], "y 通道的模板也求值：{ys:?}\n{text}");
}

fn y_scale(c: &Chart) -> crate::scale::Scale {
    let view = &c.plan().unwrap().views[0];
    view.scales
        .iter()
        .find(|s| &*s.name == "y")
        .unwrap()
        .clone()
}

#[test]
fn log_y_is_not_niced_to_powers_of_ten_by_default() {
    let spec = r#"{"type": "line", "data": [{"x": 1, "y": 0.5}, {"x": 2, "y": 7}],
        "encode": {"x": "x", "y": "y"}, "scale": {"y": {"type": "log"}}}"#;
    let (c, _) = render(spec, 60, 20);
    let s = y_scale(&c);
    assert_eq!((s.d0, s.d1), (0.5, 7.0));
}

#[test]
fn fixed_precision_formatter_gets_ticks_at_its_resolution() {
    // `.0%` 只能显示整数百分比：2.5% 的步长会显示成 3%、8%…，改用 5% 的步长。
    let spec = r#"{"type": "point", "data": [{"x": 1, "y": 0}, {"x": 2, "y": 0.225}],
        "encode": {"x": "x", "y": "y"}, "scale": {"y": {"labelFormatter": ".0%", "tickCount": 10}}}"#;
    let (c, _) = render(spec, 60, 30);
    let s = y_scale(&c);
    let labels: Vec<String> = s.ticks().iter().map(|v| s.format(v)).collect();
    for w in s.ticks().windows(2) {
        let step = w[1].as_f64().unwrap() - w[0].as_f64().unwrap();
        assert!(
            ((step * 100.0) - (step * 100.0).round()).abs() < 1e-9,
            "{labels:?}"
        );
    }
}

#[test]
fn scale_compare_orders_categories() {
    let spec = r#"{"type": "interval", "data": [{"t": "2015-11-19", "v": 1}, {"t": "2015-11-17", "v": 2}, {"t": "2015-11-18", "v": 3}],
        "encode": {"x": "t", "y": "v"},
        "scale": {"x": {"type": "band", "compare": {"expr": "Date(d).getTime() - Date(i).getTime()"}}}}"#;
    let (c, _) = render(spec, 60, 20);
    let view = &c.plan().unwrap().views[0];
    let x = view.scales.iter().find(|s| &*s.name == "x").unwrap();
    let days: Vec<i64> = x
        .cats
        .iter()
        .map(|v| match v {
            crate::data::Value::Time(t) => *t,
            other => panic!("{other:?}"),
        })
        .collect();
    assert!(days.windows(2).all(|w| w[0] < w[1]), "{days:?}");
}

#[test]
fn axis_array_entry_title_null_hides_the_title() {
    let spec = r#"{"type": "line", "data": [{"d": 1, "t": 1}, {"d": 2, "t": 3}], "encode": {"x": "d", "y": "t"},
        "axis": {"x": [{"title": null, "position": "top"}, {"title": null}]}}"#;
    let (c, _) = render(spec, 60, 20);
    let view = &c.plan().unwrap().views[0];
    let x_axes: Vec<_> = view
        .axes
        .iter()
        .filter(|a| matches!(a.position, "top" | "bottom"))
        .collect();
    assert_eq!(x_axes.len(), 2);
    assert!(x_axes.iter().all(|a| a.title.is_none()), "{x_axes:?}");
}

#[test]
fn encode_expression_returning_an_array_splits_into_y_and_y1() {
    let spec = r#"{"type": "link", "data": [{"k": "a", "v": 30}, {"k": "b", "v": 10}],
        "encode": {"x": ["k", "k"], "y": {"expr": "[0, d.v]"}}}"#;
    let (c, _) = render(spec, 40, 16);
    let plan = c.plan().unwrap();
    let el = &plan.elements[0];
    // 线段从 0 画到 v：两个端点的 y 不同。
    assert!((el.norm[0].1 - el.norm[1].1).abs() > 0.5, "{:?}", el.norm);
}

#[test]
fn x_slider_window_refits_the_y_domain() {
    let rows: Vec<String> = (0..20)
        .map(|i| {
            format!(
                r#"{{"x": {i}, "y": {}}}"#,
                if i < 10 { 10 } else { 100 + i }
            )
        })
        .collect();
    let spec = format!(
        r#"{{"type": "line", "data": [{}], "encode": {{"x": "x", "y": "y"}},
             "slider": {{"x": {{"values": [0, 0.4]}}}}}}"#,
        rows.join(",")
    );
    let (c, _) = render(&spec, 60, 20);
    let s = y_scale(&c);
    assert!(s.d1 < 50.0, "窗口里只有 10：{} {}", s.d0, s.d1);
}

#[test]
fn legend_of_a_scale_without_data_is_hidden() {
    let spec = r#"{"type": "cell", "data": [{"x": "a", "y": "b"}],
        "encode": {"x": "x", "y": "y", "color": {"expr": "d.missing"}}}"#;
    let (c, _) = render(spec, 40, 12);
    assert!(c.plan().unwrap().views[0].legends.is_empty());
}

#[test]
fn regression_curve_extends_across_its_domain() {
    use crate::data::{Table, Value};
    let rows = (1..=5).map(|i| {
        vec![
            ("x", Value::from(f64::from(i))),
            ("y", Value::from(f64::from(i * i))),
        ]
    });
    let table = Table::from_rows(rows);
    let spec = crate::opt! {"type" => "regression", "method" => "quadratic",
    "domain" => vec![-4.0, 8.0]};
    let out = super::regression(&table, &spec);
    let first = (out.get(0, "0").as_f64(), out.get(0, "1").as_f64());
    let last = out.len() - 1;
    let end = (out.get(last, "0").as_f64(), out.get(last, "1").as_f64());
    assert_eq!(first.0, Some(-4.0));
    assert!((first.1.unwrap() - 16.0).abs() < 1e-6, "{first:?}");
    assert_eq!(end.0, Some(8.0));
    assert!((end.1.unwrap() - 64.0).abs() < 1e-6, "{end:?}");
}

#[test]
fn loess_regression_smooths_through_the_points() {
    let pts: Vec<(f64, f64)> = (0..20)
        .map(|i| {
            let x = f64::from(i);
            let noise = if i % 2 == 0 { 0.5 } else { -0.5 };
            (x, 2.0 * x + noise + if i == 10 { 30.0 } else { 0.0 })
        })
        .collect();
    let fit = super::loess(&pts, 0.5);
    assert_eq!(fit.len(), 20);
    // 稳健性迭代压低离群点：第 10 个点仍贴着直线。
    assert!((fit[10].1 - 20.0).abs() < 1.5, "{:?}", fit[10]);
    assert!((fit[3].1 - 6.0).abs() < 1.0, "{:?}", fit[3]);
}

#[test]
fn numeric_strings_on_an_explicit_linear_scale_are_numbers() {
    let spec = r#"{"type": "point",
      "data": [{"x": "1", "y": 1}, {"x": "2", "y": 2}, {"x": "10", "y": 3}],
      "encode": {"x": "x", "y": "y", "shape": "point"}, "scale": {"x": {"type": "linear"}}}"#;
    let (_, text) = render(spec, 60, 12);
    // 三个点都画出来（不是全部落在 NaN 上），x 轴是数值刻度。
    assert_eq!(text.matches('●').count(), 3, "{text}");
    assert!(text.contains('8'), "{text}");
}

#[test]
fn scalar_line_y_data_overrides_the_inherited_y_field() {
    let spec = r#"{"type": "view",
      "data": [{"k": "a", "v": 2}, {"k": "b", "v": 8}],
      "encode": {"x": "k", "y": "v"},
      "children": [{"type": "interval"}, {"type": "lineY", "data": [5]}]}"#;
    let (c, text) = render(spec, 40, 12);
    // y 仍是数值轴（不是把字段名当成类别），有 0 和 8。
    assert!(text.contains(" 0 ┤") && text.contains(" 8 ┤"), "{text}");
    assert!(!text.contains(" v ┤"), "{text}");
    let _ = c;
}

#[test]
fn null_is_its_own_color_category() {
    let spec = r#"{"type": "interval",
      "data": [{"k": "a", "s": "M"}, {"k": "a", "s": null}, {"k": "a", "s": "F"}],
      "encode": {"x": "k", "y": 1, "color": "s"},
      "transform": [{"type": "stackY"}]}"#;
    let (_, text) = render(spec, 50, 12);
    let legend = text.lines().next().unwrap();
    assert!(legend.contains("■ M  ■ null  ■ F"), "{legend}");
}

#[test]
fn scale_title_fields_come_from_the_first_mark_only() {
    let spec = r#"{"type": "view",
        "data": [{"k": "a", "v": 1}, {"k": "a", "v": 3}, {"k": "b", "v": 2}],
        "children": [
          {"type": "point", "encode": {"x": "v", "y": "k"}},
          {"type": "point", "encode": {"x": "v", "y": "k"},
           "transform": [{"type": "groupY", "x": "median"}]}
        ]}"#;
    let mut c = Chart::from_json(spec).expect("spec");
    let prep = c.prepare().expect("prepared");
    let x = prep.views[0]
        .scales
        .iter()
        .find(|s| &*s.name == "x")
        .expect("x");
    // G2：标题用第一个 mark 的通道字段；第二个 mark 的 `median of v` 不追加。
    assert_eq!(x.fields.iter().map(|f| &**f).collect::<Vec<_>>(), ["v"]);
}

#[test]
fn discrete_position_domains_keep_null_like_g2() {
    // G2 inferDomainC 用 new Set(values)：x 带比例尺里 null 也是一个类别（movies 的 "null" 类型）。
    let spec = r#"{"type": "interval",
        "data": [{"g": "a", "v": 1}, {"g": null, "v": 2}, {"g": "b", "v": 3}],
        "encode": {"x": "g", "y": "v"}}"#;
    let mut c = Chart::from_json(spec).expect("spec");
    let prep = c.prepare().expect("prepared");
    let x = prep.views[0]
        .scales
        .iter()
        .find(|s| &*s.name == "x")
        .expect("x");
    assert!(
        matches!(&x.domain, crate::scale::Domain::Cat(c) if c.len() == 3),
        "{:?}",
        x.domain
    );
}

#[test]
fn boxplot_groups_by_series_within_x() {
    let spec = r#"{"type": "boxplot",
        "data": [{"x": "a", "s": "m", "y": 1}, {"x": "a", "s": "m", "y": 2},
                 {"x": "a", "s": "f", "y": 5}, {"x": "a", "s": "f", "y": 6}],
        "encode": {"x": "x", "y": "y", "series": "s"}, "style": {"point": false}}"#;
    let mut c = Chart::from_json(spec).expect("spec");
    let prep = c.prepare().expect("prepared");
    let series = prep.views[0]
        .scales
        .iter()
        .find(|s| &*s.name == "series")
        .expect("series scale");
    assert!(
        matches!(&series.domain, crate::scale::Domain::Cat(c) if c.len() == 2),
        "{:?}",
        series.domain
    );
}

#[test]
fn registered_composite_expands_without_type_and_first_mark_coordinate_wins() {
    use crate::opts::Opt;
    // G2 HOM：函数收到不含 type 的选项；视图坐标系里靠前的 mark 覆盖靠后的（bubbleOptions）。
    let mut reg = crate::mark::Registry::default();
    reg.register_composite("Pie", |o: &Opt| {
        assert!(o.get("type").is_null());
        let mut out = o.clone();
        out.merge(&crate::opt! {
            "type" => "interval",
            "coordinate" => crate::opt!{"type" => "theta", "innerRadius" => 0.6},
        });
        vec![out]
    });
    let spec = crate::json::parse(
        r#"{"type": "view", "data": [{"v": 1}, {"v": 2}], "children": [
            {"type": "Pie", "encode": {"y": "v"}},
            {"type": "text", "style": {"text": "t"}, "coordinate": {"innerRadius": 0.8}}]}"#,
    )
    .expect("json");
    let mut c = Chart::new(spec).with_registry(reg);
    let prep = c.prepare().expect("prepared");
    let coord = prep.views[0].opts.get("coordinate");
    assert_eq!(coord.get("type").str(), Some("theta"));
    assert_eq!(coord.get("innerRadius").num(), Some(0.6));
    assert_eq!(&*prep.views[0].marks[0].kind, "interval");
}

#[test]
fn facet_rect_expression_color_shares_one_domain_and_one_legend() {
    // G2 inferColor：颜色编码是回调时在整份数据上求值，有数就取范围，各格共用、图例只画一次。
    let spec = r#"{"type": "facetRect", "data": [
            {"g": "a", "x": 1, "y": 1, "v": -20}, {"g": "a", "x": 2, "y": 2, "v": -10},
            {"g": "b", "x": 1, "y": 1, "v": 5}, {"g": "b", "x": 2, "y": 2, "v": 20}],
        "encode": {"x": "g"},
        "children": [{"type": "point", "encode": {"x": "x", "y": "y", "color": {"expr": "d.v * 1"}},
            "legend": {"color": {"title": "delta"}}}]}"#;
    let mut c = Chart::from_json(spec).expect("spec");
    let prepared = c.prepare().expect("prepare").clone();
    let domains: Vec<Vec<f64>> = prepared
        .views
        .iter()
        .flat_map(|v| &v.scales)
        .filter(|s| &*s.name == "color")
        .map(|s| {
            s.opts
                .get("domain")
                .arr()
                .iter()
                .filter_map(|d| d.num())
                .collect()
        })
        .collect();
    assert!(domains.len() >= 3, "框架 + 两格：{domains:?}");
    assert!(domains.iter().all(|d| d == &[-20.0, 20.0]), "{domains:?}");
    c.render(70, 20, &ChartState::default(), Instant::now());
    let legends: Vec<_> = c
        .plan()
        .unwrap()
        .views
        .iter()
        .flat_map(|v| &v.legends)
        .collect();
    assert_eq!(legends.len(), 1);
}
