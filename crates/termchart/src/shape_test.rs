use super::*;
use crate::{Chart, ChartState};
use std::time::Instant;

fn render(spec: &str, w: u16, h: u16) -> crate::Raster {
    let mut chart = Chart::from_json(spec).unwrap();
    chart
        .render(w, h, &ChartState::default(), Instant::now())
        .clone()
}

fn ink(r: &crate::Raster, x0: u16, y0: u16, x1: u16, y1: u16) -> usize {
    let mut n = 0;
    for y in y0..y1.min(r.height()) {
        for x in x0..x1.min(r.width()) {
            if r.cell(x, y).ch != ' ' {
                n += 1;
            }
        }
    }
    n
}

#[test]
fn transform_rotates_around_origin_and_translates() {
    let m = parse_transform("translate(10, 0) rotate(90)", (0.0, 0.0));
    let (x, y) = m.apply((1.0, 0.0));
    assert!((x - 10.0).abs() < 1e-9 && (y - 1.0).abs() < 1e-9, "{x},{y}");
    assert!((m.angle() - 90.0).abs() < 1e-9);
}

#[test]
fn rotated_text_snaps_to_vertical_and_reads_bottom_to_top_at_minus_90() {
    let down = place_text("ab", (5.0, 5.0), 2.0, "start", "middle", 12.0, 90.0);
    assert_eq!(
        down,
        TextPlacement::Column {
            x: 5,
            y: 5,
            text: "ab".into()
        }
    );
    let up = place_text("ab", (5.0, 5.0), 2.0, "start", "middle", 12.0, -90.0);
    assert_eq!(
        up,
        TextPlacement::Column {
            x: 5,
            y: 3,
            text: "ba".into()
        }
    );
    // 30° 按水平写。
    assert!(matches!(
        place_text("ab", (5.0, 5.0), 2.0, "center", "middle", 12.0, 30.0),
        TextPlacement::Row { scaled: false, .. }
    ));
    // 大字号放大两倍，居中时左端多让出一倍宽度。
    assert_eq!(
        place_text("12", (10.0, 5.0), 2.0, "center", "middle", 40.0, 0.0),
        TextPlacement::Row {
            x: 8,
            y: 4,
            scaled: true
        }
    );
}

#[test]
fn outline_reads_path_commands_and_trees() {
    let cmds = Opt::Arr(vec![
        Opt::Arr(vec![Opt::from("M"), Opt::from(0.0), Opt::from(-1.0)]),
        Opt::Arr(vec![Opt::from("L"), Opt::from(1.0), Opt::from(1.0)]),
        Opt::Arr(vec![Opt::from("L"), Opt::from(-1.0), Opt::from(1.0)]),
        Opt::Arr(vec![Opt::from("Z")]),
    ]);
    assert_eq!(outline(&cmds).len(), 3);
    let tree = crate::opt! {"type" => "g", "style" => crate::opt!{"x" => 10.0},
    "children" => vec![crate::opt!{"type" => "rect", "style" => crate::opt!{"width" => 2.0, "height" => 2.0}}]};
    assert_eq!(outline(&tree)[0], (10.0, 0.0));
}

#[test]
fn shape_mark_render_tree_draws_rings_and_text_around_the_anchor() {
    let r = render(
        r#"{"type":"view","children":[
            {"type":"shape","style":{"x":"50%","y":"50%","render":{"type":"g","children":[
              {"type":"circle","style":{"cx":0,"cy":0,"r":60,"stroke":"red","lineWidth":2}},
              {"type":"text","style":{"x":0,"y":0,"text":"SECRET","textAlign":"center","textBaseline":"middle","fill":"red"}}]}}}]}"#,
        60,
        20,
    );
    let plain = r.to_plain();
    assert!(plain.contains("SECRET"), "{plain}");
    // 圈画在挂载点四周（盲文点），中心附近是文字、圈内其余地方是空的。
    assert!(
        plain
            .chars()
            .any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)),
        "{plain}"
    );
    let row = plain.lines().position(|l| l.contains("SECRET")).unwrap();
    assert!((8..=11).contains(&row), "{plain}");
}

#[test]
fn shape_mark_without_renderer_still_draws_nothing() {
    let r = render(
        r#"{"type":"view","children":[{"type":"shape","style":{"render":{"__unsupported_fn":"f"}}}]}"#,
        30,
        8,
    );
    assert_eq!(r.to_plain().trim(), "");
}

#[test]
fn registered_shape_is_called_with_anchor_in_canvas_px() {
    register("test.cross", |a: &ShapeArgs| {
        crate::opt! {"type" => "g", "children" => vec![
            crate::opt!{"type" => "line", "style" => crate::opt!{"x1" => a.x - 40.0, "y1" => a.y, "x2" => a.x + 40.0, "y2" => a.y, "stroke" => "#fff"}},
        ]}
    });
    let r = render(
        r#"{"type":"view","children":[{"type":"shape","style":{"x":"50%","y":"50%","render":"test.cross"}}]}"#,
        40,
        10,
    );
    // 横线 80px：shape mark 的 px 按 G2 画布（640px 宽）换算到 40 格宽的绘图区，约 5 格。
    let total = ink(&r, 0, 0, 40, 10);
    assert!((4..=8).contains(&total), "{}", r.to_plain());
}

#[test]
fn registered_element_shape_replaces_the_builtin_interval() {
    register("interval.testTriangle", |a: &ShapeArgs| {
        let p = &a.points;
        let d = format!(
            "M {} {} L {} {} L {} {} Z",
            p[0].0,
            p[0].1,
            (p[1].0 + p[2].0) / 2.0,
            p[1].1,
            p[3].0,
            p[3].1
        );
        crate::opt! {"type" => "path", "style" => crate::opt!{"d" => d, "fill" => a.color.to_string()}}
    });
    let spec = |shape: &str| {
        format!(
            r#"{{"type":"interval","data":[{{"a":"x","v":10}}],"encode":{{"x":"a","y":"v","shape":"{shape}"}},"axis":false}}"#
        )
    };
    let bar = render(&spec("rect"), 20, 10);
    let tri = render(&spec("testTriangle"), 20, 10);
    // 三角形顶部只有中间一点，柱子顶部是整行。
    let top_ink = |r: &crate::Raster| ink(r, 0, 0, 20, 2);
    assert!(
        top_ink(&tri) < top_ink(&bar),
        "{}\n{}",
        bar.to_plain(),
        tri.to_plain()
    );
    assert!(ink(&tri, 0, 0, 20, 10) > 0);
}

#[test]
fn gauge_pointer_tree_points_along_the_value() {
    let spec = |target: f64| {
        format!(
            r#"{{"type":"gauge","data":{{"value":{{"target":{target},"total":100}}}},"legend":false,
               "style":{{"pinShape":false,"textContent":"",
                 "pointerShape":{{"type":"path","style":{{"d":"M 0 -6 L 200 0 L 0 6 Z","fill":"red"}}}}}}}}"#
        )
    };
    let red = |r: &crate::Raster, left: bool| {
        let mut n = 0;
        for y in 0..r.height() {
            for x in 0..r.width() {
                let c = r.cell(x, y);
                let is_red = c.fg == Some(crate::color::Rgb(255, 0, 0)) && c.ch != ' ';
                if is_red && ((x < r.width() / 2) == left) {
                    n += 1;
                }
            }
        }
        n
    };
    let low = render(&spec(10.0), 40, 20);
    let high = render(&spec(90.0), 40, 20);
    assert!(red(&low, true) > red(&low, false), "{}", low.to_plain());
    assert!(red(&high, false) > red(&high, true), "{}", high.to_plain());
}

#[test]
fn liquid_registered_shape_is_evaluated_in_unit_space() {
    register("test.diamondLiquid", |a: &ShapeArgs| {
        let r = a.radius;
        Opt::from(format!(
            "M {} {} L {} {} L {} {} L {} {} Z",
            a.x,
            a.y - r,
            a.x + r,
            a.y,
            a.x,
            a.y + r,
            a.x - r,
            a.y
        ))
    });
    let custom = render(
        r#"{"type":"liquid","data":0.5,"style":{"shape":"test.diamondLiquid"}}"#,
        40,
        20,
    );
    let builtin = render(
        r#"{"type":"liquid","data":0.5,"style":{"shape":"diamond"}}"#,
        40,
        20,
    );
    assert_eq!(custom.to_plain(), builtin.to_plain());
}

#[test]
fn legend_item_marker_expression_and_label_text_apply_per_item() {
    let r = render(
        r#"{"type":"interval","data":[{"k":"a","v":1},{"k":"b","v":2}],"encode":{"x":"k","y":"v","color":"k"},
           "legend":{"color":{"itemMarker":{"expr":"['star','heart'][i]"},"itemLabelText":{"expr":"d.label + '#' + i"}}}}"#,
        40,
        10,
    );
    let top = r.row_text(0);
    assert!(top.contains("★ a#0") && top.contains("♥ b#1"), "{top}");
}

#[test]
fn legend_registered_symbol_draws_a_custom_marker() {
    register("symbol.testBar", |a: &ShapeArgs| {
        crate::opt! {"type" => "rect", "style" => crate::opt!{"x" => a.x - 4.0, "y" => a.y - 8.0, "width" => 8.0, "height" => 16.0}}
    });
    let r = render(
        r#"{"type":"interval","data":[{"k":"a","v":1}],"encode":{"x":"k","y":"v","color":"k"},
           "legend":{"color":{"itemMarker":"testBar"}}}"#,
        30,
        8,
    );
    let top = r.row_text(0);
    assert!(top.contains("⣿ a"), "{top}");
}

#[test]
fn slider_handle_icon_symbol_replaces_default_handles() {
    let r = render(
        r#"{"type":"line","data":[{"x":1,"y":1},{"x":2,"y":3},{"x":3,"y":2},{"x":4,"y":5}],"encode":{"x":"x","y":"y"},
           "slider":{"x":{"values":[0.2,0.8],"handleIconShape":"diamond","handleIconFill":"magenta"}}}"#,
        40,
        12,
    );
    let plain = r.to_plain();
    assert_eq!(plain.matches('◆').count(), 2, "{plain}");
    assert!(!plain.contains('▐'), "{plain}");
}

#[test]
fn brush_mask_tints_the_selection_and_draws_handles() {
    let spec = r#"{"type":"area","data":[{"x":1,"y":1},{"x":2,"y":3},{"x":3,"y":2},{"x":4,"y":5}],"encode":{"x":"x","y":"y"},"axis":false,
        "interaction":{"brushXHighlight":{"maskFill":"red","maskOpacity":0.5,
          "maskHandleWRender":{"type":"rect","style":{"x":-4,"y":-16,"width":4,"height":32}},"maskHandleWFill":"lime"}}}"#;
    let mut chart = Chart::from_json(spec).unwrap();
    let state = ChartState {
        brush: Some(((10, 5), (20, 5))),
        ..ChartState::default()
    };
    let r = chart.render(40, 12, &state, Instant::now()).clone();
    let bg = r.cell(15, 0).bg.unwrap();
    assert!(bg.0 > bg.1 && bg.0 > bg.2, "遮罩是红色的：{bg:?}");
    let green = (0..12).any(|y| {
        (8..12).any(|x| {
            let c = r.cell(x, y);
            c.ch != ' ' && c.fg == Some(crate::color::Rgb(0, 255, 0))
        })
    });
    assert!(green, "{}", r.to_plain());
}

#[test]
fn sync_ticks_group_transform_aligns_independent_axes() {
    let mut d = vec![(0.0, 23.4), (0.0, 162.2)];
    sync_ticks(&mut d);
    // 归一后两个上限都是 0.25 → 25 与 250：刻度对齐。
    assert_eq!(d, vec![(0.0, 25.0), (0.0, 250.0)]);
}

fn sync_ticks(d: &mut [(f64, f64)]) {
    crate::scale::sync_ticks_from_zero(d);
}
