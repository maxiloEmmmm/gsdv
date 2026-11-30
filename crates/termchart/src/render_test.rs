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
    let spec = SQUARE_RADAR
        .replace(
            "\"axis\": false",
            "\"axis\": {\"y\": {\"gridConnect\": \"line\"}, \"x\": {\"grid\": false}}",
        )
        .replace("\"v\": 1}", "\"v\": 0.2}");
    let (c, r) = render(&spec, 80, 40);
    let view = &c.plan().unwrap().views[0];
    assert!(view.axes.iter().any(|a| a.position == "radius-line"));
    // 四个类别：最外一圈网格（总会画）是正方形，边中点有网格点（圆弧会在更外面）。
    let ((cx, cy), _) = view.coord.center();
    let radius = |pos: f64| {
        let p = view.coord.map((0.0, pos));
        (p.0 - cx).hypot((p.1 - cy) / view.coord.aspect)
    };
    let ring = view
        .axes
        .iter()
        .find(|a| a.position == "radius-line")
        .and_then(|a| {
            a.ticks
                .iter()
                .map(|t| t.pos)
                .max_by(|a, b| radius(*a).total_cmp(&radius(*b)))
        })
        .unwrap();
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
        assert_eq!(tip.body.title, *k, "指针在第 {i} 个点上");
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

/// 径向条：`n` 个类别，`size` 为空时按带宽，`color` 为真时每条一种颜色。
fn radial_bars(n: usize, size: Option<u32>, color: bool) -> String {
    let data: Vec<String> = (0..n)
        .map(|i| format!(r#"{{"k": "k{i}", "v": {}}}"#, 10 + i * 7))
        .collect();
    let size = size.map_or(String::new(), |s| format!(r#", "size": {s}"#));
    let color = if color { r#", "color": "k""# } else { "" };
    format!(
        r#"{{
      "type": "interval",
      "coordinate": {{"type": "radial", "innerRadius": 0.2}},
      "data": [{}],
      "encode": {{"x": "k", "y": "v"{size}{color}}},
      "axis": false, "legend": false
    }}"#,
        data.join(", ")
    )
}

/// 沿每个图元数值方向的中线走都没有断开：`reach` 为 0 时中线经过的格本身有字形，
/// 为 1 时 3×3 格内有这个图元自己画的格（盲文细线斜着走时会落在相邻格）。
fn spine_is_continuous(c: &Chart, r: &Raster, reach: i32) {
    let plan = c.plan().unwrap();
    let coord = &plan.views[0].coord;
    for el in &plan.elements {
        let n = &el.norm;
        let xm = (n[0].0 + n[1].0) / 2.0;
        // 两端各留 1/10：端点附近的格可能只擦到边、取不到像素中心。
        for k in 8..=72 {
            let t = f64::from(k) / 80.0;
            let p = coord.map((xm, n[1].1 + (n[2].1 - n[1].1) * t));
            let (x, y) = (p.0.floor() as i32, p.1.floor() as i32);
            let near = (-reach..=reach).any(|dx| {
                (-reach..=reach).any(|dy| {
                    let (cx, cy) = ((x + dx) as u16, (y + dy) as u16);
                    r.cell(cx, cy).ch != ' ' && (reach == 0 || r.hit(cx, cy) == Some(el.id))
                })
            });
            assert!(near, "{} 在 {p:?} 断开\n{}", el.key, r.to_plain());
        }
    }
}

#[test]
fn thin_radial_bars_render_as_continuous_braille_arcs() {
    let (c, r) = render(&radial_bars(8, Some(5), false), 80, 30);
    let plan = c.plan().unwrap();
    assert!(
        plan.elements
            .iter()
            .all(|e| e.resolution == crate::canvas::Resolution::Braille),
        "不到一格厚的径向条用盲文画成线"
    );
    spine_is_continuous(&c, &r, 1);
}

#[test]
fn narrow_rose_wedges_stay_continuous() {
    let data: Vec<String> = (0..90)
        .map(|i| format!(r#"{{"k": "k{i}", "v": {}}}"#, 20 + (i * 37) % 50))
        .collect();
    let spec = format!(
        r#"{{"type": "interval", "coordinate": {{"type": "polar", "innerRadius": 0.3}},
        "data": [{}], "encode": {{"x": "k", "y": "v"}}, "axis": false}}"#,
        data.join(", ")
    );
    let (c, r) = render(&spec, 60, 24);
    spine_is_continuous(&c, &r, 0);
}

/// 相邻两个带之间的空隙在屏幕上的宽度（视觉格，取外端）。
fn band_gaps(c: &Chart) -> Vec<f64> {
    let plan = c.plan().unwrap();
    let coord = &plan.views[0].coord;
    let mut bands: Vec<(f64, f64, f64)> = plan
        .elements
        .iter()
        .map(|e| {
            let (a, b) = (e.norm[0].0, e.norm[1].0);
            (a.min(b), a.max(b), e.norm[2].1.max(e.norm[1].1))
        })
        .collect();
    bands.sort_by(|a, b| a.0.total_cmp(&b.0));
    bands
        .windows(2)
        .map(|w| {
            let y = w[0].2.min(w[1].2);
            let (p, q) = (coord.map((w[0].1, y)), coord.map((w[1].0, y)));
            (p.0 - q.0).hypot((p.1 - q.1) / coord.aspect)
        })
        .collect()
}

#[test]
fn subpixel_gaps_between_same_colour_radial_bars_widen_to_a_pixel() {
    let (c, _) = render(&radial_bars(8, None, false), 80, 30);
    let gaps = band_gaps(&c);
    // Quadrant 的子像素纵向约一列宽（半行）：缝至少这么宽才不会断成零星的洞。
    assert!(
        gaps.iter().all(|&g| g >= 1.0 - 1e-6),
        "同色的带靠缝区分，缝 {gaps:?}"
    );
}

#[test]
fn subpixel_gaps_between_differently_coloured_radial_bars_close() {
    let (c, _) = render(&radial_bars(8, None, true), 80, 30);
    let gaps = band_gaps(&c);
    assert!(
        gaps.iter().all(|&g| g < 1e-6),
        "颜色已经区分，缝合上 {gaps:?}"
    );
}

#[test]
fn polar_grid_rings_are_at_least_two_rows_apart() {
    let spec = r#"{
      "type": "line",
      "coordinate": {"type": "polar"},
      "data": [{"k": "a", "v": 1}, {"k": "b", "v": 1}, {"k": "c", "v": 1}],
      "encode": {"x": "k", "y": "v"},
      "scale": {"y": {"domain": [0, 40]}},
      "axis": {"y": {"tickCount": 40, "label": false, "title": false}, "x": {"grid": false, "label": false}}
    }"#;
    let (c, r) = render(spec, 80, 40);
    let ((cx, cy), _) = c.plan().unwrap().views[0].coord.center();
    let (x, y0) = (cx.floor() as u16, cy.floor() as u16);
    let rows: Vec<u16> = (y0 + 2..r.height())
        .filter(|&y| r.cell(x, y).ch != ' ')
        .collect();
    // 一个环在盲文里可能跨两行（压在格边界上）：相连的行算一个环，环与环之间要有空行。
    let mut rings: Vec<Vec<u16>> = Vec::new();
    for y in rows {
        match rings.last_mut() {
            Some(ring) if ring.last() == Some(&(y - 1)) => ring.push(y),
            _ => rings.push(vec![y]),
        }
    }
    assert!(
        rings.len() >= 3 && rings.iter().all(|ring| ring.len() <= 2),
        "40 个刻度只画隔开的几圈 {rings:?}\n{}",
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

#[test]
fn gradient_fill_varies_colour_along_the_bar() {
    let spec = r##"{"type": "interval", "data": [{"k": "a", "v": 10}],
        "encode": {"x": "k", "y": "v"}, "axis": false,
        "style": {"fill": "l(270) 0:#000000 1:#ffffff"}}"##;
    let (_, r) = render(spec, 20, 20);
    let colors: Vec<_> = (0..r.height())
        .filter_map(|y| {
            (0..r.width())
                .map(|x| r.cell(x, y))
                .find(|c| c.ch == '█')
                .and_then(|c| c.fg)
        })
        .collect();
    assert!(colors.len() > 5, "{}", r.to_plain());
    // 自上而下由亮到暗（l(270)：起点在下）。
    assert!(
        colors.first().unwrap().0 > 200 && colors.last().unwrap().0 < 60,
        "{colors:?}"
    );
    assert!(colors.windows(2).all(|w| w[0].0 >= w[1].0), "{colors:?}");
}

#[test]
fn gradient_colour_scale_range_shades_each_threshold() {
    // 仪表盘的 `scale.color.range` 写渐变：每段圆弧沿自己的包围盒变色。
    let spec = r##"{"type": "gauge", "data": {"value": {"target": 159, "total": 400, "thresholds": [200, 400]}},
        "scale": {"color": {"range": ["l(0):0:#000000 1:#00ff00", "l(0):0:#000000 1:#ff0000"]}}, "legend": false}"##;
    let (_, r) = render(spec, 60, 24);
    let greens: std::collections::HashSet<u8> = (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .filter_map(|(x, y)| r.cell(x, y).fg)
        .filter(|c| c.0 == 0 && c.2 == 0)
        .map(|c| c.1)
        .collect();
    assert!(greens.len() > 4, "渐变应有多种绿：{greens:?}");
}

#[test]
fn pattern_fill_draws_background_cells_with_foreground_dots() {
    let spec = r##"{"type": "interval", "data": [{"k": "a", "v": 10}],
        "encode": {"x": "k", "y": "v"}, "axis": false,
        "style": {"fill": {"image": {"type": "dots", "size": 6, "padding": 2,
            "fill": "#ff0000", "backgroundColor": "#0000ff"}}}}"##;
    let (_, r) = render(spec, 20, 20);
    let mut textured = 0;
    for y in 0..r.height() {
        for x in 0..r.width() {
            let c = r.cell(x, y);
            if ('\u{2801}'..='\u{28fe}').contains(&c.ch)
                && c.bg == Some(crate::color::Rgb(0, 0, 255))
            {
                assert_eq!(c.fg, Some(crate::color::Rgb(255, 0, 0)));
                textured += 1;
            }
        }
    }
    assert!(textured > 10, "图案：蓝底红点\n{}", r.to_plain());
}

#[test]
fn flex_x_bands_are_as_wide_as_their_weights() {
    let spec = r##"{"type": "interval",
        "data": [{"k": "a", "v": 1, "w": 1}, {"k": "b", "v": 1, "w": 3}],
        "transform": [{"type": "flexX", "field": "w"}],
        "encode": {"x": "k", "y": "v"}, "axis": false}"##;
    let (c, _) = render(spec, 41, 10);
    let els = &c.plan().unwrap().elements;
    let width = |i: usize| els[i].bbox.2 - els[i].bbox.0;
    let ratio = width(1) / width(0);
    assert!((ratio - 3.0).abs() < 0.3, "宽度比 {ratio}");
}

/// 3×2 RGBA PNG（第一行红、绿、半透明蓝）。
const TINY_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAMAAAACCAYAAACddGYaAAAAH0lEQVR42mP4z8DwHwwZ/jcwcInI/dcwsmFwC4j6DwB97gk8WRwaJAAAAABJRU5ErkJggg==";

#[test]
fn image_mark_draws_data_url_pixels_and_records_a_placement() {
    let spec = format!(
        r#"{{"type": "image", "data": [{{"a": 1}}], "axis": false,
            "style": {{"x": "50%", "y": "50%", "width": 48, "height": 64,
                       "src": "data:image/png;base64,{TINY_PNG}"}}}}"#
    );
    // 第一帧排队后台解码（还没有像素），解码完成后下一帧画出来。
    let (mut c, _) = render(&spec, 30, 12);
    assert!(c.images().wait_idle(std::time::Duration::from_secs(5)));
    let r = c
        .render(30, 12, &ChartState::default(), Instant::now())
        .clone();
    let placements = r.images();
    assert_eq!(placements.len(), 1, "{}", r.to_plain());
    let p = &placements[0];
    assert_eq!((p.cols, p.rows), (6, 4));
    assert_eq!((p.image.width, p.image.height), (3, 2));
    // 半块里画出了图片：左上角是红色。
    let cell = r.cell(p.x as u16, p.y as u16);
    assert_eq!(cell.fg, Some(crate::color::Rgb(255, 0, 0)), "{cell:?}");
}

#[test]
fn image_sources_lists_remote_images_until_the_host_provides_them() {
    let spec = r#"{"type": "image", "data": [{"a": 1}], "axis": false,
        "style": {"x": "50%", "y": "50%", "width": 48, "height": 64, "src": "https://example.com/a.png"}}"#;
    let mut c = Chart::from_json(spec).unwrap();
    c.render(30, 12, &ChartState::default(), Instant::now());
    assert_eq!(
        c.image_sources(),
        vec!["https://example.com/a.png".to_string()]
    );
    assert!(c.raster().images().is_empty());
    let png = crate::image::base64_decode(TINY_PNG).unwrap();
    c.provide_image("https://example.com/a.png", png).unwrap();
    let r = c.render(30, 12, &ChartState::default(), Instant::now());
    assert_eq!(r.images().len(), 1);
    assert!(c.image_sources().is_empty());
}

#[test]
fn view_style_fills_areas_strokes_frames_and_keeps_labels_readable() {
    let spec = r##"{"type": "interval", "data": [{"k": "a", "v": 3}, {"k": "b", "v": 5}],
        "encode": {"x": "k", "y": "v"},
        "viewStyle": {"viewFill": "#DCEEFE", "contentFill": "l(90) 0:#ffffff 1:#ff0000", "viewStroke": "#333333", "viewRadius": 4}}"##;
    let (c, r) = render(spec, 30, 12);
    let view = &c.plan().unwrap().views[0];
    assert_eq!(r.cell(29, 11).ch, '╯', "圆角边框（画在空格上）");
    // 绘图区填充是自上而下的渐变。
    let (px, py, _, ph) = view.plot;
    let top = r.cell(px as u16 + 1, py as u16).bg.unwrap();
    let bottom = r.cell(px as u16 + 1, (py + ph) as u16 - 1).bg.unwrap();
    assert_ne!(top, bottom);
    // 浅色底上的坐标轴标签换成了深色。
    let text = r.to_plain();
    let ly = text
        .lines()
        .position(|l| l.split_whitespace().any(|w| w == "a") && l.contains('b'))
        .expect("x 轴标签行") as u16;
    let lx = (0..r.width()).find(|&x| r.cell(x, ly).ch == 'a').unwrap();
    let cell = r.cell(lx, ly);
    let (fg, bg) = (cell.fg.expect("前景"), cell.bg.expect("底色"));
    assert!(fg.contrast(bg) >= 3.0, "{fg:?} on {bg:?}");
}

#[test]
fn axis_label_fill_and_tick_stroke_colour_each_tick() {
    let spec = r##"{"type": "interval", "data": [{"k": "a", "v": 3}, {"k": "b", "v": 5}],
        "encode": {"x": "k", "y": "v"},
        "axis": {"x": {"labelFill": {"expr": "d.label == 'a' ? '#ff0000' : '#00ff00'"}, "tickStroke": "#00aaff"}}}"##;
    let (_, r) = render(spec, 30, 12);
    let text = r.to_plain();
    let row = text
        .lines()
        .position(|l| l.split_whitespace().any(|w| w == "a") && l.contains('b'))
        .expect("x 轴标签行") as u16;
    let colour_of = |ch: char| {
        let x = (0..r.width()).find(|&x| r.cell(x, row).ch == ch).unwrap();
        r.cell(x, row).fg
    };
    assert_eq!(colour_of('a'), Some(crate::color::Rgb(255, 0, 0)));
    assert_eq!(colour_of('b'), Some(crate::color::Rgb(0, 255, 0)));
    let tick = (0..r.width())
        .flat_map(|x| (0..r.height()).map(move |y| (x, y)))
        .find(|&(x, y)| r.cell(x, y).ch == '┬')
        .expect("刻度线");
    assert_eq!(
        r.cell(tick.0, tick.1).fg,
        Some(crate::color::Rgb(0, 0xaa, 0xff))
    );
}

#[test]
fn rough_fill_styles_draw_hatching() {
    let spec = r##"{"type": "interval", "data": [{"k": "a", "v": 10}],
        "encode": {"x": "k", "y": "v"}, "axis": false,
        "style": {"fill": "#ff8800", "fillStyle": "hachure", "lineWidth": 2}}"##;
    let (_, r) = render(spec, 20, 12);
    let hatched = (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| ('\u{2801}'..='\u{28fe}').contains(&r.cell(x, y).ch))
        .count();
    assert!(hatched > 20, "斜线填充是盲文点阵\n{}", r.to_plain());
    assert!(crate::texture::Texture::rough("solid", crate::color::Rgb(0, 0, 0), 1.0).is_none());
}

#[test]
fn polygon_rows_with_vertex_arrays_are_one_polygon_each() {
    let spec = r#"{"type": "polygon", "axis": false, "data": [
        {"k": "a", "x": [0, 1, 1, 0], "y": [0, 0, 1, 1]},
        {"k": "b", "x": [2, 3, 3, 2], "y": [0, 0, 1, 1]}],
        "encode": {"x": "x", "y": "y", "color": "k"}}"#;
    let (c, _) = render(spec, 30, 10);
    let els = &c.plan().unwrap().elements;
    assert_eq!(els.len(), 2);
    assert!(els.iter().all(|e| e.norm.len() == 4));
}

#[test]
fn axis_line_stroke_and_title_fill_color_the_axis() {
    let (_, r) = render(
        r#"{"type":"line","data":[{"x":1,"y":1},{"x":2,"y":3}],"encode":{"x":"x","y":"y"},
           "axis":{"y":{"lineStroke":"red","titleFill":"lime","title":"YY"}}}"#,
        30,
        10,
    );
    let mut line = false;
    let mut title = false;
    for y in 0..10 {
        for x in 0..30 {
            let c = r.cell(x, y);
            line |= c.ch == '│' && c.fg == Some(crate::color::Rgb(255, 0, 0));
            title |= c.ch == 'Y' && c.fg == Some(crate::color::Rgb(0, 255, 0));
        }
    }
    assert!(line && title, "{}", r.to_plain());
}

#[test]
fn axis_breaks_draw_a_break_band_across_the_plot() {
    let (_, r) = render(
        r#"{"type":"interval","data":[{"x":"a","y":5},{"x":"b","y":1000}],"encode":{"x":"x","y":"y"},
           "axis":{"y":{"breaks":[{"start":10,"end":900}]}}}"#,
        30,
        14,
    );
    let plain = r.to_plain();
    assert!(
        plain.lines().any(|l| l.matches('≈').count() > 10),
        "{plain}"
    );
}

#[test]
fn facet_children_view_style_frames_each_cell() {
    let (_, r) = render(
        r#"{"type":"facetRect","data":[{"s":"a","x":1,"y":1},{"s":"b","x":2,"y":2}],"encode":{"x":"s"},
           "children":[{"type":"point","encode":{"x":"x","y":"y"},"viewStyle":{"plotStroke":"red"}}]}"#,
        60,
        12,
    );
    let plain = r.to_plain();
    assert_eq!(plain.matches('┌').count(), 2, "{plain}");
}

#[test]
fn big_title_takes_two_rows_and_is_recorded_as_scaled_text() {
    let (_, r) = render(
        r#"{"type":"interval","data":[{"x":"a","y":1}],"encode":{"x":"x","y":"y"},
           "title":{"title":"Sales 2024","titleFontSize":30}}"#,
        60,
        14,
    );
    let runs = r.scaled_text();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(
        (runs[0].x, runs[0].y, runs[0].text.as_str()),
        (0, 0, "Sales 2024")
    );
    assert_eq!((runs[0].cols(), runs[0].rows()), (20, 2));
    // 字符格里是块字体（六分块），不是原文。
    assert!(!r.row_text(0).contains("Sales"), "{}", r.to_plain());
}

#[test]
fn big_text_mark_falls_back_to_one_row_when_it_does_not_fit() {
    let spec = |w: u16| {
        let (_, r) = render(
            r#"{"type":"text","style":{"text":"12345","x":"50%","y":"50%","fontSize":40}}"#,
            w,
            8,
        );
        r
    };
    assert_eq!(spec(40).scaled_text().len(), 1);
    let narrow = spec(8);
    assert!(narrow.scaled_text().is_empty());
    assert!(narrow.to_plain().contains("12345"), "{}", narrow.to_plain());
}

#[test]
fn rotated_text_mark_is_written_vertically() {
    let (_, r) = render(
        r#"{"type":"text","style":{"text":"ABC","x":"50%","y":"50%","transform":"rotate(90)"}}"#,
        20,
        9,
    );
    let col: Vec<String> = (0..9).map(|y| r.row_text(y).trim().to_string()).collect();
    let joined: String = col.concat();
    assert_eq!(joined, "ABC", "{}", r.to_plain());
}

#[test]
fn bottom_axis_label_transform_rotate_stacks_labels_vertically() {
    let (_, r) = render(
        r#"{"type":"interval","data":[{"x":"abcd","y":1},{"x":"wxyz","y":2}],"encode":{"x":"x","y":"y"},
           "axis":{"x":{"labelTransform":"rotate(90)"}}}"#,
        30,
        16,
    );
    let plain = r.to_plain();
    let lines: Vec<&str> = plain.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.trim_start().starts_with('a'))
        .expect(&plain);
    for (k, ch) in ['b', 'c', 'd'].into_iter().enumerate() {
        assert!(lines[at + k + 1].contains(ch), "{plain}");
    }
}

#[test]
fn shadow_tints_cells_beside_the_mark_when_the_background_is_known() {
    let spec = |bg: &str| {
        format!(
            r#"{{"type":"interval","data":[{{"x":"a","y":1}}],"encode":{{"x":"x","y":"y"}},"axis":false,{bg}
               "style":{{"shadowColor":"black","shadowOffsetX":16,"shadowBlur":0}}}}"#
        )
    };
    let (_, lit) = render(&spec(r##""theme":{"background":"#ffffff"},"##), 20, 8);
    let (_, unknown) = render(&spec(""), 20, 8);
    let shaded = |r: &crate::raster::Raster| {
        (0..8)
            .flat_map(|y| (0..20).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let c = r.cell(x, y);
                c.ch == ' ' && c.bg.is_some_and(|b| b != crate::color::Rgb(255, 255, 255))
            })
            .count()
    };
    assert!(shaded(&lit) > 0, "{}", lit.to_plain());
    // 不知道底色时灰黑色的影子不画（画出来不是看不见就是一块黑）。
    assert_eq!(shaded(&unknown), 0);
}

#[test]
fn blur_filter_spreads_a_halo_of_the_element_color() {
    let (_, r) = render(
        r##"{"type":"point","data":[{"x":1,"y":1}],"encode":{"x":"x","y":"y","shape":"square"},"axis":false,
            "scale":{"x":{"domain":[0,2]},"y":{"domain":[0,2]}},
            "style":{"fill":"#ff0000","filter":"blur(12px)"}}"##,
        21,
        9,
    );
    let tinted = (0..9)
        .flat_map(|y| (0..21).map(move |x| (x, y)))
        .filter(|&(x, y)| r.cell(x, y).bg.is_some_and(|b| b.0 > b.1 + 20))
        .count();
    assert!(tinted >= 2, "{}", r.to_plain());
}

#[test]
fn axis_grid_stroke_and_line_width_change_grid_colour_and_glyph() {
    let spec = |axis: &str| {
        format!(
            r#"{{"type": "line", "data": [{{"x": 1, "y": 1}}, {{"x": 9, "y": 9}}],
              "encode": {{"x": "x", "y": "y"}}, "axis": {{"y": {axis}}}}}"#
        )
    };
    let grid_cells = |r: &Raster, ch: char| {
        (0..r.height())
            .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
            .filter(|&(x, y)| r.cell(x, y).ch == ch)
            .map(|(x, y)| r.cell(x, y).fg)
            .collect::<Vec<_>>()
    };
    let (_, red) = render(
        &spec(r#"{"gridStroke": "red", "gridLineWidth": 10}"#),
        60,
        20,
    );
    let heavy = grid_cells(&red, '━');
    assert!(heavy.len() > 20, "粗网格线");
    assert!(
        heavy
            .iter()
            .all(|c| *c == Some(crate::color::Rgb(255, 0, 0)))
    );
    let (_, styled) = render(&spec(r#"{"style": {"gridLineDash": [0, 0]}}"#), 60, 20);
    assert!(
        grid_cells(&styled, '─').len() > 20,
        "style 里的 gridLineDash"
    );
    let (_, hidden) = render(&spec(r#"{"gridLineWidth": 0}"#), 60, 20);
    assert!(grid_cells(&hidden, '┄').is_empty());
    // 白底上很淡的网格色在深色终端里不变成最亮的线。
    let (_, faint) = render(&spec(r##"{"gridStroke": "#efefef"}"##), 60, 20);
    let (_, plain) = render(&spec("{}"), 60, 20);
    assert_eq!(grid_cells(&faint, '┄'), grid_cells(&plain, '┄'));
}

#[test]
fn polar_tick_labels_use_label_fill() {
    let (_, r) = render(
        r#"{"type": "interval", "coordinate": {"type": "polar"},
            "data": [{"k": "Qq", "v": 3}, {"k": "Ww", "v": 5}, {"k": "Zz", "v": 4}],
            "encode": {"x": "k", "y": "v"},
            "axis": {"x": {"labelFill": "red"}}}"#,
        60,
        24,
    );
    let red = (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| r.cell(x, y).ch == 'Q')
        .all(|(x, y)| r.cell(x, y).fg == Some(crate::color::Rgb(255, 0, 0)));
    assert!(red);
    assert!((0..r.height()).any(|y| r.row_text(y).contains("Qq")));
    // radial：角度刻度沿外圈（仪表盘）。
    let (_, r) = render(
        r#"{"type": "interval", "coordinate": {"type": "radial", "innerRadius": 0.3},
            "data": [{"k": "Qq", "v": 3}, {"k": "Ww", "v": 5}, {"k": "Zz", "v": 4}],
            "encode": {"x": "k", "y": "v"},
            "axis": {"y": {"labelFill": "red"}}}"#,
        60,
        24,
    );
    let digits: Vec<_> = (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| r.cell(x, y).ch.is_ascii_digit())
        .map(|(x, y)| r.cell(x, y).fg)
        .collect();
    assert!(!digits.is_empty());
    assert!(
        digits
            .iter()
            .all(|c| *c == Some(crate::color::Rgb(255, 0, 0))),
        "{digits:?}"
    );
}

#[test]
fn text_mark_on_bar_takes_bar_colour_as_background_with_readable_fg() {
    // 文字压在条上：底色是条的颜色（不是终端背景的洞），字色与底色对比度至少 3，色相不变。
    let spec = r##"{"type": "view", "children": [
        {"type": "interval", "data": [{"k": "a", "v": 1}], "encode": {"x": "k", "y": "v"},
         "style": {"fill": "#a0ff03"}, "axis": false},
        {"type": "text", "style": {"text": "70%", "x": "50%", "y": "50%", "fill": "#b0f040", "textAlign": "center"}}]}"##;
    let (_, r) = render(spec, 30, 10);
    let text = r.to_plain();
    let y = text
        .lines()
        .position(|l| l.contains("70%"))
        .expect("文字行") as u16;
    let x = (0..r.width()).find(|&x| r.cell(x, y).ch == '7').unwrap();
    let cell = r.cell(x, y);
    let (fg, bg) = (cell.fg.expect("前景"), cell.bg.expect("底色"));
    assert_eq!(bg, crate::color::Rgb(0xa0, 0xff, 0x03));
    assert!(fg.contrast(bg) >= 3.0, "{fg:?} on {bg:?}");
}

#[test]
fn small_and_large_points_on_view_fill_adjust_to_the_same_colour() {
    // 填充过的绘图区上，小点（● 字形）和大点（盲文）按同一规则（保持色相、调亮度）调整。
    let spec = r##"{"type": "point", "data": [{"x": 1, "y": 1, "s": 1}, {"x": 5, "y": 5, "s": 40}],
        "encode": {"x": "x", "y": "y", "size": "s"}, "scale": {"size": {"range": [1, 30]}},
        "style": {"fill": "#7ab8b0", "stroke": "#7ab8b0"}, "legend": false,
        "viewStyle": {"viewFill": "#7cb7b0"}}"##;
    let (_, r) = render(spec, 40, 16);
    let mut colours = std::collections::HashSet::new();
    for y in 0..r.height() {
        for x in 0..r.width() {
            let c = r.cell(x, y);
            if r.hit(x, y).is_some() && c.ch != ' ' && c.ch != '█' {
                let (fg, bg) = (c.fg.unwrap(), c.bg.unwrap());
                assert!(fg.contrast(bg) >= 3.0, "{:?} {fg:?} on {bg:?}", c.ch);
                colours.insert(fg);
            }
        }
    }
    assert_eq!(colours.len(), 1, "{colours:?}");
}

#[test]
fn label_badge_on_translucent_element_uses_the_translucent_colour() {
    // 矩形树图：块半透明时，标签的底色也按同样的透明度画，而不是全亮的元素色。
    let spec = r##"{"type": "interval", "data": [{"k": "a", "v": 3}],
        "encode": {"x": "k", "y": "v"}, "theme": {"background": "#000000"},
        "style": {"fill": "#ff0000", "fillOpacity": 0.5},
        "labels": [{"text": "k", "position": "inside", "background": true}], "axis": false}"##;
    let (_, r) = render(spec, 20, 10);
    let text = r.to_plain();
    let y = text.lines().position(|l| l.contains('a')).expect("标签行") as u16;
    let x = (0..r.width()).find(|&x| r.cell(x, y).ch == 'a').unwrap();
    let bg = r.cell(x, y).bg.expect("底色");
    assert!(bg.0 < 160 && bg.0 > 100, "{bg:?}");
}

#[test]
fn explicit_dark_marks_adjust_to_the_cell_they_are_drawn_on() {
    // 按白色页面写的 `#000` 线、`#222` 文字：终端底色未知（假定深色）时调亮到对比度 ≥ 3；
    // 同样的黑线压在浅色填充上保持黑色（对比度本来就够）。
    use crate::color::Rgb;
    use crate::raster::ASSUMED_DARK;
    let spec = r##"{"type": "view", "data": [{"x": 1, "y": 1}, {"x": 2, "y": 3}], "children": [
        {"type": "line", "encode": {"x": "x", "y": "y"}, "style": {"stroke": "#000"}},
        {"type": "text", "encode": {"x": "x", "y": "y", "text": "y"}, "style": {"fill": "#222"}}]}"##;
    let (c, r) = render(spec, 30, 10);
    let text = c.plan().unwrap().elements.last().unwrap().color;
    assert!(text.contrast(ASSUMED_DARK) >= 3.0, "{text:?}");
    let line_ids: Vec<u32> = c.plan().unwrap().elements[..1]
        .iter()
        .map(|e| e.id)
        .collect();
    let mut seen = 0;
    for y in 0..r.height() {
        for x in 0..r.width() {
            if r.hit(x, y).is_some_and(|h| line_ids.contains(&h)) {
                let cell = r.cell(x, y);
                let fg = cell.fg.unwrap();
                assert!(
                    fg.contrast(cell.bg.unwrap_or(ASSUMED_DARK)) >= 3.0,
                    "{cell:?}"
                );
                seen += 1;
            }
        }
    }
    assert!(seen > 0);
    // 浅色填充上的黑线：不调。
    let spec = r##"{"type": "view", "data": [{"x": 1, "y": 1}, {"x": 2, "y": 3}],
        "viewStyle": {"plotFill": "#dddddd"}, "children": [
        {"type": "line", "encode": {"x": "x", "y": "y"}, "style": {"stroke": "#000"}}]}"##;
    let (c, r) = render(spec, 30, 10);
    let id = c.plan().unwrap().elements[0].id;
    let on_fill = (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| r.hit(x, y) == Some(id))
        .map(|(x, y)| r.cell(x, y))
        .find(|c| c.bg == Some(Rgb(0xdd, 0xdd, 0xdd)))
        .expect("填充上的线");
    assert_eq!(on_fill.fg, Some(Rgb(0, 0, 0)));
}

#[test]
fn radial_category_labels_line_up_along_the_start_radius() {
    // G2 radial 的 x 轴（axisLinear）在起始角那条半径上：12 点方向竖着一列，一行一个类别，
    // 放在条扫过方向的反面（左边）；横着排在 9 点那条半径上只放得下两三个。
    let spec = r#"{"type": "interval", "coordinate": {"type": "radial", "innerRadius": 0.1, "endAngle": 3.141592653589793},
        "data": [{"q": "q1", "v": 0.2}, {"q": "q2", "v": 0.3}, {"q": "q3", "v": 0.4}, {"q": "q4", "v": 0.5},
                 {"q": "q5", "v": 0.6}, {"q": "q6", "v": 0.8}, {"q": "q7", "v": 1.0}, {"q": "q8", "v": 1.2}],
        "encode": {"x": "q", "y": "v"}, "legend": false}"#;
    let (c, r) = render(spec, 100, 30);
    let text = r.to_plain();
    let view = &c.plan().unwrap().views[0];
    let ((cx, cy), _) = view.coord.center();
    let lines: Vec<&str> = text.lines().collect();
    for i in 1..=8 {
        let label = format!("q{i}");
        let (row, col) = lines
            .iter()
            .enumerate()
            .find_map(|(y, l)| l.find(&label).map(|x| (y, x)))
            .unwrap_or_else(|| panic!("{label} 缺失\n{text}"));
        assert!((row as f64) < cy && (col as f64) < cx, "{label}\n{text}");
    }
}

#[test]
fn polar_arc_axis_line_true_draws_the_outer_circle() {
    // complex-radial：圆弧轴 `line: true` 沿外圈画一圈轴线；默认（G2 不画轴线）没有。
    let spec = |line: bool| {
        format!(
            r#"{{"type": "point", "coordinate": {{"type": "polar"}},
                "data": [{{"x": 0, "y": 0}}, {{"x": 1, "y": 0}}],
                "encode": {{"x": "x", "y": "y"}},
                "axis": {{"x": {{"line": {line}, "grid": false, "label": false}}, "y": false}}}}"#
        )
    };
    let braille = |r: &Raster| {
        r.to_plain()
            .chars()
            .filter(|c| ('\u{2801}'..='\u{28ff}').contains(c))
            .count()
    };
    let (_, with) = render(&spec(true), 40, 20);
    let (_, without) = render(&spec(false), 40, 20);
    assert!(braille(&with) > 30, "{}", with.to_plain());
    assert_eq!(braille(&without), 0, "{}", without.to_plain());
}

#[test]
fn image_pattern_fill_uses_the_provided_image() {
    // G 的图片图案 `p(a)url`：图片由宿主提供（image_sources / provide_image），铺满图元。
    let spec = r#"{"type": "interval", "data": [{"k": "a", "v": 1}], "encode": {"x": "k", "y": "v"},
        "axis": false, "style": {"fill": "p(a)tile.png"}}"#;
    let mut c = Chart::from_json(spec).unwrap();
    c.render(20, 10, &ChartState::default(), Instant::now());
    assert_eq!(c.image_sources(), ["tile.png"]);
    let red = [200u8, 30, 30, 255];
    c.provide_image_rgba("tile.png", 4, 4, red.repeat(16))
        .unwrap();
    let r = c.render(20, 10, &ChartState::default(), Instant::now());
    let reddish = (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let cell = r.cell(x, y);
            [cell.fg, cell.bg]
                .iter()
                .flatten()
                .any(|c| c.0 > 150 && c.1 < 80 && c.2 < 80)
        })
        .count();
    assert!(reddish > 20, "{}", r.to_plain());
}

#[test]
fn image_shadow_glows_around_the_picture() {
    // contributor：头像 `shadowColor` + `shadowBlur`（背景已知时按颜色混合到周围的格）。
    let spec = r##"{"type": "image", "data": [{"x": 0.5, "y": 0.5}],
        "encode": {"x": "x", "y": "y", "src": "a.png", "size": 48},
        "scale": {"x": {"domain": [0, 1]}, "y": {"domain": [0, 1]}},
        "style": {"shadowColor": "#fad7e0", "shadowBlur": 40, "shadowOffsetY": 20}, "axis": false}"##;
    let mut c = Chart::from_json(spec).unwrap();
    c.set_terminal_background(Some(crate::color::Rgb(20, 20, 20)));
    c.render(40, 16, &ChartState::default(), Instant::now());
    c.provide_image_rgba("a.png", 2, 2, [40u8, 90, 200, 255].repeat(4))
        .unwrap();
    let r = c.render(40, 16, &ChartState::default(), Instant::now());
    let pink = (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            r.cell(x, y)
                .bg
                .is_some_and(|b| b.0 > b.1 + 8 && b.0 > 40 && b.2 > b.1)
        })
        .count();
    assert!(
        pink >= 4,
        "{}",
        r.to_ansi(crate::color::ColorDepth::TrueColor)
    );
}

#[test]
fn light_coloured_shadow_glows_even_when_the_background_is_unknown() {
    // 背景未知时浅色的彩色阴影（白色页面上的淡粉影）画成压低强度的同色光晕，不丢掉。
    let spec = r##"{"type": "image", "data": [{"x": 0.5, "y": 0.5}],
        "encode": {"x": "x", "y": "y", "src": "a.png", "size": 48},
        "scale": {"x": {"domain": [0, 1]}, "y": {"domain": [0, 1]}},
        "style": {"shadowColor": "#fad7e0", "shadowBlur": 40, "shadowOffsetY": 20}, "axis": false}"##;
    let mut c = Chart::from_json(spec).unwrap();
    c.render(40, 16, &ChartState::default(), Instant::now());
    c.provide_image_rgba("a.png", 2, 2, [40u8, 90, 200, 255].repeat(4))
        .unwrap();
    let r = c.render(40, 16, &ChartState::default(), Instant::now());
    let pink = (0..r.height())
        .flat_map(|y| (0..r.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            r.cell(x, y)
                .bg
                .is_some_and(|b| b.0 > b.1 + 8 && b.0 > 40 && b.2 > b.1)
        })
        .count();
    assert!(
        pink >= 4,
        "{}",
        r.to_ansi(crate::color::ColorDepth::TrueColor)
    );
}
