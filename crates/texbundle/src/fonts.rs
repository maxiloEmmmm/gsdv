//! The Type 1 fonts (`.pfb`) of the bundle's TFMs, embedded uncompressed:
//! a PFB's binary segments are eexec-encrypted and deflate saves only
//! about 9% on them, so the bytes are returned in place (`&'static`, no
//! inflate latency, no second copy in memory).

include!(concat!(env!("OUT_DIR"), "/pfb_table.rs"));

/// TFM names whose Type 1 file has another stem (dvips map files of
/// amsfonts' `latxfont.map`): DOS-era 8.3 file names.
const RENAMED: &[(&str, &str)] = &[("lcircle10", "lcircle1"), ("lcirclew10", "lcirclew")];

/// The stem of the Type 1 file for TFM `tfm_name`.
/// Example: `"lcircle10"` -> `"lcircle1"`; `"cmr10"` -> `"cmr10"`.
fn stem(tfm_name: &str) -> &str {
    RENAMED
        .iter()
        .find(|(tfm, _)| *tfm == tfm_name)
        .map_or(tfm_name, |(_, pfb)| pfb)
}

/// The Type 1 font (PFB bytes, unmodified) that draws TFM `tfm_name`
/// (`texmath::Font::name`), or `None` if the bundle has none.
/// Example: `pfb("cmmi10")` -> `Some(b"\x80\x01…")`; `pfb("ecrm1000")` -> `None`.
pub fn pfb(tfm_name: &str) -> Option<&'static [u8]> {
    let stem = stem(tfm_name);
    PFB.binary_search_by(|(s, _)| (*s).cmp(stem))
        .ok()
        .map(|i| PFB[i].1)
}

/// Bytes of all embedded Type 1 fonts. Example: `pfb_bytes()` -> about 3 MB.
pub fn pfb_bytes() -> usize {
    PFB.iter().map(|(_, d)| d.len()).sum()
}

#[cfg(test)]
#[path = "fonts_test.rs"]
mod fonts_test;
