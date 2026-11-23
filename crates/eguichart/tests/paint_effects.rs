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
    // 默认 300 ms cubicInOut：150 ms 是进度 0.5。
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
    // scaleInY（默认 300 ms cubicInOut）：150 ms 时柱长到一半。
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

#[test]
fn opacity_groups_stay_during_pie_animation() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    let spec = r##"{"type":"interval","data":[{"g":"a","v":3},{"g":"b","v":5},{"g":"c","v":2}],"encode":{"y":"v","color":"g"},"transform":[{"type":"stackY"}],"coordinate":{"type":"theta"},"axis":false,"legend":false,"style":{"opacity":0.6,"stroke":"#ffffff","lineWidth":6}}"##;
    let mut c = Chart::from_json(spec).expect("spec");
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
