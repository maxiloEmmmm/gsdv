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
        // 2.5 万个圆角矩形（超过层缓存阈值）：矩形 SDF 进缓存纹理。
        ("offset_cells_25k_cached", cells_spec(160)),
        ("offset_pie", p3_spec("pie")),
        ("offset_geo_holes", p3_spec("geo_holes")),
        ("offset_sankey", p3_spec("sankey")),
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

// ---- P3：矩形、扇形、面积、多边形与组合 mark ----

fn cat_rows(n: usize, series: usize) -> String {
    let mut rows = Vec::new();
    for i in 0..n {
        for s in 0..series {
            rows.push(format!(
                r##"{{"m":"M{i}","v":{},"s":"s{s}"}}"##,
                12 + (i * 7 + s * 11) % 30
            ));
        }
    }
    rows.join(",")
}

fn p3_cases() -> Vec<(&'static str, String)> {
    let one = cat_rows(10, 1);
    let three = cat_rows(8, 3);
    let pie = cat_rows(7, 1);
    let cells: Vec<String> = (0..12)
        .flat_map(|x| {
            (0..8).map(move |y| {
                format!(
                    r##"{{"x":"x{x}","y":"y{y}","v":{}}}"##,
                    (x * 5 + y * 3) % 17
                )
            })
        })
        .collect();
    let cells = cells.join(",");
    let hist: Vec<String> = (0..400)
        .map(|i| {
            format!(
                r##"{{"v":{:.3}}}"##,
                ((i as f64) * 0.7).sin() * 20.0 + (i % 13) as f64
            )
        })
        .collect();
    let hist = hist.join(",");
    let area: Vec<String> = (0..3)
        .flat_map(|s| {
            (0..60).map(move |i| {
                let y = ((i as f64) * 0.2 + s as f64).sin() * 8.0 + 12.0 + (i % 4) as f64;
                format!(r##"{{"x":{i},"y":{y:.3},"s":"s{s}"}}"##)
            })
        })
        .collect();
    let area = area.join(",");
    let speeds: Vec<String> = (0..90)
        .map(|i| {
            let outlier = if i % 17 == 0 { 25.0 } else { 0.0 };
            format!(
                r##"{{"g":"g{}","v":{:.2}}}"##,
                i % 3,
                ((i as f64) * 1.3).sin() * 10.0 + (i % 3) as f64 * 6.0 + outlier
            )
        })
        .collect();
    let speeds = speeds.join(",");
    let links = r#"[{"source":"Coal","target":"Power","value":10},{"source":"Gas","target":"Power","value":6},
        {"source":"Power","target":"Homes","value":9},{"source":"Power","target":"Industry","value":7}]"#;
    vec![
        (
            "bars_rounded_stroke",
            format!(
                r##"{{"type":"interval","data":[{one}],"encode":{{"x":"m","y":"v"}},
                   "style":{{"radiusTopLeft":8,"radiusTopRight":8,"stroke":"#1f2937","lineWidth":1.5,"fillOpacity":0.85}}}}"##
            ),
        ),
        (
            "bars_stacked",
            format!(
                r##"{{"type":"interval","data":[{three}],"encode":{{"x":"m","y":"v","color":"s"}},
                   "transform":[{{"type":"stackY"}}],"style":{{"radius":3}}}}"##
            ),
        ),
        (
            "bars_grouped_transposed",
            format!(
                r##"{{"type":"interval","data":[{three}],"encode":{{"x":"m","y":"v","color":"s"}},
                   "coordinate":{{"transform":[{{"type":"transpose"}}]}},
                   "transform":[{{"type":"dodgeX"}}],"style":{{"stroke":"#ffffff","lineWidth":1}}}}"##
            ),
        ),
        (
            "cell_heatmap",
            format!(
                r##"{{"type":"cell","data":[{cells}],"encode":{{"x":"x","y":"y","color":"v"}},"style":{{"inset":1}}}}"##
            ),
        ),
        (
            "rect_histogram",
            format!(
                r##"{{"type":"rect","data":[{hist}],"encode":{{"x":"v","y":"count"}},
                   "transform":[{{"type":"binX","y":"count","thresholds":30}}],"style":{{"inset":0.5}}}}"##
            ),
        ),
        (
            "pie",
            format!(
                r##"{{"type":"interval","data":[{pie}],"encode":{{"y":"v","color":"m"}},
                   "transform":[{{"type":"stackY"}}],"coordinate":{{"type":"theta"}},
                   "style":{{"stroke":"#ffffff","lineWidth":1}},"legend":false}}"##
            ),
        ),
        (
            "donut",
            format!(
                r##"{{"type":"interval","data":[{pie}],"encode":{{"y":"v","color":"m"}},
                   "transform":[{{"type":"stackY"}}],"coordinate":{{"type":"theta","innerRadius":0.55}},
                   "style":{{"fillOpacity":0.8}},"legend":false}}"##
            ),
        ),
        (
            "rose",
            format!(
                r##"{{"type":"interval","data":[{one}],"encode":{{"x":"m","y":"v","color":"m"}},
                   "coordinate":{{"type":"polar"}},"style":{{"stroke":"#1f2937","lineWidth":1}},"legend":false}}"##
            ),
        ),
        (
            "radial_bar",
            format!(
                r##"{{"type":"interval","data":[{one}],"encode":{{"x":"m","y":"v"}},
                   "coordinate":{{"type":"radial","innerRadius":0.2,"endAngle":3.14159}}}}"##
            ),
        ),
        (
            "area_stacked",
            format!(
                r##"{{"type":"area","data":[{area}],"encode":{{"x":"x","y":"y","color":"s"}},
                   "transform":[{{"type":"stackY"}}],"style":{{"fillOpacity":0.7}}}}"##
            ),
        ),
        (
            "polygon_concave",
            r##"{"type":"polygon","data":[
                {"k":"a","x":[0,4,4,2,0],"y":[0,0,4,1,4]},
                {"k":"b","x":[5,9,9,7,7,5],"y":[0,0,2,2,4,4]}],
                "encode":{"x":"x","y":"y","color":"k"},"style":{"fillOpacity":0.8,"stroke":"#111827","lineWidth":1}}"##
                .to_string(),
        ),
        (
            "boxplot",
            format!(
                r##"{{"type":"boxplot","data":[{speeds}],"encode":{{"x":"g","y":"v","color":"g"}}}}"##
            ),
        ),
        (
            "funnel",
            format!(
                r##"{{"type":"interval","data":[{pie}],"encode":{{"x":"m","y":"v","color":"m","shape":"funnel"}},
                   "coordinate":{{"transform":[{{"type":"transpose"}}]}},
                   "transform":[{{"type":"symmetryY"}}],"axis":false,"legend":false}}"##
            ),
        ),
        (
            "link",
            r##"{"type":"link","data":[{"x":1,"a":0,"b":10},{"x":2,"a":2,"b":8},{"x":3,"a":4,"b":6}],
                "encode":{"x":["x","x"],"y":["a","b"]},"style":{"lineWidth":2,"stroke":"#2563eb"},
                "axis":false}"##
                .to_string(),
        ),
        (
            "vector",
            r##"{"type":"vector","data":[{"x":1,"y":1,"r":0,"s":20},{"x":2,"y":2,"r":45,"s":30},
                {"x":3,"y":1,"r":120,"s":25},{"x":4,"y":3,"r":250,"s":35}],
                "encode":{"x":"x","y":"y","rotate":"r","size":"s"},"style":{"lineWidth":1.5},
                "axis":false}"##
                .to_string(),
        ),
        (
            "sankey",
            format!(r##"{{"type":"sankey","data":{{"value":{{"links":{links}}}}}}}"##),
        ),
        (
            "chord",
            format!(r##"{{"type":"chord","data":{{"value":{{"links":{links}}}}}}}"##),
        ),
        (
            "geo_holes",
            r##"{"type":"geoPath","coordinate":{"type":"equirectangular"},"legend":false,
                "data":[{"type":"Feature","id":1,"properties":{"name":"ring"},
                  "geometry":{"type":"Polygon","coordinates":[[[0,0],[0,20],[30,20],[30,0],[0,0]],[[5,5],[12,5],[12,15],[5,15],[5,5]]]}},
                  {"type":"Feature","id":2,"properties":{"name":"multi"},
                  "geometry":{"type":"MultiPolygon","coordinates":[[[[35,0],[50,10],[35,20],[42,10],[35,0]]],[[[52,0],[60,0],[60,8],[52,8],[52,0]]]]}}],
                "encode":{"color":"properties.name"},"style":{"stroke":"#111827","lineWidth":0.5}}"##
                .to_string(),
        ),
    ]
}

/// 渲染一个用例（GPU 画 `frames` 帧，取最后一帧）：返回严格分、容差分、实例数、"GPU 层 / 层"。
fn p3_spec(name: &str) -> String {
    p3_cases()
        .into_iter()
        .find(|(n, _)| *n == name)
        .map(|(_, s)| s)
        .expect("case")
}

/// `n × n` 的热力图（每格一个圆角矩形实例，细白描边）。不透明填充：几个物理像素大小的半透明矩形，epaint
/// 的填充羽化与内侧描边相互重叠（叠两次、偏深），SDF 没有重叠，差异与层缓存无关。
fn cells_spec(n: usize) -> String {
    let mut rows = Vec::with_capacity(n * n);
    for x in 0..n {
        for y in 0..n {
            rows.push(format!(
                r##"{{"x":{x},"y":{y},"v":{}}}"##,
                (x * 7 + y * 13) % 23
            ));
        }
    }
    format!(
        r##"{{"type":"cell","data":[{}],"encode":{{"x":"x","y":"y","color":"v"}},"axis":false,"legend":false,
            "scale":{{"x":{{"type":"band"}},"y":{{"type":"band"}}}},"style":{{"fillOpacity":1,"radius":1,"stroke":"#ffffff","lineWidth":0.5}}}}"##,
        rows.join(",")
    )
}

fn run_case(
    off: &mut Offscreen,
    goff: &mut GpuOffscreen,
    name: &str,
    spec: &str,
    scale: f32,
    frames: usize,
) -> (f64, f64, [usize; 6], String) {
    let state = ChartState::default();
    let mut cpu_chart = Chart::from_json(spec).expect(name);
    let cpu = off.render(
        &mut cpu_chart,
        480,
        300,
        &state,
        std::time::Instant::now(),
        scale,
    );
    let mut gpu_chart = Chart::from_json(spec).expect(name);
    let mut gpu_img = None;
    for _ in 0..frames {
        gpu_img = Some(
            goff.render(off, &mut gpu_chart, 480, 300, &state, scale)
                .expect("gpu render"),
        );
    }
    let gpu_img = gpu_img.expect("frame");
    let scene = gpu_chart.scene().expect("scene");
    let g = scene.gpu.as_ref().expect("gpu scene");
    let (strict, tolerant) = scores(&cpu, &gpu_img);
    if let Some(dir) = std::env::var_os("EGUICHART_PARITY_DIR").map(std::path::PathBuf::from) {
        let _ = std::fs::create_dir_all(&dir);
        let _ = cpu.save_png(&dir.join(format!("{name}_{scale}_cpu.png")));
        let _ = gpu_img.save_png(&dir.join(format!("{name}_{scale}_gpu.png")));
    }
    let layers = format!(
        "{} / {}",
        g.layers
            .iter()
            .filter(|l| matches!(l, eguichart::gpu::scene::SceneLayer::Gpu(_)))
            .count(),
        g.layers.len()
    );
    (strict, tolerant, g.counts, layers)
}

#[test]
fn gpu_rects_sectors_areas_polygons_match_cpu() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let mut failures = Vec::new();
    for (name, spec) in p3_cases() {
        for scale in [2.0, 1.0] {
            let (strict, tolerant, c, layers) =
                run_case(&mut off, &mut goff, name, &spec, scale, 1);
            println!(
                "{name:<24} ppp {scale} strict {strict:.4} tolerant {tolerant:.4}  points {} segments {} mesh vtx {} rects {} sectors {}  gpu layers / layers {layers}",
                c[0], c[1], c[2], c[3], c[4]
            );
            if tolerant > 0.01 || strict > 0.12 {
                failures.push(format!(
                    "{name}@{scale}: strict {strict:.4} tolerant {tolerant:.4}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "GPU/CPU parity: {failures:?}");
}

/// trail（`shape: "trail"` + size 通道：变宽线）：每段梯形 + 圆头。`style` 给不透明度 / 描边等。
fn trail_spec(series: usize, style: &str) -> String {
    let mut rows = Vec::new();
    for s in 0..series {
        for i in 0..24 {
            // 有缓有急的转角（含 > 90° 的尖角）与 2～14 px 的宽度变化。
            let y =
                ((i as f64) * 0.7 + s as f64).sin() * 12.0 + s as f64 * 9.0 + (i % 3) as f64 * 3.0;
            let size = 2.0 + ((i * 5 + s * 3) % 13) as f64;
            rows.push(format!(r##"{{"x":{i},"y":{y:.3},"w":{size},"s":"s{s}"}}"##));
        }
    }
    format!(
        r##"{{"type":"line","data":[{}],"encode":{{"x":"x","y":"y","color":"s","size":"w"}},
            "scale":{{"size":{{"type":"identity"}}}},"legend":false,"style":{{"shape":"trail"{style}}}}}"##,
        rows.join(",")
    )
}

/// trail 走 trail pipeline（不再是后台细分的多边形）：与 CPU 对照，半透明时重叠处的叠加次数与 CPU 相同。
///
/// 阈值比其他用例宽（严格分 ≤ 0.15、容差分 ≤ 0.02），差异在 CPU 一侧：`canvas::fill_polygon` 的羽化法线朝里
/// （两种绕向都是），CPU 的梯形是外扩半个物理像素的硬边，半透明时边内还有一圈叠两次的深色。把那里的符号改过来
/// 试过：这几个用例的严格分 / 容差分降到 ≤ 0.033 / ≤ 0.002（无轴的 `trail_simple` 0.0004 / 0）。CPU 路径要求
/// 逐字节不变，所以没有改。
#[test]
fn gpu_trail_matches_cpu() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let mut failures = Vec::new();
    for (name, spec) in [
        ("trail_simple", r##"{"type":"line","data":[{"x":0,"y":0,"w":4},{"x":1,"y":0,"w":30},{"x":2,"y":1,"w":8}],"encode":{"x":"x","y":"y","size":"w"},"axis":false,
            "scale":{"size":{"type":"identity"}},"legend":false,"style":{"shape":"trail"}}"##.to_string()),
        ("trail_opaque", trail_spec(1, "")),
        ("trail_translucent", trail_spec(1, r##","opacity":0.55"##)),
        ("trail_3_series_translucent", trail_spec(3, r##","opacity":0.6"##)),
    ] {
        for scale in [2.0, 1.0] {
            let (strict, tolerant, c, layers) = run_case(&mut off, &mut goff, name, &spec, scale, 1);
            println!(
                "{name:<28} ppp {scale} strict {strict:.4} tolerant {tolerant:.4}  segments {} mesh vtx {} trails {}  gpu layers / layers {layers}",
                c[1], c[2], c[5]
            );
            assert!(c[5] >= 2, "{name}: trail instances {}", c[5]);
            if tolerant > 0.02 || strict > 0.15 {
                failures.push(format!("{name}@{scale}: strict {strict:.4} tolerant {tolerant:.4}"));
            }
        }
    }
    assert!(failures.is_empty(), "GPU/CPU parity: {failures:?}");
}

/// 合并 GPU 层（与后一个 GPU 层不相交的文字挪到它之后）：图像与不合并时逐像素相同，GPU 层（paint 回调）变少。
#[test]
fn merged_gpu_layers_render_identically_with_fewer_callbacks() {
    let Some(gpu) = gpu() else { return };
    let mut split_gpu = gpu.clone();
    split_gpu.merge_layers = false;
    let mut off = Offscreen::new();
    let mut merged = GpuOffscreen::new(gpu);
    let mut split = GpuOffscreen::new(split_gpu);
    let state = ChartState::default();
    let mut cases = vec![
        ("lines", lines_spec()),
        ("mixed", mixed_spec()),
        ("scatter_2000", scatter_spec(2000)),
        ("thick_line", thick_line_spec()),
        ("trail_3_series", trail_spec(3, r##","opacity":0.6"##)),
        ("points_shapes", points_spec(true)),
    ];
    cases.extend(p3_cases());
    let gpu_layers = |chart: &Chart| {
        let scene = chart.scene().expect("scene");
        let g = scene.gpu.as_ref().expect("gpu scene");
        g.layers
            .iter()
            .filter(|l| matches!(l, eguichart::gpu::scene::SceneLayer::Gpu(_)))
            .count()
    };
    let (mut before, mut after) = (0, 0);
    for (name, spec) in &cases {
        for scale in [2.0, 1.0] {
            let mut a = Chart::from_json(spec).expect(name);
            let mut b = Chart::from_json(spec).expect(name);
            let img_a = merged
                .render(&mut off, &mut a, 480, 300, &state, scale)
                .expect("gpu render");
            let img_b = split
                .render(&mut off, &mut b, 480, 300, &state, scale)
                .expect("gpu render");
            let differ = img_a
                .rgba
                .chunks(4)
                .zip(img_b.rgba.chunks(4))
                .filter(|(p, q)| p != q)
                .count();
            let (la, lb) = (gpu_layers(&a), gpu_layers(&b));
            println!("{name:<24} ppp {scale} gpu layers {lb} -> {la}  differing pixels {differ}");
            assert_eq!((img_a.width, img_a.height), (img_b.width, img_b.height));
            assert_eq!(differ, 0, "{name}@{scale}: merged image differs");
            assert!(la <= lb, "{name}@{scale}: {lb} -> {la}");
            before += lb;
            after += la;
        }
    }
    println!("gpu layers (paint callbacks) total: {before} -> {after}");
    assert!(after * 3 <= before * 2, "{before} -> {after}");
}

/// 列式快路径（≥ 1 万行的 point / interval / cell 不逐行建 `Element`）在 GPU 上与逐行建图元的 GPU 路径
/// 逐像素相同（IR 相同；逐行路径与 CPU 的对照见上面各用例），散点另与 CPU 对照。
#[test]
fn gpu_columnar_marks_match_element_path() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    let bars = format!(
        r##"{{"type":"interval","data":[{}],"encode":{{"x":"m","y":"v","color":"s"}},"axis":false,
            "transform":[{{"type":"stackY"}}]}}"##,
        cat_rows(200, 60)
    );
    for (name, spec) in [
        ("columnar_scatter_30k", scatter_spec(30_000)),
        ("columnar_stacked_12k", bars),
        ("columnar_cells_110x110", cells_spec(110)),
    ] {
        for scale in [2.0, 1.0] {
            let mut images = Vec::new();
            for columns_min in [0, usize::MAX] {
                let mut chart = Chart::from_json(&spec).expect(name);
                chart.set_columns_min(columns_min);
                let mut img = None;
                // 第二帧走层缓存（大图）。
                for _ in 0..2 {
                    img = Some(
                        goff.render(&mut off, &mut chart, 480, 300, &state, scale)
                            .expect("gpu render"),
                    );
                }
                let scene = chart.scene().expect("scene");
                assert_eq!(
                    scene.plan.columns.len(),
                    usize::from(columns_min == 0),
                    "{name}"
                );
                images.push(img.expect("frame"));
            }
            let (strict, tolerant) = scores(&images[0], &images[1]);
            println!(
                "{name:<24} ppp {scale} columnar vs elements: strict {strict:.4} tolerant {tolerant:.4}"
            );
            assert_eq!(strict, 0.0, "{name}@{scale}");
        }
    }
    let (strict, tolerant, c, _) = run_case(
        &mut off,
        &mut goff,
        "columnar_scatter_30k",
        &scatter_spec(30_000),
        2.0,
        2,
    );
    assert!(c[0] >= 30_000);
    assert!(
        strict <= 0.12 && tolerant <= 0.01,
        "{strict:.4} / {tolerant:.4}"
    );
}
/// 层缓存的显存预算：三张 25.6 MB 缓存的大图超出 64 MB 时回收最久没画的那张；它再被画时重新分配，图像不变。
#[test]
fn layer_cache_budget_evicts_least_recent_chart_and_reallocates() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    let spec = cells_spec(160);
    let (w, h, ppp) = (1600, 1000, 2.0);
    let cpu = {
        let mut chart = Chart::from_json(&spec).expect("cells");
        off.render(&mut chart, w, h, &state, std::time::Instant::now(), ppp)
    };
    let mut charts: Vec<Chart> = (0..3)
        .map(|_| Chart::from_json(&spec).expect("cells"))
        .collect();
    for chart in &mut charts {
        let _ = goff
            .render(&mut off, chart, w, h, &state, ppp)
            .expect("gpu render");
    }
    let budget = eguichart::gpu::scene::LAYER_CACHE_BUDGET;
    let used = goff.gpu.layer_cache_bytes();
    println!("layer cache bytes after 3 charts: {used}");
    assert!(used <= budget, "{used} > {budget}");
    // 第一张已被回收：再画时重新分配并重画缓存。
    let img = goff
        .render(&mut off, &mut charts[0], w, h, &state, ppp)
        .expect("gpu render");
    let (strict, tolerant) = scores(&cpu, &img);
    println!("re-allocated cache strict {strict:.4} tolerant {tolerant:.4}");
    assert!(goff.gpu.layer_cache_bytes() <= budget);
    assert!(tolerant <= 0.01 && strict <= 0.12, "{strict} {tolerant}");
}
