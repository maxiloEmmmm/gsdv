//! Performance gates (release only):
//!
//! ```sh
//! cargo test -p texpaint --release --test perf_gates -- --nocapture
//! ```
//!
//! - 1000 glyph-sized paths (20 cubics in two contours, 30×30 px), each
//!   into its own image: < 20 µs per glyph.
//! - A 669-formula synthetic corpus (glyph boxes as outlines, rules,
//!   sub/superscripts at three sizes, 2.8 px/pt): p50 < 0.3 ms per
//!   formula. The same corpus with 20-cubic glyphs is reported, not gated.
#![cfg_attr(debug_assertions, allow(dead_code, unused_imports))]

use std::time::{Duration, Instant};

use texmath::{DrawItem, Font, MathBox, Node, NodeKind};
use texpaint::{BoxGlyphs, GlyphSource, Path, Rasterizer, Transform, render};

/// Deterministic pseudo-random numbers (linear congruential).
struct Lcg(u64);

impl Lcg {
    /// A number in `[0, 1)`. Example: `Lcg(1).unit()` -> `0.x`.
    fn unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// An integer in `[0, n)`. Example: `range(3)` -> `0..3`.
    fn range(&mut self, n: u32) -> u32 {
        (self.unit() * n as f64) as u32
    }
}

const PT: i32 = 65536;

/// A glyph-like outline in font units: a wavy outer contour of 12
/// cubics and a counter-wound inner one of 8 (like an `o` or `@`).
fn glyph_path(rng: &mut Lcg) -> Path {
    let mut p = Path::new();
    for (n, radius, dir) in [(12usize, 450.0f64, 1.0f64), (8, 220.0, -1.0)] {
        let pts: Vec<(f64, f64)> = (0..n)
            .map(|i| {
                let a = dir * i as f64 * std::f64::consts::TAU / n as f64;
                let r = radius * (0.85 + 0.3 * rng.unit());
                (500.0 + r * a.cos(), 400.0 + r * a.sin())
            })
            .collect();
        p.move_to(pts[0].0 as f32, pts[0].1 as f32);
        for i in 0..n {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            // Control points bulge outwards from the chord.
            let (mx, my) = ((a.0 + b.0) / 2.0 - 500.0, (a.1 + b.1) / 2.0 - 400.0);
            let k = 0.25;
            p.cubic_to(
                (a.0 + (b.0 - a.0) / 3.0 + k * mx) as f32,
                (a.1 + (b.1 - a.1) / 3.0 + k * my) as f32,
                (a.0 + 2.0 * (b.0 - a.0) / 3.0 + k * mx) as f32,
                (a.1 + 2.0 * (b.1 - a.1) / 3.0 + k * my) as f32,
                b.0 as f32,
                b.1 as f32,
            );
        }
    }
    p
}

/// Median and maximum of durations. Example: `[1, 3, 2]` -> `(2, 3)`.
fn p50_max(mut v: Vec<Duration>) -> (Duration, Duration) {
    v.sort();
    (v[v.len() / 2], v[v.len() - 1])
}

#[test]
#[cfg(not(debug_assertions))]
fn glyph_sized_paths_rasterize_under_20us() {
    let mut rng = Lcg(3);
    let paths: Vec<Path> = (0..1000).map(|_| glyph_path(&mut rng)).collect();
    let mut best = Duration::MAX;
    let mut ink = 0u64;
    for _ in 0..5 {
        let t = Instant::now();
        for (i, p) in paths.iter().enumerate() {
            // 1000 units -> 30 px, at a fractional offset; own image each.
            let off = (i % 7) as f32 * 0.13;
            let tr = Transform::glyph(0.03, off, 30.0 - 3.0 + off);
            let mut r = Rasterizer::new(31, 31);
            r.fill_path(p, &tr, texpaint::DEFAULT_TOLERANCE);
            ink += r.alpha().iter().map(|&a| a as u64).sum::<u64>();
        }
        best = best.min(t.elapsed());
    }
    let per_glyph = best.as_secs_f64() * 1e6 / paths.len() as f64;
    eprintln!("glyph raster: {per_glyph:.2} µs/glyph (20 cubics, 30×30 px, best of 5)");
    assert!(ink > 0);
    assert!(per_glyph < 20.0, "{per_glyph:.2} µs/glyph");
}

/// Three fonts at 10, 7 and 5 pt (text, script, scriptscript).
fn fonts() -> Vec<Font> {
    [("cmmi10", 10), ("cmmi7", 7), ("cmmi5", 5)]
        .iter()
        .map(|&(n, s)| Font {
            name: n.into(),
            design_size: s * PT,
            size: s * PT,
        })
        .collect()
}

/// 669 formulas shaped like the corpus: 3–60 glyphs, scripts raised and
/// lowered at smaller sizes, a fraction bar in every third formula,
/// two-line displays in every fifth.
fn synthetic_corpus() -> Vec<Vec<DrawItem>> {
    let mut rng = Lcg(669);
    (0..669)
        .map(|i| {
            let glyphs = 3 + (rng.unit().powi(2) * 57.0) as u32;
            let mut items = Vec::new();
            let mut x = 0i32;
            for g in 0..glyphs {
                let font = [0, 0, 0, 1, 1, 2][rng.range(6) as usize];
                let y = match font {
                    0 if i % 5 == 0 && g > glyphs / 2 => 14 * PT,
                    0 => 0,
                    1 => -3 * PT,
                    _ => 2 * PT,
                };
                items.push(DrawItem::Glyph {
                    x,
                    y,
                    font,
                    code: rng.range(128) as u8,
                });
                x += (3 + rng.range(5) as i32) * PT * [10, 7, 5][font] / 10;
            }
            if i % 3 == 0 {
                items.push(DrawItem::Rule {
                    x: 0,
                    y: -(5 * PT / 2),
                    width: x,
                    height: PT * 2 / 5,
                });
            }
            items
        })
        .collect()
}

/// Boxes for every code of the three fonts: widths 3–8 pt, heights up to
/// 7 pt, depths up to 2 pt (at 10 pt).
fn boxes() -> BoxGlyphs {
    let mut rng = Lcg(5);
    let mut g = BoxGlyphs::new();
    for f in fonts() {
        for code in 0..=255u8 {
            let u = f.size / 10;
            g.insert(
                &f,
                code,
                (3 + rng.range(6) as i32) * u,
                (2 + rng.range(6) as i32) * u,
                rng.range(3) as i32 * u,
            );
        }
    }
    g
}

/// The 20-cubic glyph for every character (informative run).
struct WavyGlyphs(Vec<Path>);

impl GlyphSource for WavyGlyphs {
    /// The same family of outlines for every font. Example: code 3 -> path 3.
    fn outline(&self, _font: &Font, code: u8) -> Option<Path> {
        Some(self.0[code as usize % self.0.len()].clone())
    }
}

/// Per-formula render times (best of 3 runs each) and total pixels.
fn time_corpus(corpus: &[Vec<DrawItem>], src: &impl GlyphSource) -> (Vec<Duration>, u64) {
    // The box only carries the fonts here (no specials: one layer).
    let b = MathBox {
        root: Node {
            kind: NodeKind::HBox,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            depth: 0,
            children: Vec::new(),
        },
        fonts: fonts(),
        specials: Vec::new(),
    };
    let px_per_sp = 2.8 / PT as f64;
    let mut times = Vec::new();
    let mut pixels = 0u64;
    for draw in corpus {
        let mut best = Duration::MAX;
        let mut area = 0u64;
        for _ in 0..3 {
            let t = Instant::now();
            let p = render(draw, &b, src, px_per_sp, 1 << 24).unwrap();
            let c = &p.layers[0].coverage;
            best = best.min(t.elapsed());
            area = c.width as u64 * c.height as u64;
        }
        pixels += area;
        times.push(best);
    }
    (times, pixels)
}

#[test]
#[cfg(not(debug_assertions))]
fn synthetic_corpus_renders_p50_under_300us() {
    let corpus = synthetic_corpus();
    let (times, pixels) = time_corpus(&corpus, &boxes());
    let (p50, max) = p50_max(times);
    eprintln!(
        "box glyphs: 669 formulas p50 {:.1} µs, max {:.1} µs, {} px/formula avg",
        p50.as_secs_f64() * 1e6,
        max.as_secs_f64() * 1e6,
        pixels / corpus.len() as u64
    );
    let mut rng = Lcg(9);
    let wavy = WavyGlyphs((0..32).map(|_| glyph_path(&mut rng)).collect());
    let (times, _) = time_corpus(&corpus, &wavy);
    let (p50w, maxw) = p50_max(times);
    eprintln!(
        "20-cubic glyphs: 669 formulas p50 {:.1} µs, max {:.1} µs (not gated)",
        p50w.as_secs_f64() * 1e6,
        maxw.as_secs_f64() * 1e6
    );
    assert!(p50 < Duration::from_micros(300), "p50 {p50:?}");
}
