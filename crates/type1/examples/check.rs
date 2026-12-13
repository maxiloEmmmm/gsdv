//! Acceptance driver for the type1 crate (tests/e2e/third_party/type1_amsfonts.sh).
//!
//! ```text
//! check verify --pfb DIR... --afm DIR... --tfm DIR... [--reference FILE]  every glyph vs AFM, TFM, fontTools
//! check bounds FILE...                                  advance and exact bbox per glyph
//! check dump FILE GLYPH                                 decoded charstring and outline
//! check golden --cmr10 PFB --cmr10-afm AFM              spec vectors: eexec, §6.6 "C", §8.3 flex, seac
//! check fuzz FILE... [--rounds N]                       truncated / corrupted fonts must not panic
//! ```
//! Each prints a report and exits 1 on any failure.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use type1::{BBox, Font, Glyph, Segment, eexec};

/// Dispatches the subcommand.
/// Example: `check golden --cmr10 cmr10.pfb --cmr10-afm cmr10.afm` -> "golden: ok", exit 0.
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ok = match args.first().map(String::as_str) {
        Some("verify") => verify(&Opts::parse(&args[1..])),
        Some("golden") => golden(&Opts::parse(&args[1..])),
        Some("fuzz") => fuzz(&Opts::parse(&args[1..])),
        Some("bounds") => bounds(&Opts::parse(&args[1..])),
        Some("dump") => dump(&Opts::parse(&args[1..])),
        _ => {
            eprintln!("usage: check verify|golden|fuzz ...");
            false
        }
    };
    std::process::exit(if ok { 0 } else { 1 });
}

/// Command-line options: `--key value` pairs (repeatable) and plain words.
struct Opts {
    /// Values per `--key`.
    named: HashMap<String, Vec<String>>,
    /// Arguments without a key.
    plain: Vec<String>,
}

impl Opts {
    /// Splits `--key value` pairs from plain words.
    /// Example: `["--pfb", "a", "b"]` -> named pfb=[a], plain=[b].
    fn parse(args: &[String]) -> Opts {
        let mut o = Opts {
            named: HashMap::new(),
            plain: Vec::new(),
        };
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.strip_prefix("--") {
                Some(k) => o
                    .named
                    .entry(k.to_string())
                    .or_default()
                    .extend(it.next().cloned()),
                None => o.plain.push(a.clone()),
            }
        }
        o
    }

    /// All values of `--key`.
    /// Example: `--tfm a --tfm b` -> `[a, b]`.
    fn all(&self, key: &str) -> &[String] {
        self.named.get(key).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The single value of `--key`.
    /// Example: `--rounds 50` -> `Some("50")`.
    fn one(&self, key: &str) -> Option<&str> {
        self.all(key).first().map(String::as_str)
    }
}

/// One `C ... ;` line of an AFM file.
struct AfmChar {
    /// `C` code, -1 for unencoded.
    code: i32,
    /// `WX` advance.
    wx: f64,
    /// `N` glyph name.
    name: String,
    /// `B llx lly urx ury`.
    bbox: [f64; 4],
}

/// Reads the CharMetrics of an AFM file.
/// Example: `C 40 ; WX 388 ; N parenleft ; B 99 -250 331 750 ;` -> code 40, wx 388, ...
fn read_afm(path: &Path) -> Vec<AfmChar> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut out = Vec::new();
    for line in text.lines().filter(|l| l.starts_with("C ")) {
        let mut c = AfmChar {
            code: -1,
            wx: 0.0,
            name: String::new(),
            bbox: [0.0; 4],
        };
        for field in line.split(';').map(str::trim) {
            let mut w = field.split_whitespace();
            match w.next() {
                Some("C") => c.code = w.next().and_then(|v| v.parse().ok()).unwrap_or(-1),
                Some("WX") => c.wx = w.next().and_then(|v| v.parse().ok()).unwrap_or(0.0),
                Some("N") => c.name = w.next().unwrap_or("").to_string(),
                Some("B") => {
                    for (k, v) in w.take(4).enumerate() {
                        c.bbox[k] = v.parse().unwrap_or(0.0);
                    }
                }
                _ => {}
            }
        }
        out.push(c);
    }
    out
}

/// TFM widths in design-size units ×1000, per code, read with TFtoPL's
/// loader (tftopl.web §20-§24): `width(c)` is a fix_word, 2^20 = 1.
/// Example: cmr10.tfm -> code 40 -> 388.89.
fn read_tfm(path: &Path) -> Option<HashMap<u8, f64>> {
    let bytes = std::fs::read(path).ok()?;
    let mut g = texware::tftopl::globals::Globals::new("", "");
    g.tfm_file = texware::pascal_io::ByteFile::from_bytes(bytes);
    if !g.organize() {
        return None;
    }
    let mut out = HashMap::new();
    for c in g.bc..=g.ec {
        if g.nonexistent(c) {
            continue;
        }
        let a = g.width(c);
        let fix = (g.tfm[a] << 24) | (g.tfm[a + 1] << 16) | (g.tfm[a + 2] << 8) | g.tfm[a + 3];
        out.insert(c as u8, fix as f64 / (1u32 << 20) as f64 * 1000.0);
    }
    Some(out)
}

/// Every file with extension `ext` under the directories, by file stem.
/// Example: `files(["fonts/afm"], "afm")["cmr10"]` -> `fonts/afm/.../cmr10.afm`.
fn files(dirs: &[String], ext: &str) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut todo: Vec<PathBuf> = dirs.iter().map(PathBuf::from).collect();
    while let Some(d) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if p.extension().is_some_and(|x| x == ext) {
                let stem = p
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                out.push((stem, p));
            }
        }
    }
    out.sort();
    out
}

/// The TFM name TeX uses for a pfb (latxfont.map: `lcircle10 <lcircle1.pfb`).
/// Example: `tfm_name("lcircle1")` -> `"lcircle10"`; `tfm_name("cmr10")` -> `"cmr10"`.
fn tfm_name(pfb: &str) -> String {
    match pfb {
        "lcircle1" => "lcircle10".into(),
        "lcirclew" => "lcirclew10".into(),
        _ => pfb.into(),
    }
}

/// How one AFM number compares with the exact value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fit {
    /// Equal.
    Exact,
    /// Exact value is not an integer and AFM rounds it outward (floor for
    /// a minimum, ceiling for a maximum), as a bounding box must.
    Rounded,
    /// Anything else.
    Mismatch,
}

/// Compares an exact value with the AFM integer; `max` selects the
/// outward rounding direction (advances, `None`: either neighbour).
/// Example: `fit(388.0, 388.0, None)` -> Exact; `fit(875.7, 876.0, Some(true))` -> Rounded;
/// `fit(875.7, 875.0, Some(true))` -> Mismatch.
fn fit(exact: f64, afm: f64, max: Option<bool>) -> Fit {
    let outward = match max {
        Some(true) => afm == exact.ceil(),
        Some(false) => afm == exact.floor(),
        None => afm == exact.ceil() || afm == exact.floor(),
    };
    if exact == afm {
        Fit::Exact
    } else if exact.fract() != 0.0 && outward {
        Fit::Rounded
    } else {
        Fit::Mismatch
    }
}

/// Reference outlines from an independent Type 1 interpreter
/// (tests/e2e/third_party/type1_bounds.py, fontTools): per `font/glyph`,
/// `([advance, xmin, ymin, xmax, ymax], path)`.
/// Example: line `cmr10 A 750 32.000000 0.000000 717.000000 716.000000 M...;Z` -> key `cmr10/A`.
fn read_reference(path: Option<&str>) -> HashMap<String, ([f64; 5], String)> {
    let text = path
        .map(|p| std::fs::read_to_string(p).unwrap_or_default())
        .unwrap_or_default();
    let mut out = HashMap::new();
    for line in text.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        if w.len() == 8 {
            let v: Vec<f64> = w[2..7].iter().filter_map(|x| x.parse().ok()).collect();
            if v.len() == 5 {
                out.insert(
                    format!("{}/{}", w[0], w[1]),
                    ([v[0], v[1], v[2], v[3], v[4]], drop_empty_subpaths(w[7])),
                );
            }
        }
    }
    out
}

/// Removes subpaths that are a lone `M` closed at once: fontTools records an
/// `rmoveto closepath` pair, type1 drops it (it encloses nothing, so fill and
/// bbox are the same).
/// Example: `M1,1;L2,2;Z;M5,5;Z` -> `M1,1;L2,2;Z`; `M5,5;Z` -> `-`.
fn drop_empty_subpaths(path: &str) -> String {
    let t: Vec<&str> = path.split(';').collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < t.len() {
        if t[i].starts_with('M') && t.get(i + 1) == Some(&"Z") {
            i += 2;
            continue;
        }
        out.push(t[i]);
        i += 1;
    }
    if out.is_empty() {
        "-".to_string()
    } else {
        out.join(";")
    }
}

/// The outline in the reference's path notation (3 decimals, `Z` per contour).
/// Example: a triangle -> `M0.000,0.000;L10.000,0.000;L0.000,10.000;Z`; empty -> `-`.
fn path_string(g: &Glyph) -> String {
    let p = |p: &type1::Point| format!("{:.3},{:.3}", p.x, p.y);
    let mut out = Vec::new();
    for c in &g.outline.contours {
        out.push(format!("M{}", p(&c.start)));
        for s in &c.segments {
            out.push(match s {
                Segment::Line(a) => format!("L{}", p(a)),
                Segment::Cubic(a, b, e) => format!("C{},{},{}", p(a), p(b), p(e)),
            });
        }
        out.push("Z".to_string());
    }
    if out.is_empty() {
        "-".to_string()
    } else {
        out.join(";")
    }
}

/// One glyph as `bounds` prints it: advance and bbox (zeros when empty).
/// Example: cmr10 `A` -> `[750, 32, 0, 717, 716]`.
fn metrics(g: &Glyph) -> [f64; 5] {
    let b = g
        .outline
        .bbox()
        .map(|b| [b.x_min, b.y_min, b.x_max, b.y_max])
        .unwrap_or([0.0; 4]);
    [g.advance, b[0], b[1], b[2], b[3]]
}

/// Opcode sequence of a decrypted charstring with the number pushed just
/// before each command (black book §6.2, §6.3); escapes are 256 + byte.
/// Example: `8B 8B 15` (0 0 rmoveto) -> `[(Some(0), 21)]`.
fn ops(cs: &[u8]) -> Vec<(Option<i32>, u16)> {
    let (mut out, mut i, mut last) = (Vec::new(), 0, None);
    while i < cs.len() {
        let v = cs[i];
        i += 1;
        match v {
            32..=246 => last = Some(v as i32 - 139),
            247..=250 => {
                last = cs.get(i).map(|&w| (v as i32 - 247) * 256 + w as i32 + 108);
                i += 1;
            }
            251..=254 => {
                last = cs.get(i).map(|&w| -(v as i32 - 251) * 256 - w as i32 - 108);
                i += 1;
            }
            255 => {
                last = cs
                    .get(i..i + 4)
                    .map(|b| i32::from_be_bytes([b[0], b[1], b[2], b[3]]));
                i += 4;
            }
            12 => {
                out.push((last, 256 + *cs.get(i).unwrap_or(&0) as u16));
                i += 1;
            }
            _ => out.push((last, v as u16)),
        }
    }
    out
}

/// Counters of the verify run.
#[derive(Default)]
struct Tally {
    /// Fonts parsed.
    fonts: usize,
    /// Fonts with an AFM.
    fonts_afm: usize,
    /// Fonts with a TFM.
    fonts_tfm: usize,
    /// CharStrings glyphs interpreted.
    glyphs: usize,
    /// AFM `C` lines checked against the Encoding.
    afm_codes: usize,
    /// Distinct AFM glyphs compared (bbox and advance).
    afm_glyphs: usize,
    /// TFM characters compared.
    tfm_chars: usize,
    /// bbox numbers equal to AFM.
    bbox_exact: usize,
    /// bbox numbers that the AFM rounds outward.
    bbox_rounded: usize,
    /// Glyphs compared with the reference interpreter, and disagreements.
    reference: (usize, usize),
    /// Glyphs whose charstring uses flex (`1 callsubr`).
    flex: usize,
    /// Glyphs with hint replacement (`3 callothersubr`).
    hintrep: usize,
    /// Glyphs with `seac`.
    seac: usize,
    /// Glyphs with `div`.
    div: usize,
    /// Largest |advance - TFM width×1000| among the characters within 1.
    tfm_max_diff: f64,
    /// Failures, one line each.
    failures: Vec<String>,
    /// AFM values that differ from the outline while the reference interpreter agrees with type1.
    afm_stale: Vec<String>,
    /// TFM widths that differ from hsbw while the font's own AFM WX equals hsbw.
    tfm_data: Vec<String>,
    /// Other notes (TFM codes without glyphs).
    notes: Vec<String>,
    /// Seconds spent interpreting glyphs, and glyphs interpreted, in timing rounds.
    timing: (f64, usize),
}

/// Prints a labelled list, at most `max` lines.
/// Example: `list("note", &["a".into()], 40)` -> `note: a`.
fn list(label: &str, v: &[String], max: usize) {
    for n in v.iter().take(max) {
        println!("{label}: {n}");
    }
    if v.len() > max {
        println!("{label}: ... {} more", v.len() - max);
    }
}

/// `verify`: every pfb under `--pfb` against its AFM (`--afm`), TFM
/// (`--tfm`) and, with `--reference`, an independent interpreter's output.
/// Example: amsfonts -> "fonts parsed 146/146 ... failures 0".
fn verify(o: &Opts) -> bool {
    let afms: HashMap<String, PathBuf> = files(o.all("afm"), "afm").into_iter().collect();
    let mut tfms: HashMap<String, PathBuf> = HashMap::new();
    for (stem, p) in files(o.all("tfm"), "tfm") {
        tfms.entry(stem).or_insert(p);
    }
    let reference = read_reference(o.one("reference"));
    let mut t = Tally::default();
    let pfbs = files(o.all("pfb"), "pfb");
    for (stem, path) in &pfbs {
        let data = std::fs::read(path).unwrap_or_default();
        let font = match Font::parse(&data) {
            Ok(f) => f,
            Err(e) => {
                t.failures.push(format!("{stem}: parse: {e}"));
                continue;
            }
        };
        t.fonts += 1;
        verify_font(
            stem,
            &font,
            afms.get(stem),
            tfms.get(&tfm_name(stem)),
            &reference,
            &mut t,
        );
    }
    if o.one("reference").is_some() && t.reference.0 != t.glyphs {
        t.failures.push(format!(
            "reference covers {} of {} glyphs",
            t.reference.0, t.glyphs
        ));
    }
    println!("fonts parsed      {}/{}", t.fonts, pfbs.len());
    println!(
        "glyphs            {} (every CharStrings entry interpreted)",
        t.glyphs
    );
    println!(
        "reference         {} glyphs compared with fontTools, {} disagree",
        t.reference.0, t.reference.1
    );
    println!(
        "AFM               {} fonts, {} glyphs, {} codes; bbox numbers exact {}, rounded outward {}",
        t.fonts_afm, t.afm_glyphs, t.afm_codes, t.bbox_exact, t.bbox_rounded
    );
    println!(
        "AFM stale         {} glyphs differ from their outline while fontTools agrees with type1",
        t.afm_stale.len()
    );
    println!(
        "TFM               {} fonts, {} chars; max |advance - width*1000| = {:.3}; font-data exceptions {}",
        t.fonts_tfm,
        t.tfm_chars,
        t.tfm_max_diff,
        t.tfm_data.len()
    );
    println!(
        "features          flex {} glyphs, hint replacement {}, seac {}, div {}",
        t.flex, t.hintrep, t.seac, t.div
    );
    let (secs, n) = t.timing;
    println!(
        "perf              {:.2} us per glyph outline ({} outlines timed)",
        secs * 1e6 / n.max(1) as f64,
        n
    );
    list("afm-stale", &t.afm_stale, 200);
    list("tfm-data", &t.tfm_data, 50);
    list("note", &t.notes, 40);
    list("FAIL", &t.failures, 200);
    println!("failures          {}", t.failures.len());
    t.failures.is_empty()
}

/// Checks one font: all glyphs interpret, reference agreement, AFM
/// metrics/bboxes/encoding, TFM widths.
/// Example: cmr10 -> 132 glyphs, 0 failures.
fn verify_font(
    stem: &str,
    font: &Font,
    afm: Option<&PathBuf>,
    tfm: Option<&PathBuf>,
    reference: &HashMap<String, ([f64; 5], String)>,
    t: &mut Tally,
) {
    let mut names: Vec<&str> = font.glyph_names().collect();
    names.sort();
    let mut glyphs: HashMap<&str, Glyph> = HashMap::new();
    for &n in &names {
        match font.glyph(n) {
            Ok(g) => {
                if let Some((r, rpath)) = reference.get(&format!("{stem}/{n}")) {
                    // Same advance, same bbox, and the same path point for point.
                    t.reference.0 += 1;
                    let (m, path) = (metrics(&g), path_string(&g));
                    if (0..5).any(|k| (m[k] - r[k]).abs() > 1e-4) || &path != rpath {
                        t.reference.1 += 1;
                        t.failures.push(format!(
                            "{stem}/{n}: type1 {m:?} {path} reference {r:?} {rpath}"
                        ));
                    }
                }
                glyphs.insert(n, g);
            }
            Err(e) => t.failures.push(format!("{stem}/{n}: {e}")),
        }
        let ops = ops(font.charstring(n).unwrap_or_default());
        t.flex += ops.iter().any(|&(a, op)| op == 10 && a == Some(1)) as usize;
        t.hintrep += ops.iter().any(|&(a, op)| op == 272 && a == Some(3)) as usize;
        t.seac += ops.iter().any(|&(_, op)| op == 262) as usize;
        t.div += ops.iter().any(|&(_, op)| op == 268) as usize;
    }
    t.glyphs += names.len();
    // Timing: interpret every glyph again in a few rounds.
    let start = Instant::now();
    for _ in 0..5 {
        for &n in &names {
            std::hint::black_box(font.glyph_by_name(n));
        }
    }
    t.timing.0 += start.elapsed().as_secs_f64();
    t.timing.1 += 5 * names.len();

    let mut afm_wx: HashMap<String, f64> = HashMap::new();
    if let Some(afm) = afm {
        t.fonts_afm += 1;
        for c in read_afm(afm) {
            if c.code >= 0 {
                t.afm_codes += 1;
                if font.encoding(c.code as u8) != Some(c.name.as_str()) {
                    t.failures.push(format!(
                        "{stem}: Encoding[{}] = {:?}, AFM says {}",
                        c.code,
                        font.encoding(c.code as u8),
                        c.name
                    ));
                }
            }
            // AMSFonts 3.01 lists some glyphs twice (duplicate high codes): compare each once.
            if afm_wx.insert(c.name.clone(), c.wx).is_some() {
                continue;
            }
            let Some(g) = glyphs.get(c.name.as_str()) else {
                t.failures
                    .push(format!("{stem}/{}: in AFM, no glyph", c.name));
                continue;
            };
            t.afm_glyphs += 1;
            let m = metrics(g);
            let fits = [
                fit(m[0], c.wx, None),
                fit(m[1], c.bbox[0], Some(false)),
                fit(m[2], c.bbox[1], Some(false)),
                fit(m[3], c.bbox[2], Some(true)),
                fit(m[4], c.bbox[3], Some(true)),
            ];
            t.bbox_exact += fits[1..].iter().filter(|&&f| f == Fit::Exact).count();
            t.bbox_rounded += fits[1..].iter().filter(|&&f| f == Fit::Rounded).count();
            if fits.contains(&Fit::Mismatch) {
                let line = format!(
                    "{stem}/{}: type1 WX {} B {:?}, AFM WX {} B {:?}",
                    c.name,
                    m[0],
                    &m[1..],
                    c.wx,
                    c.bbox
                );
                let r = reference.get(&format!("{stem}/{}", c.name));
                if r.is_some_and(|(r, _)| (0..5).all(|k| (m[k] - r[k]).abs() <= 1e-4)) {
                    t.afm_stale.push(line);
                } else {
                    t.failures.push(line);
                }
            }
        }
    }
    if let Some(widths) = tfm.and_then(|p| read_tfm(p)) {
        t.fonts_tfm += 1;
        let mut codes: Vec<_> = widths.into_iter().collect();
        codes.sort_by_key(|&(c, _)| c);
        for (code, w) in codes {
            let Some(g) = font.encoding(code).and_then(|n| glyphs.get(n)) else {
                t.notes.push(format!(
                    "{stem}: TFM char {code} has no glyph in the Encoding"
                ));
                continue;
            };
            t.tfm_chars += 1;
            let d = (g.advance - w).abs();
            let line = format!(
                "{stem}/{}: hsbw width {} TFM width*1000 {w:.3}",
                g.name, g.advance
            );
            if d <= 1.0 {
                t.tfm_max_diff = t.tfm_max_diff.max(d);
            } else if afm_wx.get(&g.name) == Some(&g.advance) {
                // The font program and its own AFM agree with each other, not with the TFM.
                t.tfm_data.push(line);
            } else {
                t.failures.push(line);
            }
        }
    }
}

/// `bounds FILE...`: advance and exact bbox of every glyph, one line each,
/// in the format of tests/e2e/third_party/type1_bounds.py.
/// Example: `bounds cmr10.pfb` -> `cmr10 A 750 32.000000 0.000000 717.000000 716.000000`, ...
fn bounds(o: &Opts) -> bool {
    let mut ok = true;
    for file in &o.plain {
        let stem = Path::new(file)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let Ok(font) = Font::parse(&std::fs::read(file).unwrap_or_default()) else {
            println!("{stem} PARSE-ERROR");
            ok = false;
            continue;
        };
        let mut names: Vec<&str> = font.glyph_names().collect();
        names.sort();
        for n in names {
            match font.glyph(n) {
                Ok(g) => {
                    let m = metrics(&g);
                    println!(
                        "{stem} {n} {} {:.6} {:.6} {:.6} {:.6} {}",
                        m[0],
                        m[1],
                        m[2],
                        m[3],
                        m[4],
                        path_string(&g)
                    );
                }
                Err(e) => {
                    println!("{stem} {n} ERROR {e}");
                    ok = false;
                }
            }
        }
    }
    ok
}

/// `dump FILE GLYPH`: the decoded charstring (number before each command) and the outline.
/// Example: `dump cmr10.pfb parenleft` -> `[(Some(388), 13), ...]` and the contours.
fn dump(o: &Opts) -> bool {
    let (Some(file), Some(name)) = (o.plain.first(), o.plain.get(1)) else {
        return false;
    };
    let Ok(font) = Font::parse(&std::fs::read(file).unwrap_or_default()) else {
        return false;
    };
    println!("{:?}", ops(font.charstring(name).unwrap_or_default()));
    println!("{:#?}", font.glyph(name));
    true
}

/// Encodes a charstring written as text: numbers per §6.2, command names per Appendix 2.
/// Example: `cs("50 800 hsbw")` -> `[0xBD, 0xF9, 0xB4, 0x0D]`.
fn cs(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for w in text.split_whitespace() {
        if let Ok(v) = w.parse::<i32>() {
            match v {
                -107..=107 => out.push((v + 139) as u8),
                108..=1131 => out.extend([((v - 108) / 256 + 247) as u8, ((v - 108) % 256) as u8]),
                -1131..=-108 => {
                    out.extend([((-v - 108) / 256 + 251) as u8, ((-v - 108) % 256) as u8])
                }
                _ => {
                    out.push(255);
                    out.extend(v.to_be_bytes());
                }
            }
            continue;
        }
        let op: &[u8] = match w {
            "hstem" => &[1],
            "vstem" => &[3],
            "vmoveto" => &[4],
            "rlineto" => &[5],
            "hlineto" => &[6],
            "vlineto" => &[7],
            "rrcurveto" => &[8],
            "closepath" => &[9],
            "callsubr" => &[10],
            "return" => &[11],
            "hsbw" => &[13],
            "endchar" => &[14],
            "rmoveto" => &[21],
            "hmoveto" => &[22],
            "vhcurveto" => &[30],
            "hvcurveto" => &[31],
            "dotsection" => &[12, 0],
            "vstem3" => &[12, 1],
            "hstem3" => &[12, 2],
            "seac" => &[12, 6],
            "sbw" => &[12, 7],
            "div" => &[12, 12],
            "callothersubr" => &[12, 16],
            "pop" => &[12, 17],
            "setcurrentpoint" => &[12, 33],
            _ => panic!("unknown charstring word {w}"),
        };
        out.extend_from_slice(op);
    }
    out
}

/// Builds a Type 1 font program around charstrings (§2.3, §2.4 layout):
/// clear text with StandardEncoding, then the Private and CharStrings
/// dictionaries, charstring-encrypted (§7.3, 4 zero bytes) and
/// eexec-encrypted (§7.2) as hex (PFA) or binary inside PFB segments.
/// Example: `synthetic(&[], &[("A", cs)], false)` -> a PFA `Font::parse` accepts.
fn synthetic(subrs: &[Vec<u8>], glyphs: &[(&str, Vec<u8>)], pfb: bool) -> Vec<u8> {
    let enc = |c: &[u8]| eexec::encrypt(&[&[0u8; 4][..], c].concat(), eexec::CHARSTRING_KEY);
    let mut private = b"dup /Private 8 dict dup begin /RD{string currentfile exch readstring pop}executeonly def\n".to_vec();
    private.extend(format!("/ND{{noaccess def}}executeonly def /NP{{noaccess put}}executeonly def\n/Subrs {} array\n", subrs.len()).bytes());
    for (i, s) in subrs.iter().enumerate() {
        let e = enc(s);
        private.extend(format!("dup {i} {} RD ", e.len()).bytes());
        private.extend(e);
        private.extend(b" NP\n");
    }
    private.extend(format!("ND\n2 index /CharStrings {} dict dup begin\n", glyphs.len()).bytes());
    for (n, c) in glyphs {
        let e = enc(c);
        private.extend(format!("/{n} {} RD ", e.len()).bytes());
        private.extend(e);
        private.extend(b" ND\n");
    }
    private.extend(b"end\nend\nreadonly put\nnoaccess put\ndup /FontName get exch definefont pop\nmark currentfile closefile\n");
    // §7.2: binary eexec text must not start with 4 hex digits; pick the random bytes so.
    let mut lead = [0x80u8, 0x81, 0x82, 0x83];
    let cipher = loop {
        let c = eexec::encrypt(&[&lead[..], &private[..]].concat(), eexec::EEXEC_KEY);
        if !c[..4].iter().all(|b| b.is_ascii_hexdigit()) && !c[0].is_ascii_whitespace() {
            break c;
        }
        lead[0] = lead[0].wrapping_add(1);
    };
    let clear = b"%!PS-AdobeFont-1.0: Synthetic 001.000\n11 dict begin\n/FontType 1 def\n/FontMatrix [0.001 0 0 0.001 0 0 ]readonly def\n/FontName /Synthetic def\n/FontBBox {0 -300 1000 1000 }readonly def\n/Encoding StandardEncoding def\ncurrentfile eexec\n";
    let trailer = format!(
        "{}cleartomark\n",
        "0000000000000000000000000000000000000000000000000000000000000000\n".repeat(8)
    );
    if pfb {
        let mut out = Vec::new();
        for (ty, data) in [(1u8, &clear[..]), (2, &cipher[..]), (1, trailer.as_bytes())] {
            out.extend([128, ty]);
            out.extend((data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
        }
        out.extend([128, 3]);
        out
    } else {
        let mut out = clear.to_vec();
        for line in cipher.chunks(32) {
            out.extend(line.iter().flat_map(|b| format!("{b:02x}").into_bytes()));
            out.push(b'\n');
        }
        out.extend(trailer.bytes());
        out
    }
}

/// Decodes ASCII hexadecimal, ignoring white space.
/// Example: `unhex("0a FF")` -> `[10, 255]`.
fn unhex(s: &str) -> Vec<u8> {
    let d: Vec<u8> = s.bytes().filter(u8::is_ascii_hexdigit).collect();
    d.chunks(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap_or("0"), 16).unwrap_or(0))
        .collect()
}

/// A tiny check helper for `golden`: prints and records failures.
struct Golden {
    /// Failures so far.
    failed: usize,
}

impl Golden {
    /// Records one named check.
    /// Example: `g.check("eexec §7.3", true, "")` prints `ok  eexec §7.3`.
    fn check(&mut self, what: &str, ok: bool, detail: impl std::fmt::Display) {
        if ok {
            println!("ok    {what}");
        } else {
            self.failed += 1;
            println!("FAIL  {what}: {detail}");
        }
    }
}

/// Subrs 0-3 exactly as §8.4 prescribes them.
/// Example: `standard_subrs()[1]` -> `0 1 callothersubr return`.
fn standard_subrs() -> Vec<Vec<u8>> {
    vec![
        cs("3 0 callothersubr pop pop setcurrentpoint return"),
        cs("0 1 callothersubr return"),
        cs("0 2 callothersubr return"),
        cs("return"),
    ]
}

/// `golden`: the spec's own vectors and constructions.
/// Example: -> every line `ok`, exit 0.
fn golden(o: &Opts) -> bool {
    let mut g = Golden { failed: 0 };

    // §6.6 / §7.3: the block letter "C".
    let c_text = "50 800 hsbw 0 100 vstem 0 100 hstem 600 100 hstem 0 hmoveto 700 hlineto 100 vlineto -600 hlineto 500 vlineto 600 hlineto 100 vlineto -700 hlineto closepath endchar";
    let c_plain =
        unhex("BDF9B40D8BEF038BEF01F8ECEF018B16F95006EF07FCEC06F88807F8EC06EF07FD5006090E");
    let c_cipher =
        unhex("10BF31704FAB5B1F03F9B68B1F39A66521B1841F1481697F8E12B7F7DDD6E3D7248D965B1CD45E2114");
    g.check(
        "§6.6 charstring encoding of \"C\"",
        cs(c_text) == c_plain,
        format!("{:02X?}", cs(c_text)),
    );
    let enc = eexec::encrypt(
        &[&[0u8; 4][..], &c_plain[..]].concat(),
        eexec::CHARSTRING_KEY,
    );
    g.check(
        "§7.3 charstring encryption (4330, 4 zero bytes)",
        enc == c_cipher,
        format!("{enc:02X?}"),
    );
    let dec = eexec::decrypt(&c_cipher, eexec::CHARSTRING_KEY, 4);
    g.check(
        "§7.3 charstring decryption",
        dec == c_plain,
        format!("{dec:02X?}"),
    );

    // 5015 App. E: "The correct eexec hex code for the beginning of the Symbol font".
    let symbol = "a8686bfddf470dd119f86e1b8e5b290ae7d910e9317a36f6768d8de89e7ed5b8\
                  45166db0e18e3fca77c6e789f2ac61e3ba2248c0c4ccdb4c503448893c2a909c\
                  36546b763088822eb34d1051d0ac662d8098db11f0a527a679e4ac03347df431\
                  9a689d7d65239e8502b5db9aef94cd6cebd07cee5af22db4c8c628a982cdd10";
    let plain = eexec::decrypt_eexec(format!("\r\n{symbol}").as_bytes());
    let text = String::from_utf8_lossy(&plain).into_owned();
    g.check(
        "5015 App. E eexec vector (Symbol) decrypts to the Private dict",
        text.starts_with("dup /Private"),
        format!("{text:?}"),
    );
    println!("      Symbol eexec plaintext: {text:?}");

    // §6.6 "C" through the whole parser and interpreter, PFA (hex eexec) and PFB (binary).
    for pfb in [false, true] {
        let what = if pfb {
            "PFB binary eexec"
        } else {
            "PFA hex eexec"
        };
        match Font::parse(&synthetic(&[], &[("C", c_plain.clone())], pfb)) {
            Ok(f) => {
                let glyph = f.glyph_by_code(b'C');
                let bbox = glyph.as_ref().and_then(|gl| gl.outline.bbox());
                let want = BBox {
                    x_min: 50.0,
                    y_min: 0.0,
                    x_max: 750.0,
                    y_max: 700.0,
                };
                let ok = glyph.as_ref().is_some_and(|gl| {
                    gl.advance == 800.0
                        && gl.outline.contours.len() == 1
                        && gl.outline.contours[0].segments.len() == 7
                }) && bbox == Some(want);
                g.check(
                    &format!("§6.6 \"C\" outline via {what}"),
                    ok,
                    format!("{glyph:?}"),
                );
            }
            Err(e) => g.check(&format!("§6.6 \"C\" via {what}"), false, e),
        }
    }

    // §8.3 flex example, §8.1 hint replacement (Subrs 4 of Example 1) and §8.4 Subrs 0-3.
    let mut subrs = standard_subrs();
    subrs.push(cs("0 26 hstem 674 26 hstem 86 97 vstem return"));
    let flex = cs(
        "0 300 hsbw 100 -10 rmoveto 1 callsubr 50 0 rmoveto 2 callsubr -35 0 rmoveto 2 callsubr 10 10 rmoveto 2 callsubr 25 0 rmoveto 2 callsubr 25 0 rmoveto 2 callsubr 10 -10 rmoveto 2 callsubr 15 0 rmoveto 2 callsubr 50 200 -10 0 callsubr 4 1 3 callothersubr pop callsubr 0 -100 rlineto closepath endchar",
    );
    match Font::parse(&synthetic(&subrs, &[("F", flex)], false)) {
        Ok(f) => {
            let p = |x: f64, y: f64| type1::Point { x, y };
            let want = vec![
                Segment::Cubic(p(115.0, -10.0), p(125.0, 0.0), p(150.0, 0.0)),
                Segment::Cubic(p(175.0, 0.0), p(185.0, -10.0), p(200.0, -10.0)),
                Segment::Line(p(200.0, -110.0)),
            ];
            let gl = f.glyph("F");
            let ok = gl.as_ref().is_ok_and(|gl| {
                gl.outline.contours.len() == 1
                    && gl.outline.contours[0].start == p(100.0, -10.0)
                    && gl.outline.contours[0].segments == want
            });
            g.check("§8.3 flex example -> the two original curves; §8.1 hint replacement keeps the path", ok, format!("{gl:?}"));
        }
        Err(e) => g.check("§8.3 flex font", false, e),
    }

    // seac (§6.4, 5015 App. E): Aacute = A + acute with the sidebearing points offset by (adx, ady).
    let a = cs("10 600 hsbw 0 0 rmoveto 500 hlineto 600 vlineto -500 hlineto closepath endchar");
    let acute =
        cs("30 300 hsbw 0 650 rmoveto 100 hlineto 50 vlineto -100 hlineto closepath endchar");
    let aacute = cs("10 600 hsbw 30 180 200 65 194 seac");
    match Font::parse(&synthetic(
        &[],
        &[("A", a), ("acute", acute), ("Aacute", aacute)],
        true,
    )) {
        Ok(f) => {
            let gl = f.glyph("Aacute");
            let starts: Vec<_> = gl
                .as_ref()
                .map(|gl| {
                    gl.outline
                        .contours
                        .iter()
                        .map(|c| (c.start.x, c.start.y))
                        .collect()
                })
                .unwrap_or_default();
            let bbox = gl.as_ref().ok().and_then(|gl| gl.outline.bbox());
            let ok = gl.as_ref().is_ok_and(|gl| gl.advance == 600.0)
                && starts == [(10.0, 0.0), (190.0, 850.0)]
                && bbox
                    == Some(BBox {
                        x_min: 10.0,
                        y_min: 0.0,
                        x_max: 510.0,
                        y_max: 900.0,
                    });
            g.check(
                "seac: accent sidebearing point = composite's + (adx, ady)",
                ok,
                format!("{gl:?}"),
            );
        }
        Err(e) => g.check("seac font", false, e),
    }

    // cmr10 (AMS): flex builds the cupped serifs (the parentheses use none).
    // `one`'s foot is the flex pair (95,0) -> (257,3) -> (419,0), height 3.
    if let (Some(pfb), Some(afm)) = (o.one("cmr10"), o.one("cmr10-afm")) {
        match Font::parse(&std::fs::read(pfb).unwrap_or_default()) {
            Ok(f) => {
                let afm = read_afm(Path::new(afm));
                let p = |x: f64, y: f64| type1::Point { x, y };
                let foot = [
                    Segment::Cubic(p(130.0, 3.0), p(217.0, 3.0), p(257.0, 3.0)),
                    Segment::Cubic(p(297.0, 3.0), p(384.0, 3.0), p(419.0, 0.0)),
                ];
                for name in ["one", "parenleft"] {
                    let uses_flex = ops(f.charstring(name).unwrap_or_default())
                        .iter()
                        .any(|&(a, op)| op == 10 && a == Some(1));
                    let gl = f.glyph(name);
                    let b = gl
                        .as_ref()
                        .ok()
                        .and_then(|gl| gl.outline.bbox())
                        .map(|b| [b.x_min, b.y_min, b.x_max, b.y_max]);
                    let want = afm.iter().find(|c| c.name == name).map(|c| (c.bbox, c.wx));
                    let metrics_ok = b.is_some()
                        && want.is_some_and(|(wb, wx)| {
                            Some(wb) == b && gl.as_ref().is_ok_and(|gl| gl.advance == wx)
                        });
                    let ok = if name == "one" {
                        let has_foot = gl.as_ref().is_ok_and(|gl| {
                            gl.outline
                                .contours
                                .iter()
                                .any(|c| c.segments.windows(2).any(|w| w == foot))
                        });
                        uses_flex && has_foot && metrics_ok
                    } else {
                        !uses_flex && metrics_ok
                    };
                    g.check(
                        &format!(
                            "cmr10 {name}: flex use {}, bbox/advance = AFM",
                            name == "one"
                        ),
                        ok,
                        format!("flex {uses_flex} {gl:?} afm {want:?}"),
                    );
                }
            }
            Err(e) => g.check("cmr10 parse", false, e),
        }
    }

    println!("golden: {}", if g.failed == 0 { "ok" } else { "FAILED" });
    g.failed == 0
}

/// Small deterministic generator for `fuzz` (64-bit LCG, Knuth MMIX constants).
struct Lcg(u64);

impl Lcg {
    /// The next value below `n` (`n > 0`).
    /// Example: `Lcg(1).below(10)` -> some value in 0..10.
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}

/// What one fuzz case did.
#[derive(Default)]
struct Outcome {
    /// The damaged font still parsed.
    parsed: bool,
    /// Glyphs interpreted without error.
    glyphs_ok: usize,
    /// Glyphs rejected with an error.
    glyphs_err: usize,
}

/// Parses `data` and interprets every glyph; `None` if anything panicked.
/// Example: a 10-byte prefix of cmr10.pfb -> `Some(Outcome { parsed: false, .. })`.
fn survives(data: &[u8]) -> Option<Outcome> {
    std::panic::catch_unwind(|| {
        let mut out = Outcome::default();
        if let Ok(f) = Font::parse(data) {
            out.parsed = true;
            let names: Vec<String> = f.glyph_names().map(String::from).collect();
            for n in names {
                match f.glyph(&n).map(|g| g.outline.bbox()) {
                    Ok(_) => out.glyphs_ok += 1,
                    Err(_) => out.glyphs_err += 1,
                }
            }
            for c in 0..=255u8 {
                let _ = f.glyph_by_code(c);
            }
        }
        out
    })
    .ok()
}

/// `fuzz`: per file, random truncations, random byte changes in the file,
/// and random byte changes in the decrypted program (so charstrings
/// themselves get damaged rather than the whole eexec stream).
/// Example: `fuzz cmr10.pfb --rounds 300` -> "fuzz: 900 cases, 0 panics".
fn fuzz(o: &Opts) -> bool {
    let rounds: usize = o.one("rounds").and_then(|v| v.parse().ok()).unwrap_or(300);
    let mut rng = Lcg(0x5EED);
    let (mut cases, mut panics, mut parsed, mut still_parse) = (0usize, 0usize, 0usize, 0usize);
    // Glyphs of damaged fonts drawn / rejected with an error.
    let mut glyphs = (0usize, 0usize);
    std::panic::set_hook(Box::new(|info| eprintln!("panic: {info}")));
    for file in &o.plain {
        let data = std::fs::read(file).unwrap_or_default();
        // The same font with its eexec part decrypted (§7.2), so the clear-text scan reads it all.
        let program = type1::pfb::program(&data)
            .map(|p| p.into_owned())
            .unwrap_or_default();
        let open = match program.windows(5).position(|w| w == b"eexec") {
            Some(at) => {
                // Up to `closefile`: what follows is the decrypted 512 zeros, i.e. noise.
                let dec = eexec::decrypt_eexec(&program[at + 5..]);
                let end = dec
                    .windows(9)
                    .position(|w| w == b"closefile")
                    .map_or(dec.len(), |p| p + 9);
                [&program[..at], &dec[..end]].concat()
            }
            None => program.clone(),
        };
        if Font::parse(&open).is_ok() {
            parsed += 1;
        }
        for r in 0..rounds {
            let case = match r % 3 {
                0 => data[..rng.below(data.len())].to_vec(),
                1 => {
                    let mut d = data.clone();
                    for _ in 0..1 + rng.below(8) {
                        let i = rng.below(d.len());
                        d[i] = rng.below(256) as u8;
                    }
                    d
                }
                _ => {
                    let mut d = open.clone();
                    for _ in 0..1 + rng.below(4) {
                        let i = rng.below(d.len());
                        d[i] = rng.below(256) as u8;
                    }
                    if r % 6 == 5 {
                        d.truncate(rng.below(d.len()));
                    }
                    d
                }
            };
            cases += 1;
            match survives(&case) {
                Some(out) => {
                    still_parse += out.parsed as usize;
                    glyphs.0 += out.glyphs_ok;
                    glyphs.1 += out.glyphs_err;
                }
                None => {
                    panics += 1;
                    println!("PANIC: {file} round {r}");
                }
            }
        }
    }
    println!(
        "fuzz: {} files ({} decrypted variants parse), {cases} cases ({still_parse} still parse; {} glyphs drawn, {} rejected), {panics} panics",
        o.plain.len(),
        parsed,
        glyphs.0,
        glyphs.1
    );
    panics == 0 && parsed == o.plain.len()
}
