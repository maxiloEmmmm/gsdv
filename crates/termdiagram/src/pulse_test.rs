use super::*;

#[test]
fn breathe_goes_up_and_back_each_two_periods() {
    assert_eq!(breathe(1000.0, 0.0), 0.0);
    assert!((breathe(1000.0, 500.0) - 0.5).abs() < 1e-6);
    assert_eq!(breathe(1000.0, 1000.0), 1.0);
    assert!((breathe(1000.0, 1500.0) - 0.5).abs() < 1e-6);
    assert_eq!(breathe(1000.0, 2000.0), 0.0);
    assert_eq!(breathe(0.0, 500.0), 0.0);
}

#[test]
fn glow_falls_back_to_a_lighter_stroke() {
    let (red, blue) = (Rgb(255, 0, 0), Rgb(0, 0, 255));
    assert_eq!(glow(Some(red), None, blue), red);
    assert_eq!(glow(None, Some(red), blue), red);
    assert_ne!(glow(None, Some(blue), blue), blue);
}

#[test]
fn ripple_keeps_one_free_ring_slot_moving_outward() {
    // spread 3：画 2 个环，等距错开。
    let at = |t| -> Vec<i64> { ripple(5000.0, 5, 3.0, t).iter().map(|r| r.dx).collect() };
    assert_eq!(at(0.0), [1, 2]);
    assert_eq!(at(2000.0), [2, 3]);
    assert_eq!(at(4000.0), [1, 3]);
    // 一个周期后回到原样；外扩行数是列数的一半（向上取整）。
    assert_eq!(ripple(5000.0, 5, 3.0, 5000.0), ripple(5000.0, 5, 3.0, 0.0));
    assert!(
        ripple(5000.0, 5, 3.0, 2000.0)
            .iter()
            .all(|r| r.dy == (r.dx + 1) / 2)
    );
    // 外扩 1 格：1 个环，只淡出。
    assert_eq!(ripple(1000.0, 5, 1.0, 300.0).len(), 1);
    assert!(ripple(0.0, 5, 3.0, 0.0).is_empty());
}

#[test]
fn ring_draws_dashed_frame_on_blank_cells_only() {
    let mut g = Grid::new(4, 3);
    g.put(0, 1, 'x', Pen::default());
    let r = RingDraw {
        x: 0,
        y: 0,
        w: 4,
        h: 3,
        fg: Rgb(9, 9, 9),
    };
    draw_ring(&mut g, &r);
    assert_eq!(g.row_text(0), "╭┄┄╮");
    assert_eq!(g.row_text(1), "x  ┆");
    assert_eq!(g.row_text(2), "╰┄┄╯");
}
