//! GPU 路径的健壮性回归（docs/eguichart-gpu-design.md §2.20）：空像素场、超大 buffer、层缓存超预算、
//! 离屏动画释放、跳帧后的动画计算、同一场景一帧画两次。没有 adapter 时跳过。
//! `cargo test -p eguichart --features gpu,offscreen --test gpu_robust`

#![cfg(all(feature = "gpu", feature = "offscreen"))]

use eguichart::Chart;
use eguichart::gpu::ChartGpu;
use eguichart::offscreen::{GpuOffscreen, Offscreen};
use termchart::state::ChartState;

fn gpu() -> Option<ChartGpu> {
    match ChartGpu::headless() {
        Ok(gpu) => Some(gpu),
        Err(e) => {
            println!("no wgpu adapter: {e}");
            None
        }
    }
}

fn density_rows(n: usize, y: &str) -> String {
    (0..n)
        .map(|i| format!(r#"{{"x":{},"y":{y}}}"#, i % 997))
        .collect::<Vec<_>>()
        .join(",")
}

/// 全部点落在显式定义域外（或 y 全是 NaN）的密度图：像素场是空的，不能变成没绑 buffer 的空网格绘制
/// （wgpu 校验失败、渲染线程 panic）。
#[test]
fn empty_density_field_renders_without_validation_error() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    for (name, spec) in [
        (
            "outside_domain",
            format!(
                r#"{{"type":"point","axis":false,"data":[{}],"encode":{{"x":"x","y":"y"}},
                   "scale":{{"x":{{"type":"linear","domain":[5000,6000]}},"y":{{"type":"linear","domain":[5000,6000]}}}},
                   "style":{{"density":true}}}}"#,
                density_rows(30_000, "1")
            ),
        ),
        (
            "nan_y",
            format!(
                r#"{{"type":"point","axis":false,"data":[{}],"encode":{{"x":"x","y":"y"}},
                   "style":{{"density":true}}}}"#,
                density_rows(30_000, "null")
            ),
        ),
    ] {
        let mut chart = Chart::from_json(&spec).expect(name);
        for _ in 0..2 {
            goff.render(&mut off, &mut chart, 320, 200, &state, 1.0)
                .expect(name);
        }
    }
}

fn scatter(n: usize) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| {
            let t = i as f64 * 0.37;
            format!(
                r#"{{"x":{:.3},"y":{:.3}}}"#,
                t.sin() * 50.0 + i as f64 * 0.1,
                (t * 1.7).cos() * 30.0
            )
        })
        .collect();
    format!(
        r##"{{"type":"point","axis":false,"data":[{}],"encode":{{"x":"x","y":"y"}},"style":{{"fill":"#2563eb","fillOpacity":1}}}}"##,
        rows.join(",")
    )
}

/// 屏幕图像里一块区域（物理像素）的拷贝。
fn crop(img: &eguichart::offscreen::Image, x0: u32, w: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for y in 0..img.height {
        let start = ((y * img.width + x0) * 4) as usize;
        out.extend_from_slice(&img.rgba[start..start + (w * 4) as usize]);
    }
    out
}

fn blue_pixels(rgba: &[u8]) -> usize {
    rgba.chunks(4).filter(|p| p[2] > 150 && p[0] < 120).count()
}

/// 同一张图（同一个 GPU 场景）一帧画在两处：每处用自己的视图统一变量（之前共用一个，后写的位置覆盖先写的，
/// 两处都画在第二个位置上）。
#[test]
fn same_scene_painted_twice_in_one_frame_draws_at_both_places() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu.clone());
    for n in [200, 30_000] {
        let mut chart = Chart::from_json(&scatter(n)).expect("spec");
        chart.set_gpu(Some(gpu.clone()));
        chart.set_sync_budget(std::time::Duration::MAX);
        let state = ChartState::default();
        let mut img = None;
        for _ in 0..2 {
            img = Some(
                goff.render_ui(&mut off, 640.0, 200.0, 1.0, |ui| {
                    for x in [0.0, 320.0] {
                        let rect =
                            egui::Rect::from_min_size(egui::pos2(x, 0.0), egui::vec2(320.0, 200.0));
                        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                            chart.show_scene(ui, rect.size(), &state);
                        });
                    }
                })
                .expect("render"),
            );
        }
        let img = img.unwrap();
        let (left, right) = (crop(&img, 0, 320), crop(&img, 320, 320));
        let (bl, br) = (blue_pixels(&left), blue_pixels(&right));
        println!("n {n}: blue left {bl} right {br}");
        assert!(bl > 500 && br > 500, "n {n}: left {bl} right {br}");
        let diff = left
            .iter()
            .zip(&right)
            .filter(|(a, b)| a.abs_diff(**b) > 8)
            .count();
        assert!(
            diff < left.len() / 200,
            "n {n}: halves differ in {diff} bytes"
        );
        let slots = chart
            .scene()
            .and_then(|s| s.gpu.as_ref())
            .map(|g| g.view_slots());
        assert_eq!(slots, Some(2), "n {n}");
    }
}

fn bars() -> String {
    let rows: Vec<String> = (0..8)
        .map(|i| format!(r#"{{"g":"g{i}","v":{}}}"#, 10 + i * 7))
        .collect();
    format!(
        r#"{{"type":"interval","data":[{}],"encode":{{"x":"g","y":"v","color":"g"}},"legend":false}}"#,
        rows.join(",")
    )
}

fn pinned_enter_frame(goff: &mut GpuOffscreen, off: &mut Offscreen, skip: bool) -> Vec<u8> {
    let mut chart = Chart::from_json(&bars()).expect("spec");
    chart.set_animate_enter(true);
    chart.pin_animation(Some(150.0));
    goff.skip_first_frame = skip;
    let img = goff
        .render(off, &mut chart, 320, 200, &ChartState::default(), 1.0)
        .expect("render");
    assert!(chart.gpu_animation_scene().is_some(), "GPU animation scene");
    img.rgba
}

/// 动画帧在 `prepare` 里录进 egui 的 encoder；那一帧被跳过（encoder 丢弃）后，同一毫秒数（钉住的动画）的下一帧
/// 必须重新派发插值（之前按毫秒数记"已派发"，跳过之后实例 buffer 停在终点）。
#[test]
fn skipped_frame_redispatches_animation_at_the_same_ms() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let reference = pinned_enter_frame(&mut goff, &mut off, false);
    let skipped = pinned_enter_frame(&mut goff, &mut off, true);
    let diff = reference
        .iter()
        .zip(&skipped)
        .filter(|(a, b)| a.abs_diff(**b) > 8)
        .count();
    assert!(
        diff < 64,
        "frame after a skipped frame differs in {diff} bytes"
    );
}

/// 滚出可见区的图释放 GPU 侧时，正在播放的动画（起点、终点、记录 buffer）也释放，并计入 `gpu_bytes`。
#[test]
fn release_gpu_also_releases_the_playing_animation() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let mut chart = Chart::from_json(&bars()).expect("spec");
    chart.set_animate_enter(true);
    chart.pin_animation(Some(150.0));
    goff.render(&mut off, &mut chart, 320, 200, &ChartState::default(), 1.0)
        .expect("render");
    let scene_bytes = chart
        .scene()
        .and_then(|s| s.gpu.as_ref())
        .map_or(0, |g| g.bytes);
    let anim_bytes = chart.gpu_animation_scene().expect("animation").bytes;
    assert!(scene_bytes > 0 && anim_bytes > 0);
    assert_eq!(chart.gpu_bytes(), scene_bytes + anim_bytes);
    assert_eq!(chart.release_gpu(), scene_bytes + anim_bytes);
    assert!(chart.gpu_animation_scene().is_none(), "animation released");
    assert_eq!(chart.gpu_bytes(), 0);
}
