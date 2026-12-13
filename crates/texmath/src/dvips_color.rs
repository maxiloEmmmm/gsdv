//! Colour specials of the dvips driver, which `color.sty`/`xcolor.sty`
//! write with texmath's preambles (graphics' `dvips.def`), in formulas
//! and in TikZ pictures alike:
//!
//! ```text
//! color push rgb 1 0 0      \color{red} (and \aftergroup ... pop)
//! color push cmyk 0 0 1 0   \colorbox{yellow}
//! color push gray 0.5       \color{gray}
//! color push hsb h s b      \color[hsb]{h,s,b}
//! color pop
//! color rgb 1 0 0           set without push (dvips accepts it)
//! background rgb 1 1 1      \pagecolor: page background, not ink
//! ```
//!
//! Values are fractions as dvips's `color.pro` passes them to PostScript
//! (`setrgbcolor`, `setcmykcolor`, `setgray`, `sethsbcolor`); HSB becomes
//! RGB here, as `sethsbcolor` does. A colour given by name
//! (`color push Black`, dvips's own list) is not understood: it keeps the
//! current colour, and a push still pushes so that its pop matches.

use crate::pgf::Color;

/// What a colour special does to the colour stack.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ColorSpecial {
    /// `color push …`: a new current colour; `None` when not understood
    /// (the current colour is pushed again, so the pop still matches).
    Push(Option<Color>),
    /// `color pop`.
    Pop,
    /// `color …` without push: replaces the current colour (`None`: kept).
    Set(Option<Color>),
}

/// The colour operation of a special's text, `None` for every other
/// special (`background`, `ps:`, `gsdv1:`, …).
/// Example: `"color push rgb 1 0 0"` -> `Push(Some(Rgb(1, 0, 0)))`;
/// `"color pop"` -> `Pop`; `"color push Black"` -> `Push(None)`.
pub fn color_special(text: &str) -> Option<ColorSpecial> {
    let rest = text.trim_start().strip_prefix("color")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim();
    if rest == "pop" {
        return Some(ColorSpecial::Pop);
    }
    match rest.strip_prefix("push") {
        Some(spec) if spec.is_empty() || spec.starts_with(char::is_whitespace) => {
            Some(ColorSpecial::Push(color_value(spec)))
        }
        _ => Some(ColorSpecial::Set(color_value(rest))),
    }
}

/// A dvips colour value: a model and its fractions.
/// Example: `"gray 0.5"` -> `Some(Gray(0.5))`; `"hsb 0 1 1"` ->
/// `Some(Rgb(1, 0, 0))`; `"Black"` -> `None`.
fn color_value(spec: &str) -> Option<Color> {
    let mut words = spec.split_whitespace();
    let model = words.next()?;
    let v: Vec<f64> = words
        .map(|w| w.parse::<f64>().ok())
        .collect::<Option<_>>()?;
    match (model, v.as_slice()) {
        ("rgb", &[r, g, b]) => Some(Color::Rgb(r, g, b)),
        ("cmyk", &[c, m, y, k]) => Some(Color::Cmyk(c, m, y, k)),
        ("gray", &[g]) => Some(Color::Gray(g)),
        ("hsb", &[h, s, b]) => Some(hsb(h, s, b)),
        _ => None,
    }
}

/// HSB (hue as a fraction of the circle) to RGB, as PostScript's
/// `sethsbcolor`; components are clamped to `[0, 1]` first.
/// Example: `(0, 1, 1)` -> `Rgb(1, 0, 0)`; `(x, 0, 0.5)` -> mid gray.
fn hsb(h: f64, s: f64, v: f64) -> Color {
    let (h, s, v) = (h.clamp(0.0, 1.0), s.clamp(0.0, 1.0), v.clamp(0.0, 1.0));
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
    Color::Rgb(r, g, b)
}

#[cfg(test)]
#[path = "dvips_color_test.rs"]
mod tests;
