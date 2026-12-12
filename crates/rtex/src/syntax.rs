//! [21] Introduction to the syntactic routines (tex.web §297–§299).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

impl Globals {
    /// §298 `print_cmd_chr` — `procedure print_cmd_chr(cmd:quarterword;chr_code:halfword);`
    pub fn print_cmd_chr(&mut self, cmd: i32, chr_code: i32) {
        let _ = (cmd, chr_code);
        self.unported(298)
    }

    /// §299 `show_cur_cmd_chr` — `procedure show_cur_cmd_chr;`
    pub fn show_cur_cmd_chr(&mut self) {
        self.unported(299)
    }
}
