use super::*;

#[test]
fn breathe_goes_out_and_back() {
    let rs = rings(
        &Pulse::Breathe {
            period: 1000.0,
            width: 20.0,
            color: None,
        },
        Color32::from_rgb(0x17, 0x83, 0xFF),
    );
    assert_eq!(rs.len(), 1);
    let r = &rs[0];
    assert!((progress(r, 250.0) - 0.25).abs() < 1e-5);
    assert!((progress(r, 1500.0) - 0.5).abs() < 1e-5);
    assert!((progress(r, 2000.0)).abs() < 1e-5);
    let e = lerp_end(&r.from, &r.to, progress(r, 1000.0));
    assert!((e.band - 10.0).abs() < 1e-5, "{e:?}");
}

#[test]
fn ripple_rings_are_staggered_and_fade() {
    let rs = rings(
        &Pulse::Ripple {
            period: 5000.0,
            rings: 5,
            spread: 25.0,
            color: None,
        },
        Color32::RED,
    );
    assert_eq!(rs.len(), 5);
    let delays: Vec<f32> = rs.iter().map(|r| r.delay).collect();
    assert_eq!(delays, vec![0.0, 1000.0, 2000.0, 3000.0, 4000.0]);
    assert_eq!(rs[0].from.fill.a(), 128);
    assert_eq!(rs[0].to.fill, Color32::TRANSPARENT);
    // 循环：一个周期后回到起点。
    assert!((progress(&rs[1], 1000.0)).abs() < 1e-5);
    assert!((progress(&rs[1], 6000.0)).abs() < 1e-5);
}

#[test]
fn circle_and_rect_rings_grow_outside_the_outline() {
    let end = RingEnd {
        grow: 5.0,
        band: 2.0,
        fill: Color32::RED,
        stroke: Color32::BLUE,
    };
    let c = Outline::Circle {
        center: pos2(10.0, 10.0),
        radius: 10.0,
    };
    match ring_shape(&c, &end, Pos2::ZERO, 2.0) {
        Shape::Circle(s) => {
            assert_eq!(s.radius, 30.0);
            assert_eq!(s.stroke.width, 4.0);
        }
        s => panic!("{s:?}"),
    }
    let r = Outline::Rect {
        rect: Rect::from_min_size(Pos2::ZERO, vec2(20.0, 10.0)),
        corner: 0.0,
    };
    match ring_shape(&r, &end, Pos2::ZERO, 1.0) {
        Shape::Rect(s) => assert_eq!(s.rect.width(), 30.0),
        s => panic!("{s:?}"),
    }
}
