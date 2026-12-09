use super::*;

#[test]
fn dash_lit_follows_period_and_moves_forward() {
    let f = Flow {
        dash: [2.0, 1.0],
        speed: 5.0,
    };
    let d = Dash::new(f, 0.0);
    let lit: Vec<bool> = (0..6).map(|s| d.lit(s as f32)).collect();
    assert_eq!(lit, [true, true, false, true, true, false]);
    // 200 ms 走 1 格：第 s 格变成原来第 s - 1 格的样子。
    let later = Dash::new(f, 200.0);
    for s in 1..6 {
        assert_eq!(later.lit(s as f32), d.lit(s as f32 - 1.0), "s = {s}");
    }
}

#[test]
fn negative_speed_flows_backward_and_zero_gap_is_solid() {
    let f = Flow {
        dash: [1.0, 1.0],
        speed: -5.0,
    };
    let (a, b) = (Dash::new(f, 0.0), Dash::new(f, 200.0));
    assert_eq!(b.lit(0.0), a.lit(1.0));
    let solid = Dash::new(
        Flow {
            dash: [1.0, 0.0],
            speed: 5.0,
        },
        123.0,
    );
    assert!((0..10).all(|s| solid.lit(s as f32)));
}

#[test]
fn gaps_only_fill_blank_cells() {
    let mut g = Grid::new(3, 1);
    g.put(1, 0, '│', Pen::default());
    let fg = Rgb(1, 2, 3);
    draw_gaps(&mut g, &[Gap { x: 0, y: 0, fg }, Gap { x: 1, y: 0, fg }]);
    assert_eq!(g.row_text(0), "·│");
    assert_eq!(g.cell(0, 0).fg, Some(fg));
}
