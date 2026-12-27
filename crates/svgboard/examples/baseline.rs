//! Is a board the same on the desktop and in a browser? Draws every board of `examples/boards` and
//! `examples/features` three times — our pixels, a browser on [`Scene::to_svg`], a browser on the
//! source itself — and prints the share of pixels that differ, at 1x and 2x.
//!
//! `cargo run -p svgboard --example baseline -- BROWSER OUT_DIR`, BROWSER being a Chromium that takes
//! `--headless --screenshot`. It runs with a profile of its own inside OUT_DIR. Beside the table each
//! board gets a picture `NAME@SCALE.png`: ours, browser on ours, browser on the source, side by side.
use resvg::tiny_skia::Pixmap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use svgboard::{Options, Scene};

/// A pixel differs when a channel is further apart than this: softer edges are not another picture.
const APART: u8 = 40;
/// Units between boards on the sheet.
const GAP: u32 = 10;

/// One board on the sheet.
struct Case {
    /// File name without its end.
    name: String,
    /// The source, with a namespace.
    source: String,
    /// The parsed board.
    scene: Scene,
    /// Its upper edge on the sheet.
    top: u32,
}

/// The boards of both folders, one under the other.
fn cases() -> Vec<Case> {
    let mut files: Vec<PathBuf> = Vec::new();
    for folder in ["boards", "features"] {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("examples")
            .join(folder);
        let entries = std::fs::read_dir(folder).expect("the boards");
        let mut here: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
        here.sort();
        files.extend(here);
    }
    let mut top = 0;
    let mut cases = Vec::new();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("a source");
        let scene = Scene::parse(&source, &Options::default()).expect("a board");
        for note in &scene.notes {
            println!("{}: {note}", file.display());
        }
        let source = match source.contains("xmlns=") {
            true => source,
            false => source.replacen("<svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"", 1),
        };
        let height = scene.height.ceil() as u32;
        cases.push(Case {
            name: file
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            source,
            scene,
            top,
        });
        top += height + GAP;
    }
    cases
}

/// A page with every board at its place.
fn page(cases: &[Case], ours: bool) -> String {
    let mut page = "<!doctype html><meta charset=utf-8><style>body{margin:0;background:#fff}\
                    div{position:absolute;left:0}svg,img{display:block}</style>"
        .to_owned();
    for (index, case) in cases.iter().enumerate() {
        let _ = write!(page, "<div style=\"top:{}px\">", case.top);
        if ours {
            page.push_str(&case.scene.to_svg(&format!("b{index}-")));
        } else {
            let _ = write!(
                page,
                "<img width={} height={} src=\"{index}.svg\">",
                case.scene.width, case.scene.height
            );
        }
        page.push_str("</div>");
    }
    page
}

/// Start the browser on a page; its picture is at the returned path once it has ended.
fn shoot(
    browser: &str,
    out: &Path,
    name: &str,
    scale: u32,
    size: (u32, u32),
) -> (std::process::Child, PathBuf) {
    let picture = out.join(format!("sheet-{name}@{scale}.png"));
    let child = Command::new(browser)
        .args([
            "--headless",
            "--hide-scrollbars",
            "--disable-gpu",
            "--no-first-run",
        ])
        .args([
            "--allow-file-access-from-files",
            "--virtual-time-budget=5000",
        ])
        .arg(format!(
            "--user-data-dir={}",
            out.join(format!("profile-{name}-{scale}")).display()
        ))
        .arg(format!("--force-device-scale-factor={scale}"))
        .arg(format!("--window-size={},{}", size.0, size.1))
        .arg(format!("--screenshot={}", picture.display()))
        .arg(format!(
            "file://{}",
            out.join(format!("{name}.html")).display()
        ))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("the browser");
    (child, picture)
}

/// Our pixels of a board on white.
fn drawn(scene: &Scene, scale: u32) -> Pixmap {
    let image = scene
        .raster_board(scale as f32)
        .expect("a size")
        .expect("pixels");
    let mut pixmap = Pixmap::new(image.width, image.height).expect("a size");
    for (to, from) in pixmap.data_mut().chunks_mut(4).zip(image.rgba.chunks(4)) {
        for c in 0..4 {
            to[c] = from[c] + (255 - from[3]);
        }
    }
    pixmap
}

/// The part of a sheet a board covers.
fn part(sheet: &Pixmap, top: u32, size: (u32, u32)) -> Pixmap {
    let mut part = Pixmap::new(size.0, size.1).expect("a size");
    let row = size.0 as usize * 4;
    for y in 0..size.1.min(sheet.height().saturating_sub(top)) {
        let from = ((top + y) * sheet.width() * 4) as usize;
        let to = y as usize * row;
        part.data_mut()[to..to + row].copy_from_slice(&sheet.data()[from..from + row]);
    }
    part
}

/// Percent of pixels that differ.
fn apart(a: &Pixmap, b: &Pixmap) -> f64 {
    let pairs = a.data().chunks(4).zip(b.data().chunks(4));
    let differ = pairs.filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > APART));
    differ.count() as f64 * 100.0 / f64::from(a.width() * a.height())
}

/// Three pictures side by side.
fn beside(pictures: [&Pixmap; 3], path: &Path) {
    let (width, height) = (pictures[0].width(), pictures[0].height());
    let mut all = Pixmap::new(width * 3 + 20, height).expect("a size");
    all.fill(resvg::tiny_skia::Color::BLACK);
    for (index, picture) in pictures.into_iter().enumerate() {
        let x = index as i32 * (width as i32 + 10);
        let paint = resvg::tiny_skia::PixmapPaint::default();
        all.draw_pixmap(x, 0, picture.as_ref(), &paint, Default::default(), None);
    }
    all.save_png(path).expect("a PNG");
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let browser = arguments.next().expect("a browser");
    let out = PathBuf::from(arguments.next().expect("an output folder"));
    std::fs::create_dir_all(&out).expect("the output folder");
    let out = out.canonicalize().expect("the output folder");
    let cases = cases();
    let width = cases
        .iter()
        .map(|c| c.scene.width.ceil() as u32)
        .max()
        .unwrap_or(1);
    let height = cases
        .last()
        .map_or(1, |c| c.top + c.scene.height.ceil() as u32);
    for (index, case) in cases.iter().enumerate() {
        std::fs::write(out.join(format!("{index}.svg")), &case.source).expect("a file");
    }
    std::fs::write(out.join("ours.html"), page(&cases, true)).expect("a file");
    std::fs::write(out.join("source.html"), page(&cases, false)).expect("a file");
    println!(
        "{:14} {:>5} {:>15} {:>17}",
        "board", "scale", "browser on ours", "browser on source"
    );
    for scale in [1, 2] {
        let shots = ["ours", "source"].map(|n| shoot(&browser, &out, n, scale, (width, height)));
        let sheets = shots.map(|(mut child, path)| {
            child.wait().expect("the browser");
            Pixmap::load_png(path).expect("the browser's picture")
        });
        for case in &cases {
            let ours = drawn(&case.scene, scale);
            let size = (ours.width(), ours.height());
            let [normal, source] =
                [&sheets[0], &sheets[1]].map(|s| part(s, case.top * scale, size));
            println!(
                "{:14} {scale:>4}x {:>14.2}% {:>16.2}%",
                case.name,
                apart(&ours, &normal),
                apart(&ours, &source)
            );
            beside(
                [&ours, &normal, &source],
                &out.join(format!("{}@{scale}.png", case.name)),
            );
        }
    }
}
