//! 与 G2 集成测试快照对照：
//! `cargo run --release -p eguichart --features offscreen --example compare -- <spec 目录> <快照 svg 目录> <输出目录> [过滤]`
//!
//! 每个快照：resvg 渲染 G2 的 SVG（左）、eguichart 渲染同一 spec（中，文字度量按 G2 测试环境）、
//! 两者叠加（右：G2 品红、egui 绿，重合处变灰黑）。`report.md` 按差异从大到小列出，`index.html` 是拼图墙。

#[path = "support/g2_closures.rs"]
mod g2_closures;

use eguichart::Chart;
use eguichart::offscreen::{Image, Offscreen};
use resvg::{tiny_skia, usvg};
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

fn render_svg(path: &Path, opt: &usvg::Options) -> Option<Image> {
    let data = fs::read(path).ok()?;
    let tree = usvg::Tree::from_data(&data, opt).ok()?;
    let size = tree.size().to_int_size();
    let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height())?;
    pixmap.fill(tiny_skia::Color::WHITE);
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixmap.as_mut());
    // tiny-skia 是预乘的：白底不透明，直接取。
    Some(Image {
        width: size.width(),
        height: size.height(),
        rgba: pixmap.data().to_vec(),
    })
}

fn gray(img: &Image, x: u32, y: u32) -> f32 {
    if x >= img.width || y >= img.height {
        return 1.0;
    }
    let i = ((y * img.width + x) * 4) as usize;
    let p = &img.rgba[i..i + 4];
    let a = f32::from(p[3]) / 255.0;
    let lum = (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])) / 255.0;
    lum * a + (1.0 - a)
}

/// 墨迹图（1 − 灰度）在 `r` 像素方框内的最大值（可分离的最大值滤波）。
fn dilate(ink: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut tmp = vec![0.0f32; ink.len()];
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (x.saturating_sub(r), (x + r).min(w - 1));
            tmp[y * w + x] = ink[y * w + a..=y * w + b]
                .iter()
                .copied()
                .fold(0.0, f32::max);
        }
    }
    let mut out = vec![0.0f32; ink.len()];
    for y in 0..h {
        let (a, b) = (y.saturating_sub(r), (y + r).min(h - 1));
        for x in 0..w {
            out[y * w + x] = (a..=b).map(|yy| tmp[yy * w + x]).fold(0.0, f32::max);
        }
    }
    out
}

/// 容差分数：一边的墨迹在另一边 2px 邻域内找得到就不算差（1～2px 的位移、抗锯齿差异不计），
/// 只留下结构差异（缺失 / 多余的元素、错位的组件、颜色深浅）。
fn tolerant_score(ia: &[f32], ib: &[f32], w: usize, h: usize) -> f64 {
    let (da, db) = (dilate(ia, w, h, 2), dilate(ib, w, h, 2));
    let mut diff = 0.0f64;
    let mut ink = 0.0f64;
    for i in 0..ia.len() {
        diff += f64::from((ia[i] - db[i]).max(0.0) + (ib[i] - da[i]).max(0.0));
        ink += f64::from(ia[i].max(ib[i]));
    }
    if ink > 0.0 { diff / ink / 2.0 } else { 0.0 }
}

/// 拼图：G2 | egui | 叠加。返回（拼图，差异分数 0..1，容差分数 0..1）。
fn compose(g2: &Image, ours: &Image) -> (Image, f64, f64) {
    let w = g2.width.max(ours.width);
    let h = g2.height.max(ours.height);
    let gap = 8;
    let total_w = w * 3 + gap * 2;
    let mut rgba = vec![200u8; (total_w * h * 4) as usize];
    let put = |rgba: &mut Vec<u8>, x: u32, y: u32, c: [u8; 4]| {
        let i = ((y * total_w + x) * 4) as usize;
        rgba[i..i + 4].copy_from_slice(&c);
    };
    let src = |img: &Image, x: u32, y: u32| -> [u8; 4] {
        if x >= img.width || y >= img.height {
            return [255, 255, 255, 255];
        }
        let i = ((y * img.width + x) * 4) as usize;
        let p = &img.rgba[i..i + 4];
        let a = u32::from(p[3]);
        let bl = |c: u8| ((u32::from(c) * a + 255 * (255 - a)) / 255) as u8;
        [bl(p[0]), bl(p[1]), bl(p[2]), 255]
    };
    let mut diff = 0.0f64;
    let mut ink = 0.0f64;
    let mut inks = (
        vec![0.0f32; (w * h) as usize],
        vec![0.0f32; (w * h) as usize],
    );
    for y in 0..h {
        for x in 0..w {
            put(&mut rgba, x, y, src(g2, x, y));
            put(&mut rgba, w + gap + x, y, src(ours, x, y));
            let (a, b) = (gray(g2, x, y), gray(ours, x, y));
            // 叠加：G2 墨迹 → 品红，egui 墨迹 → 绿。
            let (ia, ib) = (1.0 - a, 1.0 - b);
            let r = (255.0 * (1.0 - ib)) as u8;
            let g = (255.0 * (1.0 - ia)) as u8;
            let bch = (255.0 * (1.0 - ib)) as u8;
            put(&mut rgba, 2 * (w + gap) + x, y, [r, g, bch, 255]);
            diff += f64::from((a - b).abs());
            ink += f64::from(ia.max(ib));
            inks.0[(y * w + x) as usize] = ia;
            inks.1[(y * w + x) as usize] = ib;
        }
    }
    (
        Image {
            width: total_w,
            height: h,
            rgba,
        },
        if ink > 0.0 { diff / ink } else { 0.0 },
        tolerant_score(&inks.0, &inks.1, w as usize, h as usize),
    )
}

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
    let specs = args.first().expect("spec 目录");
    let svgs = args.get(1).expect("快照 svg 目录");
    let out = args.get(2).expect("输出目录");
    let filter = args.get(3).cloned();
    fs::create_dir_all(out).expect("输出目录");
    std::panic::set_hook(Box::new(|_| {}));
    let mut opt = usvg::Options::default();
    opt.fontdb_mut().load_system_fonts();
    // G2 快照按 Arial 量字；Linux 上没有 Arial 时用度量相同的 Liberation Sans（否则 resvg 找不到字体，参考图没有文字）。
    let sans = ["Arial", "Liberation Sans"]
        .into_iter()
        .find(|name| {
            opt.fontdb
                .faces()
                .any(|face| face.families.iter().any(|(n, _)| n == name))
        })
        .unwrap_or("Arial");
    opt.fontdb_mut().set_sans_serif_family(sans);
    let mut off = Offscreen::with_system_fonts();
    let registry = g2_closures::registry();
    let mut names: Vec<String> = fs::read_dir(svgs)
        .expect("svg 目录")
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension()? != "svg" {
                return None;
            }
            Some(p.file_stem()?.to_string_lossy().to_string())
        })
        .filter(|n| filter.as_ref().is_none_or(|f| n.contains(f.as_str())))
        .collect();
    names.sort();
    // （分数，容差分数，名字，备注）
    let mut rows: Vec<(f64, f64, String, String)> = Vec::new();
    for name in &names {
        let spec_path = Path::new(specs).join(format!("{name}.json"));
        let Ok(text) = fs::read_to_string(&spec_path) else {
            rows.push((2.0, 2.0, name.clone(), "无 spec".into()));
            continue;
        };
        let Some(g2) = render_svg(&Path::new(svgs).join(format!("{name}.svg")), &opt) else {
            rows.push((2.0, 2.0, name.clone(), "svg 渲染失败".into()));
            continue;
        };
        let result = catch_unwind(AssertUnwindSafe(|| -> Result<Image, String> {
            // JS 函数写的高阶 mark 换成 Rust 闭包（`support/g2_closures.rs`）。
            let mut spec = termchart::json::parse(&text).map_err(|e| e.to_string())?;
            g2_closures::rewrite(&mut spec, &registry);
            g2_closures::rewrite_data(name, &mut spec);
            let mut core = termchart::Chart::new(spec).with_registry(registry.clone());
            core.prepare().map_err(|e| e.to_string())?;
            let mut chart = Chart::from_core(core);
            chart.set_text_metrics(eguichart::TextMetrics::G2_NODE);
            Ok(renderer.render(&mut off, &mut chart, g2.width, g2.height))
        }));
        match result {
            Ok(Ok(ours)) => {
                let (sheet, score, tol) = compose(&g2, &ours);
                sheet
                    .save_png(&Path::new(out).join(format!("{name}.png")))
                    .ok();
                rows.push((score, tol, name.clone(), String::new()));
            }
            Ok(Err(e)) => rows.push((
                3.0,
                3.0,
                name.clone(),
                format!("错误：{}", e.chars().take(100).collect::<String>()),
            )),
            Err(_) => rows.push((4.0, 4.0, name.clone(), "崩溃".into())),
        }
    }
    rows.sort_by(|a, b| b.1.total_cmp(&a.1).then(b.0.total_cmp(&a.0)));
    let mut md = String::from(
        "# G2 集成测试快照对照\n\n左：G2（resvg 渲染 SVG），中：eguichart，右：叠加（品红 G2、绿 egui）。分数 = 灰度差 / 墨迹量（越小越接近）；容差 = 2px 邻域内找不到对应墨迹的比例（不计细小位移，按它排序）。\n\n| 快照 | 分数 | 容差 | 备注 |\n|---|---|---|---|\n",
    );
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8><title>G2 vs eguichart</title><style>body{font:12px sans-serif}img{width:100%;max-width:1960px;border:1px solid #ccc}</style>",
    );
    for (score, tol, name, note) in &rows {
        md.push_str(&format!("| {name} | {score:.3} | {tol:.3} | {note} |\n"));
        if note.is_empty() {
            html.push_str(&format!(
                "<h4>{name} — {score:.3} / {tol:.3}</h4><img loading=lazy src=\"{name}.png\">"
            ));
        }
    }
    fs::write(Path::new(out).join("report.md"), md).ok();
    fs::write(Path::new(out).join("index.html"), html).ok();
    println!("{} 个快照", rows.len());
    // 汇总（README 的口径：能渲染的快照，空图按 0.5 计入；错误 / 崩溃不计）。
    let ok: Vec<&(f64, f64, String, String)> = rows.iter().filter(|r| r.1 <= 1.0).collect();
    if !ok.is_empty() {
        let n = ok.len() as f64;
        let mut tol: Vec<f64> = ok.iter().map(|r| r.1).collect();
        tol.sort_by(f64::total_cmp);
        let mean_tol = tol.iter().sum::<f64>() / n;
        let mean_strict = ok.iter().map(|r| r.0).sum::<f64>() / n;
        let bucket = |lo: f64, hi: f64| tol.iter().filter(|t| **t >= lo && **t < hi).count();
        println!(
            "rendered {} | tolerant mean {mean_tol:.3} median {:.3} p90 {:.3} | <0.1 {} 0.1-0.2 {} 0.2-0.3 {} 0.3-0.5 {} >=0.5 {} | strict mean {mean_strict:.3}",
            ok.len(),
            tol[tol.len() / 2],
            tol[(tol.len() * 9 / 10).min(tol.len() - 1)],
            bucket(0.0, 0.1),
            bucket(0.1, 0.2),
            bucket(0.2, 0.3),
            bucket(0.3, 0.5),
            bucket(0.5, f64::INFINITY),
        );
    }
}
