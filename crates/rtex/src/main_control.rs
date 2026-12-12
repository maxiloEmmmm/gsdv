//! [46] The chief executive (tex.web §1029–§1054).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

impl Globals {
    /// §1030 `main_control` — `procedure main_control;`
    pub fn main_control(&mut self) {
        self.unported(1030)
    }

    /// §1043 `app_space` — `procedure app_space;`
    pub fn app_space(&mut self) {
        self.unported(1043)
    }

    /// §1047 `insert_dollar_sign` — `procedure insert_dollar_sign;`
    pub fn insert_dollar_sign(&mut self) {
        self.unported(1047)
    }

    /// §1049 `you_cant` — `procedure you_cant;`
    pub fn you_cant(&mut self) {
        self.unported(1049)
    }

    /// §1050 `report_illegal_case` — `procedure report_illegal_case;`
    pub fn report_illegal_case(&mut self) {
        self.unported(1050)
    }

    /// §1051 `privileged` — `function privileged:boolean;`
    pub fn privileged(&mut self) -> bool {
        self.unported(1051)
    }

    /// §1054 `its_all_over` — `function its_all_over:boolean;`
    pub fn its_all_over(&mut self) -> bool {
        self.unported(1054)
    }
}
