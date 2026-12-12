//! [10] Data structures for boxes and their friends (tex.web §133–§161).

use crate::globals::Globals;
#[allow(unused_imports)]
use crate::prelude::*;

/// WEB string constants of this module that are used as `str_number`
/// values (`self.s("...")`); `get_strings_started` preloads them (§51).
pub(crate) const POOL: &[&str] = &[];

/// §135 `box_node_size`: number of words to allocate for a box node
pub const BOX_NODE_SIZE: i32 = 7;
/// §135 `depth_offset`: position of `depth` field in a box node
pub const DEPTH_OFFSET: i32 = 2;
/// §135 `glue_offset`: position of `glue_set` in a box node
pub const GLUE_OFFSET: i32 = 6;
/// §135 `height_offset`: position of `height` field in a box node
pub const HEIGHT_OFFSET: i32 = 3;
/// §135 `hlist_node`: `type` of hlist nodes
pub const HLIST_NODE: i32 = 0;
/// §135 `list_offset`: position of `list_ptr` field in a box node
pub const LIST_OFFSET: i32 = 5;
/// §135 `normal`: the most common case when several cases are named
pub const NORMAL: i32 = 0;
/// §135 `shrinking`: glue setting applies to the shrink components
pub const SHRINKING: i32 = 2;
/// §135 `stretching`: glue setting applies to the stretch components
pub const STRETCHING: i32 = 1;
/// §135 `width_offset`: position of `width` field in a box node
pub const WIDTH_OFFSET: i32 = 1;
/// §137 `vlist_node`: `type` of vlist nodes
pub const VLIST_NODE: i32 = 1;
/// §138 `null_flag`: -2^{30}, signifies a missing item
pub const NULL_FLAG: i32 = -0o10000000000;
/// §138 `rule_node`: `type` of rule nodes
pub const RULE_NODE: i32 = 2;
/// §138 `rule_node_size`: number of words to allocate for a rule node
pub const RULE_NODE_SIZE: i32 = 4;
/// §140 `ins_node`: `type` of insertion nodes
pub const INS_NODE: i32 = 3;
/// §140 `ins_node_size`: number of words to allocate for an insertion
pub const INS_NODE_SIZE: i32 = 5;
/// §141 `mark_node`: `type` of a mark node
pub const MARK_NODE: i32 = 4;
/// §141 `small_node_size`: number of words to allocate for most node types
pub const SMALL_NODE_SIZE: i32 = 2;
/// §142 `adjust_node`: `type` of an adjust node
pub const ADJUST_NODE: i32 = 5;
/// §143 `ligature_node`: `type` of a ligature node
pub const LIGATURE_NODE: i32 = 6;
/// §145 `disc_node`: `type` of a discretionary node
pub const DISC_NODE: i32 = 7;
/// §146 `whatsit_node`: `type` of special extension nodes
pub const WHATSIT_NODE: i32 = 8;
/// §147 `after`: `subtype` for math node that winds up a formula
pub const AFTER: i32 = 1;
/// §147 `before`: `subtype` for math node that introduces a formula
pub const BEFORE: i32 = 0;
/// §147 `math_node`: `type` of a math node
pub const MATH_NODE: i32 = 9;
/// §149 `a_leaders`: `subtype` for aligned leaders
pub const A_LEADERS: i32 = 100;
/// §149 `c_leaders`: `subtype` for centered leaders
pub const C_LEADERS: i32 = 101;
/// §149 `cond_math_glue`: special `subtype` to suppress glue in the next node
pub const COND_MATH_GLUE: i32 = 98;
/// §149 `glue_node`: `type` of node that points to a glue specification
pub const GLUE_NODE: i32 = 10;
/// §149 `mu_glue`: `subtype` for math glue
pub const MU_GLUE: i32 = 99;
/// §149 `x_leaders`: `subtype` for expanded leaders
pub const X_LEADERS: i32 = 102;
/// §150 `fil`: first-order infinity
pub const FIL: i32 = 1;
/// §150 `fill`: second-order infinity
pub const FILL: i32 = 2;
/// §150 `filll`: third-order infinity
pub const FILLL: i32 = 3;
/// §150 `glue_spec_size`: number of words to allocate for a glue specification
pub const GLUE_SPEC_SIZE: i32 = 4;
/// §155 `acc_kern`: `subtype` of kern nodes from accents
pub const ACC_KERN: i32 = 2;
/// §155 `explicit`: `subtype` of kern nodes from .{kern} and .{/}
pub const EXPLICIT: i32 = 1;
/// §155 `kern_node`: `type` of a kern node
pub const KERN_NODE: i32 = 11;
/// §157 `eject_penalty`: ``negatively infinite'' penalty value
pub const EJECT_PENALTY: i32 = -INF_PENALTY;
/// §157 `inf_penalty`: ``infinite'' penalty value
pub const INF_PENALTY: i32 = INF_BAD;
/// §157 `penalty_node`: `type` of a penalty node
pub const PENALTY_NODE: i32 = 12;
/// §159 `unset_node`: `type` for an unset node
pub const UNSET_NODE: i32 = 13;

impl Globals {
    /// §136 `new_null_box` — `function new_null_box:pointer;`
    pub fn new_null_box(&mut self) -> i32 {
        self.unported(136)
    }

    /// §139 `new_rule` — `function new_rule:pointer;`
    pub fn new_rule(&mut self) -> i32 {
        self.unported(139)
    }

    /// §144 `new_ligature` — `function new_ligature(f,c:quarterword; q:pointer):pointer;`
    pub fn new_ligature(&mut self, f: i32, c: i32, q: i32) -> i32 {
        let _ = (f, c, q);
        self.unported(144)
    }

    /// §144 `new_lig_item` — `function new_lig_item(c:quarterword):pointer;`
    pub fn new_lig_item(&mut self, c: i32) -> i32 {
        let _ = (c,);
        self.unported(144)
    }

    /// §145 `new_disc` — `function new_disc:pointer;`
    pub fn new_disc(&mut self) -> i32 {
        self.unported(145)
    }

    /// §147 `new_math` — `function new_math(w:scaled;s:small_number):pointer;`
    pub fn new_math(&mut self, w: i32, s: i32) -> i32 {
        let _ = (w, s);
        self.unported(147)
    }

    /// §151 `new_spec` — `function new_spec(p:pointer):pointer;`
    pub fn new_spec(&mut self, p: i32) -> i32 {
        let _ = (p,);
        self.unported(151)
    }

    /// §152 `new_param_glue` — `function new_param_glue(n:small_number):pointer;`
    pub fn new_param_glue(&mut self, n: i32) -> i32 {
        let _ = (n,);
        self.unported(152)
    }

    /// §153 `new_glue` — `function new_glue(q:pointer):pointer;`
    pub fn new_glue(&mut self, q: i32) -> i32 {
        let _ = (q,);
        self.unported(153)
    }

    /// §154 `new_skip_param` — `function new_skip_param(n:small_number):pointer;`
    pub fn new_skip_param(&mut self, n: i32) -> i32 {
        let _ = (n,);
        self.unported(154)
    }

    /// §156 `new_kern` — `function new_kern(w:scaled):pointer;`
    pub fn new_kern(&mut self, w: i32) -> i32 {
        let _ = (w,);
        self.unported(156)
    }

    /// §158 `new_penalty` — `function new_penalty(m:integer):pointer;`
    pub fn new_penalty(&mut self, m: i32) -> i32 {
        let _ = (m,);
        self.unported(158)
    }
}

impl Globals {
    crate::mem_field!(
        /// §133 `type(#) == mem[#].hh.b0`: identifies what kind of node this is
        /// (`type` is a Rust keyword, hence `type_`).
        type_, set_type, b0, set_b0, 0
    );
    crate::mem_field!(
        /// §133 `subtype(#) == mem[#].hh.b1`: secondary identification.
        subtype, set_subtype, b1, set_b1, 0
    );
    crate::mem_field!(
        /// §134 `font == type`: the font code in a `char_node`.
        font, set_font, b0, set_b0, 0
    );
    crate::mem_field!(
        /// §134 `character == subtype`: the character code in a `char_node`.
        character, set_character, b1, set_b1, 0
    );
    crate::mem_field!(
        /// §135 `width(#) == mem[#+width_offset].sc`: width of the box, in sp.
        width, set_width, sc, set_sc, WIDTH_OFFSET
    );
    crate::mem_field!(
        /// §135 `depth(#) == mem[#+depth_offset].sc`: depth of the box, in sp.
        depth, set_depth, sc, set_sc, DEPTH_OFFSET
    );
    crate::mem_field!(
        /// §135 `height(#) == mem[#+height_offset].sc`: height of the box, in sp.
        height, set_height, sc, set_sc, HEIGHT_OFFSET
    );
    crate::mem_field!(
        /// §135 `shift_amount(#) == mem[#+4].sc`: repositioning distance, in sp.
        shift_amount, set_shift_amount, sc, set_sc, 4
    );
    crate::mem_field!(
        /// §135 `list_ptr(#) == link(#+list_offset)`: beginning of the list inside the box.
        list_ptr, set_list_ptr, rh, set_rh, LIST_OFFSET
    );
    crate::mem_field!(
        /// §135 `glue_order(#) == subtype(#+list_offset)`: applicable order of infinity.
        glue_order, set_glue_order, b1, set_b1, LIST_OFFSET
    );
    crate::mem_field!(
        /// §135 `glue_sign(#) == type(#+list_offset)`: stretching or shrinking.
        glue_sign, set_glue_sign, b0, set_b0, LIST_OFFSET
    );

    /// §135 `glue_set(#) == mem[#+glue_offset].gr`: the glue setting ratio.
    /// Example: after `set_glue_set(p, 0.5)` -> `0.5`.
    #[inline]
    pub fn glue_set(&self, p: i32) -> f64 {
        self.mem[p + GLUE_OFFSET].gr()
    }
    /// §135 set `glue_set(#)`; §109 `set_glue_ratio_zero` is `set_glue_set(p, 0.0)`.
    #[inline]
    pub fn set_glue_set(&mut self, p: i32, v: f64) {
        self.mem[p + GLUE_OFFSET].set_gr(v)
    }

    /// §134 `is_char_node(#) == (#>=hi_mem_min)`.
    /// Example: a pointer from `get_avail` -> `true`.
    #[inline]
    pub fn is_char_node(&self, p: i32) -> bool {
        p >= self.hi_mem_min
    }

    crate::mem_field!(
        /// §140 `float_cost(#) == mem[#+1].int`: the `floating_penalty` to be used.
        float_cost, set_float_cost, int, set_int, 1
    );
    crate::mem_field!(
        /// §140 `ins_ptr(#) == info(#+4)`: the vertical list to be inserted.
        ins_ptr, set_ins_ptr, lh, set_lh, 4
    );
    crate::mem_field!(
        /// §140 `split_top_ptr(#) == link(#+4)`: the `split_top_skip` to be used.
        split_top_ptr, set_split_top_ptr, rh, set_rh, 4
    );
    crate::mem_field!(
        /// §141 `mark_ptr(#) == mem[#+1].int`: head of the token list for a mark.
        mark_ptr, set_mark_ptr, int, set_int, 1
    );
    crate::mem_field!(
        /// §142 `adjust_ptr == mark_ptr`: vertical list moved out of horizontal list.
        adjust_ptr, set_adjust_ptr, int, set_int, 1
    );

    /// §143 `lig_char(#) == #+1`: the word where the ligature is to be found.
    /// Example: `lig_char(100) -> 101`.
    #[inline]
    pub fn lig_char(&self, p: i32) -> i32 {
        p + 1
    }

    crate::mem_field!(
        /// §143 `lig_ptr(#) == link(lig_char(#))`: the list of characters.
        lig_ptr, set_lig_ptr, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §145 `replace_count == subtype`: how many subsequent nodes to replace.
        replace_count, set_replace_count, b1, set_b1, 0
    );
    crate::mem_field!(
        /// §145 `pre_break == llink`: text that precedes a discretionary break.
        pre_break, set_pre_break, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §145 `post_break == rlink`: text that follows a discretionary break.
        post_break, set_post_break, rh, set_rh, 1
    );

    /// §148 `precedes_break(#) == (type(#)<math_node)`.
    #[inline]
    pub fn precedes_break(&self, p: i32) -> bool {
        self.type_(p) < MATH_NODE
    }
    /// §148 `non_discardable(#) == (type(#)<math_node)`.
    #[inline]
    pub fn non_discardable(&self, p: i32) -> bool {
        self.type_(p) < MATH_NODE
    }

    crate::mem_field!(
        /// §149 `glue_ptr == llink`: pointer to a glue specification.
        glue_ptr, set_glue_ptr, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §149 `leader_ptr == rlink`: pointer to box or rule node for leaders.
        leader_ptr, set_leader_ptr, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §150 `glue_ref_count(#) == link(#)`: reference count of a glue specification.
        glue_ref_count, set_glue_ref_count, rh, set_rh, 0
    );
    crate::mem_field!(
        /// §150 `stretch(#) == mem[#+2].sc`: the stretchability of this glob of glue.
        stretch, set_stretch, sc, set_sc, 2
    );
    crate::mem_field!(
        /// §150 `shrink(#) == mem[#+3].sc`: the shrinkability of this glob of glue.
        shrink, set_shrink, sc, set_sc, 3
    );
    crate::mem_field!(
        /// §150 `stretch_order == type`: order of infinity for stretching.
        stretch_order, set_stretch_order, b0, set_b0, 0
    );
    crate::mem_field!(
        /// §150 `shrink_order == subtype`: order of infinity for shrinking.
        shrink_order, set_shrink_order, b1, set_b1, 0
    );
    crate::mem_field!(
        /// §157 `penalty(#) == mem[#+1].int`: the added cost of breaking a list here.
        penalty, set_penalty, int, set_int, 1
    );
    crate::mem_field!(
        /// §159 `glue_stretch(#) == mem[#+glue_offset].sc`: total stretch in an unset node.
        glue_stretch, set_glue_stretch, sc, set_sc, GLUE_OFFSET
    );
    crate::mem_field!(
        /// §159 `glue_shrink == shift_amount`: total shrink in an unset node.
        glue_shrink, set_glue_shrink, sc, set_sc, 4
    );
    crate::mem_field!(
        /// §159 `span_count == subtype`: indicates the number of spanned columns.
        span_count, set_span_count, b1, set_b1, 0
    );

    /// §138 `is_running(#) == (#=null_flag)`: tests for a running dimension.
    #[inline]
    pub fn is_running(&self, d: i32) -> bool {
        d == NULL_FLAG
    }
}
