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

/// 有意与 G2 不同的快照（读起来我们的更好，或差异来自 G2 测试环境）：（名字前缀，原因）。
/// 报告里这些行标出原因，汇总另给一行不计它们的分数，免得分数误导。
/// 例：`("mockLineSmallInterval", "…")` → 名字以它开头的快照标为偏差。
const DEVIATIONS: &[(&str, &str)] = &[
    (
        "mockLineSmallInterval",
        "G2 测试按 Asia/Shanghai 解析本地时间，我们按 UTC（结果不依赖本机时区）",
    ),
    (
        "paragraphText",
        "快照的 node-canvas 退回衬线字体、行距 1.8 倍字号，我们按浏览器 1.2 倍",
    ),
    (
        "incomeLinkAnnotation",
        "坐标轴标题取第一个有字段的 mark（G2 只看第一个 mark，常量 link 在前时没有标题）",
    ),
    (
        "acmeCropIncomeIntervalConnector",
        "快照的 node-canvas 量竖排长标签比实际绘制宽约 8px（轴区多留白，绘图区底边高 8px）",
    ),
    (
        "browserImageTrending",
        "坐标轴标题取第一个有字段的 mark；快照环境不加载图片，我们画图片占位框",
    ),
];

/// 快照的偏差原因：名字匹配 `DEVIATIONS` 的前缀时返回原因。
/// 例：`"paragraphTextVis"` → `Some("快照的 node-canvas …")`，`"alphabetInterval"` → `None`。
fn deviation(name: &str) -> Option<&'static str> {
    DEVIATIONS
        .iter()
        .find(|(prefix, _)| name.starts_with(prefix))
        .map(|(_, why)| *why)
}

/// 快照的类别：顶层 mark 类型；`view` 这类容器取第一个子节点的类型（`view/line`）。
/// 例：`{"type":"view","children":[{"type":"line"}]}` → `"view/line"`，`{"type":"interval"}` → `"interval"`。
fn category(spec: &termchart::Opt) -> String {
    let top = spec.get("type").str().unwrap_or("view");
    let child = match spec.get("children") {
        termchart::Opt::Arr(c) => c.first().and_then(|c| c.get("type").str()),
        _ => None,
    };
    match child {
        Some(c) if matches!(top, "view" | "spaceLayer" | "spaceFlex" | "geoView") => {
            format!("{top}/{c}")
        }
        _ => top.to_string(),
    }
}

/// 一张快照的结果。
struct Row {
    /// 严格分（灰度差 / 墨迹量）；错误 / 崩溃时 > 1。
    strict: f64,
    /// 容差分（2px 邻域内找不到对应墨迹的比例）；错误 / 崩溃时 > 1。
    tol: f64,
    /// 快照名。
    name: String,
    /// 类别（`category`）。
    cat: String,
    /// 备注（错误原因等）。
    note: String,
}

/// 一组分数的均值、中位数、p90。例：`[0.1, 0.2, 0.3]` → `(0.2, 0.2, 0.3)`。
fn stats(values: &[f64]) -> (f64, f64, f64) {
    if values.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    (
        v.iter().sum::<f64>() / n as f64,
        v[n / 2],
        v[(n * 9 / 10).min(n - 1)],
    )
}

/// 打印一行汇总（README 的口径：能渲染的快照，空图按 0.5 计入；错误 / 崩溃不计）。
/// 例：`summary("all", &rows)` → `all: rendered 350 | tolerant mean 0.059 … | strict mean … median … p90 …`。
fn summary(label: &str, rows: &[&Row]) {
    let ok: Vec<&Row> = rows.iter().copied().filter(|r| r.tol <= 1.0).collect();
    if ok.is_empty() {
        return;
    }
    let tol: Vec<f64> = ok.iter().map(|r| r.tol).collect();
    let strict: Vec<f64> = ok.iter().map(|r| r.strict).collect();
    let (tm, tmed, tp90) = stats(&tol);
    let (sm, smed, sp90) = stats(&strict);
    let bucket = |lo: f64, hi: f64| tol.iter().filter(|t| **t >= lo && **t < hi).count();
    println!(
        "{label}: rendered {} | tolerant mean {tm:.3} median {tmed:.3} p90 {tp90:.3} | <0.1 {} 0.1-0.2 {} 0.2-0.3 {} 0.3-0.5 {} >=0.5 {} | strict mean {sm:.3} median {smed:.3} p90 {sp90:.3}",
        ok.len(),
        bucket(0.0, 0.1),
        bucket(0.1, 0.2),
        bucket(0.2, 0.3),
        bucket(0.3, 0.5),
        bucket(0.5, f64::INFINITY),
    );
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
    let row = |strict: f64, tol: f64, name: &str, cat: &str, note: &str| Row {
        strict,
        tol,
        name: name.to_string(),
        cat: cat.to_string(),
        note: note.to_string(),
    };
    let mut rows: Vec<Row> = Vec::new();
    for name in &names {
        let spec_path = Path::new(specs).join(format!("{name}.json"));
        let Ok(text) = fs::read_to_string(&spec_path) else {
            rows.push(row(2.0, 2.0, name, "-", "无 spec"));
            continue;
        };
        let cat = termchart::json::parse(&text)
            .map(|s| category(&s))
            .unwrap_or_else(|_| "-".into());
        let Some(g2) = render_svg(&Path::new(svgs).join(format!("{name}.svg")), &opt) else {
            rows.push(row(2.0, 2.0, name, &cat, "svg 渲染失败"));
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
                rows.push(row(score, tol, name, &cat, ""));
            }
            Ok(Err(e)) => rows.push(row(
                3.0,
                3.0,
                name,
                &cat,
                &format!("错误：{}", e.chars().take(100).collect::<String>()),
            )),
            Err(_) => rows.push(row(4.0, 4.0, name, &cat, "崩溃")),
        }
    }
    rows.sort_by(|a, b| b.tol.total_cmp(&a.tol).then(b.strict.total_cmp(&a.strict)));
    let mut md = String::from(
        "# G2 集成测试快照对照\n\n左：G2（resvg 渲染 SVG），中：eguichart，右：叠加（品红 G2、绿 egui）。分数 = 灰度差 / 墨迹量（越小越接近）；容差 = 2px 邻域内找不到对应墨迹的比例（不计细小位移，按它排序）。\n\n\
         「有意偏差」列：读起来我们的更好、或差异来自 G2 测试环境，分数高不代表要改（`DEVIATIONS`）。\n\n\
         | 快照 | 类别 | 分数 | 容差 | 有意偏差 | 备注 |\n|---|---|---|---|---|---|\n",
    );
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8><title>G2 vs eguichart</title><style>body{font:12px sans-serif}img{width:100%;max-width:1960px;border:1px solid #ccc}</style>",
    );
    // `scores.tsv`：名字、类别、严格分、容差分、是否有意偏差；前后两次运行逐行对比用。
    let mut tsv = String::new();
    for r in &rows {
        let dev = deviation(&r.name).unwrap_or("");
        md.push_str(&format!(
            "| {} | {} | {:.3} | {:.3} | {dev} | {} |\n",
            r.name, r.cat, r.strict, r.tol, r.note
        ));
        tsv.push_str(&format!(
            "{}\t{}\t{:.4}\t{:.4}\t{}\n",
            r.name,
            r.cat,
            r.strict,
            r.tol,
            u8::from(!dev.is_empty())
        ));
        if r.note.is_empty() {
            html.push_str(&format!(
                "<h4>{} — {:.3} / {:.3}</h4><img loading=lazy src=\"{}.png\">",
                r.name, r.strict, r.tol, r.name
            ));
        }
    }
    // 按类别汇总：容差分均值从差到好，找差异集中的类别。
    let mut cats: Vec<(String, Vec<&Row>)> = Vec::new();
    for r in rows.iter().filter(|r| r.tol <= 1.0) {
        match cats.iter_mut().find(|(c, _)| *c == r.cat) {
            Some((_, v)) => v.push(r),
            None => cats.push((r.cat.clone(), vec![r])),
        }
    }
    let cat_mean = |v: &[&Row]| v.iter().map(|r| r.tol).sum::<f64>() / v.len() as f64;
    cats.sort_by(|a, b| cat_mean(&b.1).total_cmp(&cat_mean(&a.1)));
    md.push_str("\n## 按类别\n\n| 类别 | 张数 | 容差均值 | 容差最大 | 严格均值 | 最差 |\n|---|---:|---:|---:|---:|---|\n");
    for (cat, v) in &cats {
        let worst = v
            .iter()
            .max_by(|a, b| a.tol.total_cmp(&b.tol))
            .map_or("", |r| r.name.as_str());
        md.push_str(&format!(
            "| {cat} | {} | {:.3} | {:.3} | {:.3} | {worst} |\n",
            v.len(),
            cat_mean(v),
            v.iter().map(|r| r.tol).fold(0.0, f64::max),
            v.iter().map(|r| r.strict).sum::<f64>() / v.len() as f64,
        ));
    }
    fs::write(Path::new(out).join("report.md"), md).ok();
    fs::write(Path::new(out).join("index.html"), html).ok();
    fs::write(Path::new(out).join("scores.tsv"), tsv).ok();
    println!("{} 个快照", rows.len());
    let all: Vec<&Row> = rows.iter().collect();
    summary("all", &all);
    let regular: Vec<&Row> = rows
        .iter()
        .filter(|r| deviation(&r.name).is_none())
        .collect();
    summary("excluding deliberate deviations", &regular);
}
