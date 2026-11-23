//! GPU 与 CPU 的图像对照（docs/eguichart-gpu-design.md §4.2）：同一张图分别用 CPU 路径（`Offscreen`，
//! 软件光栅）和 GPU 路径（`GpuOffscreen`：GPU 场景的 paint 回调 + egui-wgpu 画文字）渲染，比较两种分数。
//!
//! 没有 adapter 时打印 `no wgpu adapter: …` 后跳过（不算失败）。
//! `cargo test -p eguichart --features gpu,offscreen --test gpu_parity -- --nocapture`
//! 设 `EGUICHART_PARITY_DIR=<目录>` 时把两边的 PNG 写进去。

#![cfg(all(feature = "gpu", feature = "offscreen"))]

use eguichart::Chart;
use eguichart::gpu::ChartGpu;
use eguichart::offscreen::{GpuOffscreen, Offscreen, scores};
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

const SHAPES: [&str; 12] = [
    "circle",
    "square",
    "diamond",
    "triangle",
    "triangle-down",
    "hexagon",
    "bowtie",
    "cross",
    "tick",
    "plus",
    "hyphen",
    "line",
];

fn points_spec(explicit_fill: bool) -> String {
    let mut children = Vec::new();
    for (i, shape) in SHAPES.iter().enumerate() {
        let solid = match *shape {
            "triangle-down" => "triangleDown",
            s => s,
        };
        let hollow = format!("hollow{}{}", &solid[..1].to_uppercase(), &solid[1..]);
        for (j, name) in [solid.to_string(), hollow].iter().enumerate() {
            children.push(format!(
                r##"{{"type":"point","data":[{{"x":{i},"y":{y}}},{{"x":{i},"y":{y2}}}],
                   "encode":{{"x":"x","y":"y","size":{size},"shape":{{"type":"constant","value":"{name}"}}}},
                   "style":{{"shape":"{name}"{fill},"stroke":"#1f2937","lineWidth":{lw},"fillOpacity":0.8}}}}"##,
                y = j * 2,
                y2 = j * 2 + 1,
                size = 6 + (i % 3) * 3,
                fill = if explicit_fill {
                    format!(r##","fill":"{}""##, ["#2563eb", "#16a34a", "#dc2626", "#9333ea"][i % 4])
                } else {
                    String::new()
                },
                lw = 1 + (i % 2),
            ));
        }
    }
    format!(
        r##"{{"type":"view","axis":false,"scale":{{"x":{{"type":"linear","domain":[-1,12]}},"y":{{"type":"linear","domain":[-1,4]}}}},"children":[{}]}}"##,
        children.join(",")
    )
}

fn scatter_spec(n: usize) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| {
            let t = i as f64 * 0.37;
            format!(
                r##"{{"x":{:.3},"y":{:.3},"c":"{}"}}"##,
                t.sin() * 50.0 + i as f64 * 0.1,
                (t * 1.7).cos() * 30.0 + (i % 7) as f64,
                ["a", "b", "c"][i % 3]
            )
        })
        .collect();
    format!(
        r##"{{"type":"point","data":[{}],"encode":{{"x":"x","y":"y","color":"c","shape":"circle"}},"style":{{"fillOpacity":0.6}}}}"##,
        rows.join(",")
    )
}

fn lines_spec() -> String {
    let mut rows = Vec::new();
    for s in 0..4 {
        for i in 0..40 {
            let y = ((i as f64) * 0.3 + s as f64).sin() * 10.0 + s as f64 * 6.0 + (i % 5) as f64;
            rows.push(format!(r##"{{"x":{i},"y":{y:.3},"s":"s{s}"}}"##));
        }
    }
    let data = rows.join(",");
    format!(
        r##"{{"type":"view","data":[{data}],"children":[
            {{"type":"line","encode":{{"x":"x","y":"y","color":"s"}},"style":{{"lineWidth":2}}}},
            {{"type":"line","encode":{{"x":"x","y":"y","color":"s"}},"transform":[],"style":{{"lineWidth":1,"lineDash":[4,3],"strokeOpacity":0.7}}}},
            {{"type":"point","encode":{{"x":"x","y":"y","color":"s"}},"style":{{"shape":"point","r":2.5}}}}
        ]}}"##
    )
}

fn thick_line_spec() -> String {
    // 粗线 + 尖角（断开）+ 圆角端头。
    let pts = [(0, 0), (10, 30), (12, 0), (30, 25), (31, 5), (50, 20)];
    let rows: Vec<String> = pts
        .iter()
        .map(|(x, y)| format!(r##"{{"x":{x},"y":{y}}}"##))
        .collect();
    format!(
        r##"{{"type":"line","data":[{}],"encode":{{"x":"x","y":"y"}},"style":{{"lineWidth":8,"lineCap":"round","strokeOpacity":0.6}}}}"##,
        rows.join(",")
    )
}

fn mixed_spec() -> String {
    // 同一张图里柱子（CPU 细分的网格）+ 折线 + 点（GPU 实例）+ 标签（egui 文字）。
    let rows: Vec<String> = (0..12)
        .map(|i| {
            format!(
                r##"{{"m":"M{i}","v":{},"r":{}}}"##,
                20 + (i * 7) % 30,
                10 + (i * 5) % 20
            )
        })
        .collect();
    format!(
        r##"{{"type":"view","data":[{}],"children":[
            {{"type":"interval","encode":{{"x":"m","y":"v"}},"style":{{"fillOpacity":0.8}}}},
            {{"type":"line","encode":{{"x":"m","y":"r"}},"style":{{"lineWidth":2,"stroke":"#dc2626"}}}},
            {{"type":"point","encode":{{"x":"m","y":"r"}},"style":{{"fill":"#dc2626","r":4}},"labels":[{{"text":"r"}}]}}
        ]}}"##,
        rows.join(",")
    )
}

struct Case {
    name: &'static str,
    spec: String,
    scale: f32,
}

/// 同一组用例，图表不在原点（应用里的情况：预览里的图表、滚动），层缓存的贴图位置要对。
#[test]
fn gpu_matches_cpu_when_chart_is_not_at_origin() {
    let Some(gpu) = gpu() else { return };
    let dir = std::env::var_os("EGUICHART_PARITY_DIR").map(std::path::PathBuf::from);
    let mut off = Offscreen::new();
    // 应用的 surface 是 Bgra8Unorm（macOS / Metal）：用同样的目标格式。
    let gpu = ChartGpu::new(
        gpu.device.clone(),
        gpu.queue.clone(),
        gpu.info.clone(),
        eguichart::gpu::wgpu::TextureFormat::Bgra8Unorm,
        1,
    );
    let mut goff = GpuOffscreen::new(gpu);
    goff.origin = egui::vec2(37.5, 61.0);
    let state = ChartState::default();
    let mut failures = Vec::new();
    for (name, spec) in [
        ("offset_scatter_2k", scatter_spec(2000)),
        ("offset_scatter_30k_cached", scatter_spec(30_000)),
        ("offset_lines", lines_spec()),
    ] {
        let mut cpu_chart = Chart::from_json(&spec).expect(name);
        let cpu = off.render(
            &mut cpu_chart,
            480,
            300,
            &state,
            std::time::Instant::now(),
            2.0,
        );
        let mut gpu_chart = Chart::from_json(&spec).expect(name);
        // 两帧：第一帧建层缓存（之前先有一帧被 eframe 跳过），第二帧只贴图。
        goff.skip_first_frame = true;
        let _ = goff
            .render(&mut off, &mut gpu_chart, 480, 300, &state, 2.0)
            .expect("gpu render");
        let gpu_img = goff
            .render(&mut off, &mut gpu_chart, 480, 300, &state, 2.0)
            .expect("gpu render");
        let (strict, tolerant) = scores(&cpu, &gpu_img);
        println!("{name:<28} strict {strict:.4} tolerant {tolerant:.4}");
        if let Some(dir) = &dir {
            let _ = std::fs::create_dir_all(dir);
            let _ = cpu.save_png(&dir.join(format!("{name}_cpu.png")));
            let _ = gpu_img.save_png(&dir.join(format!("{name}_gpu.png")));
        }
        if tolerant > 0.01 || strict > 0.12 {
            failures.push(format!("{name}: strict {strict:.4} tolerant {tolerant:.4}"));
        }
    }
    assert!(
        failures.is_empty(),
        "GPU/CPU parity off origin: {failures:?}"
    );
}

#[test]
fn gpu_points_and_lines_match_cpu_within_tolerance() {
    let Some(gpu) = gpu() else { return };
    println!(
        "wgpu adapter: {} ({:?})",
        gpu.info.name, gpu.info.device_type
    );
    let dir = std::env::var_os("EGUICHART_PARITY_DIR").map(std::path::PathBuf::from);
    let cases = [
        Case {
            name: "point_shapes",
            spec: points_spec(true),
            scale: 2.0,
        },
        Case {
            name: "point_hollow",
            spec: points_spec(false),
            scale: 2.0,
        },
        Case {
            name: "point_shapes_1x",
            spec: points_spec(true),
            scale: 1.0,
        },
        Case {
            name: "scatter_2k",
            spec: scatter_spec(2000),
            scale: 2.0,
        },
        Case {
            // 超过层缓存阈值：点画进缓存纹理再贴回。
            name: "scatter_30k_cached",
            spec: scatter_spec(30_000),
            scale: 2.0,
        },
        Case {
            name: "lines",
            spec: lines_spec(),
            scale: 2.0,
        },
        Case {
            name: "lines_1x",
            spec: lines_spec(),
            scale: 1.0,
        },
        Case {
            name: "thick_line",
            spec: thick_line_spec(),
            scale: 2.0,
        },
        Case {
            name: "mixed",
            spec: mixed_spec(),
            scale: 2.0,
        },
    ];
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    let mut failures = Vec::new();
    for case in &cases {
        let mut cpu_chart = Chart::from_json(&case.spec).expect(case.name);
        let cpu = off.render(
            &mut cpu_chart,
            480,
            300,
            &state,
            std::time::Instant::now(),
            case.scale,
        );
        let mut gpu_chart = Chart::from_json(&case.spec).expect(case.name);
        let gpu_img = goff
            .render(&mut off, &mut gpu_chart, 480, 300, &state, case.scale)
            .expect("gpu render");
        let scene = gpu_chart.scene().expect("scene");
        let g = scene.gpu.as_ref().expect("gpu scene");
        let (strict, tolerant) = scores(&cpu, &gpu_img);
        println!(
            "{:<16} strict {strict:.4} tolerant {tolerant:.4}  points {} segments {} mesh vtx {} gpu layers {} layers {}",
            case.name,
            g.counts[0],
            g.counts[1],
            g.counts[2],
            g.layers
                .iter()
                .filter(|l| matches!(l, eguichart::gpu::scene::SceneLayer::Gpu(_)))
                .count(),
            g.layers.len(),
        );
        if let Some(dir) = &dir {
            let _ = std::fs::create_dir_all(dir);
            let _ = cpu.save_png(&dir.join(format!("{}_cpu.png", case.name)));
            let _ = gpu_img.save_png(&dir.join(format!("{}_gpu.png", case.name)));
        }
        if tolerant > 0.01 || strict > 0.12 {
            failures.push(format!(
                "{}: strict {strict:.4} tolerant {tolerant:.4}",
                case.name
            ));
        }
    }
    assert!(failures.is_empty(), "GPU/CPU parity: {failures:?}");
}
