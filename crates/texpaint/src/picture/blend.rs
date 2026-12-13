//! Blend modes (PDF 32000-1 §11.3.5): the function `B(cb, cs)` of the
//! backdrop and source colors that the compositing formula mixes in
//! where the backdrop is opaque. Separable modes act per channel
//! (§11.3.5.2, table 136), non-separable ones on the whole color
//! (§11.3.5.3, table 137). PGF names them in `\pgfsetblendmode`.

use super::color::{Rgb, luminosity};

/// A blend mode (`/BM` of an ExtGState).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BlendMode {
    /// `B = cs` (also `/Compatible`).
    Normal,
    /// `cb · cs`.
    Multiply,
    /// `cb + cs − cb · cs`.
    Screen,
    /// `HardLight(cs, cb)`.
    Overlay,
    /// `min(cb, cs)`.
    Darken,
    /// `max(cb, cs)`.
    Lighten,
    /// Brightens the backdrop by the source.
    ColorDodge,
    /// Darkens the backdrop by the source.
    ColorBurn,
    /// Multiply or screen by the source.
    HardLight,
    /// Darkens or lightens by the source, softly.
    SoftLight,
    /// `|cb − cs|`.
    Difference,
    /// `cb + cs − 2 · cb · cs`.
    Exclusion,
    /// Source hue, backdrop saturation and luminosity.
    Hue,
    /// Source saturation, backdrop hue and luminosity.
    Saturation,
    /// Source hue and saturation, backdrop luminosity.
    Color,
    /// Source luminosity, backdrop hue and saturation.
    Luminosity,
}

impl BlendMode {
    /// The mode of a PDF name (without the slash), `None` if unknown.
    /// Example: `"Multiply"` -> `Some(Multiply)`; `"Compatible"` -> `Some(Normal)`.
    pub fn from_name(name: &str) -> Option<BlendMode> {
        use BlendMode::*;
        Some(match name {
            "Normal" | "Compatible" => Normal,
            "Multiply" => Multiply,
            "Screen" => Screen,
            "Overlay" => Overlay,
            "Darken" => Darken,
            "Lighten" => Lighten,
            "ColorDodge" => ColorDodge,
            "ColorBurn" => ColorBurn,
            "HardLight" => HardLight,
            "SoftLight" => SoftLight,
            "Difference" => Difference,
            "Exclusion" => Exclusion,
            "Hue" => Hue,
            "Saturation" => Saturation,
            "Color" => Color,
            "Luminosity" => Luminosity,
            _ => return None,
        })
    }

    /// `B(cb, cs)` for non-premultiplied colors in `[0, 1]`.
    /// Example: `Multiply`, `[1, 0.5, 0]`, `[0.5; 3]` -> `[0.5, 0.25, 0]`.
    pub fn blend(self, cb: Rgb, cs: Rgb) -> Rgb {
        use BlendMode::*;
        match self {
            Normal => cs,
            Hue => set_lum(set_sat(cs, sat(cb)), luminosity(cb)),
            Saturation => set_lum(set_sat(cb, sat(cs)), luminosity(cb)),
            Color => set_lum(cs, luminosity(cb)),
            Luminosity => set_lum(cb, luminosity(cs)),
            _ => [
                self.separable(cb[0], cs[0]),
                self.separable(cb[1], cs[1]),
                self.separable(cb[2], cs[2]),
            ],
        }
    }

    /// One channel of a separable mode (table 136, PDF 2.0's
    /// ColorDodge/ColorBurn end cases).
    /// Example: `Screen`, `0.5`, `0.5` -> `0.75`.
    fn separable(self, b: f32, s: f32) -> f32 {
        use BlendMode::*;
        match self {
            Multiply => b * s,
            Screen => b + s - b * s,
            Overlay => hard_light(s, b),
            Darken => b.min(s),
            Lighten => b.max(s),
            ColorDodge => {
                if b <= 0.0 {
                    0.0
                } else if s >= 1.0 {
                    1.0
                } else {
                    (b / (1.0 - s)).min(1.0)
                }
            }
            ColorBurn => {
                if b >= 1.0 {
                    1.0
                } else if s <= 0.0 {
                    0.0
                } else {
                    1.0 - ((1.0 - b) / s).min(1.0)
                }
            }
            HardLight => hard_light(b, s),
            SoftLight => {
                if s <= 0.5 {
                    b - (1.0 - 2.0 * s) * b * (1.0 - b)
                } else {
                    let d = if b <= 0.25 {
                        ((16.0 * b - 12.0) * b + 4.0) * b
                    } else {
                        b.sqrt()
                    };
                    b + (2.0 * s - 1.0) * (d - b)
                }
            }
            Difference => (b - s).abs(),
            Exclusion => b + s - 2.0 * b * s,
            Normal | Hue | Saturation | Color | Luminosity => s,
        }
    }
}

/// HardLight of one channel. Example: `(0.5, 0.25)` -> `0.25`.
fn hard_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        b * 2.0 * s
    } else {
        let t = 2.0 * s - 1.0;
        b + t - b * t
    }
}

/// `ClipColor` (§11.3.5.3): brings a color with luminosity `l` back
/// into `[0, 1]` keeping its luminosity.
/// Example: `[1.2, 0.5, 0.5]` -> components within `[0, 1]`.
fn clip_color(c: Rgb) -> Rgb {
    let l = luminosity(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut out = c;
    if n < 0.0 && l - n > 0.0 {
        for v in &mut out {
            *v = l + (*v - l) * l / (l - n);
        }
    }
    if x > 1.0 && x - l > 0.0 {
        for v in &mut out {
            *v = l + (*v - l) * (1.0 - l) / (x - l);
        }
    }
    out
}

/// `SetLum`: the color moved to luminosity `l`.
/// Example: `set_lum([0; 3], 0.5)` -> `[0.5; 3]`.
fn set_lum(c: Rgb, l: f32) -> Rgb {
    let d = l - luminosity(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

/// `Sat`: largest minus smallest component. Example: `[1, 0.5, 0]` -> `1`.
fn sat(c: Rgb) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

/// `SetSat`: the color with saturation `s`, its components' order kept.
/// Example: `set_sat([1, 0.5, 0], 0.5)` -> `[0.5, 0.25, 0]`.
fn set_sat(c: Rgb, s: f32) -> Rgb {
    let mut idx = [0usize, 1, 2];
    idx.sort_by(|&a, &b| c[a].total_cmp(&c[b]));
    let (lo, mid, hi) = (idx[0], idx[1], idx[2]);
    let mut out = [0.0f32; 3];
    if c[hi] > c[lo] {
        out[mid] = (c[mid] - c[lo]) * s / (c[hi] - c[lo]);
        out[hi] = s;
    }
    out
}
