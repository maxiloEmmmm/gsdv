//! The colour of a formula layer. The dvips colour specials that set it
//! are parsed by `texmath::color_special`; their device colours become
//! RGB as the picture renderer converts them (`picture::color::rgb`).

use texmath::pgf::Color;

use crate::picture::color::rgb;

/// An sRGB colour, components in `[0, 1]`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rgb {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
}

impl Rgb {
    /// The RGB of a device colour, clamped; CMYK as PostScript converts it.
    /// Example: `Cmyk(0, 0, 1, 0)` -> `Rgb { r: 1, g: 1, b: 0 }`.
    pub(crate) fn of(c: &Color) -> Rgb {
        let [r, g, b] = rgb(c);
        Rgb { r, g, b }
    }
}
