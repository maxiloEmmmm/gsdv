//! Which Type 1 file draws a TFM font: the PFB file name for a TFM name,
//! after the font maps of the AMS distribution (`latxfont.map`,
//! `euler.map`). Every other font's PFB has its TFM's name.
//!
//! - `lcircle10`, `lcirclew10`: the PFB names are cut to 8 characters.
//! - Euler alphabets at 6, 8, 9 pt exist only as TFMs; `euler.map` draws
//!   them with the 7 pt (6, 8) or 10 pt (9) outlines.

/// TFM names whose PFB has another name (`latxfont.map`, `euler.map`).
const RENAMED: &[(&str, &str)] = &[
    ("lcircle10", "lcircle1"),
    ("lcirclew10", "lcirclew"),
    ("eufb6", "eufb7"),
    ("eufb8", "eufb7"),
    ("eufb9", "eufb10"),
    ("eufm6", "eufm7"),
    ("eufm8", "eufm7"),
    ("eufm9", "eufm10"),
    ("eurb6", "eurb7"),
    ("eurb8", "eurb7"),
    ("eurb9", "eurb10"),
    ("eurm6", "eurm7"),
    ("eurm8", "eurm7"),
    ("eurm9", "eurm10"),
    ("eusb6", "eusb7"),
    ("eusb8", "eusb7"),
    ("eusb9", "eusb10"),
    ("eusm6", "eusm7"),
    ("eusm8", "eusm7"),
    ("eusm9", "eusm10"),
];

/// The PFB file that draws TFM font `tfm`.
/// Example: `cmmi10` -> `cmmi10.pfb`; `lcircle10` -> `lcircle1.pfb`; `eufm8` -> `eufm7.pfb`.
pub fn pfb_file(tfm: &str) -> String {
    let stem = RENAMED
        .iter()
        .find(|(t, _)| *t == tfm)
        .map_or(tfm, |(_, p)| p);
    format!("{stem}.pfb")
}
