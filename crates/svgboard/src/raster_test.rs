use crate::raster::MAX_PIXELS;
use crate::{Image, Options, RasterError, Scene};

/// A 100×100 board with this inside.
pub(crate) fn board(inside: &str) -> Scene {
    let source = format!(r#"<svg viewBox="0 0 100 100">{inside}</svg>"#);
    Scene::parse(&source, &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

/// How much is drawn at a pixel of the board, 0 to 255; outside the image 0.
pub(crate) fn ink(image: &Image, x: i32, y: i32) -> u8 {
    let (x, y) = (x - image.x, y - image.y);
    if x < 0 || y < 0 || x >= image.width as i32 || y >= image.height as i32 {
        return 0;
    }
    image.rgba[(y as usize * image.width as usize + x as usize) * 4 + 3]
}

/// The boards of `examples`, by name.
pub(crate) fn samples() -> Vec<(String, String)> {
    let mut samples = Vec::new();
    for folder in ["boards", "features"] {
        let folder = format!("{}/examples/{folder}", env!("CARGO_MANIFEST_DIR"));
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            samples.push((name, std::fs::read_to_string(path).unwrap()));
        }
    }
    samples.sort();
    samples
}

/// The layers put together as a host does, on nothing.
pub(crate) fn compose(scene: &Scene, scale: f32) -> Image {
    let mut all = scene.raster_board(scale).unwrap().unwrap();
    all.rgba.fill(0);
    let (width, height) = (all.width as i32, all.height as i32);
    for (index, layer) in scene.layers.iter().enumerate() {
        let Some(image) = scene.raster(index, scale).unwrap() else {
            continue;
        };
        for (at, pixel) in image.rgba.chunks(4).enumerate() {
            let x = image.x + (at as u32 % image.width) as i32;
            let y = image.y + (at as u32 / image.width) as i32;
            if x < 0 || y < 0 || x >= width || y >= height {
                continue;
            }
            let to = (y * width + x) as usize * 4;
            let under = 1.0 - f32::from(pixel[3]) / 255.0 * layer.opacity;
            for (c, value) in pixel.iter().enumerate() {
                let over = f32::from(*value) * layer.opacity;
                all.rgba[to + c] = (over + f32::from(all.rgba[to + c]) * under).round() as u8;
            }
        }
    }
    all
}

#[test]
fn a_layer_comes_where_it_stands_and_without_its_opacity() {
    let scene = board(r#"<circle id="a" cx="50" cy="50" r="10" fill="red" opacity=".5"/>"#);
    let image = scene.raster(0, 2.0).unwrap().unwrap();
    assert_eq!(
        (image.x, image.y, image.width, image.height),
        (79, 79, 42, 42)
    );
    assert_eq!(ink(&image, 100, 100), 255);
    assert_eq!(scene.layers[0].opacity, 0.5);
}

#[test]
fn what_is_larger_than_the_board_is_cut_to_it() {
    let scene = board(r#"<rect id="a" x="-5000" y="-5000" width="20000" height="20000"/>"#);
    let image = scene.raster(0, 1.0).unwrap().unwrap();
    assert_eq!((image.x, image.width), (-1, 102));
}

#[test]
fn a_raster_that_is_too_large_is_refused_and_an_empty_one_is_none() {
    let scene = board(
        r#"<rect id="a" width="100" height="100"/><g id="b"/><rect id="c" x="500" width="9" height="0"/>"#,
    );
    let scale = (MAX_PIXELS as f32).sqrt() / 50.0;
    assert!(matches!(
        scene.raster(0, scale),
        Err(RasterError::TooLarge { .. })
    ));
    assert!(matches!(
        scene.raster_board(scale),
        Err(RasterError::TooLarge { .. })
    ));
    for index in 1..5 {
        assert_eq!(scene.raster(index, 1.0), Ok(None));
    }
    assert_eq!(scene.raster(0, f32::NAN), Ok(None));
}

#[test]
fn pictures_come_only_from_the_resolver() {
    // One red pixel.
    let png = {
        let mut pixmap = resvg::tiny_skia::Pixmap::new(1, 1).unwrap();
        pixmap.fill(resvg::tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        pixmap.encode_png().unwrap()
    };
    let hand = |name: &str| (name == "docs/a.png").then(|| png.clone());
    let source = r#"<svg viewBox="0 0 100 100"><image id="a" href="docs/a.png" width="50" height="50"/>
        <image href="/etc/hosts" width="9" height="9"/><image href="http://x/y.png" width="9" height="9"/></svg>"#;
    let options = Options {
        images: Some(&hand),
        ..Options::default()
    };
    let scene = Scene::parse(source, &options).unwrap();
    assert!(ink(&scene.raster(0, 1.0).unwrap().unwrap(), 25, 25) > 250);
    assert_eq!(
        scene.notes,
        [
            "image /etc/hosts is not available",
            "image http://x/y.png is not available"
        ]
    );
    let bare = Scene::parse(source, &Options::default()).unwrap();
    assert_eq!(bare.notes.len(), 3);
}

/// Sources with something missing or changed must give an error or a board, never a crash.
#[test]
fn a_broken_source_never_crashes() {
    let mut seed = 7u64;
    let mut next = |limit: usize| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) as usize % limit
    };
    let swaps = [
        "-1",
        "0",
        "1e9",
        "NaN",
        "",
        "%",
        "url(#a)",
        "<g>",
        "\"",
        "matrix(0 0 0 0 0 0)",
    ];
    let small = samples()
        .into_iter()
        .filter(|(_, source)| source.len() < 1500);
    for (_, source) in small {
        for _ in 0..12 {
            let mut broken = source.clone();
            for _ in 0..1 + next(3) {
                let from = next(broken.len());
                let to = (from + next(8)).min(broken.len());
                if broken.is_char_boundary(from) && broken.is_char_boundary(to) {
                    broken.replace_range(from..to, swaps[next(swaps.len())]);
                }
            }
            if let Ok(scene) = Scene::parse(&broken, &Options::default()) {
                let _ = scene.raster_board(0.5);
                for index in 0..scene.layers.len() {
                    let _ = scene.raster(index, 0.5);
                }
                let _ = (scene.to_svg("x"), scene.hit(5.0, 5.0));
            }
        }
    }
}
