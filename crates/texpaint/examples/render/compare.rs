//! Comparing a rendered formula with a reference raster
//! (`texpaint_reference.py`), in the reference crop's pixel grid.
//!
//! Both sides are RGB on white. Ink is measured per channel
//! (`255 - value`): black ink has it in all three channels, red ink only
//! in green and blue, white ink nowhere. The coverage-weighted IoU sums
//! `min` and `max` over pixels and channels, so a glyph in the wrong
//! colour scores as badly as a glyph in the wrong place, and for black
//! formulas it is the plain coverage IoU. Masks and bounding boxes use
//! the darkness `255 - min(R, G, B)` (any channel inked).

use std::path::Path;

use texpaint::Painting;

/// An RGB raster with the pixel corner of the TeX reference point.
pub struct Image {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Reference point's pixel corner, x.
    pub rx: i64,
    /// Reference point's pixel corner, y (down).
    pub ry: i64,
    /// `R G B` bytes per pixel, row-major, white background.
    pub rgb: Vec<u8>,
}

/// How one formula compares.
#[derive(Clone, Copy, Debug)]
pub struct Score {
    /// Intersection over union of the darkness masks (1 when both are
    /// empty).
    pub iou: f64,
    /// Coverage-weighted IoU, `Σ min(a, b) / Σ max(a, b)` over all pixels
    /// and channels (1 when both are empty): the overlap measure without
    /// the threshold, so a stroke edge near 50% coverage cannot flip it.
    pub soft_iou: f64,
    /// Largest distance between corresponding edges of the two darkness
    /// bounding boxes in pixels (`i64::MAX` when only one has ink).
    pub bbox_diff: i64,
    /// Mean absolute channel difference over the union's bounding box, 0..1.
    pub mean_diff: f64,
}

/// Composites the layers over white in paint order (`over`, in the
/// sRGB values as the reference renderer blends); colour `None` (the
/// text colour) is black, the reference document's text colour.
/// Example: one red layer -> red ink on white.
pub fn composite(p: &Painting) -> Image {
    let mut bounds: Option<[i64; 4]> = None;
    for l in &p.layers {
        let c = &l.coverage;
        let (x0, y0) = (-(c.origin.0 as i64), -(c.origin.1 as i64));
        let r = [x0, y0, x0 + c.width as i64, y0 + c.height as i64];
        bounds = Some(match bounds {
            Some(b) => [
                b[0].min(r[0]),
                b[1].min(r[1]),
                b[2].max(r[2]),
                b[3].max(r[3]),
            ],
            None => r,
        });
    }
    let [x0, y0, x1, y1] = bounds.unwrap_or([0; 4]);
    let (width, height) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let mut acc = vec![1.0f32; width * height * 3];
    for l in &p.layers {
        let c = &l.coverage;
        let col = l.color.map_or([0.0; 3], |c| [c.r, c.g, c.b]);
        let (ox, oy) = (
            (-(c.origin.0 as i64) - x0) as usize,
            (-(c.origin.1 as i64) - y0) as usize,
        );
        for j in 0..c.height as usize {
            for i in 0..c.width as usize {
                let a = c.alpha[j * c.width as usize + i] as f32 / 255.0;
                let k = ((oy + j) * width + ox + i) * 3;
                for ch in 0..3 {
                    acc[k + ch] = acc[k + ch] * (1.0 - a) + col[ch] * a;
                }
            }
        }
    }
    Image {
        width,
        height,
        rx: -x0,
        ry: -y0,
        rgb: acc.iter().map(|v| (v * 255.0 + 0.5) as u8).collect(),
    }
}

/// Reads a reference PPM with its `# ref RX RY` comment; `None` if absent.
/// Example: `P6\n# ref 84 148\n725 232\n255\n…` -> 725×232, ref (84, 148).
pub fn read_reference(path: &Path) -> Option<Image> {
    let data = std::fs::read(path).ok()?;
    let mut fields = Vec::new();
    let mut pos = 0;
    let (mut rx, mut ry) = (0, 0);
    while fields.len() < 4 {
        let end = pos + data[pos..].iter().position(|&b| b == b'\n')?;
        let line = std::str::from_utf8(&data[pos..end]).ok()?;
        pos = end + 1;
        if let Some(r) = line.strip_prefix("# ref ") {
            let mut it = r.split_whitespace().map(|v| v.parse::<i64>());
            rx = it.next()?.ok()?;
            ry = it.next()?.ok()?;
        } else {
            fields.extend(line.split_whitespace().map(str::to_string));
        }
    }
    let width: usize = fields[1].parse().ok()?;
    let height: usize = fields[2].parse().ok()?;
    let rgb = data.get(pos..pos + width * height * 3)?.to_vec();
    Some(Image {
        width,
        height,
        rx,
        ry,
        rgb,
    })
}

/// Ink per channel of `img` at pixel `(x, y)` of the frame whose
/// reference point is at `(fx, fy)`; outside the image: none.
/// Example: a white pixel -> `[0, 0, 0]`; red -> `[0, 255, 255]`.
fn ink_at(img: &Image, fx: i64, fy: i64, x: i64, y: i64) -> [u8; 3] {
    let (i, j) = (x - fx + img.rx, y - fy + img.ry);
    if i < 0 || j < 0 || i >= img.width as i64 || j >= img.height as i64 {
        return [0; 3];
    }
    let k = (j as usize * img.width + i as usize) * 3;
    [255 - img.rgb[k], 255 - img.rgb[k + 1], 255 - img.rgb[k + 2]]
}

/// Grows a bounding box `[x0, y0, x1, y1]` (inclusive) by a pixel.
/// Example: `None` + `(3, 4)` -> `[3, 4, 3, 4]`.
fn grow(b: &mut Option<[i64; 4]>, x: i64, y: i64) {
    *b = Some(match *b {
        Some([x0, y0, x1, y1]) => [x0.min(x), y0.min(y), x1.max(x), y1.max(y)],
        None => [x, y, x, y],
    });
}

/// Scores `ours` against `r` in `r`'s grid (our pixels outside it count
/// as ours only): masks are pixels with darkness `>= mask_at`, boxes come
/// from pixels with darkness `>= box_at`.
/// Example: identical images -> `iou 1, soft_iou 1, bbox_diff 0, mean_diff 0`.
pub fn score(ours: &Image, r: &Image, mask_at: u8, box_at: u8) -> Score {
    let (fx, fy) = (r.rx, r.ry);
    let (ox0, oy0) = (fx - ours.rx, fy - ours.ry);
    let x0 = ox0.min(0);
    let y0 = oy0.min(0);
    let x1 = (ox0 + ours.width as i64).max(r.width as i64);
    let y1 = (oy0 + ours.height as i64).max(r.height as i64);
    let (mut inter, mut union) = (0u64, 0u64);
    let (mut soft_min, mut soft_max) = (0u64, 0u64);
    let (mut box_ours, mut box_ref) = (None, None);
    let mut both_box: Option<[i64; 4]> = None;
    for y in y0..y1 {
        for x in x0..x1 {
            let a = ink_at(ours, fx, fy, x, y);
            let b = ink_at(r, fx, fy, x, y);
            for ch in 0..3 {
                soft_min += a[ch].min(b[ch]) as u64;
                soft_max += a[ch].max(b[ch]) as u64;
            }
            let (da, db) = (a[0].max(a[1]).max(a[2]), b[0].max(b[1]).max(b[2]));
            let (ma, mb) = (da >= mask_at, db >= mask_at);
            inter += (ma && mb) as u64;
            union += (ma || mb) as u64;
            if da >= box_at {
                grow(&mut box_ours, x, y);
            }
            if db >= box_at {
                grow(&mut box_ref, x, y);
            }
            if da > 0 || db > 0 {
                grow(&mut both_box, x, y);
            }
        }
    }
    let (mut diff_sum, mut diff_n) = (0f64, 0u64);
    if let Some([bx0, by0, bx1, by1]) = both_box {
        for y in by0..=by1 {
            for x in bx0..=bx1 {
                let (a, b) = (ink_at(ours, fx, fy, x, y), ink_at(r, fx, fy, x, y));
                for ch in 0..3 {
                    diff_sum += (a[ch] as f64 - b[ch] as f64).abs() / 255.0;
                }
                diff_n += 3;
            }
        }
    }
    let bbox_diff = match (box_ours, box_ref) {
        (Some(a), Some(b)) => (0..4).map(|k| (a[k] - b[k]).abs()).max().unwrap(),
        (None, None) => 0,
        _ => i64::MAX,
    };
    let ratio = |n: u64, d: u64| if d == 0 { 1.0 } else { n as f64 / d as f64 };
    Score {
        iou: ratio(inter, union),
        soft_iou: ratio(soft_min, soft_max),
        bbox_diff,
        mean_diff: if diff_n == 0 {
            0.0
        } else {
            diff_sum / diff_n as f64
        },
    }
}

/// Writes a comparison image over the reference crop from the darkness:
/// black where both have ink, red where only the reference has, blue
/// where only ours has.
/// Example: `diff.ppm` of a formula drawn 1 px too far right -> red left
/// edges, blue right edges.
pub fn write_diff(path: &Path, ours: &Image, r: &Image) {
    let mut data = format!("P6\n{} {}\n255\n", r.width, r.height).into_bytes();
    for y in 0..r.height as i64 {
        for x in 0..r.width as i64 {
            let a = ink_at(ours, r.rx, r.ry, x, y);
            let b = ink_at(r, r.rx, r.ry, x, y);
            let (da, db) = (a[0].max(a[1]).max(a[2]), b[0].max(b[1]).max(b[2]));
            data.extend([255 - da, 255 - da.max(db), 255 - db]);
        }
    }
    std::fs::write(path, data).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}

/// Writes an image as binary PPM with the reference point in a
/// `# ref X Y` comment (the reference rasters' format).
/// Example: 2×1 white -> `P6 # ref 0 1 2 1 255` + six 255s.
pub fn write_ppm(path: &Path, img: &Image) {
    let mut data = format!(
        "P6\n# ref {} {}\n{} {}\n255\n",
        img.rx, img.ry, img.width, img.height
    )
    .into_bytes();
    data.extend(&img.rgb);
    std::fs::write(path, data).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}
