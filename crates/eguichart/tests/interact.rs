//! P7 交互：两条路径（CPU 细分 / GPU 场景 + 状态 buffer）跑同样的交互，结果对照。
//!
//! - 输入 → 动作在两条路径上相同（共用 `interact::handle` 与同一份布局）；
//! - 状态样式（高亮 / inactive / 选中 / 图例高亮 / 区域高亮）：GPU 路径只写状态 buffer、不重建场景，
//!   画面与 CPU 路径（状态烘焙进场景）对照；
//! - 图例过滤、缩放：GPU 路径在后台重建之前，旧场景按状态 buffer 隐藏 / 按窗口仿射变换，画面与 CPU 路径
//!   重新布局后的画面对照（用例的布局不随过滤 / 缩放变化：固定定义域、不画坐标轴）。
//!
//! `cargo test -p eguichart --features gpu,offscreen --test interact -- --nocapture`

#![cfg(all(feature = "gpu", feature = "offscreen"))]

use eguichart::Chart;
use eguichart::gpu::ChartGpu;
use eguichart::offscreen::{GpuOffscreen, Image, Offscreen, scores};
use std::time::{Duration, Instant};
use termchart::interaction::Input;
use termchart::state::{Action, ChartState};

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

fn bars_spec(extra: &str) -> String {
    let rows: Vec<String> = (0..12)
        .map(|i| {
            format!(
                r#"{{"g":"G{i:02}","v":{},"c":"{}"}}"#,
                20 + (i * 7) % 30,
                ["a", "b", "c"][i % 3]
            )
        })
        .collect();
    format!(
        r#"{{"type":"interval","data":[{}],"encode":{{"x":"g","y":"v","color":"c"}}{extra}}}"#,
        rows.join(",")
    )
}

fn scatter_spec(n: usize, extra: &str) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| {
            let t = i as f64 * 0.37;
            format!(
                r#"{{"x":{:.3},"y":{:.3},"c":"{}"}}"#,
                (t.sin() * 0.5 + 0.5) * 100.0,
                ((t * 1.7).cos() * 0.5 + 0.5) * 100.0,
                ["a", "b", "c"][i % 3]
            )
        })
        .collect();
    format!(
        r#"{{"type":"point","data":[{}],"encode":{{"x":"x","y":"y","color":"c","shape":"circle"}}{extra}}}"#,
        rows.join(",")
    )
}

fn lines_spec(extra: &str) -> String {
    let mut rows = Vec::new();
    for s in 0..3 {
        for i in 0..30 {
            let y = ((i as f64) * 0.3 + s as f64).sin() * 10.0 + s as f64 * 8.0 + 20.0;
            rows.push(format!(r#"{{"x":{i},"y":{y:.3},"s":"s{s}"}}"#));
        }
    }
    format!(
        r#"{{"type":"line","data":[{}],"encode":{{"x":"x","y":"y","color":"s"}},"style":{{"lineWidth":2}}{extra}}}"#,
        rows.join(",")
    )
}

fn area_spec(extra: &str) -> String {
    let mut rows = Vec::new();
    for s in 0..3 {
        for i in 0..20 {
            let y = ((i as f64) * 0.4 + s as f64).sin() * 5.0 + 10.0;
            rows.push(format!(r#"{{"x":{i},"y":{y:.3},"s":"s{s}"}}"#));
        }
    }
    format!(
        r#"{{"type":"area","data":[{}],"encode":{{"x":"x","y":"y","color":"s"}},"transform":[{{"type":"stackY"}}]{extra}}}"#,
        rows.join(",")
    )
}

fn pie_spec(extra: &str) -> String {
    let rows: Vec<String> = (0..6)
        .map(|i| format!(r#"{{"k":"k{i}","v":{}}}"#, 3 + (i * 5) % 7))
        .collect();
    format!(
        r#"{{"type":"interval","data":[{}],"encode":{{"y":"v","color":"k"}},"transform":[{{"type":"stackY"}}],"coordinate":{{"type":"theta"}}{extra}}}"#,
        rows.join(",")
    )
}

fn columnar_bars_spec(n: usize, extra: &str) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| format!(r#"{{"x":{i},"v":{}}}"#, 10 + (i * 37) % 50))
        .collect();
    format!(
        r#"{{"type":"interval","data":[{}],"encode":{{"x":"x","y":"v"}},"axis":false{extra}}}"#,
        rows.join(",")
    )
}

/// 一条路径上的图表（同一个 `Chart` 跨帧保留：GPU 路径检查状态变化不重建）。
struct Pair {
    cpu: Chart,
    gpu: Chart,
}

impl Pair {
    fn new(spec: &str) -> Pair {
        Pair {
            cpu: Chart::from_json(spec).expect("spec"),
            gpu: Chart::from_json(spec).expect("spec"),
        }
    }
}

fn render_cpu(off: &mut Offscreen, chart: &mut Chart, state: &ChartState) -> Image {
    off.render(chart, W, H, state, Instant::now(), PPP)
}

fn render_gpu(
    off: &mut Offscreen,
    goff: &mut GpuOffscreen,
    chart: &mut Chart,
    state: &ChartState,
) -> Image {
    goff.render(off, chart, W, H, state, PPP).expect("gpu")
}

fn save(name: &str, cpu: &Image, gpu: &Image) {
    if let Some(dir) = std::env::var_os("EGUICHART_PARITY_DIR").map(std::path::PathBuf::from) {
        let _ = std::fs::create_dir_all(&dir);
        let _ = cpu.save_png(&dir.join(format!("interact_{name}_cpu.png")));
        let _ = gpu.save_png(&dir.join(format!("interact_{name}_gpu.png")));
    }
}

/// 把输入交给布局（两条路径共用的 `handle`），应用动作；返回动作。
fn drive(chart: &Chart, state: &mut ChartState, inputs: &[Input]) -> Vec<Action> {
    let mut all = Vec::new();
    for &i in inputs {
        let actions = chart.handle(state, i);
        for a in &actions {
            state.apply(a.clone());
        }
        all.extend(actions);
    }
    all
}

/// 一个状态用例：两条路径都画普通状态，再按输入改状态，比较两边（以及 GPU 没有重建场景）。
struct Case {
    name: &'static str,
    spec: String,
    /// 输入（坐标是图表局部逻辑像素）。
    inputs: Vec<Input>,
    /// 直接改状态（输入之后）。
    edit: Option<fn(&mut ChartState, &Chart)>,
    /// GPU 路径应当不重建（只写状态 buffer）。
    no_rebuild: bool,
    /// 不重建：GPU 用旧场景 + 状态 buffer 画（重建前的画面），与 CPU 重新布局后的画面比。
    stale: bool,
    /// 容差分上限（默认 0.01）。
    limit: f64,
}

fn element_center(chart: &Chart, pred: impl Fn(&termchart::model::Element) -> bool) -> (u16, u16) {
    let plan = chart.plan().expect("plan");
    let el = plan.elements.iter().find(|e| pred(e)).expect("element");
    (
        ((el.bbox.0 + el.bbox.2) / 2.0) as u16,
        ((el.bbox.1 + el.bbox.3) / 2.0) as u16,
    )
}

fn run(case: &Case, off: &mut Offscreen, goff: &mut GpuOffscreen) -> (f64, f64, String) {
    let mut pair = Pair::new(&case.spec);
    let mut state = ChartState::default();
    // 普通状态各画一帧（布局、GPU 场景）。
    let _ = render_cpu(off, &mut pair.cpu, &state);
    let base_gpu = render_gpu(off, goff, &mut pair.gpu, &state);
    let generation = pair.gpu.scene().expect("scene").generation;
    // 输入在 CPU 路径的布局上算动作；GPU 路径的布局相同（同一份 spec、尺寸、ppp），动作逐个相同。
    let mut gstate = ChartState::default();
    let mut actions = Vec::new();
    for &i in &case.inputs {
        let a = pair.cpu.handle(&state, i);
        let b = pair.gpu.handle(&gstate, i);
        assert_eq!(a, b, "{}: actions differ for {i:?}", case.name);
        for x in &a {
            state.apply(x.clone());
            gstate.apply(x.clone());
        }
        actions.extend(a);
    }
    if let Some(f) = case.edit {
        f(&mut state, &pair.cpu);
        gstate = state.clone();
    }
    let cpu = render_cpu(off, &mut pair.cpu, &state);
    if case.stale {
        goff.sync_budget = Duration::ZERO;
    }
    let gpu_img = render_gpu(off, goff, &mut pair.gpu, &gstate);
    goff.sync_budget = Duration::MAX;
    let scene = pair.gpu.scene().expect("scene");
    let g = scene.gpu.as_ref().expect("gpu scene");
    assert!(g.state.is_some(), "{}: GPU state buffer", case.name);
    if case.no_rebuild || case.stale {
        assert_eq!(
            scene.generation, generation,
            "{}: GPU path rebuilt the scene for a state change",
            case.name
        );
    }
    let (_, changed) = scores(&base_gpu, &gpu_img);
    assert!(
        changed > 0.0005,
        "{}: the state change is not visible ({changed})",
        case.name
    );
    save(case.name, &cpu, &gpu_img);
    let (strict, tolerant) = scores(&cpu, &gpu_img);
    (strict, tolerant, format!("{} actions", actions.len()))
}

fn cases() -> Vec<Case> {
    let mut v = Vec::new();
    // 1. 柱：悬停高亮（默认 active 黑色描边），其余 inactive 0.3。
    v.push(Case {
        name: "bars_hover_highlight",
        // 半透明的描边矩形：CPU（egui）填充延伸到描边下面、两层叠加，GPU 矩形 SDF 的填充止于描边内侧
        // （静止画面也一样；不透明时没有差别）。
        limit: 0.015,
        spec: bars_spec(
            r#","interaction":{"elementHighlight":true},"state":{"inactive":{"opacity":0.3}}"#,
        ),
        inputs: vec![],
        edit: Some(|s, chart| {
            let (x, y) = element_center(chart, |e| &*e.x_value.to_key() == "G03");
            let actions = chart.handle(s, Input::Move(x, y));
            for a in actions {
                s.apply(a);
            }
            s.pointer = None;
        }),
        no_rebuild: true,
        stale: false,
    });
    // 1b. 深色主题：默认描边是 G2 dark 的 colorBlack（#fff），不是看不见的黑色。
    v.push(Case {
        name: "bars_hover_highlight_dark",
        limit: 0.015,
        spec: bars_spec(
            r#","theme":"dark","interaction":{"elementHighlight":true},"state":{"inactive":{"opacity":0.3}}"#,
        ),
        inputs: vec![],
        edit: Some(|s, chart| {
            let (x, y) = element_center(chart, |e| &*e.x_value.to_key() == "G03");
            let actions = chart.handle(s, Input::Move(x, y));
            for a in actions {
                s.apply(a);
            }
            s.pointer = None;
        }),
        no_rebuild: true,
        stale: false,
    });
    // 2. 散点（逐个图元）：按颜色高亮，active 改描边、inactive 改透明度。
    v.push(Case {
        name: "scatter_highlight_by_color",
        spec: scatter_spec(
            300,
            r##","interaction":{"elementHighlightByColor":true},"state":{"active":{"stroke":"#dc2626","lineWidth":2},"inactive":{"fillOpacity":0.15,"strokeOpacity":0.15}}"##,
        ),
        inputs: vec![],
        edit: Some(|s, chart| {
            let (x, y) = element_center(chart, |e| &*e.color_value.to_key() == "b");
            for a in chart.handle(s, Input::Move(x, y)) {
                s.apply(a);
            }
            s.pointer = None;
        }),
        no_rebuild: true,
        stale: false,
        limit: 0.01,
    });
    // 3. 折线：选中一条（默认 selected 黑色描边），其余 unselected 0.3。
    v.push(Case {
        name: "lines_select",
        spec: lines_spec(
            r#","interaction":{"elementSelect":true},"state":{"unselected":{"opacity":0.3}}"#,
        ),
        inputs: vec![],
        edit: Some(|s, chart| {
            let plan = chart.plan().expect("plan");
            let el = plan
                .elements
                .iter()
                .find(|e| &*e.color_value.to_key() == "s1")
                .expect("line");
            s.selected.insert(el.key.clone());
        }),
        no_rebuild: true,
        stale: false,
        limit: 0.01,
    });
    // 4. 面积：选中（只有填充的图元补描边轮廓），其余 unselected。
    v.push(Case {
        name: "area_select_outline",
        spec: area_spec(r#","state":{"unselected":{"fillOpacity":0.25}}"#),
        inputs: vec![],
        edit: Some(|s, chart| {
            let plan = chart.plan().expect("plan");
            s.selected.insert(plan.elements[1].key.clone());
        }),
        no_rebuild: true,
        stale: false,
        limit: 0.01,
    });
    // 5. 饼：图例高亮（legendHighlight）——按颜色类，其余 inactive。
    v.push(Case {
        name: "pie_legend_highlight",
        spec: pie_spec(
            r#","interaction":{"legendHighlight":true},"state":{"inactive":{"opacity":0.25}}"#,
        ),
        inputs: vec![],
        edit: Some(|s, _| {
            s.legend_active.insert(
                (0, std::sync::Arc::from("color")),
                std::sync::Arc::from("k2"),
            );
        }),
        no_rebuild: true,
        stale: false,
        limit: 0.01,
    });
    // 6. 饼：悬停（扇形 SDF 加默认描边）。
    v.push(Case {
        name: "pie_hover",
        spec: pie_spec(
            r#","interaction":{"elementHighlight":true},"state":{"inactive":{"opacity":0.4}}"#,
        ),
        inputs: vec![],
        edit: Some(|s, chart| {
            let plan = chart.plan().expect("plan");
            s.active.insert(plan.elements[3].key.clone());
        }),
        no_rebuild: true,
        stale: false,
        limit: 0.01,
    });
    // 7. 列式散点（2 万点）：悬停一个点。
    v.push(Case {
        name: "columnar_scatter_hover",
        spec: scatter_spec(
            20_000,
            r#","interaction":{"elementHighlight":true},"state":{"inactive":{"opacity":0.2}}"#,
        ),
        inputs: vec![Input::Move(240, 150)],
        edit: Some(|s, _| s.pointer = None),
        no_rebuild: true,
        stale: false,
        limit: 0.01,
    });
    // 8. 柱：框选高亮（区域）。
    v.push(Case {
        name: "bars_brush_highlight",
        spec: bars_spec(
            r#","interaction":{"brushXHighlight":true},"state":{"inactive":{"opacity":0.3}}"#,
        ),
        inputs: vec![
            Input::DragStart(120, 150),
            Input::Drag(200, 160),
            Input::Drag(300, 170),
            Input::DragEnd(300, 170),
        ],
        edit: None,
        no_rebuild: true,
        stale: false,
        limit: 0.01,
    });
    // 9. 列式柱（2 万根，亚像素柱合成像素列）：框选高亮。
    v.push(Case {
        name: "columnar_bars_brush",
        // 亚像素柱：GPU 按普通状态把一个像素列的柱子合成一根（状态按列的并），CPU 按状态分开合并。
        limit: 0.03,
        spec: columnar_bars_spec(
            20_000,
            r#","interaction":{"brushXHighlight":true},"state":{"inactive":{"opacity":0.25}}"#,
        ),
        inputs: vec![
            Input::DragStart(150, 100),
            Input::Drag(330, 120),
            Input::DragEnd(330, 120),
        ],
        edit: None,
        no_rebuild: true,
        stale: false,
    });
    // 10. 散点：图例过滤（GPU 旧场景隐藏颜色类；CPU 重新布局，固定定义域、没有图例和坐标轴所以布局不变）。
    v.push(Case {
        name: "scatter_legend_filtered",
        spec: scatter_spec(
            600,
            r#","axis":false,"legend":false,"scale":{"x":{"domain":[0,100]},"y":{"domain":[0,100]},"color":{"domain":["a","b","c"]}}"#,
        ),
        inputs: vec![],
        edit: Some(|s, _| {
            s.apply(Action::ToggleLegend(
                0,
                std::sync::Arc::from("color"),
                std::sync::Arc::from("b"),
            ));
        }),
        no_rebuild: false,
        stale: true,
        limit: 0.01,
    });
    // 11. 散点：缩放（GPU 旧场景按窗口仿射、裁到绘图区；CPU 按新窗口重新布局）。
    v.push(Case {
        name: "scatter_zoom_uniform",
        spec: scatter_spec(
            600,
            r#","axis":false,"legend":false,"interaction":{"sliderWheel":true}"#,
        ),
        inputs: vec![],
        edit: Some(|s, _| {
            s.apply(Action::ViewportX(0, Some((0.25, 0.75))));
        }),
        no_rebuild: false,
        stale: true,
        limit: 0.01,
    });
    v
}

#[test]
fn state_styles_match_cpu_without_rebuilding_the_gpu_scene() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let mut failures = Vec::new();
    println!("{:<28} {:>8} {:>9}", "case", "strict", "tolerant");
    for case in cases() {
        let (strict, tolerant, info) = run(&case, &mut off, &mut goff);
        println!("{:<28} {strict:>8.4} {tolerant:>9.4}  {info}", case.name);
        if tolerant > case.limit || strict > 0.12 {
            failures.push(format!(
                "{}: strict {strict:.4} tolerant {tolerant:.4}",
                case.name
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

/// 交互回归（两条路径）：同样的输入在两条路径上给出同样的动作，状态改了画面跟着变，清掉后回到原样。
#[test]
fn interaction_round_trip_on_both_paths() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let spec = bars_spec(r#","interaction":{"elementHighlight":true,"elementSelect":true}"#);
    let mut pair = Pair::new(&spec);
    let mut cs = ChartState::default();
    let mut gs = ChartState::default();
    let cpu0 = render_cpu(&mut off, &mut pair.cpu, &cs);
    let gpu0 = render_gpu(&mut off, &mut goff, &mut pair.gpu, &gs);
    let (x, y) = element_center(&pair.cpu, |e| &*e.x_value.to_key() == "G05");
    let generation = pair.gpu.scene().expect("scene").generation;
    for inputs in [
        vec![Input::Move(x, y)],
        vec![Input::Click(x, y)],
        vec![Input::Click(x, y)],
        vec![Input::Leave],
    ] {
        let a = drive(&pair.cpu, &mut cs, &inputs);
        let b = drive(&pair.gpu, &mut gs, &inputs);
        assert_eq!(a, b);
        let mut c_state = cs.clone();
        c_state.pointer = None;
        let mut g_state = gs.clone();
        g_state.pointer = None;
        let cpu = render_cpu(&mut off, &mut pair.cpu, &c_state);
        let g = render_gpu(&mut off, &mut goff, &mut pair.gpu, &g_state);
        let (strict, tolerant) = scores(&cpu, &g);
        assert!(
            tolerant <= 0.01 && strict <= 0.12,
            "{inputs:?}: strict {strict} tolerant {tolerant}"
        );
    }
    assert_eq!(pair.gpu.scene().expect("scene").generation, generation);
    // 离开、取消选中后回到普通状态：两条路径的画面与第一帧相同。
    assert!(cs.active.is_empty() && cs.selected.is_empty());
    let cpu1 = render_cpu(&mut off, &mut pair.cpu, &cs);
    let gpu1 = render_gpu(&mut off, &mut goff, &mut pair.gpu, &gs);
    assert_eq!(scores(&cpu0, &cpu1), (0.0, 0.0));
    assert_eq!(scores(&gpu0, &gpu1), (0.0, 0.0));
}

fn spec_of(json: &str) -> termchart::opts::Opt {
    Chart::from_json(json).expect("spec").core().spec().clone()
}

/// 动画中改交互状态（P6 动画 + P7 状态）：GPU 动画场景与静止场景共用状态 buffer，状态作用在插值后的实例上，
/// 不重建、动画接着播；播完后与 CPU 路径（状态烘焙）的静止画面对照。
/// （CPU 同步接口的动画帧按普通状态画，状态在动画结束后生效——见设计文档 §2.17 的出入。）
#[test]
fn state_change_during_animation_applies_to_interpolated_instances() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let extra = r#","legend":false,"state":{"inactive":{"opacity":0.3}}"#;
    let first = bars_spec(extra);
    let next = first
        .replace(r#""v":20"#, r#""v":45"#)
        .replace(r#""v":41"#, r#""v":12"#);
    assert_ne!(first, next);
    let ms = 150.0;
    // 高亮第 4 根柱（key 按 x + 颜色，更新前后相同）。
    let active = |chart: &Chart| -> ChartState {
        let plan = chart.plan().expect("plan");
        let el = plan
            .elements
            .iter()
            .find(|e| &*e.x_value.to_key() == "G03")
            .expect("bar");
        let mut s = ChartState::default();
        s.active.insert(el.key.clone());
        s
    };
    // CPU：状态在动画开始前就有（烘焙进动画的起点 / 终点）。
    let mut c = Chart::from_json(&first).expect("spec");
    c.set_anim_fonts(std::sync::Arc::new(off.ctx.clone()));
    c.set_animate_updates(true);
    c.pin_animation(Some(1e9));
    let now = Instant::now();
    let _ = off.render(&mut c, W, H, &ChartState::default(), now, PPP);
    let st = active(&c);
    let _ = off.render(&mut c, W, H, &st, now, PPP);
    c.core_mut().set_spec(spec_of(&next));
    c.pin_animation(Some(ms));
    let cpu = off.render(&mut c, W, H, &st, now, PPP);
    // GPU：动画开始后才改状态（只写状态 buffer）。
    let mut g = Chart::from_json(&first).expect("spec");
    g.set_animate_updates(true);
    g.pin_animation(Some(1e9));
    let _ = render_gpu(&mut off, &mut goff, &mut g, &ChartState::default());
    g.core_mut().set_spec(spec_of(&next));
    g.pin_animation(Some(ms));
    let plain = render_gpu(&mut off, &mut goff, &mut g, &ChartState::default());
    let generation = g.scene().expect("scene").generation;
    let anim = g.gpu_animation_scene().expect("GPU animation scene");
    assert!(
        anim.state.is_some(),
        "animation scene shares the state buffer"
    );
    let st = active(&g);
    let gpu_img = render_gpu(&mut off, &mut goff, &mut g, &st);
    assert_eq!(g.scene().expect("scene").generation, generation);
    assert_eq!(g.gpu_animation_fallbacks(), Some(0));
    let (_, changed) = scores(&plain, &gpu_img);
    assert!(changed > 0.001, "state change during animation not visible");
    // 中间帧：高亮的柱子在插值后的位置（与没有状态的同一帧几何相同，只是颜色 / 描边不同）。
    save("anim_state_mid", &plain, &gpu_img);
    // 播完：与 CPU 静止画面（状态烘焙）对照。
    g.pin_animation(Some(1e9));
    let end = render_gpu(&mut off, &mut goff, &mut g, &st);
    c.pin_animation(Some(1e9));
    let cst = active(&c);
    let cpu_end = off.render(&mut c, W, H, &cst, now, PPP);
    save("anim_state_end", &cpu_end, &end);
    let _ = cpu;
    let (strict, tolerant) = scores(&cpu_end, &end);
    println!("anim_state end strict {strict:.4} tolerant {tolerant:.4}");
    assert!(
        tolerant <= 0.015 && strict <= 0.12,
        "strict {strict} tolerant {tolerant}"
    );
}

/// 默认 active / selected 描边跟主题：浅色 #000（与 G2 相同），深色 #fff（G2 dark 的 colorBlack）。
#[test]
fn default_state_stroke_follows_theme() {
    let mut off = Offscreen::new();
    for (theme, want) in [
        ("", egui::Color32::BLACK),
        (r#","theme":"dark""#, egui::Color32::WHITE),
    ] {
        let mut chart = Chart::from_json(&bars_spec(theme)).expect("spec");
        let state = ChartState::default();
        render_cpu(&mut off, &mut chart, &state);
        let plan = chart.plan().expect("plan");
        let view = &plan.views[0];
        assert_eq!(eguichart::paint::state_stroke(view), want, "{theme}");
        let st = eguichart::paint::apply_state(
            &plan.styles[0],
            eguichart::paint::ElemState::Active,
            &termchart::opts::Opt::Null,
            eguichart::paint::state_stroke(view),
        );
        assert!(
            matches!(st.stroke, Some(eguichart::style::Paint::Solid(c)) if c == want),
            "{theme}"
        );
    }
}

/// 悬停在走层缓存的层上（≥ 2 万实例）：悬停的图元进热集合、画在覆盖层，层缓存的底图不作废
/// （状态版本不变），画面与 CPU 相同；移到另一个点也一样。
#[test]
fn hover_on_cached_layer_uses_overlay_without_layer_redraw() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let spec = scatter_spec(
        30_000,
        r#","interaction":{"elementHighlight":true},"state":{"inactive":{"opacity":0.3}}"#,
    );
    let mut pair = Pair::new(&spec);
    let mut state = ChartState::default();
    render_cpu(&mut off, &mut pair.cpu, &state);
    render_gpu(&mut off, &mut goff, &mut pair.gpu, &state);
    let g = pair
        .gpu
        .scene()
        .and_then(|s| s.gpu.clone())
        .expect("GPU scene");
    assert!(
        (0..g.layers.len()).any(|l| g.is_cached_layer(l)),
        "30k points go through the layer cache"
    );
    let st = g.state.clone().expect("GPU state");
    let mut version = None;
    for (i, (x, y)) in [(240u16, 150u16), (244, 152)].into_iter().enumerate() {
        let row = format!("{x},{y}");
        drive(&pair.gpu, &mut state, &[Input::Move(x, y)]);
        assert!(!state.active.is_empty(), "hover {row} highlighted");
        state.pointer = None;
        let cpu = render_cpu(&mut off, &mut pair.cpu, &state);
        let gpu = render_gpu(&mut off, &mut goff, &mut pair.gpu, &state);
        save(&format!("overlay_hover_{i}"), &cpu, &gpu);
        assert!(st.has_hot(), "small hover set goes to the hot set");
        // 覆盖层只画悬停图元的实例区间（不是 3 万个实例逐个剔除）。
        let hot = g.hot_ranges().expect("hot instance ranges");
        assert!(
            (1..=4).contains(&hot.instances()),
            "overlay draws {} instances",
            hot.instances()
        );
        if let Some(v) = version {
            assert_eq!(
                st.version(),
                v,
                "hover move must not invalidate the layer cache"
            );
        }
        version = Some(st.version());
        let (strict, tolerant) = eguichart::offscreen::scores(&cpu, &gpu);
        // 悬停的点（默认黑色描边、不透明）在覆盖层里画出来了：指针附近的深色像素与 CPU 相当（整图分数里一个点
        // 的差异看不出来，覆盖层画错图元时整图容差分不变）。
        let dark = |img: &eguichart::offscreen::Image| {
            let (cx, cy) = ((f32::from(x) * PPP) as u32, (f32::from(y) * PPP) as u32);
            let mut n = 0;
            for py in cy.saturating_sub(24)..(cy + 24).min(img.height) {
                for px in cx.saturating_sub(24)..(cx + 24).min(img.width) {
                    let i = ((py * img.width + px) * 4) as usize;
                    let sum: u32 = img.rgba[i..i + 3].iter().map(|&v| u32::from(v)).sum();
                    n += u32::from(sum < 160);
                }
            }
            n
        };
        let (dc, dg) = (dark(&cpu), dark(&gpu));
        println!(
            "overlay hover {row}: strict {strict:.4} tolerant {tolerant:.4}; dark px cpu {dc} gpu {dg}"
        );
        assert!(
            dc > 0 && dg * 10 >= dc * 7 && dg * 10 <= dc * 13,
            "hovered point not drawn by the overlay: dark px cpu {dc} gpu {dg}"
        );
        assert!(
            tolerant <= 0.01,
            "overlay hover {row}: {strict} / {tolerant}"
        );
    }
}
