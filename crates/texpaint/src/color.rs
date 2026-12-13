//! Colour specials of the dvips driver, which `color.sty`/`xcolor.sty`
//! use with texmath's preamble (graphics' `dvips.def`):
//!
//! ```text
//! color push rgb 1 0 0      \color{red} (and \aftergroup ... pop)
//! color push cmyk 0 0 1 0   \colorbox{yellow}
//! color push gray 0.5       \color{gray}
//! color push hsb h s b
//! color pop
//! color rgb 1 0 0           set without push (dvips accepts it)
//! background rgb 1 1 1      \pagecolor: page background, not ink
//! ```
//!
//! Values are fractions in `[0, 1]` as dvips's `color.pro` passes them to
//! PostScript (`setrgbcolor`, `setcmykcolor`, `setgray`, `sethsbcolor`).
//! A colour given by name (`color push Black`, dvips's own list) is not
//! understood: it keeps the current colour.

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

/// What a colour special does to the colour stack.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ColorOp {
    /// `color push …`: a new current colour; `None` when not understood
    /// (the current colour is pushed again, so the pop still matches).
    Push(Option<Rgb>),
    /// `color pop`.
    Pop,
    /// `color …` without push: replaces the current colour (`None`: kept).
    Set(Option<Rgb>),
}

/// The colour operation of a special's text, `None` for every other
/// special (`background`, `ps:`, `pdf:`, …).
/// Example: `"color push rgb 1 0 0"` -> `Push(Some(red))`; `"color pop"` -> `Pop`.
pub fn color_op(special: &str) -> Option<ColorOp> {
    let rest = special.trim_start().strip_prefix("color")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim();
    if rest == "pop" {
        return Some(ColorOp::Pop);
    }
    match rest.strip_prefix("push") {
        Some(spec) if spec.is_empty() || spec.starts_with(char::is_whitespace) => {
            Some(ColorOp::Push(parse_color(spec)))
        }
        _ => Some(ColorOp::Set(parse_color(rest))),
    }
}

/// A dvips colour value: a model and its fractions.
/// Example: `"gray 0.5"` -> `Some(Rgb { 0.5, 0.5, 0.5 })`; `"Black"` -> `None`.
fn parse_color(spec: &str) -> Option<Rgb> {
    let mut words = spec.split_whitespace();
    let model = words.next()?;
    let v: Vec<f32> = words
        .map(|w| w.parse::<f32>().ok().map(|x| x.clamp(0.0, 1.0)))
        .collect::<Option<_>>()?;
    match (model, v.as_slice()) {
        ("rgb", &[r, g, b]) => Some(Rgb { r, g, b }),
        ("gray", &[g]) => Some(Rgb { r: g, g, b: g }),
        // PostScript's conversion (PLRM §7.2.4, setcmykcolor on an RGB device).
        ("cmyk", &[c, m, y, k]) => Some(Rgb {
            r: 1.0 - (c + k).min(1.0),
            g: 1.0 - (m + k).min(1.0),
            b: 1.0 - (y + k).min(1.0),
        }),
        ("hsb", &[h, s, b]) => Some(hsb(h, s, b)),
        _ => None,
    }
}

/// HSB (hue as a fraction of the circle) to RGB, as PostScript's
/// `sethsbcolor`. Example: `(0, 1, 1)` -> red; `(x, 0, 0.5)` -> mid gray.
fn hsb(h: f32, s: f32, v: f32) -> Rgb {
    let h6 = (h * 6.0) % 6.0;
    let i = h6.floor();
    let f = h6 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i as u32 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Rgb { r, g, b }
}

#[cfg(test)]
#[path = "color_test.rs"]
mod tests;
