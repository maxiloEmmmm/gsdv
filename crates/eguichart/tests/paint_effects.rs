//! 渐变 / 图案颜料在动画与交互状态下（fix round 2）：
//!
//! - 交互状态的透明度作用在颜料上（inactive 的渐变柱变淡）；
//! - 动画的淡入淡出作用在颜料上；
//! - update 动画里两种颜料之间的颜色过渡（片元按进度混合起点 / 终点颜料）。
//!
//! `cargo test -p eguichart --release --features gpu,offscreen --test paint_effects -- --nocapture`

#![cfg(all(feature = "gpu", feature = "offscreen"))]

use eguichart::Chart;
use eguichart::gpu::ChartGpu;
use eguichart::offscreen::{GpuOffscreen, Image, Offscreen};
use termchart::interaction::Input;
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

const W: u32 = 480;
const H: u32 = 300;
const PPP: f32 = 2.0;

fn bars(fill: &str, extra: &str) -> String {
    let rows: Vec<String> = (0..6)
        .map(|i| format!(r#"{{"g":"G{i}","v":{}}}"#, 40 + i * 9))
        .collect();
    format!(
        r#"{{"type":"interval","data":[{}],"encode":{{"x":"g","y":"v"}},"axis":false,"legend":false,"style":{{"fill":{fill}}}{extra}}}"#,
        rows.join(",")
    )
}

fn spec_of(json: &str) -> termchart::opts::Opt {
    Chart::from_json(json).expect("spec").core().spec().clone()
}

/// 图元 `key` 中心（逻辑像素）。
fn center(chart: &Chart, x: &str) -> (f32, f32) {
    let plan = chart.plan().expect("plan");
    let el = plan
        .elements
        .iter()
        .find(|e| &*e.x_value.to_key() == x)
        .expect("element");
    (
        ((el.bbox.0 + el.bbox.2) / 2.0) as f32,
        ((el.bbox.1 + el.bbox.3) / 2.0) as f32,
    )
}

/// 物理像素 16 × 16 块的平均颜色（RGB；图案的条纹取平均）。
fn px(img: &Image, (x, y): (f32, f32)) -> [f32; 3] {
    let (x0, y0) = ((x * PPP) as u32 - 8, (y * PPP) as u32 - 8);
    let mut sum = [0.0f32; 3];
    for y in y0..y0 + 16 {
        for x in x0..x0 + 16 {
            let i = ((y * img.width + x) * 4) as usize;
            for (k, s) in sum.iter_mut().enumerate() {
                *s += f32::from(img.rgba[i + k]) / 256.0;
            }
        }
    }
    sum
}

/// 与白色背景的距离（RGB 欧氏距离）。
fn ink(c: [f32; 3]) -> f32 {
    c.iter().map(|v| (255.0 - v).powi(2)).sum::<f32>().sqrt()
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f32>()
        .sqrt()
}

#[test]
fn state_opacity_applies_to_gradient_and_pattern_paints() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let extra = r#","interaction":{"elementHighlight":true},"state":{"inactive":{"opacity":0.3}}"#;
    for fill in [
        r##""#d62728""##,
        r#""l(90) 0:#d62728 1:#1f3dcc""#,
        r#""r(0.5,0.5,0.6) 0:#2ca02c 1:#7b1fa2""#,
        r##"{"image":{"type":"lines","spacing":5,"lineWidth":2,"stroke":"#ffffff","backgroundColor":"#f5222d"},"transform":"rotate(45deg)"}"##,
    ] {
        let spec = bars(fill, extra);
        let mut c = Chart::from_json(&spec).expect("spec");
        let mut state = ChartState::default();
        let base = goff
            .render(&mut off, &mut c, W, H, &state, PPP)
            .expect("gpu");
        let (hx, hy) = center(&c, "G3");
        for a in c.handle(&state, Input::Move(hx as u16, hy as u16)) {
            state.apply(a);
        }
        state.pointer = None;
        let hover = goff
            .render(&mut off, &mut c, W, H, &state, PPP)
            .expect("gpu");
        let other = center(&c, "G0");
        let (b, h) = (ink(px(&base, other)), ink(px(&hover, other)));
        let hot = (ink(px(&base, (hx, hy))), ink(px(&hover, (hx, hy))));
        println!(
            "{fill}: inactive ink {b:.1} -> {h:.1} (ratio {:.2}); hovered {:.1} -> {:.1}",
            h / b,
            hot.0,
            hot.1
        );
        // inactive 0.3：颜料的颜色按 0.3 叠在背景上（以前颜料不受状态透明度影响，比值是 1）。
        assert!(
            (h / b - 0.3).abs() < 0.08,
            "{fill}: inactive ratio {}",
            h / b
        );
        // 悬停的柱不变淡。
        assert!(hot.1 > hot.0 * 0.9, "{fill}: hovered {hot:?}");
    }
}

#[test]
fn painted_bars_fade_in_on_gpu() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let spec = bars(
        r#""l(90) 0:#d62728 1:#1f3dcc""#,
        r#","animate":{"enter":{"type":"fadeIn","duration":200,"easing":"linear"}}"#,
    );
    let state = ChartState::default();
    let mut c = Chart::from_json(&spec).expect("spec");
    c.set_animate_enter(true);
    c.pin_animation(Some(100.0));
    let mid = goff
        .render(&mut off, &mut c, W, H, &state, PPP)
        .expect("gpu");
    assert_eq!(c.gpu_animation_fallbacks(), Some(0));
    c.pin_animation(Some(1e9));
    let end = goff
        .render(&mut off, &mut c, W, H, &state, PPP)
        .expect("gpu");
    let p = center(&c, "G4");
    let ratio = ink(px(&mid, p)) / ink(px(&end, p));
    println!("fadeIn mid / end ink ratio {ratio:.2}");
    assert!((ratio - 0.5).abs() < 0.1, "fade ratio {ratio}");
}

#[test]
fn gradient_colours_blend_during_update_animation() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let a = bars(r#""l(90) 0:#ff0000 1:#ff0000""#, "");
    let b = bars(r#""l(90) 0:#0000ff 1:#0000ff""#, "");
    let state = ChartState::default();
    let mut c = Chart::from_json(&a).expect("spec");
    c.set_animate_updates(true);
    c.pin_animation(Some(1e9));
    let first = goff
        .render(&mut off, &mut c, W, H, &state, PPP)
        .expect("gpu");
    c.core_mut().set_spec(spec_of(&b));
    // 默认 300 ms in-out-cubic：150 ms 是进度 0.5。
    c.pin_animation(Some(150.0));
    let mid = goff
        .render(&mut off, &mut c, W, H, &state, PPP)
        .expect("gpu");
    assert_eq!(c.gpu_animation_fallbacks(), Some(0));
    c.pin_animation(Some(1e9));
    let last = goff
        .render(&mut off, &mut c, W, H, &state, PPP)
        .expect("gpu");
    let p = center(&c, "G2");
    let (f, m, l) = (px(&first, p), px(&mid, p), px(&last, p));
    let want = [0, 1, 2].map(|k| (f[k] + l[k]) / 2.0);
    println!("first {f:?} mid {m:?} last {l:?} (want ~{want:?})");
    assert!(dist(m, want) < 20.0, "mid {m:?} vs {want:?}");
}

/// 带阴影的柱（G 的 shadowColor / shadowBlur / shadowOffset）。
fn shadow_bars(extra: &str) -> String {
    let rows: Vec<String> = (0..6)
        .map(|i| format!(r#"{{"g":"G{i}","v":{}}}"#, 40 + i * 9))
        .collect();
    format!(
        r##"{{"type":"interval","data":[{}],"encode":{{"x":"g","y":"v"}},"axis":false,"legend":false,"style":{{"fill":"#5b8ff9","shadowColor":"rgba(0,0,0,0.7)","shadowBlur":4,"shadowOffsetX":8,"shadowOffsetY":0}}{extra}}}"##,
        rows.join(",")
    )
}

#[test]
fn shadows_follow_the_bars_during_enter_animation() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    let mut c = Chart::from_json(&shadow_bars("")).expect("spec");
    c.set_animate_enter(true);
    // scaleInY（默认 300 ms in-out-cubic）：150 ms 时柱长到一半。
    c.pin_animation(Some(150.0));
    let mid = goff
        .render(&mut off, &mut c, W, H, &state, PPP)
        .expect("gpu");
    let (groups, renders) = c.gpu_animation_fx().expect("gpu animation");
    assert_eq!(c.gpu_animation_fallbacks(), Some(0));
    c.pin_animation(Some(200.0));
    let _ = goff
        .render(&mut off, &mut c, W, H, &state, PPP)
        .expect("gpu");
    let (_, renders2) = c.gpu_animation_fx().expect("gpu animation");
    let plan = c.plan().expect("plan");
    let el = plan
        .elements
        .iter()
        .find(|e| &*e.x_value.to_key() == "G5")
        .expect("bar");
    let (x1, y0, y1) = (el.bbox.2 as f32, el.bbox.1 as f32, el.bbox.3 as f32);
    let h = y1 - y0;
    // 阴影在柱右边 8 px：下半段（柱已经长出来的部分）有阴影，上半段（柱还没到）没有。
    let low = ink(px(&mid, (x1 + 6.0, y1 - h * 0.2)));
    let high = ink(px(&mid, (x1 + 6.0, y0 + h * 0.15)));
    println!(
        "fx groups {groups}, atlas renders {renders} -> {renders2}; shadow ink low {low:.1} high {high:.1}"
    );
    assert!(groups >= 6, "fx groups {groups}");
    assert!(renders2 > renders, "atlas not redrawn per frame");
    assert!(low > 40.0, "no shadow under the growing bar: {low}");
    assert!(high < 8.0, "shadow does not follow the bar: {high}");
}

/// 带透明组的环（扇形 + 白描边，opacity 0.6：离屏组）。
const PIE_GROUPS: &str = r##"{"type":"interval","data":[{"g":"a","v":3},{"g":"b","v":5},{"g":"c","v":2}],"encode":{"y":"v","color":"g"},"transform":[{"type":"stackY"}],"coordinate":{"type":"theta"},"axis":false,"legend":false,"style":{"opacity":0.6,"stroke":"#ffffff","lineWidth":6}}"##;

#[test]
fn opacity_groups_stay_during_pie_animation() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    let mut c = Chart::from_json(PIE_GROUPS).expect("spec");
    c.set_animate_enter(true);
    c.pin_animation(Some(150.0));
    let _ = goff
        .render(&mut off, &mut c, W, H, &state, PPP)
        .expect("gpu");
    let (groups, renders) = c.gpu_animation_fx().expect("gpu animation");
    println!("pie opacity groups {groups}, renders {renders}");
    assert_eq!(c.gpu_animation_fallbacks(), Some(0));
    assert!(
        groups >= 3 && renders >= 1,
        "groups {groups} renders {renders}"
    );
}

/// 像素场（heatmap，或密度模式的散点）：一团点在 `cx` 附近；定义域固定。
fn field_spec(kind: &str, cx: f64) -> String {
    let n = if kind == "heatmap" { 40 } else { 20_000 };
    let rows: Vec<String> = (0..n)
        .map(|i| {
            let (dx, dy) = ((i % 7) as f64 * 0.15, (i / 7 % 7) as f64 * 0.15);
            format!(
                r#"{{"x":{:.2},"y":{:.2},"v":{}}}"#,
                cx + dx,
                5.0 + dy,
                10 + i % 5
            )
        })
        .collect();
    let (encode, style) = if kind == "heatmap" {
        (r#""x":"x","y":"y","color":"v""#, r#""opacity":1"#)
    } else {
        (r#""x":"x","y":"y""#, r#""density":true"#)
    };
    format!(
        r#"{{"type":"{kind}","data":[{}],"encode":{{{encode}}},"scale":{{"x":{{"domain":[0,10]}},"y":{{"domain":[0,10]}}}},"axis":false,"legend":false,"style":{{{style}}}}}"#,
        rows.join(",")
    )
}

#[test]
fn density_and_heatmap_fields_crossfade_on_data_update() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    for kind in ["heatmap", "point"] {
        let mut c = Chart::from_json(&field_spec(kind, 2.0)).expect("spec");
        c.set_animate_updates(true);
        c.pin_animation(Some(1e9));
        let first = goff
            .render(&mut off, &mut c, W, H, &state, PPP)
            .expect("gpu");
        c.core_mut().set_spec(spec_of(&field_spec(kind, 7.0)));
        c.pin_animation(Some(150.0));
        let mid = goff
            .render(&mut off, &mut c, W, H, &state, PPP)
            .expect("gpu");
        let fields = c.gpu_animation_field_layers().expect("gpu animation");
        c.pin_animation(Some(1e9));
        let last = goff
            .render(&mut off, &mut c, W, H, &state, PPP)
            .expect("gpu");
        if let Some(dir) = std::env::var_os("EGUICHART_PARITY_DIR").map(std::path::PathBuf::from) {
            let _ = std::fs::create_dir_all(&dir);
            for (name, img) in [("first", &first), ("mid", &mid), ("last", &last)] {
                let _ = img.save_png(&dir.join(format!("field_{kind}_{name}.png")));
            }
        }
        // 两团点的中心（逻辑像素；x 定义域 0..10 铺满宽度，没有坐标轴）。
        let at = |cx: f32| (W as f32 * (cx + 0.45) / 10.0, H as f32 * 0.46);
        let ink3 = |img: &Image, cx: f32| ink(px(img, at(cx)));
        let (old_f, old_m) = (ink3(&first, 2.0), ink3(&mid, 2.0));
        let (new_m, new_l) = (ink3(&mid, 7.0), ink3(&last, 7.0));
        println!(
            "{kind}: field layers {fields}; old blob {old_f:.0} -> {old_m:.0}, new blob {new_m:.0} -> {new_l:.0}"
        );
        assert!(fields >= 2, "{kind}: field layers {fields}");
        // 交叉淡化：中间帧两团都在、大约一半（以前直接换成新的场：旧的那团没了、新的是全强度）。
        assert!(old_f > 60.0 && new_l > 60.0, "{kind}: blobs not found");
        assert!(
            old_m > 0.2 * old_f && old_m < 0.8 * old_f,
            "{kind}: old blob mid {old_m} of {old_f}"
        );
        assert!(
            new_m > 0.2 * new_l && new_m < 0.8 * new_l,
            "{kind}: new blob mid {new_m} of {new_l}"
        );
    }
}

#[test]
fn tooltip_follows_the_dark_theme() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    for (theme, dark) in [("light", false), ("dark", true)] {
        let spec = bars(
            r##""#5b8ff9""##,
            &format!(r#","theme":"{theme}","interaction":{{"tooltip":true}}"#),
        );
        let mut c = Chart::from_json(&spec).expect("spec");
        let mut state = ChartState::default();
        let _ = goff
            .render(&mut off, &mut c, W, H, &state, PPP)
            .expect("gpu");
        let (x, y) = center(&c, "G1");
        for a in c.handle(&state, Input::Move(x as u16, y as u16)) {
            state.apply(a);
        }
        assert!(state.pointer.is_some(), "{theme}: pointer");
        let style = eguichart::tooltip::tip_style(c.plan().expect("plan"), None);
        // 两条路径都画 tooltip（浮层是 egui 形状）：取 tooltip 框里靠左上的一块。
        let img = goff
            .render(&mut off, &mut c, W, H, &state, PPP)
            .expect("gpu");
        let cpu = off.render(&mut c, W, H, &state, std::time::Instant::now(), PPP);
        for (path, img) in [("gpu", &img), ("cpu", &cpu)] {
            let bg = px(img, (x + 10.0 + 12.0, y + 10.0 + 6.0));
            let lum = (bg[0] + bg[1] + bg[2]) / 3.0;
            println!(
                "{theme} {path}: tooltip background {bg:?} (style {:?})",
                style.background
            );
            if dark {
                assert!(lum < 50.0, "{theme} {path}: tooltip is not dark: {bg:?}");
            } else {
                assert!(lum > 240.0, "{theme} {path}: tooltip is not white: {bg:?}");
            }
        }
        if dark {
            assert_eq!(style.title, egui::Color32::from_rgb(0xA6, 0xA6, 0xA6));
        }
    }
}

#[test]
fn effects_atlas_counts_in_the_texture_cache_budget() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    let before = goff.gpu.layer_cache_bytes();
    let mut c = Chart::from_json(PIE_GROUPS).expect("spec");
    let _ = goff
        .render(&mut off, &mut c, W, H, &state, PPP)
        .expect("gpu");
    let atlas = goff.gpu.fx_atlas_bytes();
    let used = goff.gpu.layer_cache_bytes();
    println!("atlas {atlas} B, cache total {before} -> {used} B");
    assert!(atlas > 0, "opacity-group chart has an effects atlas");
    assert!(
        used >= before + atlas,
        "atlas not counted: {used} < {before} + {atlas}"
    );
    drop(c);
    assert_eq!(
        goff.gpu.fx_atlas_bytes(),
        0,
        "atlas released with its scene"
    );
}

/// 渐变填充的点（`n` 行，重复落在 x = 2 / 5 / 8 三个位置；n ≥ 1 万时走列式快路径）。
fn gradient_points(n: usize) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| format!(r#"{{"x":{},"y":5}}"#, [2, 5, 8][i % 3]))
        .collect();
    format!(
        r#"{{"type":"point","data":[{}],"encode":{{"x":"x","y":"y","size":20}},"scale":{{"x":{{"domain":[0,10]}},"y":{{"domain":[0,10]}},"size":{{"type":"identity"}}}},"axis":false,"legend":false,"style":{{"fill":"l(0) 0:#ff0000 1:#0000ff","fillOpacity":1,"density":false}}}}"#,
        rows.join(",")
    )
}

#[test]
fn gradient_fills_on_points_and_columnar_points() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    for n in [3, 12_000] {
        let mut c = Chart::from_json(&gradient_points(n)).expect("spec");
        let img = goff
            .render(&mut off, &mut c, W, H, &state, PPP)
            .expect("gpu");
        if let Some(dir) = std::env::var_os("EGUICHART_PARITY_DIR").map(std::path::PathBuf::from) {
            let _ = std::fs::create_dir_all(&dir);
            let _ = img.save_png(&dir.join(format!("gradient_points_{n}.png")));
        }
        // x = 5 的点：中心在绘图区中间；左边偏红、右边偏蓝（以前整个点是代表色紫色）。
        let (cx, cy) = (W as f32 * 0.5, H as f32 * 0.5);
        let l = px(&img, (cx - 12.0, cy));
        let r = px(&img, (cx + 12.0, cy));
        println!("{n} points: left {l:?} right {r:?}");
        assert!(l[0] > l[2] + 60.0, "{n}: left side not red: {l:?}");
        assert!(r[2] > r[0] + 60.0, "{n}: right side not blue: {r:?}");
    }
}

/// 内容相同（只差平移）的离屏阴影共用图集的一块（§2.21）：12 根一样高的渐变柱带阴影只占 1 块（之前 12 块），
/// 每根柱的阴影仍画在自己右边；高度不同的柱各占一块。
#[test]
fn identical_shadowed_bars_share_one_atlas_region() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let state = ChartState::default();
    let spec = |same: bool| {
        let rows: Vec<String> = (0..12)
            .map(|i| {
                format!(
                    r#"{{"g":"G{i}","v":{}}}"#,
                    if same { 50 } else { 30 + i * 5 }
                )
            })
            .collect();
        format!(
            r##"{{"type":"interval","data":[{}],"encode":{{"x":"g","y":"v"}},"axis":false,"legend":false,"animate":false,"scale":{{"y":{{"domain":[0,100]}}}},"style":{{"fill":"l(90) 0:#ff0000 1:#0000ff","shadowColor":"rgba(0,0,0,0.7)","shadowBlur":6,"shadowOffsetX":6,"shadowOffsetY":0}}}}"##,
            rows.join(",")
        )
    };
    let mut results = Vec::new();
    let mut images = Vec::new();
    for (same, share) in [(true, true), (false, true), (true, false)] {
        eguichart::gpu::scene::set_fx_region_sharing(share);
        let mut goff = GpuOffscreen::new(gpu.clone());
        let mut c = Chart::from_json(&spec(same)).expect("spec");
        let img = goff
            .render(&mut off, &mut c, W, H, &state, PPP)
            .expect("gpu");
        let counts = c
            .scene()
            .and_then(|s| s.gpu.as_ref())
            .map(|g| g.fx_counts)
            .expect("GPU scene");
        let atlas = gpu.fx_atlas_bytes();
        // 每根柱右侧 4 px、半高处有阴影。
        let plan = c.plan().expect("plan");
        let inks: Vec<f32> = plan
            .elements
            .iter()
            .map(|e| {
                let (x1, y0, y1) = (e.bbox.2 as f32, e.bbox.1 as f32, e.bbox.3 as f32);
                ink(px(&img, (x1 + 4.0, (y0 + y1) / 2.0)))
            })
            .collect();
        println!(
            "same {same} share {share}: fx counts {counts:?}, atlas {atlas} B, shadow ink {inks:.0?}"
        );
        assert_eq!(counts[1], 12, "one composite per bar");
        assert!(
            inks.iter().all(|&v| v > 30.0),
            "every bar has its shadow: {inks:?}"
        );
        results.push((counts[2], atlas));
        images.push(img.rgba);
        drop(c);
    }
    eguichart::gpu::scene::set_fx_region_sharing(true);
    let (shared, shared_bytes) = results[0];
    let (distinct, distinct_bytes) = results[1];
    // 最右一根柱的阴影被绘图区裁掉一截（内容不同），自己一块。
    assert!(shared <= 2, "identical bars share one region ({shared})");
    assert_eq!(results[2].0, 12, "sharing off: one region per bar");
    let diff = images[0]
        .iter()
        .zip(&images[2])
        .filter(|(a, b)| a.abs_diff(**b) > 2)
        .count();
    assert!(diff < 16, "shared regions change the image ({diff} bytes)");
    assert_eq!(distinct, 12, "different bars keep their own regions");
    assert!(
        shared_bytes * 4 < distinct_bytes,
        "atlas {shared_bytes} B vs {distinct_bytes} B"
    );
}
