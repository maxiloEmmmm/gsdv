//! 像素场：密度模式（过绘严重的散点）与 G2 heatmap 在 CPU 路径上的绘制（`crate::field`）。

use egui::{Pos2, Rect, vec2};
use eguichart::scene::Prim;
use eguichart::{Chart, ChartState};

fn context() -> egui::Context {
    let ctx = egui::Context::default();
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |_| {});
    out.textures_delta.clear();
    ctx
}

fn fields(spec: &str, ppp: f32) -> Vec<std::sync::Arc<eguichart::field::Field>> {
    let ctx = context();
    let mut c = Chart::from_json(spec).unwrap();
    c.set_sync_budget(std::time::Duration::ZERO);
    c.core_mut().prepare().unwrap();
    let state = ChartState::default();
    let job = c
        .scene_job(
            Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0)),
            &state,
            ppp,
            std::time::Instant::now(),
        )
        .expect("job")
        .with_ir(true);
    let scene = job.build(&ctx);
    let ir = scene.ir.expect("ir");
    ir.prims
        .iter()
        .filter_map(|p| match p {
            Prim::Field(f) => Some(f.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn heatmap_mark_records_a_heat_field() {
    let rows: Vec<String> = (0..50)
        .map(|i| format!(r#"{{"x":{},"y":{},"v":{}}}"#, i % 10, i / 10, i))
        .collect();
    let spec = format!(
        r#"{{"type":"heatmap","data":[{}],"encode":{{"x":"x","y":"y","color":"v"}},"animate":false}}"#,
        rows.join(",")
    );
    let f = fields(&spec, 1.0);
    assert_eq!(f.len(), 1, "one heat field");
    assert_eq!(f[0].len(), 50);
}
