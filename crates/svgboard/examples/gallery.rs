//! Draw boards to PNG files, on white, with the notes an agent would get.
//!
//! `cargo run -p svgboard --example gallery -- OUT_DIR [SCALE] [FILE.svg …]`; without files all of
//! `examples/boards`. Example: `-- /tmp/boards 2` -> /tmp/boards/ui.png …
use std::path::{Path, PathBuf};
use svgboard::{Image, Options, Scene};

/// The `.svg` files of a folder beside this example, by name.
fn files(folder: &str) -> Vec<PathBuf> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples")
        .join(folder);
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|end| end == "svg"))
        .collect();
    files.sort();
    files
}

/// Put the layers together on white paper, as a host does.
fn compose(scene: &Scene, scale: f32) -> Image {
    let (width, height) = (
        (scene.width * scale).round() as u32,
        (scene.height * scale).round() as u32,
    );
    let mut rgba = vec![255u8; (width * height * 4) as usize];
    for (index, layer) in scene.layers.iter().enumerate() {
        let Ok(Some(image)) = scene.raster(index, scale) else {
            continue;
        };
        for y in 0..image.height as i32 {
            let row = y + image.y;
            if row < 0 || row >= height as i32 {
                continue;
            }
            for x in 0..image.width as i32 {
                let column = x + image.x;
                if column < 0 || column >= width as i32 {
                    continue;
                }
                let from = ((y as u32 * image.width + x as u32) * 4) as usize;
                let to = ((row as u32 * width + column as u32) * 4) as usize;
                let cover = f32::from(image.rgba[from + 3]) / 255.0 * layer.opacity;
                for c in 0..3 {
                    let over = f32::from(image.rgba[from + c]) * layer.opacity;
                    let under = f32::from(rgba[to + c]) * (1.0 - cover);
                    rgba[to + c] = (over + under).round().min(255.0) as u8;
                }
            }
        }
    }
    Image {
        x: 0,
        y: 0,
        width,
        height,
        rgba,
    }
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let out = PathBuf::from(arguments.next().expect("an output folder"));
    let scale: f32 = arguments
        .next()
        .map_or(1.0, |s| s.parse().expect("a scale"));
    let named: Vec<PathBuf> = arguments.map(PathBuf::from).collect();
    let files = if named.is_empty() {
        files("boards")
    } else {
        named
    };
    std::fs::create_dir_all(&out).expect("the output folder");
    for file in files {
        let name = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let source = std::fs::read_to_string(&file).expect("the source");
        let scene = match Scene::parse(&source, &Options::default()) {
            Ok(scene) => scene,
            Err(error) => {
                println!("{name}: {error}");
                continue;
            }
        };
        let image = compose(&scene, scale);
        let mut pixmap = resvg::tiny_skia::Pixmap::new(image.width, image.height).expect("a size");
        pixmap.data_mut().copy_from_slice(&image.rgba);
        pixmap
            .save_png(out.join(format!("{name}.png")))
            .expect("a PNG");
        let ids: Vec<String> = scene
            .layers
            .iter()
            .map(|l| format!("{}/{}", l.id, l.part))
            .collect();
        println!("{name}: {}×{} layers {ids:?}", scene.width, scene.height);
        for note in &scene.notes {
            println!("  {note}");
        }
    }
}
