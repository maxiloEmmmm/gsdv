//! [12] Displaying boxes (tex.web §173–§198).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §174 `short_display` — `procedure short_display(p:integer);`
    pub fn short_display(&mut self, p: i32) {
        let _ = (p,);
        self.unported(174)
    }

    /// §176 `print_font_and_char` — `procedure print_font_and_char(p:integer);`
    pub fn print_font_and_char(&mut self, p: i32) {
        let _ = (p,);
        self.unported(176)
    }

    /// §176 `print_mark` — `procedure print_mark(p:integer);`
    pub fn print_mark(&mut self, p: i32) {
        let _ = (p,);
        self.unported(176)
    }

    /// §176 `print_rule_dimen` — `procedure print_rule_dimen(d:scaled);`
    pub fn print_rule_dimen(&mut self, d: i32) {
        let _ = (d,);
        self.unported(176)
    }

    /// §177 `print_glue` — `procedure print_glue(d:scaled;order:integer;s:str_number);`
    pub fn print_glue(&mut self, d: i32, order: i32, s: impl Into<PStr>) {
        let _ = (d, order, s);
        self.unported(177)
    }

    /// §178 `print_spec` — `procedure print_spec(p:integer;s:str_number);`
    pub fn print_spec(&mut self, p: i32, s: impl Into<PStr>) {
        let _ = (p, s);
        self.unported(178)
    }

    /// §182 `show_node_list` — `procedure show_node_list(p:integer);`
    pub fn show_node_list(&mut self, p: i32) {
        let _ = (p,);
        self.unported(182)
    }

    /// §198 `show_box` — `procedure show_box(p:pointer);`
    pub fn show_box(&mut self, p: i32) {
        let _ = (p,);
        self.unported(198)
    }
}
