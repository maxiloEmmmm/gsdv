//! GPU / CPU 对照（`docs/g6-design.md` §9.5）：同一张图分别经 CPU 离屏（egui 细分 + 软件光栅）与 GPU 离屏
//! （`gpu::compile` → vizgpu headless）出图，逐像素比较。mermaid 语料与 G6 语料各一遍。
//!
//! ```sh
//! cd crates/eguidiagram
//! cargo run --release --features gpu,offscreen --example gpu_parity -- \
//!   [--mermaid DIR] [--g6 DIR] [--out DIR] [--limit N] [--shots K] [--ppp 2]
//! ```
//!
//! 输出：`<out>/parity.tsv`（每个文件：像素差 > 32 级的占比 %、平均绝对差、最大差、实例数、绘制命令数、编译耗时）、
//! `<out>/summary.txt`（分语料的分布）、`<out>/worst/`（最差的 K 张：CPU | GPU | 差异热图）。

use eguidiagram::Style;
use eguidiagram::gpu::VizGpu;
use eguidiagram::gpu::{ElemState, GpuScene, compile, offscreen, slot_styles};
use eguidiagram::offscreen::{Image, Offscreen};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use vizshape::geom::Geometry;

/// 图四周的留白（逻辑像素，整数：原点落在像素上，CPU / GPU 的取整一致）。
const PAD: f32 = 8.0;

/// 一个文件的对照结果。
struct Row {
    /// 语料名（mermaid / g6）。
    corpus: &'static str,
    /// 文件名。
    name: String,
    /// 差 > 32 级的像素占比（%）。
    mismatch: f64,
    /// 平均绝对差（0..255，所有通道）。
    mean: f64,
    /// 最大差。
    max: u8,
    /// 实例数 `[矩形, 点, 线段, 网格顶点, 字形顶点]`。
    counts: [usize; 5],
    /// 绘制命令数。
    draws: usize,
    /// 编译 + 上传耗时（ms）。
    build_ms: f64,
}

/// 两张同尺寸图逐像素比：`(差 > 32 的像素占比 %, 平均绝对差, 最大差, 差异热图)`。
///
/// 示例：完全相同 -> `(0.0, 0.0, 0, 全白)`。
fn diff(a: &Image, b: &Image) -> (f64, f64, u8, Image) {
    let mut heat = Image::filled(a.width, a.height, egui::Color32::WHITE);
    let (mut bad, mut sum, mut max) = (0usize, 0u64, 0u8);
    let n = (a.width * a.height) as usize;
    for i in 0..n {
        let (p, q) = (&a.rgba[i * 4..i * 4 + 3], &b.rgba[i * 4..i * 4 + 3]);
        let d = (0..3).map(|k| p[k].abs_diff(q[k])).max().unwrap_or(0);
        sum += (0..3).map(|k| u64::from(p[k].abs_diff(q[k]))).sum::<u64>();
        max = max.max(d);
        if d > 32 {
            bad += 1;
        }
        let v = 255 - d;
        heat.rgba[i * 4..i * 4 + 4].copy_from_slice(&[255, v, v, 255]);
    }
    (
        bad as f64 * 100.0 / n.max(1) as f64,
        sum as f64 / (n.max(1) * 3) as f64,
        max,
        heat,
    )
}

/// 横向拼图。示例：两张 100×50 -> 200×50。
fn hstack(imgs: &[&Image]) -> Image {
    let w: u32 = imgs.iter().map(|i| i.width).sum();
    let h = imgs.iter().map(|i| i.height).max().unwrap_or(1);
    let mut out = Image::filled(w, h, egui::Color32::WHITE);
    let mut x0 = 0;
    for img in imgs {
        for y in 0..img.height {
            for x in 0..img.width {
                let s = ((y * img.width + x) * 4) as usize;
                let d = ((y * w + x0 + x) * 4) as usize;
                out.rgba[d..d + 4].copy_from_slice(&img.rgba[s..s + 4]);
            }
        }
        x0 += img.width;
    }
    out
}

/// 目录里按名字排序的文件（`ext` 后缀）。示例：`files(dir, "mmd")` -> 排好序的路径。
fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files(&p, ext));
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// 一张图的对照结果：(差 > 32 的占比, 平均差, 最大差, CPU 图, GPU 图, 热图, 实例数, 绘制命令数, 编译耗时 ms)。
type Outcome = (f64, f64, u8, Image, Image, Image, [usize; 5], usize, f64);

/// 对照一张图：CPU 离屏一张、GPU 离屏一张，返回结果与两张图。
///
/// 示例：一张 2 节点的 flowchart -> 差异很小的一行。
fn run_one(
    gpu: &VizGpu,
    off: &mut Offscreen,
    style: &Style,
    geom: &Geometry,
) -> Result<Outcome, String> {
    let cpu = off.render(geom, style, PAD);
    let t = Instant::now();
    let data = compile(&off.ctx, geom, style, 1.0);
    let scene = GpuScene::upload(gpu, data, &slot_styles(false, 1.0, false));
    let build_ms = t.elapsed().as_secs_f64() * 1e3;
    let size = [cpu.width as f32 / off.scale, cpu.height as f32 / off.scale];
    let (w, h, rgba) = offscreen::render(
        gpu,
        &scene,
        size,
        off.scale,
        [PAD, PAD],
        1.0,
        off.clear,
        &ElemState::default(),
    )?;
    let gpu_img = Image {
        width: w,
        height: h,
        rgba,
    };
    if (w, h) != (cpu.width, cpu.height) {
        return Err(format!("size {w}x{h} vs {}x{}", cpu.width, cpu.height));
    }
    let (m, mean, max, heat) = diff(&cpu, &gpu_img);
    Ok((
        m,
        mean,
        max,
        cpu,
        gpu_img,
        heat,
        scene.counts,
        scene.draw_count(),
        build_ms,
    ))
}

fn main() {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let mermaid =
        arg("--mermaid").map_or(home.join(".cache/gsdv-work/mermaid/corpus"), PathBuf::from);
    let g6 = arg("--g6").map_or(home.join(".cache/gsdv-work/g6/site"), PathBuf::from);
    let out = arg("--out").map_or(home.join(".cache/gsdv-work/g6-p4/parity"), PathBuf::from);
    let limit: usize = arg("--limit")
        .and_then(|v| v.parse().ok())
        .unwrap_or(usize::MAX);
    let shots: usize = arg("--shots").and_then(|v| v.parse().ok()).unwrap_or(12);
    let ppp: f32 = arg("--ppp").and_then(|v| v.parse().ok()).unwrap_or(2.0);
    let gpu = match VizGpu::headless() {
        Ok(g) => g,
        Err(e) => {
            println!("skip: {e}");
            return;
        }
    };
    gpu.warm_up();
    println!("GPU: {} ({:?})", gpu.info.name, gpu.info.backend);
    fs::create_dir_all(out.join("worst")).expect("输出目录");
    let mut rows: Vec<Row> = Vec::new();
    let mut imgs: Vec<(String, Image)> = Vec::new();
    // mermaid：mermaid 字体（与对照工具相同）。
    {
        let (mut off, style) = Offscreen::with_mermaid_fonts();
        off.scale = ppp;
        for path in files(&mermaid, "mmd").into_iter().take(limit) {
            let Ok(src) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(geom) = mermaid::parse(&src)
                .and_then(|p| diagram::egui::layout(&p, Some(&off.ctx), &style))
            else {
                continue;
            };
            let name = path
                .strip_prefix(&mermaid)
                .unwrap_or(&path)
                .display()
                .to_string();
            match run_one(&gpu, &mut off, &style, &geom) {
                Ok((m, mean, max, cpu, g, heat, counts, draws, build_ms)) => {
                    imgs.push((
                        format!("mermaid-{}", name.replace('/', "-")),
                        hstack(&[&cpu, &g, &heat]),
                    ));
                    rows.push(Row {
                        corpus: "mermaid",
                        name,
                        mismatch: m,
                        mean,
                        max,
                        counts,
                        draws,
                        build_ms,
                    });
                }
                Err(e) => println!("mermaid {name}: {e}"),
            }
            // 只留最差的几张图，省内存。
            keep_worst(&rows, &mut imgs, shots);
        }
    }
    // G6：默认字体（与 compare_g6 相同）。
    {
        let mut off = Offscreen::new();
        off.scale = ppp;
        let style = Style::default();
        for path in files(&g6, "json").into_iter().take(limit) {
            let Ok(src) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(geom) =
                g6::parse(&src).and_then(|p| diagram::egui::layout(&p, Some(&off.ctx), &style))
            else {
                continue;
            };
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            // 超大的图（> 4000 万像素）跳过离屏（软件光栅太慢），只编译。
            if geom.width * geom.height > 4.0e7 {
                println!(
                    "g6 {name}: {}x{} skipped (too large for CPU raster)",
                    geom.width, geom.height
                );
                continue;
            }
            match run_one(&gpu, &mut off, &style, &geom) {
                Ok((m, mean, max, cpu, g, heat, counts, draws, build_ms)) => {
                    imgs.push((format!("g6-{name}"), hstack(&[&cpu, &g, &heat])));
                    rows.push(Row {
                        corpus: "g6",
                        name,
                        mismatch: m,
                        mean,
                        max,
                        counts,
                        draws,
                        build_ms,
                    });
                }
                Err(e) => println!("g6 {name}: {e}"),
            }
            keep_worst(&rows, &mut imgs, shots * 2);
        }
    }
    let mut tsv = String::from(
        "corpus\tname\tmismatch%\tmean\tmax\trects\tpoints\tsegments\tmesh_vtx\tglyph_vtx\tdraws\tbuild_ms\n",
    );
    for r in &rows {
        tsv.push_str(&format!(
            "{}\t{}\t{:.3}\t{:.3}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.2}\n",
            r.corpus,
            r.name,
            r.mismatch,
            r.mean,
            r.max,
            r.counts[0],
            r.counts[1],
            r.counts[2],
            r.counts[3],
            r.counts[4],
            r.draws,
            r.build_ms
        ));
    }
    fs::write(out.join("parity.tsv"), tsv).expect("写 parity.tsv");
    let mut summary = String::new();
    for corpus in ["mermaid", "g6"] {
        let mut v: Vec<&Row> = rows.iter().filter(|r| r.corpus == corpus).collect();
        if v.is_empty() {
            continue;
        }
        v.sort_by(|a, b| a.mismatch.total_cmp(&b.mismatch));
        let pct = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize].mismatch;
        let mean_m = v.iter().map(|r| r.mismatch).sum::<f64>() / v.len() as f64;
        let mean_abs = v.iter().map(|r| r.mean).sum::<f64>() / v.len() as f64;
        let under = |t: f64| v.iter().filter(|r| r.mismatch <= t).count();
        summary.push_str(&format!(
            "{corpus}: n {}, mismatch% mean {:.3} p50 {:.3} p90 {:.3} p99 {:.3} max {:.3}; mean abs {:.3}; <=0.5% {} <=1% {} <=2% {}\n",
            v.len(), mean_m, pct(0.5), pct(0.9), pct(0.99), pct(1.0), mean_abs, under(0.5), under(1.0), under(2.0)
        ));
        summary.push_str("  worst:");
        for r in v.iter().rev().take(8) {
            summary.push_str(&format!(" {} {:.2}%", r.name, r.mismatch));
        }
        summary.push('\n');
    }
    print!("{summary}");
    fs::write(out.join("summary.txt"), &summary).expect("写 summary");
    for (name, img) in &imgs {
        let _ = img.save_png(&out.join("worst").join(format!("{name}.png")));
    }
}

/// 只保留最差的 `k` 张拼图（按 `rows` 里同名的 mismatch）。
///
/// 示例：`k = 2`、三张图 -> 去掉最好的一张。
fn keep_worst(rows: &[Row], imgs: &mut Vec<(String, Image)>, k: usize) {
    if imgs.len() <= k {
        return;
    }
    let score = |n: &str| {
        rows.iter()
            .find(|r| n.ends_with(&r.name.replace('/', "-")))
            .map_or(0.0, |r| r.mismatch)
    };
    imgs.sort_by(|a, b| score(&b.0).total_cmp(&score(&a.0)));
    imgs.truncate(k);
}
