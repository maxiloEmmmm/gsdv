//! Comparing a formula's coverage with a reference raster
//! (`texpaint_reference.py`): binary ink masks, their IoU, and the ink
//! bounding boxes, in the reference crop's pixel grid.

use std::path::Path;

use texpaint::Coverage;

/// A reference raster: ink per pixel and the pixel corner of the TeX
/// reference point.
pub struct Reference {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// Reference point's pixel corner, x.
    pub rx: i64,
    /// Reference point's pixel corner, y (down).
    pub ry: i64,
    /// Ink 0..=255, row-major.
    pub ink: Vec<u8>,
}

/// How one formula compares.
#[derive(Clone, Copy, Debug)]
pub struct Score {
    /// Intersection over union of the ink masks (1 when both are empty).
    pub iou: f64,
    /// Coverage-weighted IoU, `Σ min(a, b) / Σ max(a, b)` over all pixels
    /// (1 when both are empty): the same overlap measure without the
    /// threshold, so a stroke edge near 50% coverage cannot flip it.
    pub soft_iou: f64,
    /// Largest distance between corresponding edges of the two ink
    /// bounding boxes in pixels (`i64::MAX` when only one has ink).
    pub bbox_diff: i64,
    /// Mean absolute ink difference over the union's bounding box, 0..1.
    pub mean_diff: f64,
}

/// Reads a reference PGM with its `# ref RX RY` comment; `None` if absent.
/// Example: `P5\n# ref 84 148\n725 232\n255\n…` -> 725×232, ref (84, 148).
pub fn read_reference(path: &Path) -> Option<Reference> {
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
    let ink = data.get(pos..pos + width * height)?.to_vec();
    Some(Reference {
        width,
        height,
        rx,
        ry,
        ink,
    })
}

/// Our ink at reference pixel `(x, y)`: the coverage is placed so that
/// its `origin` falls on the reference point. Example: outside -> 0.
fn ours_at(c: &Coverage, r: &Reference, x: i64, y: i64) -> u8 {
    let i = x - r.rx + c.origin.0 as i64;
    let j = y - r.ry + c.origin.1 as i64;
    if i < 0 || j < 0 || i >= c.width as i64 || j >= c.height as i64 {
        return 0;
    }
    c.alpha[j as usize * c.width as usize + i as usize]
}

/// Grows a bounding box `[x0, y0, x1, y1]` (inclusive) by a pixel.
/// Example: `None` + `(3, 4)` -> `[3, 4, 3, 4]`.
fn grow(b: &mut Option<[i64; 4]>, x: i64, y: i64) {
    *b = Some(match *b {
        Some([x0, y0, x1, y1]) => [x0.min(x), y0.min(y), x1.max(x), y1.max(y)],
        None => [x, y, x, y],
    });
}

/// Scores `c` against `r`: masks are pixels with ink `>= mask_at`, boxes
/// are taken from pixels with ink `>= box_at`. Our pixels outside the
/// reference crop count as ours only.
/// Example: identical images -> `iou 1, bbox_diff 0, mean_diff 0`.
pub fn score(c: &Coverage, r: &Reference, mask_at: u8, box_at: u8) -> Score {
    // The grid covering both: the reference crop and our image placed in it.
    let ox0 = r.rx - c.origin.0 as i64;
    let oy0 = r.ry - c.origin.1 as i64;
    let x0 = ox0.min(0);
    let y0 = oy0.min(0);
    let x1 = (ox0 + c.width as i64).max(r.width as i64);
    let y1 = (oy0 + c.height as i64).max(r.height as i64);
    let (mut inter, mut union) = (0u64, 0u64);
    let (mut soft_min, mut soft_max) = (0u64, 0u64);
    let (mut box_ours, mut box_ref) = (None, None);
    let (mut diff_sum, mut diff_n) = (0f64, 0u64);
    let mut both_box: Option<[i64; 4]> = None;
    for y in y0..y1 {
        for x in x0..x1 {
            let a = ours_at(c, r, x, y);
            let b = if x >= 0 && y >= 0 && (x as usize) < r.width && (y as usize) < r.height {
                r.ink[y as usize * r.width + x as usize]
            } else {
                0
            };
            let (ma, mb) = (a >= mask_at, b >= mask_at);
            soft_min += a.min(b) as u64;
            soft_max += a.max(b) as u64;
            inter += (ma && mb) as u64;
            union += (ma || mb) as u64;
            if a >= box_at {
                grow(&mut box_ours, x, y);
            }
            if b >= box_at {
                grow(&mut box_ref, x, y);
            }
            if a > 0 || b > 0 {
                grow(&mut both_box, x, y);
            }
        }
    }
    if let Some([bx0, by0, bx1, by1]) = both_box {
        for y in by0..=by1 {
            for x in bx0..=bx1 {
                let a = ours_at(c, r, x, y) as f64;
                let b = if x >= 0 && y >= 0 && (x as usize) < r.width && (y as usize) < r.height {
                    r.ink[y as usize * r.width + x as usize] as f64
                } else {
                    0.0
                };
                diff_sum += (a - b).abs() / 255.0;
                diff_n += 1;
            }
        }
    }
    let bbox_diff = match (box_ours, box_ref) {
        (Some(a), Some(b)) => (0..4).map(|k| (a[k] - b[k]).abs()).max().unwrap(),
        (None, None) => 0,
        _ => i64::MAX,
    };
    Score {
        iou: if union == 0 {
            1.0
        } else {
            inter as f64 / union as f64
        },
        soft_iou: if soft_max == 0 {
            1.0
        } else {
            soft_min as f64 / soft_max as f64
        },
        bbox_diff,
        mean_diff: if diff_n == 0 {
            0.0
        } else {
            diff_sum / diff_n as f64
        },
    }
}

/// Writes a comparison image: black where both have ink, red where only
/// the reference has, blue where only ours has, over the reference crop.
/// Example: `diff.ppm` of a formula drawn 1 px too far right -> red left
/// edges, blue right edges.
pub fn write_diff(path: &Path, c: &Coverage, r: &Reference) {
    let mut data = format!("P6\n{} {}\n255\n", r.width, r.height).into_bytes();
    for y in 0..r.height as i64 {
        for x in 0..r.width as i64 {
            let a = ours_at(c, r, x, y);
            let b = r.ink[y as usize * r.width + x as usize];
            data.extend([255 - a, 255 - a.max(b), 255 - b]);
        }
    }
    std::fs::write(path, data).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
}
