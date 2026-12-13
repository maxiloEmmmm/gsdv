//! Device colors to RGB (PDF 32000-1 §8.6.4, §10.4): what the picture
//! paints is RGB, as the dvips color specials of formulas.

use texmath::pgf::{Color, ColorSpace};

/// An RGB color, components in `[0, 1]`.
pub type Rgb = [f32; 3];

/// Black, the initial color of the device spaces (§8.6.8).
pub const BLACK: Rgb = [0.0, 0.0, 0.0];

/// The RGB of a device color; CMYK as PostScript converts it on an RGB
/// device (PLRM §7.2.4, `r = 1 - min(1, c + k)`), the conversion TeX's
/// color specials and `crate::color` use. Components are clamped.
/// Example: `Cmyk(0, 0, 1, 0)` -> `[1, 1, 0]`; `Gray(0.5)` -> `[0.5; 3]`.
pub fn rgb(c: &Color) -> Rgb {
    let u = |v: f64| v.clamp(0.0, 1.0) as f32;
    match *c {
        Color::Gray(g) => [u(g); 3],
        Color::Rgb(r, g, b) => [u(r), u(g), u(b)],
        Color::Cmyk(c, m, y, k) => cmyk(u(c), u(m), u(y), u(k)),
    }
}

/// PostScript's CMYK to RGB. Example: `(1, 0, 0, 0.1)` -> `[0, 0.9, 0.9]`.
pub fn cmyk(c: f32, m: f32, y: f32, k: f32) -> Rgb {
    [
        1.0 - (c + k).min(1.0),
        1.0 - (m + k).min(1.0),
        1.0 - (y + k).min(1.0),
    ]
}

/// The RGB of components in a device color space, `None` when the count
/// does not fit the space (or the space is a pattern space).
/// Example: `Rgb`, `[1, 0, 0]` -> `Some([1, 0, 0])`; `Gray`, `[1, 0]` -> `None`.
pub fn components(space: &ColorSpace, v: &[f64]) -> Option<Rgb> {
    let u = |x: f64| x.clamp(0.0, 1.0) as f32;
    match (space, v) {
        (ColorSpace::Gray, &[g]) => Some([u(g); 3]),
        (ColorSpace::Rgb, &[r, g, b]) => Some([u(r), u(g), u(b)]),
        (ColorSpace::Cmyk, &[c, m, y, k]) => Some(cmyk(u(c), u(m), u(y), u(k))),
        _ => None,
    }
}

/// Number of components of a device color space (0 for patterns).
/// Example: `Cmyk` -> `4`.
pub fn count(space: &ColorSpace) -> usize {
    match space {
        ColorSpace::Gray => 1,
        ColorSpace::Rgb => 3,
        ColorSpace::Cmyk => 4,
        ColorSpace::Pattern(_) => 0,
    }
}

/// Luminosity of an RGB color as PDF's soft masks compute it (§11.3.5.3,
/// `Lum`): `0.3 R + 0.59 G + 0.11 B`.
/// Example: white -> `1`; pure green -> `0.59`.
pub fn luminosity(c: Rgb) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
