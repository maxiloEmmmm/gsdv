//! How long a board takes: `cargo run -p svgboard --release --example speed`.
//!
//! Boards of 200 and 5000 elements — boxes with Chinese and Latin labels, lines, circles — once with an
//! `id` on every tenth element and once with none.
use std::fmt::Write as _;
use std::time::Instant;
use svgboard::{Options, Scene, diff, load_fonts};

/// A board of `count` elements, everything `shift` further right.
fn board(count: usize, named: bool, shift: usize) -> String {
    let mut svg = "<svg viewBox=\"0 0 1200 800\" font-family=\"sans-serif\">".to_owned();
    for i in 0..count / 4 {
        let (x, y) = (i * 37 % 1100 + shift, i * 53 % 760);
        let id = match named && i % 3 == 0 {
            true => format!(" id=\"n{i}\""),
            false => String::new(),
        };
        let _ = write!(
            svg,
            "<g{id}><rect x=\"{x}\" y=\"{y}\" width=\"90\" height=\"30\" rx=\"6\" fill=\"#dbeafe\" stroke=\"#2563eb\"/>\
             <text x=\"{}\" y=\"{}\" font-size=\"12\">节点 node {i}</text>\
             <path d=\"M{x} {y}q20 40 60 20\" fill=\"none\" stroke=\"#64748b\"/></g>",
            x + 8,
            y + 19
        );
    }
    svg + "</svg>"
}

/// Run `work` five times; the middle time in milliseconds.
fn time<T>(mut work: impl FnMut() -> T) -> f64 {
    let mut times: Vec<f64> = (0..5)
        .map(|_| {
            let start = Instant::now();
            std::hint::black_box(work());
            start.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[2]
}

fn main() {
    let start = Instant::now();
    load_fonts();
    println!(
        "system fonts, once: {:.0} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );
    println!("elements  ids  layers    parse     diff  layers@2x  board@2x   to_svg (ms)");
    for count in [200, 5000] {
        for named in [true, false] {
            let source = board(count, named, 0);
            let options = Options::default();
            let scene = Scene::parse(&source, &options).expect("a board");
            let next = Scene::parse(&board(count, named, 40), &options).expect("a board");
            println!(
                "{count:8} {named:>5} {:7} {:8.1} {:8.2} {:10.1} {:9.1} {:8.1}",
                scene.layers.len(),
                time(|| Scene::parse(&source, &options)),
                time(|| diff(&scene, &next)),
                time(|| (0..scene.layers.len())
                    .filter_map(|i| scene.raster(i, 2.0).ok()?)
                    .count()),
                time(|| scene.raster_board(2.0)),
                time(|| scene.to_svg("b-").len()),
            );
        }
    }
}
