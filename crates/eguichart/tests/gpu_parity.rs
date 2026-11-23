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
        // P4：颜料坐标由片元位置经视图统一变量反算（图表不在原点、层缓存纹理里都要对）。
        (
            "offset_grad_bars",
            paint_bars(r##""fill":"l(90) 0:#ffffff 1:#1890ff","radius":6"##, ""),
        ),
        (
            "offset_grad_cells_25k_cached",
            cells_spec(160).replace(
                r##""fillOpacity":1"##,
                r##""fill":"l(0) 0:#ffffff 1:#722ed1""##,
            ),
        ),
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
    let layers = if g.fx_counts == [0; 4] {
        layers
    } else {
        format!("{layers}  fx {:?}", g.fx_counts)
    };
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
/// 阈值与其他用例相同（严格分 ≤ 0.12、容差分 ≤ 0.01）。P2 时放宽过（0.15 / 0.02）：当时 CPU
/// `canvas::fill_polygon` 的羽化法线朝里，梯形是外扩半个物理像素的硬边；P4 修掉了。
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
            if tolerant > 0.01 || strict > 0.12 {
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

// ---- P4：渐变、图案 ----

/// 5 根柱；`style` 是 style 对象的内容，`extra` 接在 spec 末尾。
fn paint_bars(style: &str, extra: &str) -> String {
    format!(
        r##"{{"type":"interval","data":[{{"g":"a","v":3}},{{"g":"b","v":5}},{{"g":"c","v":2}},{{"g":"d","v":6}},{{"g":"e","v":4}}],
            "encode":{{"x":"g","y":"v","color":"g"}},"legend":false,"style":{{{style}}}{extra}}}"##
    )
}

fn paint_donut(style: &str) -> String {
    format!(
        r##"{{"type":"interval","data":[{{"k":"a","v":3}},{{"k":"b","v":5}},{{"k":"c","v":2}},{{"k":"d","v":4}}],
            "encode":{{"y":"v","color":"k"}},"transform":[{{"type":"stackY"}}],"legend":false,"axis":false,
            "coordinate":{{"type":"theta","innerRadius":0.5,"outerRadius":0.9}},"style":{{{style}}}}}"##
    )
}

/// 渐变（CPU 路径也画：CPU 做参照）。
fn gradient_cases() -> Vec<(&'static str, String)> {
    vec![
        (
            "grad_bars_linear",
            paint_bars(r##""fill":"l(90) 0:#ffffff 1:#1890ff","radius":6"##, ""),
        ),
        (
            "grad_bars_radial",
            paint_bars(r##""fill":"r(0.5,0.5,1) 0:#ffffff 1:#f5222d""##, ""),
        ),
        (
            "grad_bars_css",
            paint_bars(
                r##""fill":"linear-gradient(-90deg, white 0%, darkgreen 100%)""##,
                "",
            ),
        ),
        (
            "grad_donut",
            paint_donut(r##""fill":"l(0) 0:#ffffff 1:#722ed1""##),
        ),
        (
            "grad_area_and_line",
            r##"{"type":"area","data":[{"x":0,"y":2},{"x":1,"y":5},{"x":2,"y":3},{"x":3,"y":7},{"x":4,"y":4},{"x":5,"y":6}],
                "encode":{"x":"x","y":"y"},"style":{"fill":"l(270) 0:#ffffff 0.5:#7ec2f3 1:#1890ff","stroke":"l(0) 0:#ff0000 1:#0000ff","lineWidth":3}}"##
                .to_string(),
        ),
        (
            "grad_polygon",
            r##"{"type":"polygon","data":[{"x":[10,60,90,40,20],"y":[10,5,60,80,50]}],"encode":{"x":"x","y":"y"},"axis":false,
                "scale":{"x":{"domain":[0,100]},"y":{"domain":[0,100]}},"style":{"fill":"l(45) 0:#fadb14 1:#eb2f96"}}"##
                .to_string(),
        ),
        (
            "grad_line_stroke",
            r##"{"type":"line","data":[{"x":0,"y":2},{"x":1,"y":5},{"x":2,"y":3},{"x":3,"y":7},{"x":4,"y":4}],"encode":{"x":"x","y":"y"},
                "style":{"stroke":"l(0) 0:#ff0000 1:#0000ff","lineWidth":5}}"##
                .to_string(),
        ),
    ]
}

type PaintStats = eguichart::gpu::paint::PaintStats;

fn gpu_paint_stats(chart: &Chart) -> PaintStats {
    chart
        .scene()
        .and_then(|s| s.gpu.as_ref())
        .map(|g| g.paint_stats)
        .unwrap_or_default()
}

/// 渐变：GPU（逐像素查 LUT）与 CPU（12 px 网格的顶点色）对照，并确认真的走了颜料记录。
#[test]
fn gpu_gradients_match_cpu() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let mut failures = Vec::new();
    for (name, spec) in gradient_cases() {
        for scale in [2.0, 1.0] {
            let (strict, tolerant, c, layers) =
                run_case(&mut off, &mut goff, name, &spec, scale, 1);
            let mut chart = Chart::from_json(&spec).expect(name);
            goff.render(
                &mut off,
                &mut chart,
                480,
                300,
                &ChartState::default(),
                scale,
            )
            .expect("gpu render");
            let stats = gpu_paint_stats(&chart);
            println!(
                "{name:<30} ppp {scale} strict {strict:.4} tolerant {tolerant:.4}  segments {} mesh vtx {} rects {} sectors {}  paint records {} luts {}  gpu layers / layers {layers}",
                c[1], c[2], c[3], c[4], stats.records, stats.gradients
            );
            assert!(
                stats.records >= 1 && stats.gradients >= 1,
                "{name}: {stats:?}"
            );
            if name.starts_with("grad_bars") {
                assert!(c[3] >= 5, "{name}: rect SDF instances {}", c[3]);
            }
            if name == "grad_donut" {
                assert!(c[4] >= 3, "{name}: sector SDF instances {}", c[4]);
            }
            if tolerant > 0.01 || strict > 0.12 {
                failures.push(format!(
                    "{name}@{scale}: strict {strict:.4} tolerant {tolerant:.4}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "GPU/CPU parity: {failures:?}");
}

/// 16×16 的平滑图片（图片图案用）：颜色沿 x / y 渐变，中间一圈深色环。
fn tile_image() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            let (fx, fy) = (x as f32 / 15.0, y as f32 / 15.0);
            let d = ((x as f32 - 7.5).hypot(y as f32 - 7.5) - 5.0).abs();
            let k = if d < 1.5 { 0.35 } else { 1.0 };
            rgba.extend_from_slice(&[
                ((230.0 - 120.0 * fx) * k) as u8,
                ((90.0 + 100.0 * fy) * k) as u8,
                ((60.0 + 170.0 * fx * fy) * k) as u8,
                255,
            ]);
        }
    }
    rgba
}

const TILE_SRC: &str = "https://example.com/eguichart-tile.png";

type MakeSpec = Box<dyn Fn(&str) -> String>;

/// 只有 GPU 能画的颜料（图案、图片图案、conic）：（名字、由 `fill` 的 JSON 值生成 spec、`fill`）。
fn pattern_cases() -> Vec<(&'static str, MakeSpec, String)> {
    let bars = |extra: &'static str| -> MakeSpec {
        Box::new(move |fill: &str| {
            paint_bars(&format!(r##""fill":{fill}{extra}"##), r##","axis":false"##)
        })
    };
    vec![
        (
            "pattern_dots_bars",
            bars(""),
            r##"{"image":{"type":"dots","size":6,"padding":2,"fill":"#ffffff","backgroundColor":"#1890ff","isStagger":true},"repetition":"repeat","transform":"rotate(30deg)"}"##.to_string(),
        ),
        (
            "pattern_lines_bars",
            bars(r##","radius":5"##),
            r##"{"image":{"type":"lines","spacing":5,"lineWidth":2,"stroke":"#ffffff","backgroundColor":"#f5222d","backgroundOpacity":0.8},"transform":"rotate(45deg)"}"##.to_string(),
        ),
        (
            "pattern_squares_bars",
            bars(""),
            r##"{"image":{"type":"squares","size":5,"padding":1,"fill":"#13c2c2","isStagger":false},"transform":"rotate(15deg)"}"##.to_string(),
        ),
        (
            "pattern_dots_donut",
            Box::new(|fill: &str| paint_donut(&format!(r##""fill":{fill}"##))),
            r##"{"image":{"type":"dots","size":5,"padding":3,"fill":"#262626","backgroundColor":"#ffd666"}}"##.to_string(),
        ),
        (
            "pattern_custom_tile",
            bars(""),
            r##"{"image":{"type":"rect","style":{"width":10,"height":10,"fill":"#fadb14"},"children":[
                {"type":"circle","style":{"cx":5,"cy":5,"r":2.5,"fill":"#000000"}},
                {"type":"rect","style":{"x":0,"y":0,"width":3,"height":3,"fill":"#2f54eb"}},
                {"type":"path","style":{"d":"M 0 10 L 10 0","stroke":"#d4380d","lineWidth":1.5}}]}}"##.to_string(),
        ),
        ("pattern_image", bars(""), format!(r##""p(a){TILE_SRC}""##)),
        // 矩形的渐变描边：CPU 路径按代表色（中间色）画整圈，参照逐像素取渐变色。
        (
            "grad_rect_stroke",
            Box::new(|stroke: &str| {
                paint_bars(
                    &format!(r##""fill":"#e6f4ff","stroke":{stroke},"lineWidth":3"##),
                    r##","axis":false"##,
                )
            }),
            r##""l(0) 0:#fa8c16 1:#722ed1""##.to_string(),
        ),
        (
            "conic_bars",
            bars(""),
            r##""conic-gradient(from 30deg at 50% 50%, #ff0000, #00cc00, #0000ff, #ff0000)""##.to_string(),
        ),
    ]
}

fn provide_tile(chart: &mut Chart) {
    chart
        .provide_image_rgba(TILE_SRC, 16, 16, tile_image())
        .expect("tile");
}

fn render_cpu(off: &mut Offscreen, spec: &str, scale: f32) -> eguichart::offscreen::Image {
    let mut chart = Chart::from_json(spec).expect("spec");
    provide_tile(&mut chart);
    off.render(
        &mut chart,
        480,
        300,
        &ChartState::default(),
        std::time::Instant::now(),
        scale,
    )
}

/// 场景 IR 里的着色几何（参照用：几何、颜料、参照包围盒）。
fn painted_parts(off: &Offscreen, spec: &str, scale: f32) -> Vec<eguichart::fill::PaintPart> {
    let mut chart = Chart::from_json(spec).expect("spec");
    chart.set_animate_enter(false);
    chart.set_animate_updates(false);
    provide_tile(&mut chart);
    chart.core_mut().prepare().expect("prepare");
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(480.0, 300.0));
    let job = chart
        .scene_job(
            rect,
            &ChartState::default(),
            scale,
            std::time::Instant::now(),
        )
        .expect("job");
    let scene = job.with_ir(true).build(&off.ctx);
    scene
        .ir
        .as_ref()
        .expect("ir")
        .prims
        .iter()
        .filter_map(|p| match p {
            eguichart::scene::Prim::Painted { parts, .. } => Some(parts.clone()),
            _ => None,
        })
        .flatten()
        .filter(|p| p.fill.is_some())
        .collect()
}

/// 点在几何里（`slack` 局部像素的余量）。
fn part_contains(part: &eguichart::fill::PaintPart, p: egui::Pos2, slack: f32) -> bool {
    use eguichart::fill::PaintGeom;
    match &part.geom {
        PaintGeom::Rect { rect, .. } => rect.expand(slack).contains(p),
        PaintGeom::Sector(s) => {
            let d = p - s.center;
            let r = d.length();
            if r < s.r0 - slack || r > s.r1 + slack {
                return false;
            }
            let mut a = d.y.atan2(d.x);
            while a < s.a0 {
                a += std::f32::consts::TAU;
            }
            let margin = slack / r.max(1.0);
            a <= s.a1 + margin || a - std::f32::consts::TAU >= s.a0 - margin
        }
        _ => part.bbox.expand(slack).contains(p),
    }
}

/// 颜料在局部坐标 `p` 处的预乘颜色（0..=1）：termchart `Texture::sample`（图案）/ conic 的 CPU 求值，
/// 一个物理像素里 4 × 4 个子样本平均（抗锯齿）。
fn paint_reference(
    part: &eguichart::fill::PaintPart,
    p: egui::Pos2,
    scale: f32,
    resolved: Option<&termchart::texture::Texture>,
) -> [f32; 4] {
    use eguichart::fill::FillKind;
    let fill = part.fill.as_ref().expect("fill");
    let b = part.bbox;
    let bbox = (
        f64::from(b.min.x),
        f64::from(b.min.y),
        f64::from(b.max.x),
        f64::from(b.max.y),
    );
    let mut sum = [0.0f32; 4];
    const N: usize = 4;
    for j in 0..N {
        for i in 0..N {
            let q = p + egui::vec2(
                ((i as f32 + 0.5) / N as f32 - 0.5) / scale,
                ((j as f32 + 0.5) / N as f32 - 0.5) / scale,
            );
            let c = match &fill.kind {
                FillKind::Texture(_) => {
                    let t = resolved.expect("resolved texture");
                    t.sample(f64::from(q.x), f64::from(q.y), bbox, (0.01, 0.01))
                        .map_or([0.0; 4], |s| {
                            let a = s.alpha as f32;
                            [
                                f32::from(s.color.0) / 255.0 * a,
                                f32::from(s.color.1) / 255.0 * a,
                                f32::from(s.color.2) / 255.0 * a,
                                a,
                            ]
                        })
                }
                FillKind::Conic {
                    center,
                    start,
                    stops,
                } => {
                    let c = egui::pos2(
                        b.min.x + center.x * b.width(),
                        b.min.y + center.y * b.height(),
                    );
                    let v = q - c;
                    let t = ((v.x.atan2(-v.y) - start) / std::f32::consts::TAU).rem_euclid(1.0);
                    eguichart::canvas::Gradient::at(stops, t)
                        .to_array()
                        .map(|v| f32::from(v) / 255.0)
                }
                FillKind::Gradient(g) => g.color(b, q).to_array().map(|v| f32::from(v) / 255.0),
            };
            // 颜料的整体不透明度（`fillOpacity` 等）已经在覆盖率里：覆盖率来自同样不透明度的实色填充。
            for k in 0..4 {
                sum[k] += c[k];
            }
        }
    }
    sum.map(|v| v / (N * N) as f32)
}

/// 图案 / conic 的 CPU 逐像素参照：CPU 路径画三遍（填充换成黑、白、透明）得到每个像素的覆盖率与底色，
/// 再按 [`paint_reference`] 的颜色合成：`参照 = 覆盖率 × 颜料 + 底色 × (1 - 覆盖率 × 颜料 alpha)`。
fn pattern_reference(
    off: &mut Offscreen,
    make: &dyn Fn(&str) -> String,
    fill: &str,
    scale: f32,
) -> (eguichart::offscreen::Image, usize) {
    let black = render_cpu(off, &make(r##""#000000""##), scale);
    let white = render_cpu(off, &make(r##""#ffffff""##), scale);
    let none = render_cpu(off, &make(r##""transparent""##), scale);
    let parts = painted_parts(off, &make(fill), scale);
    let images = termchart::image::ImageStore::default();
    images.insert(
        TILE_SRC,
        termchart::image::LoadedImage::from_rgba(16, 16, tile_image()).expect("tile"),
    );
    // 图片图案先取到图片（每块几何一次）。
    let resolved: Vec<Option<std::sync::Arc<termchart::texture::Texture>>> = parts
        .iter()
        .map(|p| match p.fill.as_ref().map(|f| &f.kind) {
            Some(eguichart::fill::FillKind::Texture(t)) => {
                Some(termchart::texture::Texture::with_images(t, Some(&images)).expect("image"))
            }
            _ => None,
        })
        .collect();
    let mut out = eguichart::offscreen::Image {
        width: none.width,
        height: none.height,
        rgba: none.rgba.clone(),
    };
    for y in 0..black.height {
        for x in 0..black.width {
            let i = ((y * black.width + x) * 4) as usize;
            let cov = (0..3)
                .map(|k| f32::from(white.rgba[i + k]) - f32::from(black.rgba[i + k]))
                .sum::<f32>()
                / (3.0 * 255.0);
            if cov <= 0.5 / 255.0 {
                continue;
            }
            let p = egui::pos2((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
            let Some(k) = (0..parts.len())
                .find(|&k| part_contains(&parts[k], p, 0.0))
                .or_else(|| (0..parts.len()).find(|&k| part_contains(&parts[k], p, 1.5)))
            else {
                continue;
            };
            let c = paint_reference(&parts[k], p, scale, resolved[k].as_deref());
            for k in 0..3 {
                let bg = f32::from(none.rgba[i + k]) / 255.0;
                let v = cov * c[k] + bg * (1.0 - cov * c[3]);
                out.rgba[i + k] = (v * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    (out, parts.len())
}

/// 图案（dots / lines / squares、自定义图形树、图片图案）与 conic：CPU 路径只画代表色，参照是在 CPU 的覆盖率上
/// 逐像素按 termchart 的图案语义（`Texture::sample`）合成的图。
#[test]
fn gpu_patterns_match_per_pixel_reference() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let mut failures = Vec::new();
    for (name, make, fill) in pattern_cases() {
        for scale in [2.0, 1.0] {
            let (reference, parts) = pattern_reference(&mut off, &*make, &fill, scale);
            let spec = make(&fill);
            let mut chart = Chart::from_json(&spec).expect(name);
            provide_tile(&mut chart);
            let img = goff
                .render(
                    &mut off,
                    &mut chart,
                    480,
                    300,
                    &ChartState::default(),
                    scale,
                )
                .expect("gpu render");
            let scene = chart.scene().expect("scene");
            let g = scene.gpu.as_ref().expect("gpu scene");
            let stats = g.paint_stats;
            let (strict, tolerant) = scores(&reference, &img);
            if let Some(dir) =
                std::env::var_os("EGUICHART_PARITY_DIR").map(std::path::PathBuf::from)
            {
                let _ = std::fs::create_dir_all(&dir);
                let _ = reference.save_png(&dir.join(format!("{name}_{scale}_ref.png")));
                let _ = img.save_png(&dir.join(format!("{name}_{scale}_gpu.png")));
            }
            println!(
                "{name:<24} ppp {scale} strict {strict:.4} tolerant {tolerant:.4}  parts {parts}  rects {} sectors {}  paint {stats:?}",
                g.counts[3], g.counts[4]
            );
            assert!(parts >= 4, "{name}: painted parts {parts}");
            assert!(stats.records >= 4, "{name}: {stats:?}");
            if name.starts_with("pattern") {
                assert!(stats.patterns >= 1, "{name}: {stats:?}");
            }
            if name == "pattern_image" {
                assert_eq!(stats.images, 1, "{name}: {stats:?}");
            }
            if name.ends_with("donut") {
                assert!(
                    g.counts[4] >= 4,
                    "{name}: sector SDF instances {}",
                    g.counts[4]
                );
            } else {
                assert!(
                    g.counts[3] >= 5,
                    "{name}: rect SDF instances {}",
                    g.counts[3]
                );
            }
            if tolerant > 0.01 || strict > 0.12 {
                failures.push(format!(
                    "{name}@{scale}: strict {strict:.4} tolerant {tolerant:.4}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "GPU/reference parity: {failures:?}");
}

// ---------------------------------------------------------------------------------------------
// P4 效果：阴影与透明组。CPU 路径不画这些效果，所以参照是在测试里逐像素合成的：每个图元单独用 CPU 画
// （同一组固定的比例尺定义域）三次——原样、填充与描边都换成黑色（得到内容的 alpha）、只画黑色填充（阴影遮罩，
// G：有填充时阴影只随填充画）——再按 canvas 的顺序逐个合成：遮罩平移、高斯模糊（σ = shadowBlur / 2）、
// 染色画在底下，然后画图元（透明组：图元以 opacity 1 画出的预乘颜色整体乘 opacity）。全部在 gamma 空间、预乘。

/// 参照渲染的变体。
#[derive(Clone, Copy, PartialEq)]
enum FxMode {
    /// 原样（GPU 画的 spec）。
    Normal,
    /// 原样但 opacity 1（透明组的组内内容）。
    Opaque,
    /// 填充、描边换成黑色（内容 alpha）。
    Black,
    /// 只画黑色填充（阴影遮罩）。
    BlackFill,
}

struct FxCase {
    name: &'static str,
    /// 图元个数（参照逐个合成）。
    n: usize,
    /// 阴影：颜色（预乘 0..1）、shadowBlur、偏移、遮罩只取填充。
    shadow: Option<([f32; 4], f32, [f32; 2], bool)>,
    /// 透明组的 opacity（1：没有）。
    opacity: f32,
    /// `fx_counts` 的期望：解析阴影实例数、合成实例数、离屏块数、要模糊的块数。
    counts: [usize; 4],
    /// 图元本身（不含效果）用 GPU 路径画（文字：软件光栅与 GPU 采样的文字差异与效果无关，大字号时会主导严格分）。
    gpu_content: bool,
}

/// 第 `only` 个图元可见（`None`：全部）。
fn fx_spec(name: &str, only: Option<usize>, mode: FxMode) -> String {
    let keep = |i: usize| only.is_none_or(|k| k == i);
    let black = matches!(mode, FxMode::Black | FxMode::BlackFill);
    // 用户样式（mode 改写颜色、去掉描边 / opacity）。
    let style = |fill: &str, stroke: Option<(&str, f32)>, extra: &str, opacity: f32| -> String {
        let mut s = Vec::new();
        let fill = if black { "#000000" } else { fill };
        if !fill.is_empty() {
            s.push(format!(r#""fill":"{fill}""#));
        }
        match (stroke, mode) {
            (_, FxMode::BlackFill) | (None, _) => s.push(r#""lineWidth":0"#.to_string()),
            (Some((c, w)), _) => {
                let c = if black { "#000000" } else { c };
                s.push(format!(r#""stroke":"{c}","lineWidth":{w}"#));
            }
        }
        if opacity < 1.0 && mode == FxMode::Normal {
            s.push(format!(r#""opacity":{opacity}"#));
        }
        if !extra.is_empty() {
            s.push(extra.to_string());
        }
        format!("{{{}}}", s.join(","))
    };
    let cats: Vec<String> = (0..6).map(|i| format!(r#""c{i}""#)).collect();
    let domain = cats.join(",");
    let rows = |n: usize, f: &dyn Fn(usize) -> String| -> String {
        (0..n)
            .filter(|i| keep(*i))
            .map(f)
            .collect::<Vec<_>>()
            .join(",")
    };
    // 扇形：显式起止（不用 stackY，单独画一个扇形时位置不变）。
    let arcs = || -> String {
        let v = [30, 20, 25, 15, 10];
        let mut acc = 0;
        let mut out = Vec::new();
        for (i, x) in v.iter().enumerate() {
            if keep(i) {
                out.push(format!(r#"{{"m":"c{i}","y0":{acc},"y1":{}}}"#, acc + x));
            }
            acc += x;
        }
        out.join(",")
    };
    let common = r#""axis":false,"legend":false,"animate":false"#;
    match name {
        "bars_shadow" => format!(
            r##"{{"type":"interval","data":[{}],"encode":{{"x":"c","y":"v"}},
               "scale":{{"x":{{"domain":[{domain}]}},"y":{{"domain":[0,50]}}}},{common},
               "style":{}}}"##,
            rows(6, &|i| format!(
                r#"{{"c":"c{i}","v":{}}}"#,
                15 + (i * 7) % 30
            )),
            style(
                "#5B8FF9",
                None,
                r#""shadowColor":"rgba(0,0,0,0.6)","shadowBlur":10,"shadowOffsetX":6,"shadowOffsetY":6"#,
                1.0
            )
        ),
        "rounded_bars_shadow" => format!(
            r##"{{"type":"interval","data":[{}],"encode":{{"x":"c","y":"v"}},
               "scale":{{"x":{{"domain":[{domain}]}},"y":{{"domain":[0,50]}}}},{common},
               "style":{}}}"##,
            rows(5, &|i| format!(
                r#"{{"c":"c{i}","v":{}}}"#,
                20 + (i * 9) % 25
            )),
            style(
                "#F6BD16",
                Some(("#1e40af", 2.0)),
                r#""radius":10,"shadowColor":"rgba(30,64,175,0.5)","shadowBlur":16,"shadowOffsetX":4,"shadowOffsetY":8"#,
                1.0
            )
        ),
        "points_shadow" => format!(
            r##"{{"type":"point","data":[{}],"encode":{{"x":"x","y":"y","shape":"point","size":"s"}},
               "scale":{{"x":{{"domain":[0,10]}},"y":{{"domain":[0,10]}},"size":{{"type":"identity"}}}},{common},
               "style":{}}}"##,
            rows(5, &|i| format!(
                r#"{{"x":{},"y":{},"s":{}}}"#,
                1 + i * 2,
                2 + (i * 3) % 7,
                10 + i * 3
            )),
            style(
                "#5AD8A6",
                None,
                r#""fillOpacity":1,"shadowColor":"rgba(0,0,0,0.5)","shadowBlur":8,"shadowOffsetX":3,"shadowOffsetY":4"#,
                1.0
            )
        ),
        "line_shadow" => format!(
            r##"{{"type":"line","data":[{}],"encode":{{"x":"x","y":"y"}},
               "scale":{{"x":{{"domain":[0,9]}},"y":{{"domain":[0,40]}}}},{common},
               "style":{{"stroke":"{}","lineWidth":4,"shadowColor":"rgba(0,0,0,0.5)","shadowBlur":10,"shadowOffsetX":10,"shadowOffsetY":10}}}}"##,
            (0..10)
                .map(|i| format!(r#"{{"x":{i},"y":{}}}"#, 8 + (i * 13) % 25))
                .collect::<Vec<_>>()
                .join(","),
            // 线没有填充：遮罩就是描边。
            if black { "#000000" } else { "#5B8FF9" }
        ),
        "area_shadow" => format!(
            r##"{{"type":"area","data":[{}],"encode":{{"x":"x","y":"y"}},
               "scale":{{"x":{{"domain":[0,9]}},"y":{{"domain":[0,40]}}}},{common},
               "style":{}}}"##,
            (0..10)
                .map(|i| format!(r#"{{"x":{i},"y":{}}}"#, 10 + (i * 11) % 22))
                .collect::<Vec<_>>()
                .join(","),
            style(
                "#5B8FF9",
                None,
                r#""fillOpacity":0.85,"shadowColor":"rgba(0,0,0,0.6)","shadowBlur":12,"shadowOffsetY":8"#,
                1.0
            )
        ),
        "donut_shadow" => format!(
            r##"{{"type":"interval","data":[{}],"encode":{{"y":"y0","y1":"y1","color":"m"}},
               "scale":{{"y":{{"domain":[0,100]}},"color":{{"domain":[{domain}]}}}},
               "coordinate":{{"type":"theta","innerRadius":0.55}},{common},
               "style":{}}}"##,
            arcs(),
            style(
                "",
                None,
                r#""shadowColor":"rgba(0,0,0,0.5)","shadowBlur":12,"shadowOffsetX":0,"shadowOffsetY":4"#,
                1.0
            )
        ),
        "text_shadow" => format!(
            r##"{{"type":"text","data":[{}],"encode":{{"x":"x","y":"y","text":"t"}},
               "scale":{{"x":{{"domain":[0,10]}},"y":{{"domain":[0,10]}}}},{common},
               "style":{{"fill":"{}","fontSize":30,"textAlign":"center","textBaseline":"middle","shadowColor":"rgba(0,0,0,0.6)","shadowBlur":8,"shadowOffsetX":4,"shadowOffsetY":4}}}}"##,
            rows(3, &|i| format!(
                r#"{{"x":{},"y":{},"t":"Shadow {i}"}}"#,
                2 + i * 3,
                2 + i * 3
            )),
            if black { "#000000" } else { "#1f2937" }
        ),
        "bars_stroke_opacity" => format!(
            r##"{{"type":"interval","data":[{}],"encode":{{"x":"c","y":"v"}},
               "scale":{{"x":{{"domain":[{domain}]}},"y":{{"domain":[0,50]}}}},{common},
               "style":{}}}"##,
            rows(6, &|i| format!(
                r#"{{"c":"c{i}","v":{}}}"#,
                15 + (i * 7) % 30
            )),
            style("#5B8FF9", Some(("#111827", 3.0)), "", 0.5)
        ),
        "points_overlap_opacity" => format!(
            r##"{{"type":"point","data":[{}],"encode":{{"x":"x","y":"y","shape":{{"type":"constant","value":"hollowDiamond"}},"size":"s"}},
               "scale":{{"x":{{"domain":[0,10]}},"y":{{"domain":[0,10]}},"size":{{"type":"identity"}}}},{common},
               "style":{}}}"##,
            rows(4, &|i| format!(
                r#"{{"x":{},"y":{},"s":36}}"#,
                3 + i,
                4 + (i % 2)
            )),
            style(
                "#E8684A",
                Some(("#111827", 5.0)),
                r#""fillOpacity":1,"shape":"hollowDiamond""#,
                0.5
            )
        ),
        "polygons_overlap_opacity" => format!(
            r##"{{"type":"polygon","data":[{}],"encode":{{"x":"x","y":"y","color":"k"}},
               "scale":{{"x":{{"domain":[0,10]}},"y":{{"domain":[0,10]}},"color":{{"domain":["a","b","c"]}}}},{common},
               "style":{}}}"##,
            rows(3, &|i| {
                let o = i as f64 * 2.0;
                format!(
                    r#"{{"k":"{}","x":[{},{},{}],"y":[{},{},{}]}}"#,
                    ["a", "b", "c"][i],
                    1.0 + o,
                    6.0 + o,
                    3.5 + o,
                    1.0 + o * 0.5,
                    1.5 + o * 0.5,
                    7.0 + o * 0.5
                )
            }),
            style("", Some(("#111827", 6.0)), r#""fillOpacity":1"#, 0.6)
        ),
        "pie_stroke_opacity" => format!(
            r##"{{"type":"interval","data":[{}],"encode":{{"y":"y0","y1":"y1","color":"m"}},
               "scale":{{"y":{{"domain":[0,100]}},"color":{{"domain":[{domain}]}}}},
               "coordinate":{{"type":"theta"}},{common},
               "style":{}}}"##,
            arcs(),
            style("", Some(("#ffffff", 6.0)), "", 0.6)
        ),
        other => panic!("unknown fx case {other}"),
    }
}

fn fx_cases() -> Vec<FxCase> {
    let black = |a: f32| [0.0, 0.0, 0.0, a];
    let case = |name, n, shadow, opacity, counts| FxCase {
        name,
        n,
        shadow,
        opacity,
        counts,
        gpu_content: name == "text_shadow",
    };
    vec![
        case(
            "bars_shadow",
            6,
            Some((black(0.6), 10.0, [6.0, 6.0], true)),
            1.0,
            [6, 0, 0, 0],
        ),
        case(
            "rounded_bars_shadow",
            5,
            Some((
                [
                    30.0 / 255.0 * 0.5,
                    64.0 / 255.0 * 0.5,
                    175.0 / 255.0 * 0.5,
                    0.5,
                ],
                16.0,
                [4.0, 8.0],
                true,
            )),
            1.0,
            [5, 0, 0, 0],
        ),
        case(
            "points_shadow",
            5,
            Some((black(0.5), 8.0, [3.0, 4.0], true)),
            1.0,
            [5, 0, 0, 0],
        ),
        case(
            "line_shadow",
            1,
            Some((black(0.5), 10.0, [10.0, 10.0], false)),
            1.0,
            [0, 1, 1, 1],
        ),
        case(
            "area_shadow",
            1,
            Some((black(0.6), 12.0, [0.0, 8.0], true)),
            1.0,
            [0, 1, 1, 1],
        ),
        case(
            "donut_shadow",
            5,
            Some((black(0.5), 12.0, [0.0, 4.0], true)),
            1.0,
            [0, 5, 5, 5],
        ),
        case(
            "text_shadow",
            3,
            Some((black(0.6), 8.0, [4.0, 4.0], true)),
            1.0,
            [0, 3, 3, 3],
        ),
        case("bars_stroke_opacity", 6, None, 0.5, [0, 0, 0, 0]),
        case("points_overlap_opacity", 4, None, 0.5, [0, 0, 0, 0]),
        case("polygons_overlap_opacity", 3, None, 0.6, [0, 3, 3, 0]),
        case("pie_stroke_opacity", 5, None, 0.6, [0, 5, 5, 0]),
    ]
}

/// 预乘浮点像素（gamma 空间，0..1）。
type Plane = Vec<[f32; 4]>;

fn to_plane(img: &eguichart::offscreen::Image) -> Plane {
    img.rgba
        .chunks_exact(4)
        .map(|p| {
            let a = f32::from(p[3]) / 255.0;
            [
                f32::from(p[0]) / 255.0 * a,
                f32::from(p[1]) / 255.0 * a,
                f32::from(p[2]) / 255.0 * a,
                a,
            ]
        })
        .collect()
}

/// 可分离高斯（零填充，核半径 ⌈3σ⌉，权重归一化），单通道。
fn blur_plane(src: &[f32], w: usize, h: usize, sigma: f32) -> Vec<f32> {
    let n = (3.0 * sigma).ceil() as i64;
    let k: Vec<f32> = (-n..=n)
        .map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp())
        .collect();
    let sum: f32 = k.iter().sum();
    let pass = |src: &[f32], horizontal: bool| -> Vec<f32> {
        let mut out = vec![0.0; w * h];
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let mut acc = 0.0;
                for (j, kw) in k.iter().enumerate() {
                    let d = j as i64 - n;
                    let (sx, sy) = if horizontal { (x + d, y) } else { (x, y + d) };
                    if sx >= 0 && sy >= 0 && sx < w as i64 && sy < h as i64 {
                        acc += src[sy as usize * w + sx as usize] * kw;
                    }
                }
                out[y as usize * w + x as usize] = acc / sum;
            }
        }
        out
    };
    pass(&pass(src, true), false)
}

/// 按 canvas 语义合成的参照图。
fn fx_reference(
    off: &mut Offscreen,
    goff: &mut GpuOffscreen,
    case: &FxCase,
    scale: f32,
) -> eguichart::offscreen::Image {
    let state = ChartState::default();
    let mut render = |spec: String| {
        if case.gpu_content {
            // 去掉效果键，用 GPU 路径画图元本身。
            let spec = spec.replace(r#""shadow"#, r#""_noshadow"#);
            let mut chart = Chart::from_json(&spec).expect(case.name);
            return to_plane(
                &goff
                    .render(off, &mut chart, 480, 300, &state, scale)
                    .expect("gpu render"),
            );
        }
        let mut chart = Chart::from_json(&spec).expect(case.name);
        to_plane(&off.render(
            &mut chart,
            480,
            300,
            &state,
            std::time::Instant::now(),
            scale,
        ))
    };
    let (w, h) = (
        (480.0 * scale).round() as usize,
        (300.0 * scale).round() as usize,
    );
    let mut out: Plane = vec![[1.0, 1.0, 1.0, 1.0]; w * h];
    let content_mode = if case.opacity < 1.0 {
        FxMode::Opaque
    } else {
        FxMode::Normal
    };
    for i in 0..case.n {
        let img = render(fx_spec(case.name, Some(i), content_mode));
        let alpha: Vec<f32> = render(fx_spec(case.name, Some(i), FxMode::Black))
            .iter()
            .map(|p| (1.0 - p[0]).clamp(0.0, 1.0))
            .collect();
        if let Some((color, blur_px, offset, fill_only)) = case.shadow {
            let mask: Vec<f32> = if fill_only {
                render(fx_spec(case.name, Some(i), FxMode::BlackFill))
                    .iter()
                    .map(|p| (1.0 - p[0]).clamp(0.0, 1.0))
                    .collect()
            } else {
                alpha.clone()
            };
            let (dx, dy) = (
                (offset[0] * scale).round() as i64,
                (offset[1] * scale).round() as i64,
            );
            let mut shifted = vec![0.0; w * h];
            for y in 0..h as i64 {
                for x in 0..w as i64 {
                    let (sx, sy) = (x - dx, y - dy);
                    if sx >= 0 && sy >= 0 && sx < w as i64 && sy < h as i64 {
                        shifted[y as usize * w + x as usize] = mask[sy as usize * w + sx as usize];
                    }
                }
            }
            let a = blur_plane(&shifted, w, h, blur_px * 0.5 * scale);
            for (o, a) in out.iter_mut().zip(a) {
                let o0 = *o;
                for c in 0..4 {
                    o[c] = color[c] * a + o0[c] * (1.0 - color[3] * a);
                }
            }
        }
        // 图元（预乘）= 白底上的图 − 白底剩下的部分；透明组整体乘 opacity。
        let k = case.opacity;
        for ((o, p), a) in out.iter_mut().zip(&img).zip(&alpha) {
            for c in 0..3 {
                let premul = p[c] - (1.0 - a);
                o[c] = premul * k + o[c] * (1.0 - a * k);
            }
        }
    }
    eguichart::offscreen::Image {
        width: w as u32,
        height: h as u32,
        rgba: out
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8))
            .collect(),
    }
}

#[test]
fn gpu_shadows_and_group_opacity_match_canvas_reference() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    let only = std::env::var("EGUICHART_FX_CASE").ok();
    let mut failures = Vec::new();
    for case in fx_cases() {
        if only.as_deref().is_some_and(|o| o != case.name) {
            continue;
        }
        for scale in [2.0, 1.0] {
            let reference = fx_reference(&mut off, &mut goff, &case, scale);
            let spec = fx_spec(case.name, None, FxMode::Normal);
            let mut chart = Chart::from_json(&spec).expect(case.name);
            let img = goff
                .render(&mut off, &mut chart, 480, 300, &state, scale)
                .expect("gpu render");
            // 第二帧：图集已画好，不再重画，图像相同。
            let img2 = goff
                .render(&mut off, &mut chart, 480, 300, &state, scale)
                .expect("gpu render");
            let scene = chart.scene().expect("scene");
            let g = scene.gpu.as_ref().expect("gpu scene");
            // CPU 路径（不画效果）与参照的差：说明效果确实可见。
            let mut cpu_chart = Chart::from_json(&spec).expect(case.name);
            let cpu = off.render(
                &mut cpu_chart,
                480,
                300,
                &state,
                std::time::Instant::now(),
                scale,
            );
            let (strict, tolerant) = scores(&reference, &img);
            let (cpu_strict, cpu_tolerant) = scores(&reference, &cpu);
            if let Some(dir) =
                std::env::var_os("EGUICHART_PARITY_DIR").map(std::path::PathBuf::from)
            {
                let _ = std::fs::create_dir_all(&dir);
                let n = case.name;
                let _ = reference.save_png(&dir.join(format!("fx_{n}_{scale}_ref.png")));
                let _ = img.save_png(&dir.join(format!("fx_{n}_{scale}_gpu.png")));
                let _ = cpu.save_png(&dir.join(format!("fx_{n}_{scale}_cpu.png")));
            }
            println!(
                "{:<26} ppp {scale} strict {strict:.4} tolerant {tolerant:.4} (CPU, no effect: {cpu_strict:.4} / {cpu_tolerant:.4})  fx {:?} renders {} points {}",
                case.name,
                g.fx_counts,
                g.fx_renders(),
                g.counts[0]
            );
            if tolerant > 0.01 || strict > 0.12 {
                failures.push(format!(
                    "{}@{scale}: strict {strict:.4} tolerant {tolerant:.4}",
                    case.name
                ));
            }
            if g.fx_counts != case.counts {
                failures.push(format!(
                    "{}@{scale}: fx counts {:?} != {:?}",
                    case.name, g.fx_counts, case.counts
                ));
            }
            if g.fx_renders() != usize::from(case.counts[2] > 0) {
                failures.push(format!(
                    "{}@{scale}: fx renders {}",
                    case.name,
                    g.fx_renders()
                ));
            }
            if img.rgba != img2.rgba {
                failures.push(format!("{}@{scale}: second frame differs", case.name));
            }
        }
    }
    assert!(failures.is_empty(), "effects parity: {failures:?}");
}

#[test]
fn charts_without_effects_have_no_effect_passes() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let state = ChartState::default();
    for (name, spec) in p3_cases() {
        let mut chart = Chart::from_json(&spec).expect(name);
        goff.render(&mut off, &mut chart, 480, 300, &state, 2.0)
            .expect("gpu render");
        let scene = chart.scene().expect("scene");
        let g = scene.gpu.as_ref().expect("gpu scene");
        assert_eq!(g.fx_counts, [0; 4], "{name}");
        assert_eq!(g.fx_renders(), 0, "{name}");
    }
}

// ---- P5：像素场（密度、heatmap）----

/// `n` 个点：三团高斯（Box–Muller，确定性）+ 均匀背景。`color` 时按团着色；`style` 接进 style。
fn cluster_spec(n: usize, color: bool, style: &str) -> String {
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    let centers = [(30.0, 40.0, 8.0), (65.0, 70.0, 12.0), (75.0, 25.0, 5.0)];
    let rows: Vec<String> = (0..n)
        .map(|i| {
            let k = i % 4;
            let (x, y) = if k == 3 {
                (next() * 100.0, next() * 100.0)
            } else {
                let (cx, cy, sd) = centers[k];
                let r = (-2.0 * next().max(1e-12).ln()).sqrt() * sd;
                let a = std::f64::consts::TAU * next();
                (cx + r * a.cos(), cy + r * a.sin())
            };
            format!(
                r##"{{"x":{x:.3},"y":{y:.3},"c":"{}"}}"##,
                ["a", "b", "c", "d"][k]
            )
        })
        .collect();
    let enc = if color {
        r#""x":"x","y":"y","color":"c""#
    } else {
        r#""x":"x","y":"y""#
    };
    format!(
        r##"{{"type":"point","data":[{}],"encode":{{{enc}}},"legend":false,"style":{{{style}}}}}"##,
        rows.join(",")
    )
}

fn heat_spec(n: usize, style: &str) -> String {
    let rows: Vec<String> = (0..n)
        .map(|i| {
            let t = i as f64 * 0.61;
            format!(
                r##"{{"x":{:.2},"y":{:.2},"v":{}}}"##,
                50.0 + t.sin() * (20.0 + (i % 9) as f64 * 3.0),
                50.0 + (t * 1.3).cos() * (15.0 + (i % 5) as f64 * 4.0),
                (i * 37) % 100
            )
        })
        .collect();
    format!(
        r##"{{"type":"heatmap","data":[{}],"encode":{{"x":"x","y":"y","color":"v"}},"axis":false,"animate":false,"style":{{{style}}}}}"##,
        rows.join(",")
    )
}

/// 密度模式与 heatmap：GPU（累积纹理 + resolve 进层缓存）对 CPU 参照（`field::rasterize`，CPU 路径的绘制）。
#[test]
fn gpu_density_and_heatmap_match_cpu_raster() {
    let Some(gpu) = gpu() else { return };
    println!("density accumulation in f32: {}", gpu.field_f32());
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let cases = [
        ("density_auto_120k", cluster_spec(120_000, false, "")),
        (
            "density_classes_30k",
            cluster_spec(30_000, true, r#""density":true"#),
        ),
        (
            "density_linear_120k",
            cluster_spec(120_000, false, r#""densityScale":"linear""#),
        ),
        ("heatmap_default", heat_spec(400, "")),
        (
            "heatmap_opacity0",
            heat_spec(
                400,
                r#""opacity":0,"blur":0.5,"gradient":[[0,"white"],[0.5,"blue"],[1,"red"]]"#,
            ),
        ),
    ];
    let mut failures = Vec::new();
    for (name, spec) in &cases {
        for scale in [2.0, 1.0] {
            let (strict, tolerant, _, layers) = run_case(&mut off, &mut goff, name, spec, scale, 2);
            let fields = goff_fields(&mut off, &mut goff, spec, scale);
            println!(
                "{name:<22} ppp {scale} strict {strict:.4} tolerant {tolerant:.4}  fields {fields}  gpu layers / layers {layers}"
            );
            if fields != 1 {
                failures.push(format!("{name}@{scale}: {fields} fields"));
            }
            if tolerant > 0.01 || strict > 0.12 {
                failures.push(format!(
                    "{name}@{scale}: strict {strict:.4} tolerant {tolerant:.4}"
                ));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
    // 关掉密度模式：同样的 12 万点逐点画（没有场）。
    let off_spec = cluster_spec(120_000, false, r#""density":false"#);
    assert_eq!(goff_fields(&mut off, &mut goff, &off_spec, 1.0), 0);
}

fn goff_fields(off: &mut Offscreen, goff: &mut GpuOffscreen, spec: &str, scale: f32) -> usize {
    let mut chart = Chart::from_json(spec).expect("spec");
    let _ = goff
        .render(off, &mut chart, 480, 300, &ChartState::default(), scale)
        .expect("gpu render");
    let scene = chart.scene().expect("scene");
    scene.gpu.as_ref().expect("gpu scene").field_count()
}

/// CPU 路径的超大图（网格超过 64 MB）：几何在后台光栅化成图片，文字仍是矢量；与 GPU 逐点画的图像一致。
#[test]
fn cpu_raster_of_huge_chart_matches_gpu() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu);
    let spec = cluster_spec(150_000, true, r#""density":false"#);
    for scale in [2.0, 1.0] {
        let (strict, tolerant, c, layers) =
            run_case(&mut off, &mut goff, "cpu_raster_150k", &spec, scale, 2);
        println!(
            "cpu_raster_150k ppp {scale} strict {strict:.4} tolerant {tolerant:.4}  points {}  gpu layers / layers {layers}",
            c[0]
        );
        assert!(c[0] >= 150_000);
        assert!(
            strict <= 0.12 && tolerant <= 0.01,
            "{strict:.4} / {tolerant:.4}"
        );
    }
}

/// 释放 GPU 侧（滚出视口很远的图）：buffer 归零；再构建时复用布局（只重做记录、编译、上传），图像不变。
#[test]
fn released_chart_rebuilds_from_kept_layout() {
    let Some(gpu) = gpu() else { return };
    let mut off = Offscreen::new();
    let mut goff = GpuOffscreen::new(gpu.clone());
    let state = ChartState::default();
    let spec = cluster_spec(120_000, false, "");
    let mut chart = Chart::from_json(&spec).expect("spec");
    let before = goff
        .render(&mut off, &mut chart, 480, 300, &state, 2.0)
        .expect("gpu render");
    let bytes = chart.gpu_bytes();
    assert!(bytes > 0);
    assert_eq!(chart.release_gpu(), bytes);
    assert_eq!(chart.gpu_bytes(), 0);
    assert!(chart.scene().is_none());
    let after = goff
        .render(&mut off, &mut chart, 480, 300, &state, 2.0)
        .expect("gpu render");
    let (strict, _) = scores(&before, &after);
    assert_eq!(strict, 0.0);
    let scene = chart.scene().expect("rebuilt scene");
    assert_eq!(
        scene.timings.layout,
        std::time::Duration::ZERO,
        "layout reused"
    );
    assert!(chart.gpu_bytes() > 0);
}
