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
