//! [35] Subroutines for math mode (tex.web §699–§718).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §699 `script_script_size`: size code for the smallest size in a family
pub const SCRIPT_SCRIPT_SIZE: i32 = 32;
/// §699 `script_size`: size code for the medium size in a family
pub const SCRIPT_SIZE: i32 = 16;
/// §699 `text_size`: size code for the largest size in a family
pub const TEXT_SIZE: i32 = 0;
/// §700 `total_mathsy_params`.
pub const TOTAL_MATHSY_PARAMS: i32 = 22;
/// §701 `total_mathex_params`.
pub const TOTAL_MATHEX_PARAMS: i32 = 13;

impl Globals {
    /// §699 `print_size` — `procedure print_size(s:integer);`
    pub fn print_size(&mut self, s: i32) {
        let _ = (s,);
        self.unported(699)
    }

    /// §704 `fraction_rule` — `function fraction_rule(t:scaled):pointer;`
    pub fn fraction_rule(&mut self, t: i32) -> i32 {
        let _ = (t,);
        self.unported(704)
    }

    /// §705 `overbar` — `function overbar(b:pointer;k,t:scaled):pointer;`
    pub fn overbar(&mut self, b: i32, k: i32, t: i32) -> i32 {
        let _ = (b, k, t);
        self.unported(705)
    }

    /// §706 `var_delimiter` — `function var_delimiter(d:pointer;s:small_number;v:scaled):pointer;`
    pub fn var_delimiter(&mut self, d: i32, s: i32, v: i32) -> i32 {
        let _ = (d, s, v);
        self.unported(706)
    }

    /// §709 `char_box` — `function char_box(f:internal_font_number;c:quarterword):pointer;`
    pub fn char_box(&mut self, f: i32, c: i32) -> i32 {
        let _ = (f, c);
        self.unported(709)
    }

    /// §711 `stack_into_box` — `procedure stack_into_box(b:pointer;f:internal_font_number; c:quarterword);`
    pub fn stack_into_box(&mut self, b: i32, f: i32, c: i32) {
        let _ = (b, f, c);
        self.unported(711)
    }

    /// §712 `height_plus_depth` — `function height_plus_depth(f:internal_font_number;c:quarterword):scaled;`
    pub fn height_plus_depth(&mut self, f: i32, c: i32) -> i32 {
        let _ = (f, c);
        self.unported(712)
    }

    /// §715 `rebox` — `function rebox(b:pointer;w:scaled):pointer;`
    pub fn rebox(&mut self, b: i32, w: i32) -> i32 {
        let _ = (b, w);
        self.unported(715)
    }

    /// §716 `math_glue` — `function math_glue(g:pointer;m:scaled):pointer;`
    pub fn math_glue(&mut self, g: i32, m: i32) -> i32 {
        let _ = (g, m);
        self.unported(716)
    }

    /// §717 `math_kern` — `procedure math_kern(p:pointer;m:scaled);`
    pub fn math_kern(&mut self, p: i32, m: i32) {
        let _ = (p, m);
        self.unported(717)
    }

    /// §718 `flush_math` — `procedure flush_math;`
    pub fn flush_math(&mut self) {
        self.unported(718)
    }
}
