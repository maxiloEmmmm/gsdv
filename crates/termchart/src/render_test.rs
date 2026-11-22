//! 渲染回归：颜色合成、透明度、极坐标。

use crate::Chart;
use crate::raster::Raster;
use crate::state::ChartState;
use std::time::Instant;

fn render(json: &str, w: u16, h: u16) -> (Chart, Raster) {
    let mut c = Chart::from_json(json).expect("spec");
    let r = c
        .render(w, h, &ChartState::default(), Instant::now())
        .clone();
    (c, r)
}

const PIE: &str = r#"{
  "type": "interval",
  "coordinate": {"type": "theta", "outerRadius": 0.8},
  "data": [{"k": "a", "v": 40}, {"k": "b", "v": 21}, {"k": "c", "v": 17}, {"k": "d", "v": 13}, {"k": "e", "v": 9}],
  "transform": [{"type": "stackY"}],
  "encode": {"y": "v", "color": "k"},
  "legend": false
}"#;

#[test]
fn pie_wedges_meet_at_the_centre() {
    let (c, r) = render(PIE, 60, 30);
    let ((cx, cy), _) = c.plan().unwrap().views[0].coord.center();
    let (cx, cy) = (cx.floor() as u16, cy.floor() as u16);
    for y in cy - 1..=cy + 1 {
        for x in cx - 2..=cx + 2 {
            let cell = r.cell(x, y);
            assert!(
                cell.ch != ' ' && !('\u{2800}'..='\u{28ff}').contains(&cell.ch),
                "圆心附近 ({x},{y}) 不应留洞：{:?}\n{}",
                cell.ch,
                r.to_plain()
            );
        }
    }
}

#[test]
fn donut_keeps_its_hole() {
    let spec = PIE.replace(
        "\"outerRadius\": 0.8",
        "\"outerRadius\": 0.8, \"innerRadius\": 0.5",
    );
    let (c, r) = render(&spec, 60, 30);
    let ((cx, cy), _) = c.plan().unwrap().views[0].coord.center();
    assert_eq!(r.cell(cx as u16, cy as u16).ch, ' ', "环形图保留中心洞");
}

#[test]
fn pie_outside_labels_sit_next_to_the_ring() {
    let spec = PIE.replace(
        "\"legend\": false",
        "\"legend\": false, \"labels\": [{\"text\": \"k\", \"position\": \"outside\"}]",
    );
    let (c, r) = render(&spec, 80, 30);
    let view = &c.plan().unwrap().views[0];
    let ((cx, cy), radius) = view.coord.center();
    for l in view.labels.iter().filter(|l| l.show) {
        let (lx, ly) = (
            f64::from(l.x)
                + if f64::from(l.x) < cx {
                    f64::from(l.width)
                } else {
                    0.0
                },
            f64::from(l.y) + 0.5,
        );
        let d = (lx - cx).hypot((ly - cy) / view.coord.aspect);
        assert!(
            d < radius + 6.0,
            "标签 {:?} 离环太远：{d} vs 半径 {radius}\n{}",
            l.text,
            r.to_plain()
        );
    }
}

const SQUARE_RADAR: &str = r#"{
  "type": "line",
  "coordinate": {"type": "polar"},
  "data": [{"k": "a", "v": 1}, {"k": "b", "v": 1}, {"k": "c", "v": 1}, {"k": "d", "v": 1}],
  "encode": {"x": "k", "y": "v"},
  "scale": {"y": {"domain": [0, 1]}},
  "axis": false
}"#;

#[test]
fn polar_line_connects_points_with_chords_and_closes() {
    let (c, r) = render(SQUARE_RADAR, 80, 40);
    let plan = c.plan().unwrap();
    let view = &plan.views[0];
    let ((cx, cy), _) = view.coord.center();
    let el = &plan.elements[0];
    assert_eq!(el.points.len(), 4);
    let painted = |x: f64, y: f64| {
        (-1..=1).any(|dx| {
            (-1..=1).any(|dy| {
                r.cell(
                    (x.floor() as i32 + dx) as u16,
                    (y.floor() as i32 + dy) as u16,
                )
                .ch != ' '
            })
        })
    };
    for i in 0..4 {
        let (a, b) = (el.points[i], el.points[(i + 1) % 4]);
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        assert!(
            painted(mid.0, mid.1),
            "弦中点 {mid:?} 应该有线（含闭合段）\n{}",
            r.to_plain()
        );
        // 同一角度上外接圆的位置不应该有线（不是圆弧）。
        let (dx, dy) = (mid.0 - cx, (mid.1 - cy) / view.coord.aspect);
        let len = dx.hypot(dy);
        let ra = (a.0 - cx).hypot((a.1 - cy) / view.coord.aspect);
        let arc = (cx + dx / len * ra, cy + dy / len * ra * view.coord.aspect);
        let cell = r.cell(arc.0.floor() as u16, arc.1.floor() as u16);
        assert_eq!(cell.ch, ' ', "圆弧位置 {arc:?} 不应有线\n{}", r.to_plain());
    }
}

#[test]
fn radar_coordinate_draws_one_axis_per_dimension() {
    let spec = r#"{
      "type": "line",
      "coordinate": {"type": "radar"},
      "data": [{"a": 1, "b": 5, "c": 3}, {"a": 4, "b": 2, "c": 6}],
      "encode": {"position": ["a", "b", "c"]}
    }"#;
    let (c, r) = render(spec, 80, 30);
    let axes: Vec<_> = c.plan().unwrap().views[0]
        .axes
        .iter()
        .filter(|a| a.position == "radar")
        .collect();
    assert_eq!(axes.len(), 3, "每个维度一条径向轴");
    assert!(axes[0].grid && !axes[1].grid, "只有第一条轴带网格");
    let text = r.to_plain();
    for title in ["a", "b", "c"] {
        assert!(
            text.lines()
                .any(|l| l.split_whitespace().any(|w| w == title)),
            "缺少维度标题 {title}\n{text}"
        );
    }
}

#[test]
fn grid_connect_line_draws_polygon_rings() {
    let spec = SQUARE_RADAR.replace(
        "\"axis\": false",
        "\"axis\": {\"y\": {\"gridConnect\": \"line\"}, \"x\": {\"grid\": false}}",
    );
    let (c, r) = render(&spec, 80, 40);
    let view = &c.plan().unwrap().views[0];
    assert!(view.axes.iter().any(|a| a.position == "radius-line"));
    // 四个类别：中间那一圈网格是正方形，边中点有网格点（圆弧会在更外面）。
    let ring = view
        .axes
        .iter()
        .find(|a| a.position == "radius-line")
        .and_then(|a| {
            a.ticks
                .iter()
                .map(|t| t.pos)
                .min_by(|a, b| (a - 0.5).abs().total_cmp(&(b - 0.5).abs()))
        })
        .unwrap();
    let ((cx, cy), _) = view.coord.center();
    let arc = view.axes.iter().find(|a| a.position == "arc").unwrap();
    let (p0, p1) = (
        view.coord.map((arc.ticks[0].pos, ring)),
        view.coord.map((arc.ticks[1].pos, ring)),
    );
    let mid = ((p0.0 + p1.0) / 2.0, (p0.1 + p1.1) / 2.0);
    let near = |x: f64, y: f64| {
        (-1..=1).any(|dx| {
            (-1..=1).any(|dy| {
                r.cell(
                    (x.floor() as i32 + dx) as u16,
                    (y.floor() as i32 + dy) as u16,
                )
                .ch != ' '
            })
        })
    };
    assert!(near(mid.0, mid.1), "多边形边中点 {mid:?}\n{}", r.to_plain());
    let (dx, dy) = (mid.0 - cx, (mid.1 - cy) / view.coord.aspect);
    let ra = (p0.0 - cx).hypot((p0.1 - cy) / view.coord.aspect);
    let len = dx.hypot(dy);
    let arc_pt = (cx + dx / len * ra, cy + dy / len * ra * view.coord.aspect);
    assert_eq!(
        r.cell(arc_pt.0.floor() as u16, arc_pt.1.floor() as u16).ch,
        ' ',
        "不是圆弧 {arc_pt:?}\n{}",
        r.to_plain()
    );
}

#[test]
fn polar_tooltip_follows_the_angle_under_the_pointer() {
    let spec = SQUARE_RADAR.replace("\"v\": 1}, {\"k\": \"b\"", "\"v\": 0.5}, {\"k\": \"b\"");
    let (c, _) = render(&spec, 80, 40);
    let plan = c.plan().unwrap();
    let el = &plan.elements[0];
    for (i, k) in ["a", "b", "c", "d"].iter().enumerate() {
        let p = el.points[i];
        let state = ChartState {
            pointer: Some((p.0 as u16, p.1 as u16)),
            ..ChartState::default()
        };
        let mut c2 = Chart::from_json(&spec).unwrap();
        let raster = c2.render(80, 40, &state, Instant::now()).clone();
        let tip =
            crate::render::tooltip(c2.plan().unwrap(), &state, &raster).expect("应有 tooltip");
        assert_eq!(tip.title, *k, "指针在第 {i} 个点上");
    }
}

#[test]
fn rose_stroke_separates_same_colour_wedges_and_is_not_the_fill() {
    let spec = r##"{
      "type": "interval",
      "coordinate": {"type": "polar"},
      "data": [{"k": "a", "v": 3}, {"k": "b", "v": 5}, {"k": "c", "v": 4}, {"k": "d", "v": 6}],
      "encode": {"x": "k", "y": "v"},
      "scale": {"x": {"padding": 0}},
      "style": {"stroke": "#fff", "lineWidth": 1},
      "axis": false
    }"##;
    let (c, r) = render(spec, 60, 30);
    let theme_color = crate::theme::Theme::default().color;
    assert_eq!(
        c.plan().unwrap().elements[0].color,
        theme_color,
        "stroke 不是填充色"
    );
    let white = crate::color::Rgb(255, 255, 255);
    let (mut fill, mut sep) = (0, 0);
    for y in 0..r.height() {
        for x in 0..r.width() {
            let cell = r.cell(x, y);
            fill += usize::from(cell.fg == Some(theme_color) || cell.bg == Some(theme_color));
            sep += usize::from(cell.fg == Some(white) || cell.bg == Some(white));
        }
    }
    assert!(
        fill > 50 && sep > 5,
        "填充 {fill} 格，分隔线 {sep} 格\n{}",
        r.to_plain()
    );
}

#[test]
fn gradient_line_is_one_series_coloured_per_segment() {
    let spec = r#"{
      "type": "line",
      "data": [{"x": 1, "y": 1, "c": "a"}, {"x": 2, "y": 3, "c": "a"}, {"x": 3, "y": 2, "c": "b"}, {"x": 4, "y": 4, "c": "b"}],
      "encode": {"x": "x", "y": "y", "color": "c"},
      "style": {"gradient": "x"},
      "legend": false
    }"#;
    let (c, r) = render(spec, 60, 20);
    let plan = c.plan().unwrap();
    assert_eq!(plan.elements.len(), 1, "gradient 时颜色不分系列");
    let el = &plan.elements[0];
    assert_eq!(el.point_colors.len(), 4);
    let (a, b) = (el.point_colors[0], el.point_colors[3]);
    assert_ne!(a, b);
    let mut seen = (false, false);
    for y in 0..r.height() {
        for x in 0..r.width() {
            let fg = r.cell(x, y).fg;
            seen.0 |= fg == Some(a);
            seen.1 |= fg == Some(b);
        }
    }
    assert!(seen.0 && seen.1, "两种颜色都画出来\n{}", r.to_plain());
}

#[test]
fn gauge_arc_fills_the_plot_and_labels_its_ticks() {
    let spec = r#"{"type": "gauge", "data": {"value": {"target": 120, "total": 400, "name": "score"}}, "legend": false}"#;
    let (c, r) = render(spec, 100, 30);
    let text = r.to_plain();
    let lines: Vec<&str> = text.lines().collect();
    // 270° 左右的弧：最下面几行也有弧（不是整圆留出的空白）。
    assert!(lines[26..].iter().any(|l| l.contains('█')), "{text}");
    let view = &c.plan().unwrap().views[0];
    let arc = view
        .axes
        .iter()
        .find(|a| a.position == "arc-y")
        .expect("角度刻度");
    let labels: Vec<&str> = arc.ticks.iter().map(|t| t.label.as_str()).collect();
    assert!(
        labels.contains(&"0") && labels.contains(&"400"),
        "{labels:?}"
    );
    for l in ["0", "200", "400"] {
        assert!(
            lines
                .iter()
                .any(|line| line.split_whitespace().any(|w| w == l)),
            "{l}\n{text}"
        );
    }
}

#[test]
fn polar_angle_axis_uses_tick_filter_formatter_and_title() {
    let spec = r#"{"type": "line", "coordinate": {"type": "polar"},
        "data": [{"k": "a", "v": 1}, {"k": "b", "v": 2}, {"k": "c", "v": 3}, {"k": "d", "v": 2}],
        "encode": {"x": "k", "y": "v"},
        "axis": {"x": {"tickFilter": "i && i !== ticks.length - 1", "labelFormatter": "d.toUpperCase()", "title": "Keys"}}}"#;
    let (c, r) = render(spec, 60, 24);
    let text = r.to_plain();
    let view = &c.plan().unwrap().views[0];
    let arc = view.axes.iter().find(|a| a.position == "arc").unwrap();
    let labels: Vec<&str> = arc.ticks.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["B", "C"]);
    assert!(text.contains("Keys"), "{text}");
}
