//! 折线 / 面积的 M4 降采样按物理像素列（逻辑宽 × ppp）分桶：高分屏上不丢细节，ppp 变了重新布局。

use egui::{Pos2, Rect, pos2, vec2};
use eguichart::layout::{LayoutOptions, layout};
use eguichart::{Chart, ChartState, Table};
use std::sync::Arc;
use std::time::Instant;
use termchart::Column;

const N: usize = 200_000;
const W: f32 = 480.0;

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

fn chart(kind: &str) -> Chart {
    let mut table = Table::new();
    table.set_column("x", Column::Num((0..N).map(|i| i as f64).collect()));
    table.set_column(
        "y",
        Column::Num(
            (0..N)
                .map(|i| ((i as f64) * 0.001).sin() * 100.0 + ((i * 7919) % 41) as f64)
                .collect(),
        ),
    );
    let spec = format!(r#"{{"type":"{kind}","encode":{{"x":"x","y":"y"}},"animate":false}}"#);
    let mut c = Chart::from_json(&spec).expect("spec");
    c.set_animate_enter(false);
    c.set_animate_updates(false);
    c.set_data(table);
    c.core_mut().prepare().expect("prepare");
    c
}

fn line_points(c: &mut Chart, ctx: &egui::Context, ratio: f32) -> usize {
    let prepared = c.core_mut().prepare().expect("prepare").clone();
    let options = LayoutOptions {
        pixel_ratio: ratio,
        ..LayoutOptions::default()
    };
    let plan = layout(
        &prepared,
        vec2(W, 300.0),
        &ChartState::default(),
        ctx,
        &options,
    );
    plan.elements[0].points.len()
}

#[test]
fn layout_options_default_pixel_ratio_is_one() {
    assert_eq!(LayoutOptions::default().pixel_ratio, 1.0);
}

#[test]
fn line_m4_buckets_by_physical_pixel_columns() {
    let ctx = context();
    let mut c = chart("line");
    let one = line_points(&mut c, &ctx, 1.0);
    let two = line_points(&mut c, &ctx, 2.0);
    // 每列最多 4 点：ppp 2 时列数翻倍，保留的点也大约翻倍。
    assert!(one <= W as usize * 4 + 8, "{one}");
    assert!(two <= W as usize * 8 + 16, "{two}");
    assert!(two > one * 3 / 2, "ppp 1: {one}，ppp 2: {two}");
    // 非法比例按 1 处理。
    assert_eq!(line_points(&mut c, &ctx, 0.0), one);
    assert_eq!(line_points(&mut c, &ctx, f32::NAN), one);
}

#[test]
fn area_m4_buckets_by_physical_pixel_columns() {
    let ctx = context();
    let mut c = chart("area");
    let one = line_points(&mut c, &ctx, 1.0) / 2;
    let two = line_points(&mut c, &ctx, 2.0) / 2;
    assert!(two > one * 3 / 2, "ppp 1: {one}，ppp 2: {two}");
}

#[test]
fn paint_relayouts_when_pixels_per_point_changes() {
    let ctx = context();
    let mut c = chart("line");
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(W, 300.0));
    let state = ChartState::default();
    c.frame_shapes(&ctx, rect, &state, Instant::now(), 1.0);
    let plan1 = c.plan().expect("plan").clone();
    c.frame_shapes(&ctx, rect, &state, Instant::now(), 1.0);
    assert!(
        Arc::ptr_eq(&plan1, c.plan().expect("plan")),
        "同一 ppp 复用布局"
    );
    c.frame_shapes(&ctx, rect, &state, Instant::now(), 2.0);
    let plan2 = c.plan().expect("plan").clone();
    assert!(!Arc::ptr_eq(&plan1, &plan2), "ppp 变了要重新布局");
    assert!(plan2.elements[0].points.len() > plan1.elements[0].points.len());
}

#[test]
fn scene_job_layout_uses_pixels_per_point() {
    let ctx = context();
    let mut c = chart("line");
    let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(W, 300.0));
    let state = ChartState::default();
    let one = c
        .scene_job(rect, &state, 1.0, Instant::now())
        .expect("job")
        .build(&ctx);
    let two = c
        .scene_job(rect, &state, 2.0, Instant::now())
        .expect("job")
        .build(&ctx);
    assert!(two.plan.elements[0].points.len() > one.plan.elements[0].points.len());
}
