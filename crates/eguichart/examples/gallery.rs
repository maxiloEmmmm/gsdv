//! 批量渲染一个目录里的 JSON spec 成 PNG（G2 官网示例验收）：
//! `cargo run --release -p eguichart --features offscreen --example gallery -- <spec 目录> <输出目录> [宽] [高] [过滤]`
//!
//! 尺寸默认取 spec 根节点的 `width` / `height`（没有时 640×480）。生成 `report.md`（成功 / 空图 /
//! 错误 / 崩溃与耗时）和 `index.html`（缩略图墙）。

use eguichart::Chart;
use eguichart::offscreen::{Image, Offscreen};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Instant;

/// `--backend cpu|gpu`（gpu 需要 feature `gpu` 与 adapter）：从参数里取出，返回是否用 GPU。
fn take_backend(args: &mut Vec<String>) -> bool {
    let Some(i) = args.iter().position(|a| a == "--backend") else {
        return false;
    };
    let value = args.get(i + 1).cloned().unwrap_or_default();
    args.drain(i..(i + 2).min(args.len()));
    match value.as_str() {
        "gpu" => true,
        "cpu" => false,
        other => panic!("--backend {other}: expected cpu or gpu"),
    }
}

/// 渲染器：CPU（软件光栅）或 GPU（headless wgpu，和应用同一条路径）。
struct Renderer {
    #[cfg(feature = "gpu")]
    gpu: Option<eguichart::offscreen::GpuOffscreen>,
}

impl Renderer {
    fn new(gpu: bool) -> Renderer {
        #[cfg(feature = "gpu")]
        {
            Renderer {
                gpu: gpu.then(|| {
                    let g = eguichart::gpu::ChartGpu::headless().expect("wgpu adapter");
                    eprintln!("GPU backend: {}", g.info.name);
                    eguichart::offscreen::GpuOffscreen::new(g)
                }),
            }
        }
        #[cfg(not(feature = "gpu"))]
        {
            assert!(!gpu, "--backend gpu needs --features gpu");
            Renderer {}
        }
    }

    fn render(&mut self, off: &mut Offscreen, chart: &mut Chart, w: u32, h: u32) -> Image {
        #[cfg(feature = "gpu")]
        if let Some(g) = self.gpu.as_mut() {
            return g
                .render(
                    off,
                    chart,
                    w,
                    h,
                    &termchart::state::ChartState::default(),
                    1.0,
                )
                .expect("gpu render");
        }
        eguichart::offscreen::render_spec(off, chart, w, h, 1.0)
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut renderer = Renderer::new(take_backend(&mut args));
    let dir = args.first().expect("spec 目录");
    let out = args.get(1).expect("输出目录");
    let fixed_w: Option<u32> = args.get(2).and_then(|s| s.parse().ok());
    let fixed_h: Option<u32> = args.get(3).and_then(|s| s.parse().ok());
    let filter = args.get(4).cloned();
    let node_metrics = std::env::var("G2_NODE_METRICS").is_ok();
    fs::create_dir_all(out).expect("创建输出目录");
    std::panic::set_hook(Box::new(|_| {}));
    let mut entries: Vec<_> = fs::read_dir(dir)
        .expect("读取目录")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter(|p| {
            filter
                .as_ref()
                .is_none_or(|f| p.to_string_lossy().contains(f.as_str()))
        })
        .collect();
    entries.sort();
    let mut off = Offscreen::with_system_fonts();
    let (mut ok, mut components, mut empty, mut error, mut panic) = (0, 0, 0, 0, 0);
    let mut rows = Vec::new();
    let mut cards = Vec::new();
    for path in &entries {
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let text = fs::read_to_string(path).unwrap_or_default();
        let started = Instant::now();
        let result = catch_unwind(AssertUnwindSafe(|| -> Result<(usize, bool), String> {
            let value: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let w = fixed_w
                .or_else(|| {
                    value
                        .get("width")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as u32)
                })
                .unwrap_or(640);
            let h = fixed_h
                .or_else(|| {
                    value
                        .get("height")
                        .and_then(|v| v.as_f64())
                        .map(|v| v as u32)
                })
                .unwrap_or(480);
            let mut chart = Chart::from_json(&text).map_err(|e| e.to_string())?;
            if node_metrics {
                chart.set_text_metrics(eguichart::TextMetrics::G2_NODE);
            }
            let mut img = renderer.render(&mut off, &mut chart, w, h);
            // 图片由宿主加载（库不做 IO）：本地文件直接读，远程 URL 从 `TERMCHART_IMAGE_CACHE`
            // 目录找（文件名是把 URL 的非字母数字换成 `_`）。
            let sources = chart.image_sources();
            let mut provided = false;
            for src in &sources {
                let cached = std::env::var("TERMCHART_IMAGE_CACHE").ok().map(|dir| {
                    let name: String = src
                        .chars()
                        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                        .collect();
                    format!("{dir}/{name}")
                });
                let bytes = termchart::image::read_local(src)
                    .ok()
                    .or_else(|| cached.and_then(|f| fs::read(f).ok()));
                if let Some(bytes) = bytes {
                    provided |= chart.provide_image(src, bytes).is_ok();
                }
            }
            if provided {
                img = renderer.render(&mut off, &mut chart, w, h);
            }
            img.save_png(&std::path::Path::new(out).join(format!("{name}.png")))
                .map_err(|e| e.to_string())?;
            // 没有图元时看画面上有没有东西（单独的坐标轴 / 图例组件、只有视图底色的空数据图）。
            let ink = img
                .rgba
                .chunks_exact(4)
                .any(|p| p[3] > 0 && p[..3] != [255, 255, 255]);
            Ok((chart.plan().map_or(0, |p| p.elements.len()), ink))
        }));
        let ms = started.elapsed().as_secs_f64() * 1e3;
        let status = match result {
            Ok(Ok((n, _))) if n > 0 => {
                ok += 1;
                format!("ok ({n})")
            }
            Ok(Ok((_, true))) => {
                components += 1;
                "components".to_string()
            }
            Ok(Ok(_)) => {
                empty += 1;
                "empty".to_string()
            }
            Ok(Err(e)) => {
                error += 1;
                format!("error: {}", e.chars().take(120).collect::<String>())
            }
            Err(p) => {
                panic += 1;
                let msg = p
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                format!("panic: {}", msg.chars().take(120).collect::<String>())
            }
        };
        rows.push(format!("| {name} | {status} | {ms:.1} |"));
        cards.push(format!(
            "<figure><img loading=lazy src=\"{name}.png\"><figcaption>{name} — {status}</figcaption></figure>"
        ));
    }
    let summary = format!(
        "共 {}：成功 {ok}，只有组件 {components}，空图 {empty}，错误 {error}，崩溃 {panic}",
        entries.len()
    );
    println!("{summary}");
    let report = format!(
        "# eguichart 画廊\n\n{summary}\n\n| 示例 | 结果 | 耗时 ms |\n|---|---|---|\n{}\n",
        rows.join("\n")
    );
    fs::write(format!("{out}/report.md"), report).ok();
    let html = format!(
        "<!doctype html><meta charset=utf-8><title>eguichart gallery</title><style>body{{font:12px sans-serif;display:flex;flex-wrap:wrap;gap:8px}}figure{{margin:0;width:320px}}img{{width:320px;border:1px solid #ddd}}</style>{}",
        cards.join("")
    );
    fs::write(format!("{out}/index.html"), html).ok();
}
