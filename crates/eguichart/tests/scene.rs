//! 场景 IR 与后台布局（P1）：IR 重放与直接细分逐字节相同；后台构建与同步绘制相同；
//! 小图同帧重新布局、大图交给后台并沿用旧场景；过期结果丢弃。

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use eguichart::{Chart, ChartResponse, ChartState};
use std::time::{Duration, Instant};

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

/// 跑一帧，在 `size` 的区域里 `show_scene`。
fn frame(ctx: &egui::Context, chart: &mut Chart, size: Vec2, state: &ChartState) -> ChartResponse {
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200.0, 800.0))),
        ..Default::default()
    };
    let mut response = None;
    let mut out = ctx.run_ui(raw, |ui| {
        response = Some(chart.show_scene(ui, size, state));
    });
    out.textures_delta.clear();
    response.expect("show_scene ran")
}

const SPECS: &[&str] = &[
    // 分类柱 + 标签 + 图例。
    r#"{"type":"interval","data":[{"g":"a","v":3,"c":"x"},{"g":"b","v":5,"c":"y"},{"g":"c","v":2,"c":"x"}],
        "encode":{"x":"g","y":"v","color":"c"},"labels":[{"text":"v"}]}"#,
    // 多系列折线（点、虚线）。
    r#"{"type":"line","data":[{"x":1,"y":2,"s":"a"},{"x":2,"y":5,"s":"a"},{"x":3,"y":3,"s":"a"},
        {"x":1,"y":4,"s":"b"},{"x":2,"y":1,"s":"b"},{"x":3,"y":6,"s":"b"}],
        "encode":{"x":"x","y":"y","color":"s"},"style":{"lineDash":[4,2]}}"#,
    // 面积（渐变）。
    r#"{"type":"area","data":[{"x":1,"y":2},{"x":2,"y":5},{"x":3,"y":3},{"x":4,"y":6}],
        "encode":{"x":"x","y":"y","color":"y"},"style":{"gradient":"x"}}"#,
    // 饼图（极坐标、扇形、外部标签）。
    r#"{"type":"interval","data":[{"k":"a","v":3},{"k":"b","v":5},{"k":"c","v":2}],
        "encode":{"y":"v","color":"k"},"transform":[{"type":"stackY"}],
        "coordinate":{"type":"theta","outerRadius":0.8},"labels":[{"text":"k","position":"outside"}]}"#,
    // 散点（多种 shape）+ 连续图例。
    r#"{"type":"point","data":[{"x":1,"y":2,"z":1},{"x":2,"y":5,"z":4},{"x":3,"y":3,"z":9}],
        "encode":{"x":"x","y":"y","size":"z","color":"z","shape":"x"}}"#,
    // 渐变 / 图案（P4：`Prim::Painted` 的 CPU 图元重放）：图案柱、渐变描边柱、conic 柱。
    r##"{"type":"interval","data":[{"g":"a","v":3},{"g":"b","v":5},{"g":"c","v":2}],
        "encode":{"x":"g","y":"v","color":"g"},"style":{"radius":4,
        "fill":{"image":{"type":"dots","size":6,"padding":2,"fill":"#ffffff","backgroundColor":"#5B8FF9"},"transform":"rotate(30deg)"}}}"##,
    r##"{"type":"interval","data":[{"g":"a","v":3},{"g":"b","v":5}],"encode":{"x":"g","y":"v"},
        "style":{"fill":"conic-gradient(from 45deg, red, blue)","stroke":"l(0) 0:#ff0000 1:#0000ff","lineWidth":3}}"##,
    // 渐变饼（扇形 SDF + 渐变）与渐变面积 + 渐变线。
    r##"{"type":"interval","data":[{"k":"a","v":3},{"k":"b","v":5}],"encode":{"y":"v","color":"k"},
        "transform":[{"type":"stackY"}],"coordinate":{"type":"theta"},"style":{"fill":"r(0.5,0.5,1) 0:#ffffff 1:#1890ff"}}"##,
    r##"{"type":"area","data":[{"x":1,"y":2},{"x":2,"y":5},{"x":3,"y":3}],"encode":{"x":"x","y":"y"},
        "style":{"fill":"l(270) 0:#ffffff 1:#1890ff","stroke":"l(0) 0:#ff0000 1:#00aa00","lineWidth":2}}"##,
    // 文字 mark（多行、旋转）。
    r#"{"type":"text","data":[{"x":1,"y":2,"t":"one\ntwo"}],"encode":{"x":"x","y":"y","text":"t"},
        "style":{"rotate":30,"fontSize":16}}"#,
];

fn chart(spec: &str) -> Chart {
    let mut c = Chart::from_json(spec).expect("spec");
    c.set_animate_enter(false);
    c.set_animate_updates(false);
    c.core_mut().prepare().expect("prepare");
    c
}

fn rect() -> Rect {
    Rect::from_min_size(pos2(13.0, 21.0), vec2(480.0, 300.0))
}

#[test]
fn scene_ir_replays_byte_identical_to_direct_tessellation() {
    let ctx = context();
    for spec in SPECS {
        let mut c = chart(spec);
        let job = c
            .scene_job(rect(), &ChartState::default(), 2.0, Instant::now())
            .expect("job");
        let recorded = job.clone().with_ir(true).build(&ctx);
        let direct = job.with_ir(false).build(&ctx);
        let ir = recorded.ir.as_ref().expect("ir");
        assert!(!ir.is_empty(), "{spec}");
        assert!(direct.ir.is_none());
        assert_eq!(*recorded.output, *direct.output, "{spec}");
        assert!(recorded.timings.record > Duration::ZERO);
    }
}

#[test]
fn gradient_and_pattern_fills_are_recorded_as_painted_prims() {
    let ctx = context();
    // 图案柱 3 个、conic 柱 2 个（渐变描边另一块）、渐变饼至少 1 个扇形（反推不出扇形的多边形照旧是渐变填充）。
    for (spec, want) in [(SPECS[5], 3), (SPECS[6], 2), (SPECS[7], 1)] {
        let mut c = chart(spec);
        let job = c
            .scene_job(rect(), &ChartState::default(), 2.0, Instant::now())
            .expect("job");
        let scene = job.with_ir(true).build(&ctx);
        let ir = scene.ir.as_ref().expect("ir");
        let painted: Vec<_> = ir
            .prims
            .iter()
            .filter_map(|p| match p {
                eguichart::scene::Prim::Painted { parts, cpu } => Some((parts, cpu)),
                _ => None,
            })
            .collect();
        assert!(painted.len() >= want, "{spec}: {}", painted.len());
        for (parts, cpu) in painted {
            assert!(!cpu.is_empty(), "CPU prims recorded");
            assert!(parts.iter().any(|p| p.fill.is_some()), "{spec}");
        }
    }
}

#[test]
fn background_scene_matches_synchronous_paint() {
    let ctx = context();
    for spec in SPECS {
        let mut c = chart(spec);
        let state = ChartState::default();
        let now = Instant::now();
        let sync = c.paint(&ctx, rect(), &state, now, 2.0);
        let job = c.scene_job(rect(), &state, 2.0, now).expect("job");
        let fonts = ctx.clone();
        let scene = std::thread::spawn(move || job.build(&fonts))
            .join()
            .expect("build thread");
        assert_eq!(scene.origin, rect().min);
        assert_eq!(*scene.output, *sync, "{spec}");
    }
}

#[test]
fn small_chart_relayouts_in_the_same_frame() {
    let ctx = context();
    let mut c = chart(SPECS[0]);
    // debug 构建慢十倍：给足预算，这里只验证同步路径（预算判断在 release 关卡里测）。
    c.set_sync_budget(Duration::from_secs(5));
    let state = ChartState::default();
    let r = frame(&ctx, &mut c, vec2(400.0, 300.0), &state);
    assert!(r.build.is_none(), "small chart builds synchronously");
    assert!(c.scene().is_some());
    let r = frame(&ctx, &mut c, vec2(500.0, 260.0), &state);
    assert!(r.build.is_none());
    assert_eq!(c.plan().unwrap().size, vec2(500.0, 260.0));
    // 不变时不重建。
    let generation = c.scene().unwrap().generation;
    let r = frame(&ctx, &mut c, vec2(500.0, 260.0), &state);
    assert!(r.build.is_none());
    assert_eq!(c.scene().unwrap().generation, generation);
}

#[test]
fn large_chart_builds_in_background_and_keeps_the_old_scene_meanwhile() {
    let ctx = context();
    let mut c = chart(SPECS[1]);
    c.set_sync_budget(Duration::ZERO);
    let state = ChartState::default();
    let job = frame(&ctx, &mut c, vec2(400.0, 300.0), &state)
        .build
        .expect("background job");
    assert!(c.scene().is_none());
    assert!(c.begin_build(&job));
    // 进行中：不再给任务（只保留最新请求，结果回来后再给）。
    assert!(
        frame(&ctx, &mut c, vec2(410.0, 300.0), &state)
            .build
            .is_none()
    );
    let fonts = ctx.clone();
    let scene = std::thread::spawn(move || job.build(&fonts))
        .join()
        .unwrap();
    assert!(c.accept_scene(scene, Instant::now()));
    assert!(!c.is_building());
    // 结果回来后按最新尺寸再给一次；旧场景继续画。
    let job = frame(&ctx, &mut c, vec2(410.0, 300.0), &state)
        .build
        .expect("relayout job");
    assert_eq!(c.plan().unwrap().size, vec2(400.0, 300.0));
    assert!(c.begin_build(&job));
    let scene = job.build(&ctx);
    assert!(c.accept_scene(scene, Instant::now()));
    assert_eq!(c.plan().unwrap().size, vec2(410.0, 300.0));
    assert!(
        frame(&ctx, &mut c, vec2(410.0, 300.0), &state)
            .build
            .is_none()
    );
}

#[test]
fn stale_scene_results_are_dropped() {
    let ctx = context();
    let mut c = chart(SPECS[0]);
    let state = ChartState::default();
    let now = Instant::now();
    let old = c.scene_job(rect(), &state, 1.0, now).unwrap();
    let new = c
        .scene_job(rect().translate(vec2(0.0, 0.0)), &state, 2.0, now)
        .unwrap();
    assert!(new.generation() > old.generation());
    assert!(c.accept_scene(new.build(&ctx), now));
    assert!(!c.accept_scene(old.build(&ctx), now));
    assert_eq!(c.scene().unwrap().key, c.scene().unwrap().key);
}

#[test]
fn abandoned_build_is_requested_again() {
    let ctx = context();
    let mut c = chart(SPECS[0]);
    c.set_sync_budget(Duration::ZERO);
    let state = ChartState::default();
    let job = frame(&ctx, &mut c, vec2(300.0, 200.0), &state)
        .build
        .unwrap();
    assert!(c.begin_build(&job));
    c.abandon_build(job.generation());
    assert!(
        frame(&ctx, &mut c, vec2(300.0, 200.0), &state)
            .build
            .is_some()
    );
}

#[test]
fn appended_data_scene_built_from_params_needs_no_ui_rebuild() {
    // Live Panel 流式追加：UI 线程取参数，后台 prepare + 构建，换入后 UI 线程不再布局。
    let ctx = context();
    let mut c = chart(SPECS[1]);
    c.set_sync_budget(Duration::from_secs(5));
    let state = ChartState::default();
    let size = vec2(420.0, 280.0);
    frame(&ctx, &mut c, size, &state);
    let params = c.scene_params(&state).expect("shown once");
    let mut fork = c.core().fork().expect("fork");
    let fonts = ctx.clone();
    let (fork, scene) = std::thread::spawn(move || {
        fork.push_rows([vec![
            ("x", eguichart::Value::Num(4.0)),
            ("y", eguichart::Value::Num(2.0)),
            ("s", eguichart::Value::from("a")),
        ]]);
        let prepared = fork.prepare().expect("prepare").clone();
        let scene = params.job(prepared).build(&fonts);
        (fork, scene)
    })
    .join()
    .unwrap();
    c.core_mut().adopt_prepared(fork);
    assert!(c.accept_scene(scene, Instant::now()));
    let generation = c.scene().unwrap().generation;
    assert!(frame(&ctx, &mut c, size, &state).build.is_none());
    assert_eq!(c.scene().unwrap().generation, generation);
}

#[test]
fn hover_reuses_the_layout_and_only_repaints() {
    let ctx = context();
    let mut c = chart(SPECS[0]);
    let state = ChartState::default();
    frame(&ctx, &mut c, vec2(400.0, 300.0), &state);
    let plan = c.plan().unwrap().clone();
    let mut hovered = state.clone();
    hovered.hover = vec!["0".into()].into_iter().collect();
    let job = c
        .scene_job(
            Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0)),
            &hovered,
            ctx.pixels_per_point(),
            Instant::now(),
        )
        .expect("style changed");
    let scene = job.build(&ctx);
    assert!(std::sync::Arc::ptr_eq(&scene.plan, &plan));
    assert_eq!(scene.timings.layout, Duration::ZERO);
}

/// slider 手柄文字：视口端点落在刻度之间时按刻度间隔取精度（以前是 `48539.82176108565`）；
/// `labelFormatter` 优先。
#[test]
fn slider_handle_labels_use_tick_precision_and_label_formatter() {
    let ctx = context();
    let data: Vec<String> = (0..50)
        .map(|i| format!(r#"{{"x": {}, "y": {}}}"#, i as f64 * 2039.7, i % 7))
        .collect();
    let spec = |extra: &str| {
        format!(
            r#"{{"type": "line", "data": [{}], "encode": {{"x": "x", "y": "y"}},
                 "slider": {{"x": {{"values": [0.4813, 0.9137]{extra}}}}}}}"#,
            data.join(",")
        )
    };
    let labels = |json: &str| {
        let mut chart = Chart::from_json(json).expect("spec");
        let plan = chart
            .layout(
                vec2(640.0, 400.0),
                &ChartState::default(),
                &ctx,
                Instant::now(),
            )
            .expect("plan");
        plan.views[0]
            .comps
            .iter()
            .find(|c| c.kind == eguichart::plan::CompKind::Slider)
            .and_then(|c| c.handle_labels.clone())
            .expect("slider labels")
    };
    let (a, b) = labels(&spec(""));
    for label in [&a, &b] {
        assert!(!label.contains('.'), "{label}");
        assert!(label.parse::<f64>().is_ok(), "{label}");
    }
    let (a, _) = labels(&spec(r#", "labelFormatter": ".1f""#));
    assert_eq!(a.split('.').nth(1).map(str::len), Some(1), "{a}");
}

/// 横轴最后一个标签伸出绘图区（`Nov 22` 落在右端）：G2 整轴转 90°；gsdv 宿主主题只在标签相撞时转，
/// 这里加宽右留白、标签保持水平。
#[test]
fn gsdv_theme_rotates_x_labels_only_when_they_collide() {
    let ctx = context();
    let days: Vec<String> = (16..=22)
        .map(|d| format!(r#"{{"day": "2026-11-{d}", "ms": {}}}"#, 40 + d))
        .collect();
    let spec = |theme: &str| {
        format!(
            r#"{{"type": "line", "data": [{}], "encode": {{"x": "day", "y": "ms"}}{theme}}}"#,
            days.join(",")
        )
    };
    let axis_x = |json: &str| {
        let mut chart = Chart::from_json(json).expect("spec");
        let plan = chart
            .layout(
                vec2(800.0, 288.0),
                &ChartState::default(),
                &ctx,
                Instant::now(),
            )
            .expect("plan");
        let axis = plan.views[0]
            .comps
            .iter()
            .find(|c| {
                c.kind == eguichart::plan::CompKind::Axis && c.side == eguichart::plan::Side::Bottom
            })
            .expect("x axis")
            .clone();
        (axis.label_rotate, plan.views[0].inner.right())
    };
    let (g2_rotate, _) = axis_x(&spec(""));
    assert!(g2_rotate > 1.0, "G2 rotates when the last label sticks out");
    let (rotate, right) = axis_x(&spec(
        r##", "theme": {"type": "gsdv", "background": "#ffffff"}"##,
    ));
    assert_eq!(
        rotate, 0.0,
        "gsdv keeps labels horizontal when they do not collide"
    );
    assert!(
        right < 800.0 - 16.0,
        "right padding grew to fit the last label: {right}"
    );
    // 窄到标签相撞：gsdv 主题也转。
    let mut chart = Chart::from_json(&spec(r##", "theme": {"type": "gsdv"}"##)).unwrap();
    let plan = chart
        .layout(
            vec2(160.0, 288.0),
            &ChartState::default(),
            &ctx,
            Instant::now(),
        )
        .unwrap();
    let rotate = plan.views[0]
        .comps
        .iter()
        .find(|c| {
            c.kind == eguichart::plan::CompKind::Axis && c.side == eguichart::plan::Side::Bottom
        })
        .unwrap()
        .label_rotate;
    assert!(rotate > 1.0, "colliding labels still rotate");
}
