//! rtex: a faithful pure-Rust port of Knuth's `tex.web` (TeX 3.141592653)
//! with e-TeX (`etex.ch`, e-TeX 2.6) and the pdfTeX primitives LaTeX3
//! requires.
//!
//! One module per tex.web part ("chapter"), in tex.web order, plus the
//! `etex_*` modules for e-TeX's chapter [53a]; every procedure is a method
//! on [`globals::Globals`] named after the WEB procedure, and every item's
//! doc comment names its etex.web section (§1–§1378 are tex.web's).
//! See `README.md` and `ETEX.md` for the porting conventions.

// tex.web style: WEB names, Pascal integer arithmetic, procedures with many
// parameters, `if` chains mirroring `case` statements, and explicit index
// loops over Pascal arrays. Allowed crate-wide so the port can follow the
// WEB text line by line instead of idiomatic Rust.
#![allow(
    clippy::too_many_arguments,
    clippy::collapsible_if,
    clippy::collapsible_match,
    clippy::collapsible_else_if,
    clippy::needless_range_loop,
    clippy::new_ret_no_self,
    clippy::manual_range_contains,
    clippy::identity_op,
    clippy::neg_multiply,
    clippy::comparison_chain,
    clippy::if_same_then_else,
    clippy::match_overlapping_arm,
    clippy::nonminimal_bool,
    clippy::assign_op_pattern,
    clippy::erasing_op,
    clippy::precedence,
    clippy::let_and_return,
    clippy::needless_return,
    clippy::unnecessary_cast,
    clippy::bool_comparison,
    clippy::single_match,
    clippy::manual_div_ceil,
    clippy::absurd_extreme_comparisons,
    clippy::new_without_default,
    clippy::needless_late_init
)]

pub mod constants;
pub mod globals;

pub mod align; // [37] §768–§812
pub mod arith; // [7] §99–§109
pub mod build_boxes; // [47] §1055–§1135
pub mod build_math; // [48] §1136–§1207
pub mod build_tokens; // [27] §464–§486
pub mod chars; // [2] §17–§24
pub mod commands; // [15] §207–§210
pub mod conditional; // [28] §487–§510
pub mod copy; // [14] §203–§206
pub mod debug; // [52] §1338–§1339
pub mod destroy; // [13] §199–§202
pub mod display; // [12] §173–§198
pub mod dump; // [50] §1299–§1329
pub mod dvi; // [31] §583–§591
pub mod eqtb; // [17] §220–§255
pub mod errors; // [6] §72–§98
pub mod etex_cond; // [53a] §1497–§1507
pub mod etex_expr; // [53a] §1513–§1543
pub mod etex_mode; // [53a] §1379–§1391, §1394–§1405
pub mod etex_para; // [53a] §1577–§1601
pub mod etex_pseudo; // [53a] §1482–§1496
pub mod etex_sparse; // [53a] §1544–§1576
pub mod etex_texxet; // [53a] §1428–§1481
pub mod etex_tokens; // [53a] §1413–§1419
pub mod etex_trace; // [53a] §1392–§1393, §1406–§1412, §1420–§1422, §1508–§1512
pub mod expand; // [25] §366–§401
pub mod extensions; // [53] §1340–§1378
pub mod files; // [29] §511–§538
pub mod hash; // [18] §256–§267
pub mod host; // host interface: §27 files, §33 terminal, §73/§82 error records
pub mod hyphen; // [42] §919–§941
pub mod input_maint; // [23] §321–§331
pub mod input_stack; // [22] §300–§320
pub mod io; // [3] §25–§37
pub mod linebreak; // [38] §813–§861
pub mod linebreak_post; // [39] §862–§890
pub mod main_control; // [46] §1029–§1054
pub mod main_program; // [51] §1330–§1337
pub mod math_struct; // [34] §680–§698
pub mod math_sub; // [35] §699–§718
pub mod mem_layout; // [11] §162–§172
pub mod memory; // [9] §115–§132
pub mod mlist; // [36] §719–§767
pub mod mode_indep; // [49] §1208–§1298
pub mod nest; // [16] §211–§219
pub mod nodes; // [10] §133–§161
pub mod pack; // [33] §644–§679
pub mod packed; // [8] §110–§114
pub mod paged; // host layer: arrays on zero-fill pages of their own
pub mod page; // [45] §980–§1028
pub mod pdftex; // pdftex.web §442–§450, §494–§498, §673–§708, §1537–§1584
pub mod posthyph; // [41] §900–§918
pub mod prehyph; // [40] §891–§899
pub mod printing; // [5] §54–§71
pub mod save; // [19] §268–§288
pub mod scan; // [26] §402–§463
pub mod scanner; // [24] §332–§365
pub mod shipout; // [32] §592–§643
pub mod snapshot; // host interface: `Clone` of `Globals` (used ranges of the big arrays)
pub mod strings; // [4] §38–§53
pub mod syntax; // [21] §297–§299
pub mod tfm; // [30] §539–§582
pub mod tokens; // [20] §289–§296
pub mod trie_init; // [43] §942–§966
pub mod vsplit; // [44] §967–§979

/// Everything a chapter module needs: all WEB constants of all chapters,
/// the packed types and the file types. Each module says
/// `use crate::prelude::*;` so WEB names resolve as in tex.web.
#[allow(unused_imports)]
pub mod prelude {
    pub use crate::align::*;
    pub use crate::arith::*;
    pub use crate::build_boxes::*;
    pub use crate::build_math::*;
    pub use crate::build_tokens::*;
    pub use crate::chars::*;
    pub use crate::commands::*;
    pub use crate::conditional::*;
    pub use crate::constants::*;
    pub use crate::copy::*;
    pub use crate::debug::*;
    pub use crate::destroy::*;
    pub use crate::display::*;
    pub use crate::dump::*;
    pub use crate::dvi::*;
    pub use crate::eqtb::*;
    pub use crate::errors::*;
    pub use crate::etex_cond::*;
    pub use crate::etex_expr::*;
    pub use crate::etex_mode::*;
    pub use crate::etex_para::*;
    pub use crate::etex_pseudo::*;
    pub use crate::etex_sparse::*;
    pub use crate::etex_texxet::*;
    pub use crate::etex_tokens::*;
    pub use crate::etex_trace::*;
    pub use crate::expand::*;
    pub use crate::extensions::*;
    pub use crate::files::*;
    pub use crate::globals::{InStateRecord, ListStateRecord};
    pub use crate::hash::*;
    pub use crate::host::*;
    pub use crate::hyphen::*;
    pub use crate::input_maint::*;
    pub use crate::input_stack::*;
    pub use crate::io::*;
    pub use crate::linebreak::*;
    pub use crate::linebreak_post::*;
    pub use crate::main_control::*;
    pub use crate::main_program::*;
    pub use crate::math_struct::*;
    pub use crate::math_sub::*;
    pub use crate::mem_layout::*;
    pub use crate::memory::*;
    pub use crate::mlist::*;
    pub use crate::mode_indep::*;
    pub use crate::nest::*;
    pub use crate::nodes::*;
    pub use crate::pack::*;
    pub use crate::packed::*;
    pub use crate::page::*;
    pub use crate::pdftex::*;
    pub use crate::posthyph::*;
    pub use crate::prehyph::*;
    pub use crate::printing::*;
    pub use crate::save::*;
    pub use crate::scan::*;
    pub use crate::scanner::*;
    pub use crate::shipout::*;
    pub use crate::strings::*;
    pub use crate::syntax::*;
    pub use crate::tfm::*;
    pub use crate::tokens::*;
    pub use crate::trie_init::*;
    pub use crate::vsplit::*;
}
