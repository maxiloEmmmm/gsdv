//! 与 G2 集成测试快照对照：
//! `cargo run --release -p eguichart --features offscreen --example compare -- <spec 目录> <快照 svg 目录> <输出目录> [过滤]`
//!
//! 每个快照：resvg 渲染 G2 的 SVG（左）、eguichart 渲染同一 spec（中，文字度量按 G2 测试环境）、
//! 两者叠加（右：G2 品红、egui 绿，重合处变灰黑）。`report.md` 按差异从大到小列出，`index.html` 是拼图墙。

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

/// 拼图：G2 | egui | 叠加。返回（拼图，差异分数 0..1）。
fn compose(g2: &Image, ours: &Image) -> (Image, f64) {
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
        }
    }
    (
        Image {
            width: total_w,
            height: h,
            rgba,
        },
        if ink > 0.0 { diff / ink } else { 0.0 },
    )
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let specs = args.first().expect("spec 目录");
    let svgs = args.get(1).expect("快照 svg 目录");
    let out = args.get(2).expect("输出目录");
    let filter = args.get(3).cloned();
    fs::create_dir_all(out).expect("输出目录");
    std::panic::set_hook(Box::new(|_| {}));
    let mut opt = usvg::Options::default();
    opt.fontdb_mut().load_system_fonts();
    opt.fontdb_mut().set_sans_serif_family("Arial");
    let mut off = Offscreen::with_system_fonts();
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
    let mut rows: Vec<(f64, String, String)> = Vec::new();
    for name in &names {
        let spec_path = Path::new(specs).join(format!("{name}.json"));
        let Ok(text) = fs::read_to_string(&spec_path) else {
            rows.push((2.0, name.clone(), "无 spec".into()));
            continue;
        };
        let Some(g2) = render_svg(&Path::new(svgs).join(format!("{name}.svg")), &opt) else {
            rows.push((2.0, name.clone(), "svg 渲染失败".into()));
            continue;
        };
        let result = catch_unwind(AssertUnwindSafe(|| -> Result<Image, String> {
            let mut chart = Chart::from_json(&text).map_err(|e| e.to_string())?;
            chart.set_text_metrics(eguichart::TextMetrics::G2_NODE);
            Ok(eguichart::offscreen::render_spec(
                &mut off, &mut chart, g2.width, g2.height, 1.0,
            ))
        }));
        match result {
            Ok(Ok(ours)) => {
                let (sheet, score) = compose(&g2, &ours);
                sheet
                    .save_png(&Path::new(out).join(format!("{name}.png")))
                    .ok();
                rows.push((score, name.clone(), String::new()));
            }
            Ok(Err(e)) => rows.push((
                3.0,
                name.clone(),
                format!("错误：{}", e.chars().take(100).collect::<String>()),
            )),
            Err(_) => rows.push((4.0, name.clone(), "崩溃".into())),
        }
    }
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut md = String::from(
        "# G2 集成测试快照对照\n\n左：G2（resvg 渲染 SVG），中：eguichart，右：叠加（品红 G2、绿 egui）。分数 = 灰度差 / 墨迹量（越小越接近）。\n\n| 快照 | 分数 | 备注 |\n|---|---|---|\n",
    );
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8><title>G2 vs eguichart</title><style>body{font:12px sans-serif}img{width:100%;max-width:1960px;border:1px solid #ccc}</style>",
    );
    for (score, name, note) in &rows {
        md.push_str(&format!("| {name} | {score:.3} | {note} |\n"));
        if note.is_empty() {
            html.push_str(&format!(
                "<h4>{name} — {score:.3}</h4><img loading=lazy src=\"{name}.png\">"
            ));
        }
    }
    fs::write(Path::new(out).join("report.md"), md).ok();
    fs::write(Path::new(out).join("index.html"), html).ok();
    println!("{} 个快照", rows.len());
}
