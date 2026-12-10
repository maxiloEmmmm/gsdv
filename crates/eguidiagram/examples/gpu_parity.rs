//! GPU / CPU 对照（`docs/g6-design.md` §9.5）：同一张图分别经 CPU 离屏（egui 细分 + 软件光栅）与 GPU 离屏
//! （`gpu::compile` → vizgpu headless）出图，逐像素比较。mermaid 语料与 G6 语料各一遍。
//!
//! ```sh
//! cd crates/eguidiagram
//! cargo run --release --features gpu,offscreen --example gpu_parity -- \
//!   [--mermaid DIR] [--g6 DIR] [--out DIR] [--limit N] [--shots K] [--ppp 2] [--anim N]
//! ```
//!
//! `--anim N`：动画对照（每个语料前 N 张图，默认输出 `~/.cache/gsdv-work/anim/gpu/parity`）——过渡（首次 enter、
//! 节点平移）在 t = 0、total/2、total 三帧 GPU 与 CPU 逐像素比，t = 0 / total 与静止的起点 / 终点比，全部边流动时
//! 某一时刻 GPU 与 CPU 比。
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

/// 一张图的动画对照：过渡（enter 与平移）在 0、total/2、total 三个时刻 GPU 与 CPU 的差，端点与静止场景的差，
/// 流动在某个时刻 GPU 与 CPU 的差。
struct AnimRow {
    /// 语料。
    corpus: &'static str,
    /// 文件名。
    name: String,
    /// 过渡种类（enter / move）。
    case: &'static str,
    /// 三个时刻 GPU / CPU 差 > 32 的占比（%）。
    gpu_cpu: [f64; 3],
    /// GPU 过渡 t=0 与静止起点、t=total 与静止终点的差（%）。
    ends: [f64; 2],
    /// 交叉淡化的图元数；`None` = 没能在 GPU 上配对（原因在 `fallback`）。
    crossfaded: Option<usize>,
    /// 过渡场景的编译 + 上传耗时（ms）。
    build_ms: f64,
    /// 没能在 GPU 上配对的原因。
    fallback: String,
}

/// 平移过渡的终点：每个节点（连同它的文字）按下标挪一个确定的偏移，边不动。
///
/// 示例：节点 3 -> 挪 `(3 % 7 · 6 − 18, 3 % 5 · 6 − 12)`。
fn jitter(g: &Geometry) -> Geometry {
    let mut out = g.clone();
    for p in &mut out.prims {
        if let vizshape::geom::Prim::Shape {
            rect,
            role: vizshape::geom::Role::Node(i),
            ..
        }
        | vizshape::geom::Prim::Text {
            rect,
            role: vizshape::geom::Role::Node(i),
            ..
        } = p
        {
            rect.x += (*i % 7) as f64 * 6.0 - 18.0;
            rect.y += (*i % 5) as f64 * 6.0 - 12.0;
        }
    }
    out
}

/// CPU 离屏画过渡在 `ms` 处（或流动在循环时间 `loop_ms`）的一帧：画布 `w × h`（逻辑像素），原点在留白处。
fn cpu_frame(
    off: &mut Offscreen,
    style: &Style,
    frame: eguidiagram::motion::Frame<'_>,
    loop_ms: f32,
    (w, h): (f32, f32),
) -> Image {
    let mut scratch = eguidiagram::motion::Scratch::default();
    off.run((w, h), Vec::new(), 0.0, |ui| {
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
        let painter = ui.painter().with_clip_rect(rect);
        let tf = eguidiagram::Transform {
            origin: egui::pos2(PAD, PAD),
            scale: 1.0,
        };
        painter.extend(eguidiagram::motion::paint_frame(
            &painter,
            frame,
            tf,
            style,
            loop_ms,
            &mut scratch,
            &mut |_, _, _| {},
        ));
    })
}

/// GPU 离屏画一帧（过渡场景在 `clock`）。
fn gpu_frame(
    gpu: &VizGpu,
    off: &Offscreen,
    scene: &GpuScene,
    (w, h): (f32, f32),
    clock: eguidiagram::gpu::Clock,
) -> Result<Image, String> {
    let (w, h, rgba) = offscreen::render_at(
        gpu,
        scene,
        [w, h],
        off.scale,
        ([PAD, PAD], 1.0),
        off.clear,
        &ElemState::default(),
        clock,
    )?;
    Ok(Image {
        width: w,
        height: h,
        rgba,
    })
}

/// 一张图的动画对照（enter、平移、流动）。示例：一张 flowchart -> 两行（enter、move）。
fn anim_one(
    gpu: &VizGpu,
    off: &mut Offscreen,
    style: &Style,
    corpus: &'static str,
    name: &str,
    geom: &Geometry,
    shots: &Path,
) -> Vec<AnimRow> {
    use eguidiagram::gpu::Clock;
    use eguidiagram::motion::{Frame, vector_opts};
    use vizshape::tween::{Cause, tween};
    let mut rows = Vec::new();
    // 先离屏画一帧：上下文的像素密度设成 `off.scale`（GPU 编译的字形按它光栅化）。
    let _ = off.render(geom, style, PAD);
    let mut g = geom.clone();
    g.motion = Some(std::sync::Arc::new(vizshape::motion::Motion::g6_default()));
    let to2 = jitter(&g);
    let size = (
        (geom.width as f32 + 2.0 * PAD).ceil().max(1.0),
        (geom.height as f32 + 2.0 * PAD).ceil().max(1.0) + 40.0,
    );
    let styles = slot_styles(false, 1.0, false);
    let cases: [(&'static str, Geometry, &Geometry, Cause); 2] = [
        ("enter", Geometry::default(), &g, Cause::Initial),
        ("move", g.clone(), &to2, Cause::Data),
    ];
    for (case, from, to, cause) in cases {
        let Some(tw) = tween(&from, to, cause, vector_opts()) else {
            continue;
        };
        let t = Instant::now();
        let built = eguidiagram::gpu::anim::build(&off.ctx, gpu, &tw, style, 1.0, &styles);
        let build_ms = t.elapsed().as_secs_f64() * 1e3;
        let tw = std::sync::Arc::new(tw);
        let mut row = AnimRow {
            corpus,
            name: name.to_string(),
            case,
            gpu_cpu: [0.0; 3],
            ends: [0.0; 2],
            crossfaded: None,
            build_ms,
            fallback: String::new(),
        };
        let scene = match built {
            Ok((scene, stats)) => {
                row.crossfaded = Some(stats.crossfaded);
                scene
            }
            Err(e) => {
                row.fallback = e;
                rows.push(row);
                continue;
            }
        };
        let times = [0.0, tw.total / 2.0, tw.total];
        let mut pics = Vec::new();
        for (k, ms) in times.iter().enumerate() {
            let cpu = cpu_frame(
                off,
                style,
                Frame::Tween {
                    tween: &tw,
                    ms: *ms,
                },
                0.0,
                size,
            );
            let clock = Clock {
                tween_ms: *ms,
                loop_ms: 0.0,
            };
            let Ok(gimg) = gpu_frame(gpu, off, &scene, size, clock) else {
                continue;
            };
            let (m, _, _, heat) = diff(&cpu, &gimg);
            row.gpu_cpu[k] = m;
            pics.push((cpu, gimg, heat));
        }
        // 端点与静止场景：t = 0 对起点几何的静止编译，t = total 对终点几何的静止编译。
        for (k, g_end) in [(0usize, &from), (1, to)] {
            let st = GpuScene::upload(gpu, compile(&off.ctx, g_end, style, 1.0), &styles);
            let a = gpu_frame(
                gpu,
                off,
                &scene,
                size,
                Clock {
                    tween_ms: times[k * 2],
                    loop_ms: 0.0,
                },
            );
            let b = gpu_frame(gpu, off, &st, size, Clock::default());
            if let (Ok(a), Ok(b)) = (a, b) {
                row.ends[k] = diff(&a, &b).0;
            }
        }
        if pics.len() == 3 && row.gpu_cpu.iter().any(|m| *m > 0.5) {
            let refs: Vec<&Image> = pics.iter().flat_map(|(c, g, h)| [c, g, h]).collect();
            let _ = hstack(&refs)
                .save_png(&shots.join(format!("{corpus}-{}-{case}.png", name.replace('/', "-"))));
        }
        rows.push(row);
    }
    // 流动：全部边流动，循环时间 370 ms。
    let mut gf = geom.clone();
    let edges: std::collections::BTreeSet<usize> = gf
        .prims
        .iter()
        .filter_map(|p| match p.role() {
            vizshape::geom::Role::Edge(i) => Some(i),
            _ => None,
        })
        .collect();
    gf.flows = edges
        .into_iter()
        .map(|i| {
            (
                i,
                vizshape::motion::Flow {
                    dash: [9.0, 5.0],
                    speed: 45.0,
                },
            )
        })
        .collect();
    if !gf.flows.is_empty() {
        let gf = std::sync::Arc::new(gf);
        let scene = GpuScene::upload(gpu, compile(&off.ctx, &gf, style, 1.0), &styles);
        let cpu = cpu_frame(
            off,
            style,
            Frame::Still {
                geom: &gf,
                hold: None,
            },
            370.0,
            size,
        );
        if let Ok(g) = gpu_frame(
            gpu,
            off,
            &scene,
            size,
            Clock {
                tween_ms: 0.0,
                loop_ms: 370.0,
            },
        ) {
            let m = diff(&cpu, &g).0;
            rows.push(AnimRow {
                corpus,
                name: name.to_string(),
                case: "flow",
                gpu_cpu: [m; 3],
                ends: [0.0; 2],
                crossfaded: Some(0),
                build_ms: 0.0,
                fallback: String::new(),
            });
        }
    }
    rows
}

/// 动画对照（`--anim N`：每个语料前 N 张图）：写 `<out>/anim.tsv`、`<out>/anim_summary.txt`，差大的拼图进
/// `<out>/anim/`（每行：t=0、t=total/2、t=total 各 CPU | GPU | 热图）。
fn anim_parity(gpu: &VizGpu, mermaid: &Path, g6: &Path, out: &Path, n: usize, ppp: f32) {
    let shots = out.join("anim");
    fs::create_dir_all(&shots).expect("输出目录");
    let mut rows: Vec<AnimRow> = Vec::new();
    {
        let (mut off, style) = Offscreen::with_mermaid_fonts();
        off.scale = ppp;
        for path in files(mermaid, "mmd").into_iter().take(n) {
            let Ok(src) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(geom) = mermaid::parse(&src)
                .and_then(|p| eguidiagram::layout::layout(&p, Some(&off.ctx), &style))
            else {
                continue;
            };
            let name = path
                .strip_prefix(mermaid)
                .unwrap_or(&path)
                .display()
                .to_string();
            rows.extend(anim_one(
                gpu, &mut off, &style, "mermaid", &name, &geom, &shots,
            ));
        }
    }
    {
        let mut off = Offscreen::new();
        off.scale = ppp;
        let style = Style::default();
        for path in files(g6, "json").into_iter().take(n) {
            let Ok(src) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(geom) = g6::parse(&src)
                .and_then(|p| eguidiagram::layout::layout(&p, Some(&off.ctx), &style))
            else {
                continue;
            };
            if geom.width * geom.height > 4.0e6 {
                continue;
            }
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            rows.extend(anim_one(gpu, &mut off, &style, "g6", &name, &geom, &shots));
        }
    }
    let mut tsv = String::from(
        "corpus\tname\tcase\tt0%\thalf%\ttotal%\tstart_vs_static%\tend_vs_static%\tcrossfaded\tbuild_ms\tfallback\n",
    );
    for r in &rows {
        tsv.push_str(&format!(
            "{}\t{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{}\t{:.1}\t{}\n",
            r.corpus,
            r.name,
            r.case,
            r.gpu_cpu[0],
            r.gpu_cpu[1],
            r.gpu_cpu[2],
            r.ends[0],
            r.ends[1],
            r.crossfaded.map_or("-".into(), |c| c.to_string()),
            r.build_ms,
            r.fallback
        ));
    }
    fs::write(out.join("anim.tsv"), tsv).expect("写 anim.tsv");
    let mut summary = String::new();
    for corpus in ["mermaid", "g6"] {
        for case in ["enter", "move", "flow"] {
            let v: Vec<&AnimRow> = rows
                .iter()
                .filter(|r| r.corpus == corpus && r.case == case)
                .collect();
            if v.is_empty() {
                continue;
            }
            let fell = v.iter().filter(|r| r.crossfaded.is_none()).count();
            let ok: Vec<&&AnimRow> = v.iter().filter(|r| r.crossfaded.is_some()).collect();
            let stat = |f: &dyn Fn(&AnimRow) -> f64| {
                let mut x: Vec<f64> = ok.iter().map(|r| f(r)).collect();
                x.sort_by(|a, b| a.total_cmp(b));
                if x.is_empty() {
                    return (0.0, 0.0, 0.0);
                }
                let mean = x.iter().sum::<f64>() / x.len() as f64;
                (
                    mean,
                    x[((x.len() - 1) as f64 * 0.9).round() as usize],
                    x[x.len() - 1],
                )
            };
            let line = |label: &str, (mean, p90, max): (f64, f64, f64)| {
                format!("  {label}: mean {mean:.3}% p90 {p90:.3}% max {max:.3}%\n")
            };
            summary.push_str(&format!(
                "{corpus} {case}: n {}, GPU fallback {fell}, crossfaded prims {}\n",
                v.len(),
                ok.iter().filter_map(|r| r.crossfaded).sum::<usize>()
            ));
            summary.push_str(&line("GPU vs CPU t=0", stat(&|r| r.gpu_cpu[0])));
            if case != "flow" {
                summary.push_str(&line("GPU vs CPU t=total/2", stat(&|r| r.gpu_cpu[1])));
                summary.push_str(&line("GPU vs CPU t=total", stat(&|r| r.gpu_cpu[2])));
                summary.push_str(&line("t=0 vs static from", stat(&|r| r.ends[0])));
                summary.push_str(&line("t=total vs static to", stat(&|r| r.ends[1])));
            }
        }
    }
    print!("{summary}");
    fs::write(out.join("anim_summary.txt"), &summary).expect("写 anim_summary");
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
    if let Some(n) = arg("--anim").and_then(|v| v.parse().ok()) {
        let out = arg("--out").map_or(home.join(".cache/gsdv-work/anim/gpu/parity"), PathBuf::from);
        anim_parity(&gpu, &mermaid, &g6, &out, n, ppp);
        return;
    }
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
                .and_then(|p| eguidiagram::layout::layout(&p, Some(&off.ctx), &style))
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
            let Ok(geom) = g6::parse(&src)
                .and_then(|p| eguidiagram::layout::layout(&p, Some(&off.ctx), &style))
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
