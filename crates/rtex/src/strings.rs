//! [4] String handling (tex.web §38–§53).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// A WEB string argument: either a pool string number (`str_number`) or a
/// WEB string constant written in the source.
///
/// TANGLE turns a one-character constant such as `"="` into its character
/// code and a longer one into a pool string number; `From<&'static str>`
/// does the same split, so `print("=")` takes the `s<256` path of §59 just
/// as in tex.web. Example: `PStr::from("=") -> PStr::Num(61)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PStr {
    /// A `str_number` (including single characters `0..255`).
    Num(i32),
    /// A multi-character WEB string constant.
    Lit(&'static str),
}

impl From<i32> for PStr {
    fn from(s: i32) -> PStr {
        PStr::Num(s)
    }
}

impl From<&'static str> for PStr {
    fn from(s: &'static str) -> PStr {
        if s.len() == 1 {
            PStr::Num(s.as_bytes()[0] as i32)
        } else {
            PStr::Lit(s)
        }
    }
}

impl Globals {
    /// §43 `make_string` — `function make_string : str_number;`
    pub fn make_string(&mut self) -> i32 {
        self.unported(43)
    }

    /// §45 `str_eq_buf` — `function str_eq_buf(s:str_number;k:integer):boolean;`
    pub fn str_eq_buf(&mut self, s: i32, k: i32) -> bool {
        let _ = (s, k);
        self.unported(45)
    }

    /// §46 `str_eq_str` — `function str_eq_str(s,t:str_number):boolean;`
    pub fn str_eq_str(&mut self, s: i32, t: i32) -> bool {
        let _ = (s, t);
        self.unported(46)
    }

    /// §47 `get_strings_started` — `function get_strings_started:boolean;`
    pub fn get_strings_started(&mut self) -> bool {
        self.unported(47)
    }
}
