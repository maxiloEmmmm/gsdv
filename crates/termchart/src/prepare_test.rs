use crate::Chart;
use crate::model::ViewPlan;
use crate::state::ChartState;
use std::time::Instant;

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
    assert_eq!(text.matches('●').count(), 27, "{text}");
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
