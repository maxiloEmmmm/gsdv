//! CPU 路径的滚动（docs/eguichart-gpu-design.md §2.20）：原点变了时不复制、改写整份网格，平移在细分之后做。

use egui::{Rect, Shape, pos2, vec2};
use eguichart::{Chart, ChartState};
use std::sync::Arc;

fn bars(n: usize) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| format!(r#"{{"g":"g{i}","v":{}}}"#, 5 + (i * 7) % 23))
        .collect();
    format!(
        r#"{{"type":"interval","data":[{}],"encode":{{"x":"g","y":"v"}},"axis":false,"legend":false}}"#,
        rows.join(",")
    )
}

fn meshes(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<*const egui::epaint::Mesh>) {
    fn walk(s: &Shape, out: &mut Vec<*const egui::epaint::Mesh>) {
        match s {
            Shape::Mesh(m) => out.push(Arc::as_ptr(m)),
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    for c in shapes {
        walk(&c.shape, out);
    }
}

/// 一帧：图表画在 `min`，返回细分前的形状与细分后的顶点包围盒。
fn frame(
    ctx: &egui::Context,
    chart: &mut Chart,
    min: egui::Pos2,
) -> (Vec<egui::epaint::ClippedShape>, Rect) {
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 800.0))),
        ..Default::default()
    };
    let mut output = ctx.run_ui(raw, |ui| {
        let rect = Rect::from_min_size(min, vec2(400.0, 300.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            chart.show_scene(ui, rect.size(), &ChartState::default());
        });
    });
    output.textures_delta.clear();
    let shapes = output.shapes.clone();
    let prims = ctx.tessellate(output.shapes, 1.0);
    let mut bounds = Rect::NOTHING;
    for p in &prims {
        if let egui::epaint::Primitive::Mesh(m) = &p.primitive {
            for v in &m.vertices {
                bounds.extend_with(v.pos);
            }
        }
    }
    (shapes, bounds)
}

#[test]
fn scrolled_cpu_scene_is_translated_after_tessellation_without_copying_meshes() {
    let ctx = egui::Context::default();
    ctx.run_ui(Default::default(), |_| {})
        .textures_delta
        .clear();
    let mut chart = Chart::from_json(&bars(400)).expect("spec");
    chart.set_sync_budget(std::time::Duration::MAX);
    let (_, at_origin) = frame(&ctx, &mut chart, pos2(10.0, 10.0));
    let scene = chart.scene().expect("scene").clone();
    let mut built = Vec::new();
    for (_, s) in scene.output.iter() {
        if let Shape::Mesh(m) = s {
            built.push(Arc::as_ptr(m));
        }
    }
    assert!(!built.is_empty(), "the chart has meshes");
    // 滚动 37 点：同一个场景（不重建），网格是同一份（只克隆 Arc），顶点整体移动。
    let (shapes, scrolled) = frame(&ctx, &mut chart, pos2(10.0, 47.0));
    assert!(Arc::ptr_eq(chart.scene().unwrap(), &scene), "no rebuild");
    let mut painted = Vec::new();
    meshes(&shapes, &mut painted);
    assert!(
        built.iter().all(|p| painted.contains(p)),
        "meshes were copied for the new origin"
    );
    let shift = scrolled.min - at_origin.min;
    assert!(
        (shift - vec2(0.0, 37.0)).length() < 0.01,
        "vertices moved by {shift:?}"
    );
}
