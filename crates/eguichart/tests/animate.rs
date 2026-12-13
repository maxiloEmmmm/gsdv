//! P6 动画：t = 0.5 的中间帧 GPU 与 CPU 路径对照（每种 G2 动画类型）、打断时画面连续、
//! 动画数据的结构（GPU 起点逐实例对上，没有退回静止终点）。
//!
//! CPU 路径（同步接口 `paint`）与 GPU 路径（场景接口 `show_scene`）各自从同一段 spec 开始、做同样的
//! 数据更新，把动画时钟钉在同一毫秒数（`Chart::pin_animation`）后比较图像。

#![cfg(all(feature = "gpu", feature = "offscreen"))]

use eguichart::Chart;
use eguichart::gpu::ChartGpu;
use eguichart::offscreen::{GpuOffscreen, Image, Offscreen, scores};
use std::sync::Arc;
use std::time::Instant;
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

fn spec_of(json: &str) -> termchart::opts::Opt {
    Chart::from_json(json).expect("spec").core().spec().clone()
}

/// 一个用例：起始 spec、（update / exit 时）更新后的 spec、是否播放 enter。
struct Case {
    name: &'static str,
    first: String,
    then: Option<String>,
    enter: bool,
    /// 阈值（严格分、容差分）。
    limit: (f64, f64),
}

fn bars(values: &[(&str, f64)], extra: &str) -> String {
    let rows: Vec<String> = values
        .iter()
        .map(|(g, v)| format!(r#"{{"g":"{g}","v":{v}}}"#))
        .collect();
    format!(
        r#"{{"type":"interval","data":[{}],"encode":{{"x":"g","y":"v","color":"g"}},"legend":false{extra}}}"#,
        rows.join(",")
    )
}

fn series(n: usize, phase: f64, kind: &str, extra: &str) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| {
            let x = i as f64;
            format!(
                r#"{{"x":{x},"y":{:.3}}}"#,
                50.0 + 30.0 * (x * 0.5 + phase).sin()
            )
        })
        .collect();
    format!(
        r#"{{"type":"{kind}","data":[{}],"encode":{{"x":"x","y":"y"}}{extra}}}"#,
        rows.join(",")
    )
}

/// 柱顶的数值标签（G2 `labels: [{text: "v"}]`，居中锚点）。
const LABELS: &str = r#","labels":[{"text":"v","position":"top","fontSize":14}]"#;

fn cases() -> Vec<Case> {
    let abc = [("A", 30.0), ("B", 80.0), ("C", 45.0), ("D", 60.0)];
    let abc2 = [("A", 70.0), ("B", 20.0), ("C", 90.0), ("D", 35.0)];
    let pie = |vals: &[(&str, f64)], extra: &str| {
        bars(
            vals,
            &format!(
                r#","coordinate":{{"type":"theta"}},"transform":[{{"type":"stackY"}}],"axis":false{extra}"#
            ),
        )
    };
    vec![
        Case {
            name: "bars_scaleInY",
            first: bars(&abc, ""),
            then: None,
            enter: true,
            limit: (0.12, 0.01),
        },
        Case {
            name: "bars_scaleInX_transposed",
            first: bars(
                &abc,
                r#","coordinate":{"transform":[{"type":"transpose"}]}"#,
            ),
            then: None,
            enter: true,
            limit: (0.12, 0.01),
        },
        Case {
            name: "bars_growInX",
            first: bars(&abc, r#","animate":{"enter":{"type":"growInX"}}"#),
            then: None,
            enter: true,
            limit: (0.12, 0.01),
        },
        Case {
            name: "bars_growInY",
            first: bars(&abc, r#","animate":{"enter":{"type":"growInY"}}"#),
            then: None,
            enter: true,
            limit: (0.12, 0.01),
        },
        Case {
            name: "bars_zoomIn",
            first: bars(&abc, r#","animate":{"enter":{"type":"zoomIn"}}"#),
            then: None,
            enter: true,
            limit: (0.12, 0.01),
        },
        Case {
            name: "bars_fadeIn_delay_linear",
            first: bars(
                &abc,
                r#","animate":{"enter":{"type":"fadeIn","delay":50,"duration":200,"easing":"linear"}}"#,
            ),
            then: None,
            enter: true,
            limit: (0.12, 0.01),
        },
        Case {
            name: "bars_morph_update",
            first: bars(&abc, ""),
            then: Some(bars(&abc2, "")),
            enter: false,
            limit: (0.12, 0.01),
        },
        Case {
            name: "bars_exit_fadeOut",
            first: bars(&abc, ""),
            then: Some(bars(&abc[..2], "")),
            enter: false,
            limit: (0.12, 0.012),
        },
        Case {
            name: "bars_exit_scaleOutY",
            first: bars(&abc, r#","animate":{"exit":{"type":"scaleOutY"}}"#),
            then: Some(bars(
                &abc[..2],
                r#","animate":{"exit":{"type":"scaleOutY"}}"#,
            )),
            enter: false,
            limit: (0.12, 0.012),
        },
        Case {
            name: "bars_exit_zoomOut",
            first: bars(&abc, r#","animate":{"exit":{"type":"zoomOut"}}"#),
            then: Some(bars(&abc[..2], r#","animate":{"exit":{"type":"zoomOut"}}"#)),
            enter: false,
            limit: (0.12, 0.012),
        },
        Case {
            name: "bars_exit_scaleOutX",
            first: bars(&abc, r#","animate":{"exit":{"type":"scaleOutX"}}"#),
            then: Some(bars(
                &abc[..2],
                r#","animate":{"exit":{"type":"scaleOutX"}}"#,
            )),
            enter: false,
            limit: (0.12, 0.012),
        },
        Case {
            name: "pie_waveIn",
            first: pie(&abc, ""),
            then: None,
            enter: true,
            limit: (0.12, 0.015),
        },
        Case {
            name: "pie_morph_update",
            first: pie(&abc, ""),
            then: Some(pie(&abc2, "")),
            enter: false,
            limit: (0.12, 0.015),
        },
        Case {
            name: "bar_to_pie_resample",
            first: bars(&abc, r#","axis":false"#),
            then: Some(pie(&abc, "")),
            enter: false,
            limit: (0.15, 0.02),
        },
        Case {
            name: "line_pathIn",
            first: series(24, 0.0, "line", ""),
            then: None,
            enter: true,
            limit: (0.12, 0.01),
        },
        Case {
            name: "area_pathIn",
            first: series(24, 0.0, "area", ""),
            then: None,
            enter: true,
            limit: (0.12, 0.01),
        },
        Case {
            name: "line_morph_update",
            first: series(24, 0.0, "line", ""),
            then: Some(series(24, 1.5, "line", "")),
            enter: false,
            limit: (0.12, 0.01),
        },
        Case {
            name: "area_morph_update",
            first: series(24, 0.0, "area", ""),
            then: Some(series(24, 1.5, "area", "")),
            enter: false,
            limit: (0.12, 0.012),
        },
        Case {
            name: "line_stream_append",
            first: series(24, 0.0, "line", ""),
            then: Some(series(30, 0.0, "line", "")),
            enter: false,
            limit: (0.12, 0.012),
        },
        Case {
            name: "points_fadeIn",
            first: series(40, 0.0, "point", ""),
            then: None,
            enter: true,
            limit: (0.12, 0.01),
        },
        Case {
            name: "points_zoomIn",
            first: series(
                40,
                0.0,
                "point",
                r#","animate":{"enter":{"type":"zoomIn"}}"#,
            ),
            then: None,
            enter: true,
            limit: (0.12, 0.01),
        },
        Case {
            name: "points_scaleInY",
            first: series(
                40,
                0.0,
                "point",
                r#","animate":{"enter":{"type":"scaleInY"}}"#,
            ),
            then: None,
            enter: true,
            limit: (0.12, 0.01),
        },
        Case {
            name: "points_morph",
            first: series(40, 0.0, "point", ""),
            then: Some(series(40, 2.0, "point", "")),
            enter: false,
            limit: (0.12, 0.01),
        },
        Case {
            name: "bars_label_text_tween",
            first: bars(&abc, LABELS),
            then: Some(bars(&abc2, LABELS)),
            enter: false,
            limit: (0.12, 0.012),
        },
        Case {
            name: "sorted_bars_axis_labels_move",
            first: bars(&abc, r#","transform":[{"type":"sortX","by":"y"}]"#),
            then: Some(bars(&abc2, r#","transform":[{"type":"sortX","by":"y"}]"#)),
            enter: false,
            limit: (0.12, 0.012),
        },
    ]
}

/// CPU 路径（同步接口）在 `ms` 时的画面。
fn cpu_frame(off: &mut Offscreen, case: &Case, ms: f32, scale: f32) -> Image {
    let state = ChartState::default();
    let mut c = Chart::from_json(&case.first).expect(case.name);
    c.set_anim_fonts(Arc::new(off.ctx.clone()));
    c.set_animate_enter(case.enter);
    c.set_animate_updates(true);
    c.pin_animation(Some(ms));
    let now = Instant::now();
    let img = off.render(&mut c, W, H, &state, now, scale);
    match &case.then {
        None => img,
        Some(next) => {
            c.pin_animation(Some(1e9));
            let _ = off.render(&mut c, W, H, &state, now, scale);
            c.core_mut().set_spec(spec_of(next));
            c.pin_animation(Some(ms));
            off.render(&mut c, W, H, &state, now, scale)
        }
    }
}

/// GPU 路径（场景接口）在 `ms` 时的画面；返回图像与动画退回静止终点的图元数。
fn gpu_frame(
    off: &mut Offscreen,
    goff: &mut GpuOffscreen,
    case: &Case,
    ms: f32,
    scale: f32,
) -> (Image, usize) {
    let state = ChartState::default();
    let mut c = Chart::from_json(&case.first).expect(case.name);
    c.set_animate_enter(case.enter);
    c.set_animate_updates(true);
    c.pin_animation(Some(ms));
    let mut img = goff.render(off, &mut c, W, H, &state, scale).expect("gpu");
    if let Some(next) = &case.then {
        c.pin_animation(Some(1e9));
        let _ = goff.render(off, &mut c, W, H, &state, scale);
        c.core_mut().set_spec(spec_of(next));
        c.pin_animation(Some(ms));
        img = goff.render(off, &mut c, W, H, &state, scale).expect("gpu");
    }
    let scene = c.scene().expect("scene");
    assert!(scene.gpu.is_some(), "{}: gpu scene", case.name);
    let fallbacks = c
        .gpu_animation_fallbacks()
        .unwrap_or_else(|| panic!("{}: no GPU animation scene at {ms} ms", case.name));
    (img, fallbacks)
}

#[test]
fn mid_frame_gpu_matches_cpu_for_every_animation_type() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let dir = std::env::var_os("EGUICHART_PARITY_DIR").map(std::path::PathBuf::from);
    let mut failures = Vec::new();
    println!(
        "{:<32} {:>8} {:>9} {:>8} {:>9} {:>4}",
        "case", "strict", "tolerant", "vs t=1", "static", "fb"
    );
    for case in cases() {
        // 默认时长 300 ms、in-out-cubic：150 ms 时进度 0.5（fadeIn 用例 delay 50 + 200 ms linear 同样是 0.5）。
        let ms = 150.0;
        let scale = 2.0;
        let cpu = cpu_frame(&mut off, &case, ms, scale);
        let (gpu_img, fallbacks) = gpu_frame(&mut off, &mut goff, &case, ms, scale);
        let end = cpu_frame(&mut off, &case, 1e9, scale);
        // 静止画面本身的 CPU / GPU 差异（文字、虚线、小圆的抗锯齿在两种光栅下的差别）：动画帧不应比它差太多
        // （严格分 +0.1：缩小中的空心小圆，抗锯齿差异占比变大；容差分 +0.006）。
        let last = case.then.as_deref().unwrap_or(&case.first);
        let mut still = Chart::from_json(last).expect(case.name);
        still.set_animate_updates(false);
        let gpu_end = goff
            .render(&mut off, &mut still, W, H, &ChartState::default(), scale)
            .expect("gpu");
        let (base_s, base_t) = scores(&end, &gpu_end);
        let (strict, tolerant) = scores(&cpu, &gpu_img);
        // 中间帧确实在动（与终点不同）。
        let (_, moved) = scores(&cpu, &end);
        println!(
            "{:<32} {strict:>8.4} {tolerant:>9.4} {moved:>8.4} {:>9} {fallbacks:>4}",
            case.name,
            format!("{base_s:.3}/{base_t:.4}")
        );
        if let Some(dir) = &dir {
            let _ = std::fs::create_dir_all(dir);
            let _ = cpu.save_png(&dir.join(format!("anim_{}_cpu.png", case.name)));
            let _ = gpu_img.save_png(&dir.join(format!("anim_{}_gpu.png", case.name)));
        }
        let (ls, lt) = (
            case.limit.0.max(base_s + 0.1),
            case.limit.1.max(base_t + 0.006),
        );
        if strict > ls || tolerant > lt || fallbacks > 0 || moved < 0.002 {
            failures.push(format!(
                "{}: strict {strict:.4} tolerant {tolerant:.4} moved {moved:.4} fallbacks {fallbacks}",
                case.name
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn interrupted_animation_continues_from_the_current_visual_state() {
    let mut off = Offscreen::new();
    let state = ChartState::default();
    let a = bars(&[("A", 30.0), ("B", 80.0), ("C", 45.0)], "");
    let b = bars(&[("A", 90.0), ("B", 20.0), ("C", 60.0)], "");
    let c3 = bars(&[("A", 10.0), ("B", 50.0), ("D", 70.0)], "");
    let now = Instant::now();
    let mut ch = Chart::from_json(&a).expect("a");
    ch.set_anim_fonts(Arc::new(off.ctx.clone()));
    ch.pin_animation(Some(1e9));
    let _ = off.render(&mut ch, W, H, &state, now, 1.0);
    ch.core_mut().set_spec(spec_of(&b));
    ch.pin_animation(Some(120.0));
    let before = off.render(&mut ch, W, H, &state, now, 1.0);
    // 新数据在过渡中到达：新动画从画面上此刻的样子出发。
    // 新数据在时钟 120 ms 时到达（此刻冻结、取画面上的样子作起点），再看新动画的第 0 ms。
    ch.core_mut().set_spec(spec_of(&c3));
    let _ = off.render(&mut ch, W, H, &state, now, 1.0);
    ch.pin_animation(Some(0.0));
    let after = off.render(&mut ch, W, H, &state, now, 1.0);
    let (strict, tolerant) = scores(&before, &after);
    println!("interrupt continuity: strict {strict:.4} tolerant {tolerant:.4}");
    // 坐标轴（连续轴的刻度是新数据的）可以跳；图元本身连续。
    assert!(tolerant < 0.01, "jump at interrupt: {strict} / {tolerant}");
    // 最后停在新数据上。
    ch.pin_animation(Some(1e9));
    let end = off.render(&mut ch, W, H, &state, now, 1.0);
    // 对照：同样的数据序列、不开动画（颜色记忆相同）。
    let mut fresh = Chart::from_json(&a).expect("a");
    fresh.set_animate_updates(false);
    let _ = off.render(&mut fresh, W, H, &state, now, 1.0);
    fresh.core_mut().set_spec(spec_of(&b));
    let _ = off.render(&mut fresh, W, H, &state, now, 1.0);
    fresh.core_mut().set_spec(spec_of(&c3));
    let want = off.render(&mut fresh, W, H, &state, now, 1.0);
    let (s, t) = scores(&end, &want);
    assert!(t < 1e-3 && s < 0.02, "end state {s} / {t}");
    // 中途的画面确实在动。
    let (_, mid_t) = scores(&before, &end);
    assert!(mid_t > 0.002);
}

#[test]
fn interrupted_gpu_animation_continues_from_the_current_visual_state() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    let a = series(24, 0.0, "line", "");
    let b = series(24, 1.5, "line", "");
    let c3 = series(24, 3.0, "line", "");
    let mut ch = Chart::from_json(&a).expect("a");
    ch.pin_animation(Some(1e9));
    let _ = goff
        .render(&mut off, &mut ch, W, H, &state, 1.0)
        .expect("gpu");
    ch.core_mut().set_spec(spec_of(&b));
    ch.pin_animation(Some(120.0));
    let before = goff
        .render(&mut off, &mut ch, W, H, &state, 1.0)
        .expect("gpu");
    ch.core_mut().set_spec(spec_of(&c3));
    let _ = goff
        .render(&mut off, &mut ch, W, H, &state, 1.0)
        .expect("gpu");
    ch.pin_animation(Some(0.0));
    let after = goff
        .render(&mut off, &mut ch, W, H, &state, 1.0)
        .expect("gpu");
    let (strict, tolerant) = scores(&before, &after);
    if let Some(dir) = std::env::var_os("EGUICHART_PARITY_DIR").map(std::path::PathBuf::from) {
        let _ = before.save_png(&dir.join("interrupt_gpu_before.png"));
        let _ = after.save_png(&dir.join("interrupt_gpu_after.png"));
    }
    println!("gpu interrupt continuity: strict {strict:.4} tolerant {tolerant:.4}");
    assert!(tolerant < 0.01, "jump at interrupt: {strict} / {tolerant}");
    assert_eq!(ch.gpu_animation_fallbacks(), Some(0));
}

#[test]
fn split_by_group_key_starts_every_new_bar_from_the_old_one() {
    let mut off = Offscreen::new();
    let state = ChartState::default();
    let enc =
        r#""encode":{"x":"k","y":"v","key":"k","groupKey":"grp"},"axis":false,"legend":false"#;
    let one = format!(r#"{{"type":"interval","data":[{{"k":"all","grp":"all","v":60}}],{enc}}}"#);
    let three = format!(
        r#"{{"type":"interval","data":[{{"k":"a","grp":"all","v":20}},{{"k":"b","grp":"all","v":30}},{{"k":"c","grp":"all","v":40}}],{enc}}}"#
    );
    let now = Instant::now();
    let mut c = Chart::from_json(&one).expect("one");
    c.set_anim_fonts(Arc::new(off.ctx.clone()));
    c.pin_animation(Some(1e9));
    let _ = off.render(&mut c, W, H, &state, now, 1.0);
    c.core_mut().set_spec(spec_of(&three));
    c.pin_animation(Some(150.0));
    let _ = off.render(&mut c, W, H, &state, now, 1.0);
    let ir = c.animation().expect("split animation").clone();
    // 一对多：三根新柱的起点都是旧的那一根柱（同一个 x 范围），不是各自从基线长出。
    let starts: Vec<(f32, f32)> = ir
        .items
        .iter()
        .filter(|i| i.slot != eguichart::animate::STATIC)
        .filter_map(|i| match &i.from {
            Some(eguichart::scene::Prim::Rect { rect, .. }) => Some((rect.min.x, rect.max.x)),
            _ => None,
        })
        .collect();
    assert_eq!(starts.len(), 3, "{starts:?}");
    assert!(
        starts
            .iter()
            .all(|s| (s.0 - starts[0].0).abs() < 0.5 && (s.1 - starts[0].1).abs() < 0.5)
    );
}

/// 动画在 `ms` 时画出来的文字（CPU 路径的一帧；GPU 路径的文字用同一份 `AnimIr` 的过渡文字）。
fn frame_texts(c: &Chart, ms: f32) -> Vec<String> {
    let ir = c.animation().expect("animation");
    let mut out: Vec<String> = ir
        .frame(ms)
        .prims
        .iter()
        .filter_map(|p| match p {
            eguichart::scene::Prim::Shape(egui::Shape::Text(t)) => {
                Some(t.galley.text().to_string())
            }
            _ => None,
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

#[test]
fn number_labels_tween_during_update_animation() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    let one = bars(&[("A", 33.0), ("B", 85.0)], LABELS);
    let two = bars(&[("A", 71.0), ("B", 21.0)], LABELS);
    let now = Instant::now();
    // CPU 路径（同步接口）。
    let mut c = Chart::from_json(&one).expect("one");
    c.set_anim_fonts(Arc::new(off.ctx.clone()));
    c.set_animate_updates(true);
    c.pin_animation(Some(1e9));
    let _ = off.render(&mut c, W, H, &state, now, 1.0);
    c.core_mut().set_spec(spec_of(&two));
    c.pin_animation(Some(150.0));
    let _ = off.render(&mut c, W, H, &state, now, 1.0);
    // 150 ms（in-out-cubic 进度 0.5）：33 -> 71 的标签是 52，85 -> 21 的是 53（刻度都是 10 的倍数）。
    let mid = frame_texts(&c, 150.0);
    assert!(
        mid.contains(&"52".to_string()) && mid.contains(&"53".to_string()),
        "{mid:?}"
    );
    assert!(
        !mid.contains(&"71".to_string()) && !mid.contains(&"21".to_string()),
        "{mid:?}"
    );
    let quarter = frame_texts(&c, 90.0);
    assert!(
        quarter.iter().any(|t| t
            .parse::<f64>()
            .is_ok_and(|v| v > 33.0 && v < 52.0 && v % 10.0 != 0.0)),
        "{quarter:?}"
    );
    let end = frame_texts(&c, 1e9);
    assert!(
        end.contains(&"71".to_string()) && end.contains(&"21".to_string()),
        "{end:?}"
    );
    // GPU 路径：动画场景的文字带同样的过渡文字（每个数值标签都有）。
    let mut g = Chart::from_json(&one).expect("one");
    g.set_animate_updates(true);
    g.pin_animation(Some(1e9));
    let _ = goff.render(&mut off, &mut g, W, H, &state, 1.0);
    g.core_mut().set_spec(spec_of(&two));
    g.pin_animation(Some(150.0));
    let _ = goff.render(&mut off, &mut g, W, H, &state, 1.0);
    let tweens = g
        .animation()
        .expect("gpu animation")
        .items
        .iter()
        .filter(|i| i.tween.is_some())
        .count();
    assert!(tweens >= 2, "tweens {tweens}");
    assert_eq!(frame_texts(&g, 150.0), mid);
}
