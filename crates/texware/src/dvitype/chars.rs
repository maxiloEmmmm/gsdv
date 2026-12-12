//! [2] The character set, dvitype.web §8–§12: `xord` and `xchr`.

use super::globals::Globals;

/// §9 `first_text_char`: ordinal number of the smallest `text_char`.
pub const FIRST_TEXT_CHAR: i32 = 0;
/// §9 `last_text_char`: ordinal number of the largest `text_char`.
pub const LAST_TEXT_CHAR: i32 = 127;

impl Globals {
    /// §11 and §12 `Set initial values` of `xchr` and `xord`: codes
    /// `" ".."~"` are themselves, all others print as `?`; `xord` is the
    /// inverse, mapping every other character to `" "`. System-dependent:
    /// terminal bytes 128..255 (beyond `last_text_char`) also map to `" "`.
    /// Example: `xchr[0o101] -> b'A'`, `xchr[7] -> b'?'`, `xord[9] -> 0o40`.
    pub fn init_xchr_xord(&mut self) {
        for i in 0..=0o37 {
            self.xchr[i] = b'?';
        }
        // §11 lists xchr[@'40]:=' ' through xchr[@'176]:='~' one by one
        for i in 0o40..=0o176 {
            self.xchr[i] = i as u8;
        }
        for i in 0o177..=255 {
            self.xchr[i] = b'?';
        }
        for i in FIRST_TEXT_CHAR..=255 {
            self.xord[i] = 0o40;
        }
        for i in b' ' as i32..=b'~' as i32 {
            let c = self.xchr[i] as i32;
            self.xord[c] = i;
        }
    }
}
