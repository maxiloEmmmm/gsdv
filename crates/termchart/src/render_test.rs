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
