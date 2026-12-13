//! texpaint's side of tests/e2e/third_party/texpaint_stroke.sh.
//!
//! - `stroke_sheet render CASES OUT PX_PER_BP`: every case's content
//!   stream (texpaint_stroke.py's subset: w J j M d m l c v y h re S s n
//!   q Q and diagonal cm) stroked by [`texpaint::stroke`] in user space,
//!   mapped by the CTM and filled by [`Rasterizer`] -> `OUT/<id>.pgm`
//!   (coverage, y down, page origin bottom-left as in PDF).
//! - `stroke_sheet perf`: stroking a TikZ-sized 200-segment path (lines
//!   and cubics) with dashes, release only, gate < 200 µs; a stress path
//!   of tight curves is timed too, not gated.
//!
//! Hairlines (`0 w`) are stroked in device space with width 1 px, dash
//! lengths scaled by the CTM's mean scale (see `texpaint::stroke` docs).

use std::fs;
use std::time::{Duration, Instant};

use texpaint::{
    Dash, LineCap, LineJoin, Path, PathOp, Point, Rasterizer, StrokeStyle, Transform, stroke,
};

/// Stroke and fill tolerance in device pixels: texpaint's default.
const TOL_PX: f32 = texpaint::DEFAULT_TOLERANCE;

/// Perf gate for the 200-segment dashed path.
const PERF_GATE: Duration = Duration::from_micros(200);

/// The graphics state the subset touches.
#[derive(Clone)]
struct GState {
    /// Diagonal CTM: x scale, y scale, x and y translation (bp).
    ctm: [f32; 4],
    /// Line parameters.
    style: StrokeStyle,
}

/// A token of the content stream.
#[derive(Debug)]
enum Tok {
    /// A number operand.
    Num(f32),
    /// An array operand (dash arrays only).
    Arr(Vec<f32>),
    /// An operator.
    Op(String),
}

/// Splits a one-line content stream into tokens.
/// Example: `"[3 1] 0 d"` -> `[Arr([3, 1]), Num(0), Op("d")]`.
fn tokens(src: &str) -> Vec<Tok> {
    let spaced = src.replace('[', " [ ").replace(']', " ] ");
    let mut out = Vec::new();
    let mut arr: Option<Vec<f32>> = None;
    for w in spaced.split_whitespace() {
        match (w, arr.as_mut()) {
            ("[", _) => arr = Some(Vec::new()),
            ("]", _) => out.push(Tok::Arr(arr.take().unwrap_or_default())),
            (_, Some(a)) => a.push(w.parse().expect("number in array")),
            (_, None) => match w.parse::<f32>() {
                Ok(v) => out.push(Tok::Num(v)),
                Err(_) => out.push(Tok::Op(w.to_string())),
            },
        }
    }
    out
}

/// The CTM followed by the page-to-pixel map (`ppb` px per bp, y flipped
/// on a page `height` px tall).
/// Example: identity CTM, ppb 4, height 160 -> `(x, y) -> (4x, 160 - 4y)`.
fn device(ctm: [f32; 4], ppb: f32, height: f32) -> Transform {
    Transform {
        scale_x: ppb * ctm[0],
        scale_y: -ppb * ctm[1],
        tx: ppb * ctm[2],
        ty: height - ppb * ctm[3],
    }
}

/// Maps every point of `p` by `t`. Example: identity -> the same path.
fn map(p: &Path, t: &Transform) -> Path {
    let ops = p
        .ops
        .iter()
        .map(|op| match *op {
            PathOp::MoveTo(a) => PathOp::MoveTo(t.apply(a)),
            PathOp::LineTo(a) => PathOp::LineTo(t.apply(a)),
            PathOp::CubicTo(a, b, c) => PathOp::CubicTo(t.apply(a), t.apply(b), t.apply(c)),
            PathOp::Close => PathOp::Close,
        })
        .collect();
    Path { ops }
}

/// Strokes `path` under `gs` into `r` (module docs; hairlines in device space).
/// Example: `10 10 m 20 10 l`, width 2, ppb 4 -> a 40×8 px bar.
fn paint(r: &mut Rasterizer, path: &Path, gs: &GState, ppb: f32) {
    let dev = device(gs.ctm, ppb, r.height() as f32);
    if gs.style.is_hairline() {
        let mut st = gs.style.clone();
        st.width = 1.0;
        let mean = (dev.scale_x * dev.scale_y).abs().sqrt();
        if let Some(d) = st.dash.as_mut() {
            d.array.iter_mut().for_each(|v| *v *= mean);
            d.phase *= mean;
        }
        let outline = stroke(&map(path, &dev), &st, TOL_PX);
        r.fill_path(&outline, &Transform::IDENTITY, TOL_PX);
        return;
    }
    let scale = dev.scale_x.abs().max(dev.scale_y.abs());
    let outline = stroke(path, &gs.style, TOL_PX / scale);
    r.fill_path(&outline, &dev, TOL_PX);
}

/// Runs one case's content stream into a `w × h` px image.
/// Example: `"2 w 0 0 m 10 0 l S"` -> a stroked line.
fn run_case(content: &str, w: usize, h: usize, ppb: f32) -> Rasterizer {
    let mut r = Rasterizer::new(w, h);
    let mut gs = GState {
        ctm: [1.0, 1.0, 0.0, 0.0],
        style: StrokeStyle::default(),
    };
    let mut stack = Vec::new();
    let mut path = Path::new();
    let mut nums: Vec<f32> = Vec::new();
    let mut arr: Option<Vec<f32>> = None;
    let (mut cur, mut start) = (Point::default(), Point::default());
    for t in tokens(content) {
        let op = match t {
            Tok::Num(v) => {
                nums.push(v);
                continue;
            }
            Tok::Arr(a) => {
                arr = Some(a);
                continue;
            }
            Tok::Op(op) => op,
        };
        let n = &nums;
        match op.as_str() {
            "w" => gs.style.width = n[0],
            "J" => gs.style.cap = LineCap::from_pdf(n[0] as u8),
            "j" => gs.style.join = LineJoin::from_pdf(n[0] as u8),
            "M" => gs.style.miter_limit = n[0],
            "d" => {
                let a = arr.take().unwrap_or_default();
                gs.style.dash = (!a.is_empty()).then(|| Dash {
                    array: a,
                    phase: n[0],
                });
            }
            "m" => {
                path.move_to(n[0], n[1]);
                (cur, start) = (Point::new(n[0], n[1]), Point::new(n[0], n[1]));
            }
            "l" => {
                path.line_to(n[0], n[1]);
                cur = Point::new(n[0], n[1]);
            }
            "c" => {
                path.cubic_to(n[0], n[1], n[2], n[3], n[4], n[5]);
                cur = Point::new(n[4], n[5]);
            }
            "v" => {
                path.cubic_to(cur.x, cur.y, n[0], n[1], n[2], n[3]);
                cur = Point::new(n[2], n[3]);
            }
            "y" => {
                path.cubic_to(n[0], n[1], n[2], n[3], n[2], n[3]);
                cur = Point::new(n[2], n[3]);
            }
            "h" => {
                path.close();
                cur = start;
            }
            "re" => {
                path.rect(n[0], n[1], n[0] + n[2], n[1] + n[3]);
                path.close();
                (cur, start) = (Point::new(n[0], n[1]), Point::new(n[0], n[1]));
            }
            "S" | "s" => {
                if op == "s" {
                    path.close();
                }
                paint(&mut r, &path, &gs, ppb);
                path = Path::new();
            }
            "n" => path = Path::new(),
            "q" => stack.push(gs.clone()),
            "Q" => gs = stack.pop().expect("balanced q/Q"),
            "cm" => {
                assert!(n[1] == 0.0 && n[2] == 0.0, "diagonal cm only");
                let c = gs.ctm;
                gs.ctm = [
                    c[0] * n[0],
                    c[1] * n[3],
                    c[0] * n[4] + c[2],
                    c[1] * n[5] + c[3],
                ];
            }
            other => panic!("unsupported operator {other}"),
        }
        nums.clear();
    }
    r
}

/// Renders every case of the case file into `out` as PGM.
/// Example: `render cases.txt out 4` -> `out/<id>.pgm` per case.
fn render(cases: &str, out: &str, ppb: f32) {
    fs::create_dir_all(out).expect("output directory");
    let text = fs::read_to_string(cases).expect("case file");
    let mut n = 0;
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        // id, size, content and CoreGraphics' optional reference content.
        let mut f = line.split('\t');
        let (id, size, content) = (f.next().unwrap(), f.next().unwrap(), f.next().unwrap());
        let mut s = size.split_whitespace().map(|v| v.parse::<f32>().unwrap());
        let (w, h) = (s.next().unwrap(), s.next().unwrap());
        let (wp, hp) = ((w * ppb).round() as usize, (h * ppb).round() as usize);
        let r = run_case(content, wp, hp, ppb);
        let mut pgm = format!("P5\n{wp} {hp}\n255\n").into_bytes();
        pgm.extend(r.alpha());
        fs::write(format!("{out}/{id}.pgm"), pgm).expect("write pgm");
        n += 1;
    }
    println!("texpaint rasters: {n}");
}

/// A 200-segment path, 100 lines alternating with 100 cubics along a
/// wave: `step` bp per line + cubic, cubic control points `amp` bp off
/// the axis (tight S-curves when `amp` is large against `step`).
/// Example: `wave(6, 8)` -> 600 bp wide, 54 chords per cubic at 0.0125 bp.
fn wave(step: f32, amp: f32) -> Path {
    let mut p = Path::new();
    p.move_to(0.0, 0.0);
    for i in 0..100 {
        let x = i as f32 * step;
        let y = if i % 2 == 0 { amp } else { -amp };
        p.line_to(x + step / 3.0, y * 0.5);
        p.cubic_to(x + step / 2.0, y, x + step * 5.0 / 6.0, -y, x + step, 0.0);
    }
    p
}

/// A TikZ-sized drawing: 200 segments along `10 sin(2πx/40)` bp over
/// 160 bp, lines and cubics (tangent-matched, as `plot[smooth]`)
/// alternating every 0.8 bp.
/// Example: `sine_plot().ops.len()` -> `201`.
fn sine_plot() -> Path {
    let k = std::f32::consts::TAU / 40.0;
    let (f, df) = (
        |x: f32| 10.0 * (k * x).sin(),
        |x: f32| 10.0 * k * (k * x).cos(),
    );
    let h = 0.8;
    let mut p = Path::new();
    p.move_to(0.0, 0.0);
    for i in 0..100 {
        let (x1, x2) = (2.0 * h * i as f32 + h, 2.0 * h * (i + 1) as f32);
        p.line_to(x1, f(x1));
        p.cubic_to(
            x1 + h / 3.0,
            f(x1) + df(x1) * h / 3.0,
            x2 - h / 3.0,
            f(x2) - df(x2) * h / 3.0,
            x2,
            f(x2),
        );
    }
    p
}

/// Median time of `f` over enough runs to be stable.
/// Example: a 10 µs closure -> about 10 µs.
fn median(mut f: impl FnMut()) -> Duration {
    for _ in 0..50 {
        f();
    }
    let mut v: Vec<Duration> = (0..501)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed()
        })
        .collect();
    v.sort();
    v[v.len() / 2]
}

/// Times `path` stroked with `width` under dashed round, dashed butt/miter
/// and solid styles; prints them and returns the slower dashed time.
/// Example: the TikZ-sized wave -> about 100 µs.
fn time_styles(name: &str, path: &Path, width: f32, dash: &[f32]) -> Duration {
    let tol = TOL_PX / 4.0; // 4 px per bp.
    let mut st = StrokeStyle {
        width,
        cap: LineCap::Round,
        join: LineJoin::Round,
        dash: Some(Dash {
            array: dash.to_vec(),
            phase: 0.0,
        }),
        ..StrokeStyle::default()
    };
    let mut ops = 0;
    let round = median(|| ops = stroke(path, &st, tol).ops.len());
    let round_ops = ops;
    st.cap = LineCap::Butt;
    st.join = LineJoin::Miter;
    let butt = median(|| ops = stroke(path, &st, tol).ops.len());
    st.dash = None;
    let solid = median(|| ops = stroke(path, &st, tol).ops.len());
    let us = |d: Duration| d.as_secs_f64() * 1e6;
    println!(
        "{name}: width {width} bp, tolerance {tol} bp (0.05 px at 4 px/bp)\n  dashed {dash:?}, round caps/joins: {:.1} µs ({round_ops} outline ops)\n  dashed {dash:?}, butt/miter:       {:.1} µs\n  solid, butt/miter:               {:.1} µs ({ops} outline ops)",
        us(round),
        us(butt),
        us(solid),
    );
    round.max(butt)
}

/// The perf gate (module docs): a TikZ-sized 200-segment path
/// ([`sine_plot`], `thick` 0.8 bp, `dashed` [3 3]) is gated; a stress
/// wave of tight S-curves ([`wave`], 54 chords per cubic) is reported.
/// Exits 1 when over. Example: `stroke_sheet perf` -> timings and PASS/FAIL.
fn perf() {
    let gated = time_styles(
        "tikz-sized sine plot, 200 segments",
        &sine_plot(),
        0.8,
        &[3.0, 3.0],
    );
    time_styles(
        "stress wave, 200 segments (not gated)",
        &wave(6.0, 8.0),
        2.0,
        &[4.0, 2.0],
    );
    if cfg!(debug_assertions) {
        println!("debug build: perf not gated");
    } else if gated < PERF_GATE {
        println!(
            "PASS perf: dashed 200-segment path < {} µs",
            PERF_GATE.as_micros()
        );
    } else {
        println!(
            "FAIL perf: dashed 200-segment path >= {} µs",
            PERF_GATE.as_micros()
        );
        std::process::exit(1);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("render") => render(&args[2], &args[3], args[4].parse().expect("px per bp")),
        Some("perf") => perf(),
        _ => {
            eprintln!("usage: stroke_sheet render CASES OUT PX_PER_BP | stroke_sheet perf");
            std::process::exit(2);
        }
    }
}
