//! GPU headless 骨架（feature `gpu`）：不开窗口拿 wgpu adapter，画到离屏纹理再读回。
//!
//! 没有 adapter（例如没有 GPU 也没有 lavapipe 的 Linux CI）时打印原因后跳过，不算失败，也不会默默变绿：
//! 输出里能看到 `no wgpu adapter: …`。
//!
//! `cargo test -p eguichart --features gpu --test gpu_headless -- --nocapture`

#![cfg(feature = "gpu")]

use egui::epaint::{Mesh, Vertex};
use egui::{Color32, Pos2, Rect, pos2};
use eguichart::gpu::ChartGpu;

fn gpu() -> Option<ChartGpu> {
    match ChartGpu::headless() {
        Ok(gpu) => {
            println!(
                "wgpu adapter: {} ({:?}, {:?})",
                gpu.info.name, gpu.info.device_type, gpu.info.backend
            );
            Some(gpu)
        }
        Err(e) => {
            println!("no wgpu adapter: {e} — skipped");
            None
        }
    }
}

fn quad(r: Rect, color: Color32) -> Mesh {
    let mut m = Mesh::default();
    for p in [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ] {
        m.vertices.push(Vertex {
            pos: p,
            uv: Pos2::ZERO,
            color,
        });
    }
    m.indices.extend([0, 1, 2, 0, 2, 3]);
    m
}

fn px(rgba: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

fn close(a: [u8; 4], b: [u8; 4]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 1)
}

#[test]
fn headless_renders_mesh_and_reads_back() {
    let Some(gpu) = gpu() else { return };
    let meshes = [quad(
        Rect::from_min_max(pos2(8.0, 8.0), pos2(24.0, 24.0)),
        Color32::from_rgb(37, 99, 235),
    )];
    let (w, h, rgba) = gpu
        .render_meshes(&meshes, [32.0, 32.0], 2.0, [255, 255, 255, 255])
        .expect("render");
    assert_eq!((w, h), (64, 64));
    assert_eq!(rgba.len(), 64 * 64 * 4);
    // 中心是蓝色，角上是底色。
    assert!(close(px(&rgba, w, 32, 32), [37, 99, 235, 255]));
    assert!(close(px(&rgba, w, 2, 2), [255, 255, 255, 255]));
    assert!(close(px(&rgba, w, 61, 61), [255, 255, 255, 255]));
}

#[test]
fn headless_blends_premultiplied_in_gamma_space_like_egui() {
    // 半透明叠加：egui 的颜色是预乘 sRGB，混合在 gamma 空间做（非 sRGB 目标），
    // 与 egui-wgpu / 离屏软件光栅一致：out = src + dst × (1 − src.a)。
    let Some(gpu) = gpu() else { return };
    let half_red = Color32::from_rgba_unmultiplied(255, 0, 0, 128);
    let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(16.0, 16.0));
    let (w, _, rgba) = gpu
        .render_meshes(&[quad(full, half_red)], [16.0, 16.0], 1.0, [0, 0, 255, 255])
        .expect("render");
    let [r, g, b, _] = half_red.to_array();
    let a = f32::from(half_red.a()) / 255.0;
    let expect = [r, g, (f32::from(b) + 255.0 * (1.0 - a)).round() as u8, 255];
    let got = px(&rgba, w, 8, 8);
    assert!(close(got, expect), "got {got:?}, expected {expect:?}");
}

#[test]
fn pipelines_are_cached() {
    let Some(gpu) = gpu() else { return };
    let t = std::time::Instant::now();
    gpu.warm_up();
    let first = t.elapsed();
    let t = std::time::Instant::now();
    let _ = gpu.pipeline(eguichart::gpu::PipelineKind::Mesh);
    let second = t.elapsed();
    println!("mesh pipeline: compile {first:?}, cached {second:?}");
    assert!(second < first.max(std::time::Duration::from_micros(200)));
}
