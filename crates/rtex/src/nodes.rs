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
/// §147 (etex.ch) `begin_LR_type(#)==(#-after+before)`: the begin code
/// matching end code `x`. Example: `begin_lr_type(END_L_CODE) -> BEGIN_L_CODE`.
#[inline]
pub const fn begin_lr_type(x: i32) -> i32 {
    x - AFTER + BEFORE
}
/// §147 (etex.ch) `M_code=2`
pub const M_CODE: i32 = 2;
/// §147 (etex.ch) `begin_M_code=M_code+before`: `subtype` for `\beginM` node
pub const BEGIN_M_CODE: i32 = M_CODE + BEFORE;
/// §147 (etex.ch) `end_M_code=M_code+after`: `subtype` for `\endM` node
pub const END_M_CODE: i32 = M_CODE + AFTER;
/// §147 (etex.ch) `L_code=4`
pub const L_CODE: i32 = 4;
/// §147 (etex.ch) `begin_L_code=L_code+begin_M_code`: `subtype` for
/// `\beginL` node
pub const BEGIN_L_CODE: i32 = L_CODE + BEGIN_M_CODE;
/// §147 (etex.ch) `end_L_code=L_code+end_M_code`: `subtype` for `\endL` node
pub const END_L_CODE: i32 = L_CODE + END_M_CODE;
/// §147 (etex.ch) `R_code=L_code+L_code`
pub const R_CODE: i32 = L_CODE + L_CODE;
/// §147 (etex.ch) `begin_R_code=R_code+begin_M_code`: `subtype` for
/// `\beginR` node
pub const BEGIN_R_CODE: i32 = R_CODE + BEGIN_M_CODE;
/// §147 (etex.ch) `end_R_code=R_code+end_M_code`: `subtype` for `\endR` node
pub const END_R_CODE: i32 = R_CODE + END_M_CODE;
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
    /// §136 `new_null_box`: creates a new box node (an empty `hlist_node`).
    /// Example: `new_null_box()` -> width/depth/height 0, `list_ptr=null`.
    pub fn new_null_box(&mut self) -> i32 {
        let p = self.get_node(BOX_NODE_SIZE);
        self.set_type(p, HLIST_NODE);
        self.set_subtype(p, MIN_QUARTERWORD);
        self.set_width(p, 0);
        self.set_depth(p, 0);
        self.set_height(p, 0);
        self.set_shift_amount(p, 0);
        self.set_list_ptr(p, NULL);
        self.set_glue_sign(p, NORMAL);
        self.set_glue_order(p, NORMAL);
        self.set_glue_set(p, 0.0); // set_glue_ratio_zero
        p
    }

    /// §139 `new_rule`: a rule node with running dimensions.
    /// Example: `new_rule()` -> width/depth/height `null_flag`.
    pub fn new_rule(&mut self) -> i32 {
        let p = self.get_node(RULE_NODE_SIZE);
        self.set_type(p, RULE_NODE);
        self.set_subtype(p, 0); // the subtype is not used
        self.set_width(p, NULL_FLAG);
        self.set_depth(p, NULL_FLAG);
        self.set_height(p, NULL_FLAG);
        p
    }

    /// §144 `new_ligature`: a ligature node for font `f`, character `c`
    /// and original characters `q`. Example: `fi` ligature over `f`,`i`.
    pub fn new_ligature(&mut self, f: i32, c: i32, q: i32) -> i32 {
        let p = self.get_node(SMALL_NODE_SIZE);
        self.set_type(p, LIGATURE_NODE);
        self.set_font(self.lig_char(p), f);
        self.set_character(self.lig_char(p), c);
        self.set_lig_ptr(p, q);
        self.set_subtype(p, 0);
        p
    }

    /// §144 `new_lig_item`: an item of the `lig_stack`.
    /// Example: `new_lig_item(c)` -> `character=c`, `lig_ptr=null`.
    pub fn new_lig_item(&mut self, c: i32) -> i32 {
        let p = self.get_node(SMALL_NODE_SIZE);
        self.set_character(p, c);
        self.set_lig_ptr(p, NULL);
        p
    }

    /// §145 `new_disc`: creates an empty `disc_node`.
    /// Example: `new_disc()` -> `replace_count=0`, empty pre/post break.
    pub fn new_disc(&mut self) -> i32 {
        let p = self.get_node(SMALL_NODE_SIZE);
        self.set_type(p, DISC_NODE);
        self.set_replace_count(p, 0);
        self.set_pre_break(p, NULL);
        self.set_post_break(p, NULL);
        p
    }

    /// §147 `new_math`: a math node of width `w` and subtype `s`.
    /// Example: `new_math(0, before)`.
    pub fn new_math(&mut self, w: i32, s: i32) -> i32 {
        let p = self.get_node(SMALL_NODE_SIZE);
        self.set_type(p, MATH_NODE);
        self.set_subtype(p, s);
        self.set_width(p, w);
        p
    }

    /// §151 `new_spec`: duplicates a glue specification.
    /// Example: `new_spec(zero_glue)` -> a fresh `0pt` spec, ref count null.
    pub fn new_spec(&mut self, p: i32) -> i32 {
        let q = self.get_node(GLUE_SPEC_SIZE);
        self.mem[q] = self.mem[p];
        self.set_glue_ref_count(q, NULL);
        self.set_width(q, self.width(p));
        self.set_stretch(q, self.stretch(p));
        self.set_shrink(q, self.shrink(p));
        q
    }

    /// §152 `new_param_glue`: a glue node for glue parameter number `n`.
    /// Example: `new_param_glue(baseline_skip_code)`.
    pub fn new_param_glue(&mut self, n: i32) -> i32 {
        let p = self.get_node(SMALL_NODE_SIZE);
        self.set_type(p, GLUE_NODE);
        self.set_subtype(p, n + 1);
        self.set_leader_ptr(p, NULL);
        let q = self.glue_par(n); // §224 Current mem equivalent of glue parameter number n
        self.set_glue_ptr(p, q);
        self.add_glue_ref(q);
        p
    }

    /// §153 `new_glue`: an anonymous glue node pointing to spec `q`.
    /// Example: `new_glue(fil_glue)`.
    pub fn new_glue(&mut self, q: i32) -> i32 {
        let p = self.get_node(SMALL_NODE_SIZE);
        self.set_type(p, GLUE_NODE);
        self.set_subtype(p, NORMAL);
        self.set_leader_ptr(p, NULL);
        self.set_glue_ptr(p, q);
        self.add_glue_ref(q);
        p
    }

    /// §154 `new_skip_param`: a glue node with a fresh copy of glue
    /// parameter `n`; `temp_ptr` points to the new spec.
    /// Example: `new_skip_param(split_top_skip_code)`.
    pub fn new_skip_param(&mut self, n: i32) -> i32 {
        let g = self.glue_par(n);
        self.temp_ptr = self.new_spec(g);
        let p = self.new_glue(self.temp_ptr);
        self.set_glue_ref_count(self.temp_ptr, NULL);
        self.set_subtype(p, n + 1);
        p
    }

    /// §156 `new_kern`: a kern node having width `w`.
    /// Example: `new_kern(-65536)`.
    pub fn new_kern(&mut self, w: i32) -> i32 {
        let p = self.get_node(SMALL_NODE_SIZE);
        self.set_type(p, KERN_NODE);
        self.set_subtype(p, NORMAL);
        self.set_width(p, w);
        p
    }

    /// §158 `new_penalty`: a penalty node of penalty `m`.
    /// Example: `new_penalty(inf_penalty)`.
    pub fn new_penalty(&mut self, m: i32) -> i32 {
        let p = self.get_node(SMALL_NODE_SIZE);
        self.set_type(p, PENALTY_NODE);
        self.set_subtype(p, 0); // the subtype is not used
        self.set_penalty(p, m);
        p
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
        /// §141 (etex.ch) `mark_ptr(#) == link(#+1)`: head of the token list
        /// for a mark.
        mark_ptr, set_mark_ptr, rh, set_rh, 1
    );
    crate::mem_field!(
        /// §141 (etex.ch) `mark_class(#) == info(#+1)`: the mark class.
        mark_class, set_mark_class, lh, set_lh, 1
    );
    crate::mem_field!(
        /// §142 (etex.ch) `adjust_ptr(#) == mem[#+1].int`: vertical list moved
        /// out of horizontal list.
        adjust_ptr, set_adjust_ptr, int, set_int, 1
    );

    /// §147 (etex.ch) `end_LR(#)==odd(subtype(#))`: is math node `p` an
    /// end node (`\endM`, `\endL`, `\endR`, or `after`)?
    /// Example: `\endL` node -> `true`.
    #[inline]
    pub fn end_lr(&self, p: i32) -> bool {
        odd(self.subtype(p))
    }

    /// §147 (etex.ch) `end_LR_type(#)==(L_code*(subtype(#) div L_code)+end_M_code)`:
    /// the end code matching math node `p`.
    /// Example: `\beginR` node -> `end_R_code`.
    #[inline]
    pub fn end_lr_type(&self, p: i32) -> i32 {
        L_CODE * (self.subtype(p) / L_CODE) + END_M_CODE
    }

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
