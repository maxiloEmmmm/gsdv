//! 窄于一个像素的柱子按像素列合并：几十万根柱子画成一片实心柱色，而不是几百次低覆盖率叠加
//! （浅色下发白、深色下 8 位取整出色带）。

use egui::{Pos2, Rect, Shape, pos2, vec2};
use eguichart::{Chart, ChartState};
use std::time::Instant;

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |_| {});
    out.textures_delta.clear();
    ctx
}

/// `n` 根柱子画进 300px 宽的图，返回网格顶点总数。
fn vertices(ctx: &egui::Context, n: usize, extra: &str) -> usize {
    let data: Vec<String> = (0..n)
        .map(|i| format!(r#"{{"k":"k{i}","v":{}}}"#, 1 + i % 7))
        .collect();
    let spec = format!(
        r#"{{"type":"interval","data":[{}],"encode":{{"x":"k","y":"v"}},
            "axis":false,"animate":false{extra}}}"#,
        data.join(",")
    );
    let mut c = Chart::from_json(&spec).expect("spec");
    c.set_animate_enter(false);
    c.set_animate_updates(false);
    c.core_mut().prepare().expect("prepare");
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0));
    let out = c.paint(ctx, rect, &ChartState::default(), Instant::now(), 2.0);
    out.iter()
        .map(|(_, s)| match s {
            Shape::Mesh(m) => m.vertices.len(),
            _ => 0,
        })
        .sum()
}

#[test]
fn subpixel_bars_merge_into_one_bar_per_pixel_column() {
    let ctx = context();
    let dense = vertices(&ctx, 6_000, "");
    let denser = vertices(&ctx, 30_000, "");
    // 合并后顶点数只跟像素列数有关，不随柱子数增长（不合并时每根柱子一个矩形）。
    assert!(dense < 6_000 * 4, "{dense}");
    assert!(denser < dense * 3 / 2, "{dense} -> {denser}");
}

#[test]
fn bars_wider_than_a_pixel_or_with_strokes_are_painted_one_by_one() {
    let ctx = context();
    // 100 根 ≈ 2.5px 宽：每根照画。
    let wide = vertices(&ctx, 100, "");
    let twice = vertices(&ctx, 200, "");
    assert!(twice > wide * 3 / 2, "{wide} -> {twice}");
    // 有描边的窄柱子不合并（描边要逐根画）。
    let stroked = r##","style":{"stroke":"#000","lineWidth":1}"##;
    assert!(vertices(&ctx, 6_000, stroked) > vertices(&ctx, 6_000, "") * 4);
}
