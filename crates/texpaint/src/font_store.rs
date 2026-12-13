//! Glyph outlines from Type 1 fonts: TFM name -> PFB bytes from a loader
//! -> `type1::Font`, parsed once per font and kept.
//!
//! Which file draws a TFM font and where its bytes live is the loader's
//! business (`texbundle::pfb` in the app: embedded fonts, its own name
//! map), so the lookup can be swapped without touching the rest.
//! Outlines are interpreted from the charstrings on every call (a few
//! µs), not cached.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use texmath::Font;

use crate::formula::GlyphSource;
use crate::path::Path;

/// A parsed font, or `None` when the loader had no bytes or parsing failed.
type Slot = Arc<OnceLock<Option<Arc<type1::Font>>>>;

/// Where PFB bytes come from: TFM name (`cmmi10`) -> the PFB file's bytes.
type Loader = Box<dyn Fn(&str) -> Option<Cow<'static, [u8]>> + Send + Sync>;

/// Type 1 fonts by TFM name, parsed on first use.
pub struct FontStore {
    /// TFM name -> PFB bytes.
    load: Loader,
    /// One slot per TFM name asked for; the lock covers only the lookup,
    /// parsing runs in the slot's `OnceLock`.
    fonts: Mutex<HashMap<String, Slot>>,
}

impl FontStore {
    /// A store reading the PFB of a TFM font through `load` (given the
    /// TFM name, as `texmath::Font::name`).
    /// Example: `FontStore::new(|tfm| texbundle::pfb(tfm).map(Cow::Borrowed))`.
    pub fn new(
        load: impl Fn(&str) -> Option<Cow<'static, [u8]>> + Send + Sync + 'static,
    ) -> FontStore {
        FontStore {
            load: Box::new(load),
            fonts: Mutex::new(HashMap::new()),
        }
    }

    /// The Type 1 font drawing TFM font `tfm`, parsed on first use;
    /// `None` when its PFB is missing or broken (remembered, not retried).
    /// Example: `font("cmmi10")` -> `Some(CMMI10)`; `font("nosuch")` -> `None`.
    pub fn font(&self, tfm: &str) -> Option<Arc<type1::Font>> {
        let slot = {
            let mut fonts = self.fonts.lock().unwrap_or_else(|e| e.into_inner());
            match fonts.get(tfm) {
                Some(s) => s.clone(),
                None => fonts.entry(tfm.to_string()).or_default().clone(),
            }
        };
        slot.get_or_init(|| {
            let bytes = (self.load)(tfm)?;
            type1::Font::parse(&bytes).ok().map(Arc::new)
        })
        .clone()
    }
}

impl GlyphSource for FontStore {
    /// The glyph the font's Encoding gives `code`, in 1000 units per em.
    /// Example: `cmr10`, `b'('` -> the `parenleft` outline.
    fn outline(&self, font: &Font, code: u8) -> Option<Path> {
        let f = self.font(&font.name)?;
        let glyph = f.glyph_by_code(code)?;
        Some(outline_path(&glyph.outline, f.matrix))
    }
}

/// A type1 outline as a [`Path`] in 1000 units per em: points mapped by
/// the `FontMatrix` `[a b c d tx ty]` (character space to em), times 1000.
/// Example: matrix `[0.001 0 0 0.001 0 0]`, line to `(250, 700)` -> `LineTo(250, 700)`.
pub fn outline_path(o: &type1::Outline, matrix: [f64; 6]) -> Path {
    let [a, b, c, d, tx, ty] = matrix;
    let map = |p: type1::Point| {
        (
            (1000.0 * (a * p.x + c * p.y + tx)) as f32,
            (1000.0 * (b * p.x + d * p.y + ty)) as f32,
        )
    };
    let mut path = Path::new();
    for contour in &o.contours {
        let (x, y) = map(contour.start);
        path.move_to(x, y);
        for s in &contour.segments {
            match *s {
                type1::Segment::Line(p) => {
                    let (x, y) = map(p);
                    path.line_to(x, y);
                }
                type1::Segment::Cubic(c1, c2, p) => {
                    let ((x1, y1), (x2, y2), (x, y)) = (map(c1), map(c2), map(p));
                    path.cubic_to(x1, y1, x2, y2, x, y);
                }
            }
        }
    }
    path
}
