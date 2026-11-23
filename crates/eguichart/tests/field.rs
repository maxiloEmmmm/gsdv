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

fn scatter(n: usize, style: &str) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| {
            let t = i as f64 * 0.37;
            format!(
                r#"{{"x":{:.3},"y":{:.3}}}"#,
                t.sin() * 50.0 + (i % 1000) as f64 * 0.1,
                (t * 1.7).cos() * 30.0 + (i % 7) as f64
            )
        })
        .collect();
    format!(
        r#"{{"type":"point","data":[{}],"encode":{{"x":"x","y":"y"}},"style":{{{style}}}}}"#,
        rows.join(",")
    )
}

/// CPU 路径（没有 GPU）的场景：网格字节数与纹理数。
fn cpu_scene(spec: &str) -> (usize, usize) {
    let ctx = context();
    let mut c = Chart::from_json(spec).unwrap();
    c.set_sync_budget(std::time::Duration::ZERO);
    c.core_mut().prepare().unwrap();
    let job = c
        .scene_job(
            Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0)),
            &ChartState::default(),
            2.0,
            std::time::Instant::now(),
        )
        .expect("job");
    let scene = job.build(&ctx);
    let bytes = scene
        .output
        .iter()
        .map(|(_, s)| match s {
            egui::Shape::Mesh(m) => m.vertices.len() * 20 + m.indices.len() * 4,
            _ => 0,
        })
        .sum();
    (bytes, scene.textures.len())
}

#[test]
fn auto_density_switches_on_heavy_overdraw_only() {
    // 12 万点（远超 4 倍过绘）：密度场；关掉时逐点画。
    assert_eq!(fields(&scatter(120_000, ""), 1.0).len(), 1);
    assert_eq!(
        fields(&scatter(120_000, r#""density":false"#), 1.0).len(),
        0
    );
    // 2 万点：低于自动阈值的点数，逐点画；显式打开时是场。
    assert_eq!(fields(&scatter(20_000, ""), 1.0).len(), 0);
    assert_eq!(fields(&scatter(20_000, r#""density":true"#), 1.0).len(), 1);
}

#[test]
fn cpu_path_draws_density_as_one_texture() {
    let (bytes, textures) = cpu_scene(&scatter(120_000, ""));
    assert_eq!(textures, 1);
    assert!(bytes < 4 << 20, "{bytes}");
}

#[test]
fn cpu_path_rasterises_huge_meshes_instead_of_dropping_them() {
    // 15 万个逐点圆细分出来远超 64 MB：几何画进一张图片，输出里的网格很小。
    let (bytes, textures) = cpu_scene(&scatter(150_000, r#""density":false"#));
    assert_eq!(textures, 1);
    assert!(bytes < eguichart::build::CPU_MESH_BUDGET_BYTES, "{bytes}");
}

#[test]
fn progressive_build_shows_a_sampled_scene_first() {
    let ctx = context();
    let mut c = Chart::from_json(&scatter(40_000, "")).unwrap();
    c.set_sync_budget(std::time::Duration::ZERO);
    c.core_mut().prepare().unwrap();
    let state = ChartState::default();
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(640.0, 480.0));
    let job = c
        .scene_job(rect, &state, 1.0, std::time::Instant::now())
        .expect("job");
    assert!(c.begin_build(&job));
    let mut coarse = None;
    let full = job.build_progressive_with(&ctx, 10_000, 4_000, |s| coarse = Some(s));
    let coarse = coarse.expect("coarse scene first");
    assert!(coarse.coarse && !full.coarse);
    assert_eq!(coarse.generation, full.generation);
    let rows = |s: &eguichart::ChartScene| {
        s.plan.columns.iter().map(|m| m.cols.len()).sum::<usize>() + s.plan.elements.len()
    };
    assert_eq!(rows(&coarse), 4_000);
    assert_eq!(rows(&full), 40_000);
    let now = std::time::Instant::now();
    assert!(c.accept_scene(coarse, now));
    assert!(c.is_building(), "the full scene is still on its way");
    assert!(c.accept_scene(full, now));
    assert!(!c.is_building());
    assert_eq!(rows(c.scene().unwrap()), 40_000);
}
