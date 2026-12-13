//! The global variables of tex.web, collected in one struct.
//!
//! Every `@<Global variables@>` fragment of tex.web becomes a field of
//! [`Globals`] with the WEB name in snake_case; every procedure becomes a
//! method `impl Globals` in the module of its chapter. Pascal arrays keep
//! their index ranges through [`PArray`] (the four largest, `mem`,
//! `font_info`, `str_pool` and `str_start`, through [`PagedArray`], which
//! takes zero-fill pages of its own). The single owner of all TeX state is
//! the one `Globals` value created by [`Globals::new`].

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::paged::PagedArray;
#[allow(unused_imports)]
use crate::prelude::*;

/// §212 `list_state_record`: the state of one semantic level.
#[derive(Clone, Copy, Default, Debug)]
pub struct ListStateRecord {
    /// `mode_field`: `-mmode..mmode`.
    pub mode_field: i32,
    /// `head_field`: header node of the list.
    pub head_field: i32,
    /// `tail_field`: final node on the list.
    pub tail_field: i32,
    /// `pg_field`: `prev_graf`.
    pub pg_field: i32,
    /// `ml_field`: `mode_line`.
    pub ml_field: i32,
    /// `aux_field`: `prev_depth` / `space_factor`+`clang` / `incompleat_noad`.
    pub aux_field: MemoryWord,
    /// §212 (etex.ch) `eTeX_aux_field`: auxiliary data for e-TeX, known as
    /// `LR_save` (vertical modes), `LR_box` (display math mode) and
    /// `delim_ptr` (math mode).
    pub etex_aux_field: i32,
}

/// §300 `in_state_record`: the state of one input level.
#[derive(Clone, Copy, Default, Debug)]
pub struct InStateRecord {
    /// `state_field`: scanner state, or `token_list`.
    pub state_field: i32,
    /// `index_field`: file level or token list type.
    pub index_field: i32,
    /// `start_field`: starting position in `buffer` or token list.
    pub start_field: i32,
    /// `loc_field`: location of first unread character / token.
    pub loc_field: i32,
    /// `limit_field`: end of current line, or `param_start`.
    pub limit_field: i32,
    /// `name_field`: name of the current file, or macro `cs` pointer.
    pub name_field: i32,
}

/// Every global variable of tex.web (§13 … §1345), plus the host
/// interface of the system-dependent parts (`crate::host`).
///
/// `Clone` (snapshot.rs) duplicates the whole engine state (a snapshot);
/// it needs every open file to be in memory or discarded, since an open
/// disk file cannot be duplicated (`io::AlphaFile`'s `clone`).
pub struct Globals {
    /// §13 `bad`: is some "constant" wrong?
    pub bad: i32,
    /// §20 `xord`: specifies conversion of input characters.
    pub xord: PArray<i32>,
    /// §20 `xchr`: specifies conversion of output characters.
    pub xchr: PArray<u8>,
    /// §26 `name_of_file`: `packed array[1..file_name_size] of char`.
    pub name_of_file: PArray<u8>,
    /// §26 `name_length`: this many characters of `name_of_file` are relevant.
    pub name_length: i32,
    /// §30 `buffer`: lines of characters being read.
    pub buffer: PArray<i32>,
    /// §30 `first`: the first unused position in `buffer`.
    pub first: i32,
    /// §30 `last`: end of the line just input to `buffer`.
    pub last: i32,
    /// §30 `max_buf_stack`: largest index used in `buffer`.
    pub max_buf_stack: i32,
    /// §32 `term_in`: the terminal as an input file.
    pub term_in: AlphaFile,
    /// §32 `term_out`: the terminal as an output file.
    pub term_out: AlphaFile,
    /// §37 system-dependent: the first input line taken from the command
    /// line, consumed by `init_terminal`; `None` means prompt with `**`.
    pub command_line: Option<Vec<u8>>,
    /// §39 `str_pool`: the characters.
    pub str_pool: PagedArray<u8>,
    /// §39 `str_start`: the starting pointers.
    pub str_start: PagedArray<i32>,
    /// §39 `pool_ptr`: first unused position in `str_pool`.
    pub pool_ptr: i32,
    /// §39 `str_ptr`: number of the current string being created.
    pub str_ptr: i32,
    /// §39 `init_pool_ptr`: the starting value of `pool_ptr`.
    pub init_pool_ptr: i32,
    /// §39 `init_str_ptr`: the starting value of `str_ptr`.
    pub init_str_ptr: i32,
    /// §54 `log_file`: transcript of TeX session.
    pub log_file: AlphaFile,
    /// §54 `selector`: where to print a message.
    pub selector: i32,
    /// §54 `dig`: digits in a number being output.
    pub dig: [i32; 23],
    /// §54 `tally`: the number of characters recently printed.
    pub tally: i32,
    /// §54 `term_offset`: the number of characters on the current terminal line.
    pub term_offset: i32,
    /// §54 `file_offset`: the number of characters on the current file line.
    pub file_offset: i32,
    /// §54 `trick_buf`: circular buffer for pseudoprinting.
    pub trick_buf: PArray<i32>,
    /// §54 `trick_count`: threshold for pseudoprinting.
    pub trick_count: i32,
    /// §54 `first_count`: another variable for pseudoprinting.
    pub first_count: i32,
    /// §73 `interaction`: current level of interaction.
    pub interaction: i32,
    /// §76 `deletions_allowed`: is it safe for `error` to call `get_token`?
    pub deletions_allowed: bool,
    /// §76 `set_box_allowed`: is it safe to do a `\setbox` assignment?
    pub set_box_allowed: bool,
    /// §76 `history`: has the source input been clean so far?
    pub history: i32,
    /// §76 `error_count`: the number of scrolled errors since the last
    /// paragraph ended.
    pub error_count: i32,
    /// §79 `help_line`: helps for the next `error` (WEB string literals).
    pub help_line: [&'static str; 6],
    /// §79 `help_ptr`: the number of help lines present.
    pub help_ptr: i32,
    /// §79 `use_err_help`: should the `err_help` list be shown?
    pub use_err_help: bool,
    /// §96 `interrupt`: should TeX pause for instructions?
    pub interrupt: i32,
    /// §96 `OK_to_interrupt`: should interrupts be observed?
    pub ok_to_interrupt: bool,
    /// System-dependent (§96, host interface): the signal by which
    /// another thread of the host interrupts TeX, standing in for an
    /// operating system's interrupt handler; `check_interrupt` turns a
    /// raised signal into `interrupt:=1` and lowers it. `None`: no
    /// interrupts (tex.web's default). A clone has `None` (it never
    /// shares the original's signal).
    pub interrupt_signal: Option<Arc<AtomicBool>>,
    /// §104 `arith_error`: has arithmetic overflow occurred recently?
    pub arith_error: bool,
    /// §104 `remainder`: amount subtracted to get an exact division.
    pub remainder: i32,
    /// §115 `temp_ptr`: a pointer variable for occasional emergency use.
    pub temp_ptr: i32,
    /// §116 `mem`: the big dynamic storage area.
    pub mem: PagedArray<MemoryWord>,
    /// §116 `lo_mem_max`: the largest location of variable-size memory in use.
    pub lo_mem_max: i32,
    /// §116 `hi_mem_min`: the smallest location of one-word memory in use.
    pub hi_mem_min: i32,
    /// §117 `var_used`: how much variable-size memory is in use.
    pub var_used: i32,
    /// §117 `dyn_used`: how much one-word memory is in use.
    pub dyn_used: i32,
    /// §118 `avail`: head of the list of available one-word nodes.
    pub avail: i32,
    /// §118 `mem_end`: the last one-word node used in `mem`.
    pub mem_end: i32,
    /// §124 `rover`: points to some node in the list of empties.
    pub rover: i32,
    /// §165 `free`: free cells (debug).
    #[cfg(feature = "debug")]
    pub free: PArray<bool>,
    /// §165 `was_free`: previously free cells (debug).
    #[cfg(feature = "debug")]
    pub was_free: PArray<bool>,
    /// §165 `was_mem_end`: previous `mem_end` (debug).
    #[cfg(feature = "debug")]
    pub was_mem_end: i32,
    /// §165 `was_lo_max`: previous `lo_mem_max` (debug).
    #[cfg(feature = "debug")]
    pub was_lo_max: i32,
    /// §165 `was_hi_min`: previous `hi_mem_min` (debug).
    #[cfg(feature = "debug")]
    pub was_hi_min: i32,
    /// §165 `panicking`: do we want to check memory constantly? (debug)
    #[cfg(feature = "debug")]
    pub panicking: bool,
    /// §173 `font_in_short_display`: an internal font number.
    pub font_in_short_display: i32,
    /// §181 `depth_threshold`: maximum nesting depth in box displays.
    pub depth_threshold: i32,
    /// §181 `breadth_max`: maximum number of items shown at the same list level.
    pub breadth_max: i32,
    /// §213 `nest`: the semantic nest.
    pub nest: PArray<ListStateRecord>,
    /// §213 `nest_ptr`: first unused location of `nest`.
    pub nest_ptr: i32,
    /// §213 `max_nest_stack`: maximum of `nest_ptr` when pushing.
    pub max_nest_stack: i32,
    /// §213 `cur_list`: the "top" semantic state.
    pub cur_list: ListStateRecord,
    /// §213 `shown_mode`: most recent mode shown by `\tracingcommands`.
    pub shown_mode: i32,
    /// §246 `old_setting`: saved `selector`.
    pub old_setting: i32,
    /// §246 `sys_time`: time supplied by external system.
    pub sys_time: i32,
    /// §246 `sys_day`: day supplied by external system.
    pub sys_day: i32,
    /// §246 `sys_month`: month supplied by external system.
    pub sys_month: i32,
    /// §246 `sys_year`: year supplied by external system.
    pub sys_year: i32,
    /// §253 `eqtb`: the table of equivalents, `active_base..eqtb_size`.
    pub eqtb: PArray<MemoryWord>,
    /// §253 `xeq_level`: levels of regions 5 and 6, `int_base..eqtb_size`.
    pub xeq_level: PArray<i32>,
    /// §256 `hash`: the hash table, `hash_base..undefined_control_sequence-1`.
    pub hash: PArray<TwoHalves>,
    /// §256 `hash_used`: allocation pointer for `hash`.
    pub hash_used: i32,
    /// §256 `no_new_control_sequence`: are new identifiers legal?
    pub no_new_control_sequence: bool,
    /// §256 `cs_count`: total number of known identifiers.
    pub cs_count: i32,
    /// §271 `save_stack`.
    pub save_stack: PArray<MemoryWord>,
    /// §271 `save_ptr`: first unused entry on `save_stack`.
    pub save_ptr: i32,
    /// §271 `max_save_stack`: maximum usage of save stack.
    pub max_save_stack: i32,
    /// §271 `cur_level`: current nesting level for groups.
    pub cur_level: i32,
    /// §271 `cur_group`: current group type.
    pub cur_group: i32,
    /// §271 `cur_boundary`: where the current level begins.
    pub cur_boundary: i32,
    /// §286 `mag_set`: if nonzero, this magnification should be used henceforth.
    pub mag_set: i32,
    /// §297 `cur_cmd`: current command set by `get_next`.
    pub cur_cmd: i32,
    /// §297 `cur_chr`: operand of current command.
    pub cur_chr: i32,
    /// §297 `cur_cs`: control sequence found here, zero if none found.
    pub cur_cs: i32,
    /// §297 `cur_tok`: packed representative of `cur_cmd` and `cur_chr`.
    pub cur_tok: i32,
    /// §301 `input_stack`.
    pub input_stack: PArray<InStateRecord>,
    /// §301 `input_ptr`: first unused location of `input_stack`.
    pub input_ptr: i32,
    /// §301 `max_in_stack`: largest value of `input_ptr` when pushing.
    pub max_in_stack: i32,
    /// §301 `cur_input`: the "top" input state.
    pub cur_input: InStateRecord,
    /// §304 `in_open`: the number of lines in the buffer, less one.
    pub in_open: i32,
    /// §304 `open_parens`: the number of open text files.
    pub open_parens: i32,
    /// §304 `input_file`: `array[1..max_in_open] of alpha_file`.
    pub input_file: PArray<AlphaFile>,
    /// §304 `line`: current line number in the current source file.
    pub line: i32,
    /// §304 `line_stack`: `array[1..max_in_open] of integer`.
    pub line_stack: PArray<i32>,
    /// §305 `scanner_status`: can a subfile end now?
    pub scanner_status: i32,
    /// §305 `warning_index`: identifier relevant to non-`normal` scanner status.
    pub warning_index: i32,
    /// §305 `def_ref`: reference count of token list being defined.
    pub def_ref: i32,
    /// §308 `param_stack`: token list pointers for parameters.
    pub param_stack: PArray<i32>,
    /// §308 `param_ptr`: first unused entry in `param_stack`.
    pub param_ptr: i32,
    /// §308 `max_param_stack`: largest value of `param_ptr`.
    pub max_param_stack: i32,
    /// §309 `align_state`: group level with respect to current alignment.
    pub align_state: i32,
    /// §310 `base_ptr`: shallowest level shown by `show_context`.
    pub base_ptr: i32,
    /// §333 `par_loc`: location of `\par` in `eqtb`.
    pub par_loc: i32,
    /// §333 `par_token`: token representing `\par`.
    pub par_token: i32,
    /// §361 `force_eof`: should the next `\input` be aborted early?
    pub force_eof: bool,
    /// §382 `cur_mark`: token lists for marks, `top_mark_code..split_bot_mark_code`.
    pub cur_mark: [i32; 5],
    /// §387 `long_state`: governs the acceptance of `\par`.
    pub long_state: i32,
    /// §388 `pstack`: arguments supplied to a macro.
    pub pstack: [i32; 9],
    /// §410 `cur_val`: value returned by numeric scanners.
    pub cur_val: i32,
    /// §410 `cur_val_level`: the "level" of this value.
    pub cur_val_level: i32,
    /// §438 `radix`: `scan_int` sets this to 8, 10, 16, or zero.
    pub radix: i32,
    /// §447 `cur_order`: order of infinity found by `scan_dimen`.
    pub cur_order: i32,
    /// §480 `read_file`: used for `\read`.
    pub read_file: PArray<AlphaFile>,
    /// §480 `read_open`: state of `read_file[n]`, `array[0..16]`.
    pub read_open: [i32; 17],
    /// §489 `cond_ptr`: top of the condition stack.
    pub cond_ptr: i32,
    /// §489 `if_limit`: upper bound on `fi_or_else` codes.
    pub if_limit: i32,
    /// §489 `cur_if`: type of conditional being worked on.
    pub cur_if: i32,
    /// §489 `if_line`: line where that conditional began.
    pub if_line: i32,
    /// §493 `skip_line`: skipping began here.
    pub skip_line: i32,
    /// §512 `cur_name`: name of file just scanned.
    pub cur_name: i32,
    /// §512 `cur_area`: file area just scanned, or `""`.
    pub cur_area: i32,
    /// §512 `cur_ext`: file extension just scanned, or `""`.
    pub cur_ext: i32,
    /// §513 `area_delimiter`: the most recent area delimiter, if any.
    pub area_delimiter: i32,
    /// §513 `ext_delimiter`: the relevant `.`, if any.
    pub ext_delimiter: i32,
    /// §513 (web2c tex.ch) `quoted_filename`: the current file name is
    /// inside `"…"` (system-dependent, see `more_name`).
    pub quoted_filename: bool,
    /// §520 `TEX_format_default`.
    pub tex_format_default: PArray<u8>,
    /// §527 `name_in_progress`: is a file name being scanned?
    pub name_in_progress: bool,
    /// §527 `job_name`: principal file name.
    pub job_name: i32,
    /// §527 `log_opened`: has the transcript file been opened?
    pub log_opened: bool,
    /// §532 `dvi_file`: the device-independent output goes here.
    pub dvi_file: ByteFile,
    /// §532 `output_file_name`: full name of the output file.
    pub output_file_name: i32,
    /// §532 `log_name`: full name of the log file.
    pub log_name: i32,
    /// §539 `tfm_file`.
    pub tfm_file: ByteFile,
    /// §549 `font_info`: the big collection of font data.
    pub font_info: PagedArray<MemoryWord>,
    /// §549 `fmem_ptr`: first unused word of `font_info`.
    pub fmem_ptr: i32,
    /// §549 `font_ptr`: largest internal font number in use.
    pub font_ptr: i32,
    /// §549 `font_check`: check sum.
    pub font_check: PArray<FourQuarters>,
    /// §549 `font_size`: "at" size.
    pub font_size: PArray<i32>,
    /// §549 `font_dsize`: "design" size.
    pub font_dsize: PArray<i32>,
    /// §549 `font_params`: how many font parameters are present.
    pub font_params: PArray<i32>,
    /// §549 `font_name`: name of the font.
    pub font_name: PArray<i32>,
    /// §549 `font_area`: area of the font.
    pub font_area: PArray<i32>,
    /// §549 `font_bc`: beginning (smallest) character code.
    pub font_bc: PArray<i32>,
    /// §549 `font_ec`: ending (largest) character code.
    pub font_ec: PArray<i32>,
    /// §549 `font_glue`: glue specification for interword space.
    pub font_glue: PArray<i32>,
    /// §549 `font_used`: has a character from this font appeared in the output?
    pub font_used: PArray<bool>,
    /// §549 `hyphen_char`: current `\hyphenchar` values.
    pub hyphen_char: PArray<i32>,
    /// §549 `skew_char`: current `\skewchar` values.
    pub skew_char: PArray<i32>,
    /// §549 `bchar_label`: start of `lig_kern` program for left boundary char.
    pub bchar_label: PArray<i32>,
    /// §549 `font_bchar`: boundary character, `non_char` if there is none.
    pub font_bchar: PArray<i32>,
    /// §549 `font_false_bchar`: `font_bchar` if it doesn't exist in the font.
    pub font_false_bchar: PArray<i32>,
    /// §550 `char_base`: base addresses for `char_info`.
    pub char_base: PArray<i32>,
    /// §550 `width_base`: base addresses for widths.
    pub width_base: PArray<i32>,
    /// §550 `height_base`: base addresses for heights.
    pub height_base: PArray<i32>,
    /// §550 `depth_base`: base addresses for depths.
    pub depth_base: PArray<i32>,
    /// §550 `italic_base`: base addresses for italic corrections.
    pub italic_base: PArray<i32>,
    /// §550 `lig_kern_base`: base addresses for ligature/kerning programs.
    pub lig_kern_base: PArray<i32>,
    /// §550 `kern_base`: base addresses for kerns.
    pub kern_base: PArray<i32>,
    /// §550 `exten_base`: base addresses for extensible recipes.
    pub exten_base: PArray<i32>,
    /// §550 `param_base`: base addresses for font parameters.
    pub param_base: PArray<i32>,
    /// §555 `null_character`: nonexistent character information.
    pub null_character: FourQuarters,
    /// §592 `total_pages`: the number of pages that have been shipped out.
    pub total_pages: i32,
    /// §592 `max_v`: maximum height-plus-depth of pages shipped so far.
    pub max_v: i32,
    /// §592 `max_h`: maximum width of pages shipped so far.
    pub max_h: i32,
    /// §592 `max_push`: deepest nesting of `push` commands encountered so far.
    pub max_push: i32,
    /// §592 `last_bop`: location of previous `bop` in the DVI output.
    pub last_bop: i32,
    /// §592 `dead_cycles`: recent outputs that didn't ship anything out.
    pub dead_cycles: i32,
    /// §592 `doing_leaders`: are we inside a leader box?
    pub doing_leaders: bool,
    /// §592 `c`: character in current `char_node`.
    pub c: i32,
    /// §592 `f`: font in current `char_node`.
    pub f: i32,
    /// §592 `rule_ht`: size of current rule being output.
    pub rule_ht: i32,
    /// §592 `rule_dp`: size of current rule being output.
    pub rule_dp: i32,
    /// §592 `rule_wd`: size of current rule being output.
    pub rule_wd: i32,
    /// §592 `g`: current glue specification.
    pub g: i32,
    /// §592 `lq`: quantity used in calculations for leaders.
    pub lq: i32,
    /// §592 `lr`: quantity used in calculations for leaders.
    pub lr: i32,
    /// §595 `dvi_buf`: buffer for DVI output.
    pub dvi_buf: PArray<u8>,
    /// §595 `half_buf`: half of `dvi_buf_size`.
    pub half_buf: i32,
    /// §595 `dvi_limit`: end of the current half buffer.
    pub dvi_limit: i32,
    /// §595 `dvi_ptr`: the next available buffer address.
    pub dvi_ptr: i32,
    /// §595 `dvi_offset`: `dvi_buf_size` times the number of times the output
    /// buffer has been fully emptied.
    pub dvi_offset: i32,
    /// §595 `dvi_gone`: the number of bytes already output to `dvi_file`.
    pub dvi_gone: i32,
    /// §605 `down_ptr`: head of the down stack.
    pub down_ptr: i32,
    /// §605 `right_ptr`: head of the right stack.
    pub right_ptr: i32,
    /// §616 `dvi_h`: a DVI reader program thinks we are here.
    pub dvi_h: i32,
    /// §616 `dvi_v`: a DVI reader program thinks we are here.
    pub dvi_v: i32,
    /// §616 `cur_h`: TeX thinks we are here.
    pub cur_h: i32,
    /// §616 `cur_v`: TeX thinks we are here.
    pub cur_v: i32,
    /// §616 `dvi_f`: the current font.
    pub dvi_f: i32,
    /// §616 `cur_s`: current depth of output box nesting, initially -1.
    pub cur_s: i32,
    /// §646 `total_stretch`: glue found by `hpack` or `vpack`, by `glue_ord`.
    pub total_stretch: [i32; 4],
    /// §646 `total_shrink`: glue found by `hpack` or `vpack`, by `glue_ord`.
    pub total_shrink: [i32; 4],
    /// §646 `last_badness`: badness of the most recently packaged box.
    pub last_badness: i32,
    /// §647 `adjust_tail`: tail of adjustment list.
    pub adjust_tail: i32,
    /// §661 `pack_begin_line`: source file line where the current paragraph
    /// or alignment began; negative denotes alignment.
    pub pack_begin_line: i32,
    /// §684 `empty_field`.
    pub empty_field: TwoHalves,
    /// §684 `null_delimiter`.
    pub null_delimiter: FourQuarters,
    /// §719 `cur_mlist`: beginning of mlist to be translated.
    pub cur_mlist: i32,
    /// §719 `cur_style`: style code at current place in the list.
    pub cur_style: i32,
    /// §719 `cur_size`: size code corresponding to `cur_style`.
    pub cur_size: i32,
    /// §719 `cur_mu`: the math unit width corresponding to `cur_size`.
    pub cur_mu: i32,
    /// §719 `mlist_penalties`: should `mlist_to_hlist` insert penalties?
    pub mlist_penalties: bool,
    /// §724 `cur_f`: the `font` field of a `math_char`.
    pub cur_f: i32,
    /// §724 `cur_c`: the `character` field of a `math_char`.
    pub cur_c: i32,
    /// §724 `cur_i`: the `char_info` of a `math_char`, or a lig/kern instruction.
    pub cur_i: FourQuarters,
    /// §764 `magic_offset`: used to find inter-element spacing.
    pub magic_offset: i32,
    /// §770 `cur_align`: current position in preamble list.
    pub cur_align: i32,
    /// §770 `cur_span`: start of currently spanned columns in preamble list.
    pub cur_span: i32,
    /// §770 `cur_loop`: place to copy when extending a periodic preamble.
    pub cur_loop: i32,
    /// §770 `align_ptr`: most recently pushed-down alignment stack node.
    pub align_ptr: i32,
    /// §770 `cur_head`: adjustment list head.
    pub cur_head: i32,
    /// §770 `cur_tail`: adjustment list tail.
    pub cur_tail: i32,
    /// §814 `just_box`: the `hlist_node` for the last line of the new paragraph.
    pub just_box: i32,
    /// §821 `passive`: most recent node on passive list.
    pub passive: i32,
    /// §821 `printed_node`: most recent node that has been printed.
    pub printed_node: i32,
    /// §821 `pass_number`: the number of passive nodes allocated on this pass.
    pub pass_number: i32,
    /// §823 `active_width`: `array[1..6]`, distance from first active node to `cur_p`.
    pub active_width: [i32; 7],
    /// §823 `cur_active_width`: `array[1..6]`, distance from current active node.
    pub cur_active_width: [i32; 7],
    /// §823 `background`: `array[1..6]`, length of an "empty" line.
    pub background: [i32; 7],
    /// §823 `break_width`: `array[1..6]`, length being computed after current break.
    pub break_width: [i32; 7],
    /// §825 `no_shrink_error_yet`: have we complained about infinite shrinkage?
    pub no_shrink_error_yet: bool,
    /// §828 `cur_p`: the current breakpoint under consideration.
    pub cur_p: i32,
    /// §828 `second_pass`: is this our second attempt to break this paragraph?
    pub second_pass: bool,
    /// §828 `final_pass`: is this our final attempt to break this paragraph?
    pub final_pass: bool,
    /// §828 `threshold`: maximum badness on feasible lines.
    pub threshold: i32,
    /// §833 `minimal_demerits`: `array[very_loose_fit..tight_fit]`.
    pub minimal_demerits: [i32; 4],
    /// §833 `minimum_demerits`: best total demerits known for current line
    /// class and position.
    pub minimum_demerits: i32,
    /// §833 `best_place`: how to achieve `minimal_demerits`.
    pub best_place: [i32; 4],
    /// §833 `best_pl_line`: corresponding line number.
    pub best_pl_line: [i32; 4],
    /// §839 `disc_width`: the length of discretionary material preceding a break.
    pub disc_width: i32,
    /// §847 `easy_line`: line numbers `>easy_line` are equivalent in break nodes.
    pub easy_line: i32,
    /// §847 `last_special_line`: line numbers `>last_special_line` all have
    /// the same width.
    pub last_special_line: i32,
    /// §847 `first_width`: the width of all lines `<=last_special_line`.
    pub first_width: i32,
    /// §847 `second_width`: the width of all lines `>last_special_line`.
    pub second_width: i32,
    /// §847 `first_indent`: left margin to go with `first_width`.
    pub first_indent: i32,
    /// §847 `second_indent`: left margin to go with `second_width`.
    pub second_indent: i32,
    /// §872 `best_bet`: use this passive node and its predecessors.
    pub best_bet: i32,
    /// §872 `fewest_demerits`: the demerits associated with `best_bet`.
    pub fewest_demerits: i32,
    /// §872 `best_line`: line number following the last line of the new paragraph.
    pub best_line: i32,
    /// §872 `actual_looseness`: the difference between `line_number(best_bet)`
    /// and the optimum `best_line`.
    pub actual_looseness: i32,
    /// §872 `line_diff`: the difference between the current line number and
    /// the optimum `best_line`.
    pub line_diff: i32,
    /// §892 `hc`: word to be hyphenated, `array[0..65]`.
    pub hc: [i32; 66],
    /// §892 `hn`: the number of positions occupied in `hc`.
    pub hn: i32,
    /// §892 `ha`: nodes `ha..hb` should be replaced by the hyphenated result.
    pub ha: i32,
    /// §892 `hb`: see `ha`.
    pub hb: i32,
    /// §892 `hf`: font number of the letters in `hc`.
    pub hf: i32,
    /// §892 `hu`: like `hc`, before conversion to lowercase, `array[0..63]`.
    pub hu: [i32; 64],
    /// §892 `hyf_char`: hyphen character of the relevant font.
    pub hyf_char: i32,
    /// §892 `cur_lang`: current hyphenation table of interest.
    pub cur_lang: i32,
    /// §892 `init_cur_lang`.
    pub init_cur_lang: i32,
    /// §892 `l_hyf`: limit on fragment sizes.
    pub l_hyf: i32,
    /// §892 `r_hyf`: limit on fragment sizes.
    pub r_hyf: i32,
    /// §892 `init_l_hyf`.
    pub init_l_hyf: i32,
    /// §892 `init_r_hyf`.
    pub init_r_hyf: i32,
    /// §892 `hyf_bchar`: boundary character after c_n.
    pub hyf_bchar: i32,
    /// §900 `hyf`: odd values indicate discretionary hyphens, `array[0..64]`.
    pub hyf: [i32; 65],
    /// §900 `init_list`: list of punctuation characters preceding the word.
    pub init_list: i32,
    /// §900 `init_lig`: does `init_list` represent a ligature?
    pub init_lig: bool,
    /// §900 `init_lft`: if so, did the ligature involve a left boundary?
    pub init_lft: bool,
    /// §905 `hyphen_passed`: first hyphen in a ligature, if any.
    pub hyphen_passed: i32,
    /// §907 `cur_l`: character before the cursor.
    pub cur_l: i32,
    /// §907 `cur_r`: character after the cursor.
    pub cur_r: i32,
    /// §907 `cur_q`: where a ligature should be detached.
    pub cur_q: i32,
    /// §907 `lig_stack`: unfinished business to the right of the cursor.
    pub lig_stack: i32,
    /// §907 `ligature_present`: should a ligature node be made for `cur_l`?
    pub ligature_present: bool,
    /// §907 `lft_hit`: did we hit a ligature with a boundary character?
    pub lft_hit: bool,
    /// §907 `rt_hit`: did we hit a ligature with a boundary character?
    pub rt_hit: bool,
    /// §921 `trie`: `trie_link`, `trie_char`, `trie_op`, `array[trie_pointer]`.
    pub trie: PArray<TwoHalves>,
    /// §921 `hyf_distance`: position `k-j` of n_j, `array[1..trie_op_size]`.
    pub hyf_distance: PArray<i32>,
    /// §921 `hyf_num`: value of n_j, `array[1..trie_op_size]`.
    pub hyf_num: PArray<i32>,
    /// §921 `hyf_next`: continuation code, `array[1..trie_op_size]`.
    pub hyf_next: PArray<i32>,
    /// §921 `op_start`: offset for current language, `array[ASCII_code]`.
    pub op_start: PArray<i32>,
    /// §926 `hyph_word`: exception words.
    pub hyph_word: PArray<i32>,
    /// §926 `hyph_list`: lists of hyphen positions.
    pub hyph_list: PArray<i32>,
    /// §926 `hyph_count`: the number of words in the exception dictionary.
    pub hyph_count: i32,
    /// §943 `trie_op_hash`: trie op codes for quadruples,
    /// `array[-trie_op_size..trie_op_size]`.
    pub trie_op_hash: PArray<i32>,
    /// §943 `trie_used`: largest opcode used so far for this language.
    pub trie_used: PArray<i32>,
    /// §943 `trie_op_lang`: language part of a hashed quadruple.
    pub trie_op_lang: PArray<i32>,
    /// §943 `trie_op_val`: opcode corresponding to a hashed quadruple.
    pub trie_op_val: PArray<i32>,
    /// §943 `trie_op_ptr`: number of stored ops so far.
    pub trie_op_ptr: i32,
    /// §947 `trie_c`: characters to match.
    pub trie_c: PArray<i32>,
    /// §947 `trie_o`: operations to perform.
    pub trie_o: PArray<i32>,
    /// §947 `trie_l`: left subtrie links.
    pub trie_l: PArray<i32>,
    /// §947 `trie_r`: right subtrie links.
    pub trie_r: PArray<i32>,
    /// §947 `trie_ptr`: the number of nodes in the trie.
    pub trie_ptr: i32,
    /// §947 `trie_hash`: used to identify equivalent subtries.
    pub trie_hash: PArray<i32>,
    /// §950 `trie_taken`: does a family start here? `array[1..trie_size]`.
    pub trie_taken: PArray<bool>,
    /// §950 `trie_min`: the first possible slot for each character.
    pub trie_min: PArray<i32>,
    /// §950 `trie_max`: largest location used in `trie`.
    pub trie_max: i32,
    /// §950 `trie_not_ready`: is the trie still in linked form?
    pub trie_not_ready: bool,
    /// §971 `best_height_plus_depth`: height of the best box, without
    /// stretching or shrinking.
    pub best_height_plus_depth: i32,
    /// §980 `page_tail`: the final node on the current page.
    pub page_tail: i32,
    /// §980 `page_contents`: what is on the current page so far?
    pub page_contents: i32,
    /// §980 `page_max_depth`: maximum box depth on page being built.
    pub page_max_depth: i32,
    /// §980 `best_page_break`: break here to get the best page known so far.
    pub best_page_break: i32,
    /// §980 `least_page_cost`: the score for this currently best page.
    pub least_page_cost: i32,
    /// §980 `best_size`: its `page_goal`.
    pub best_size: i32,
    /// §982 `page_so_far`: height and glue of the current page, `array[0..7]`.
    pub page_so_far: [i32; 8],
    /// §982 `last_glue`: used to implement `\lastskip`.
    pub last_glue: i32,
    /// §982 `last_penalty`: used to implement `\lastpenalty`.
    pub last_penalty: i32,
    /// §982 `last_kern`: used to implement `\lastkern`.
    pub last_kern: i32,
    /// §982 `insert_penalties`: sum of the penalties for held-over insertions.
    pub insert_penalties: i32,
    /// §989 `output_active`: are we in the midst of an output routine?
    pub output_active: bool,
    /// §1032 `main_f`: the current font.
    pub main_f: i32,
    /// §1032 `main_i`: character information bytes for `cur_l`.
    pub main_i: FourQuarters,
    /// §1032 `main_j`: ligature/kern command.
    pub main_j: FourQuarters,
    /// §1032 `main_k`: index into `font_info`.
    pub main_k: i32,
    /// §1032 `main_p`: temporary register for list manipulation.
    pub main_p: i32,
    /// §1032 `main_s`: space factor value.
    pub main_s: i32,
    /// §1032 `bchar`: boundary character of current font, or `non_char`.
    pub bchar: i32,
    /// §1032 `false_bchar`: nonexistent character matching `bchar`, or `non_char`.
    pub false_bchar: i32,
    /// §1032 `cancel_boundary`: should the left boundary be ignored?
    pub cancel_boundary: bool,
    /// §1032 `ins_disc`: should we insert a discretionary node?
    pub ins_disc: bool,
    /// §1074 `cur_box`: box to be placed into its context.
    pub cur_box: i32,
    /// §1266 `after_token`: zero, or a saved token.
    pub after_token: i32,
    /// §1281 `long_help_seen`: has the long `\errmessage` help been used?
    pub long_help_seen: bool,
    /// §1299 `format_ident`.
    pub format_ident: i32,
    /// §1305 `fmt_file`: for input or output of format information.
    pub fmt_file: WordFile,
    /// §1331 `ready_already`: a sacrifice of purity for economy.
    pub ready_already: i32,
    /// §1342 `write_file`: `array[0..15] of alpha_file`.
    pub write_file: PArray<AlphaFile>,
    /// §1342 `write_open`: `array[0..17] of boolean`.
    pub write_open: [bool; 18],
    /// §1345 `write_loc`: `eqtb` address of `\write`.
    pub write_loc: i32,
    /// §982 (etex.ch) `last_node_type`: used to implement `\lastnodetype`.
    pub last_node_type: i32,
    /// §1383 `eTeX_mode`: `0..1`, identifies compatibility and extended mode.
    pub etex_mode: i32,
    /// §1391 `eof_seen`: `array[1..max_in_open] of boolean`, has eof been
    /// seen?
    pub eof_seen: PArray<bool>,
    /// §1436 `LR_ptr`: stack of LR codes for `hpack`, `ship_out`, and
    /// `init_math`.
    pub lr_ptr: i32,
    /// §1436 `LR_problems`: counts missing begins and ends.
    pub lr_problems: i32,
    /// §1436 `cur_dir`: current text direction.
    pub cur_dir: i32,
    /// §1485 `pseudo_files`: stack of pseudo files.
    pub pseudo_files: i32,
    /// §1508 `grp_stack`: `array[0..max_in_open] of save_pointer`, initial
    /// `cur_boundary`.
    pub grp_stack: PArray<i32>,
    /// §1508 `if_stack`: `array[0..max_in_open] of pointer`, initial
    /// `cond_ptr`.
    pub if_stack: PArray<i32>,
    /// §1549 `max_reg_num`: largest allowed register number.
    pub max_reg_num: i32,
    /// §1549 `max_reg_help_line`: first line of help message (a WEB string
    /// constant, see README "Strings").
    pub max_reg_help_line: &'static str,
    /// §1551 `sa_root`: `array[int_val..mark_val] of pointer`, roots of
    /// sparse arrays (`sa_mark==sa_root[mark_val]`).
    pub sa_root: [i32; 7],
    /// §1551 `cur_ptr`: value returned by `new_index` and `find_sa_element`.
    pub cur_ptr: i32,
    /// §1551 `sa_null`: two `null` pointers.
    pub sa_null: MemoryWord,
    /// §1570 `sa_chain`: chain of saved sparse array entries.
    pub sa_chain: i32,
    /// §1570 `sa_level`: group level for `sa_chain`.
    pub sa_level: i32,
    /// §1577 `last_line_fill`: the `par_fill_skip` glue node of the new
    /// paragraph.
    pub last_line_fill: i32,
    /// §1577 `do_last_line_fit`: special algorithm for last line of
    /// paragraph?
    pub do_last_line_fit: bool,
    /// §1577 `active_node_size`: number of words in active nodes.
    pub active_node_size: i32,
    /// §1577 `fill_width`: `array[0..2] of scaled`, infinite stretch
    /// components of `par_fill_skip`.
    pub fill_width: [i32; 3],
    /// §1577 `best_pl_short`: `array[very_loose_fit..tight_fit] of scaled`,
    /// `shortfall` corresponding to `minimal_demerits`.
    pub best_pl_short: [i32; 4],
    /// §1577 `best_pl_glue`: `array[very_loose_fit..tight_fit] of scaled`,
    /// corresponding glue stretch or shrink.
    pub best_pl_glue: [i32; 4],
    /// §1593 `hyph_start`: root of the packed trie for `hyph_codes`.
    pub hyph_start: i32,
    /// §1593 `hyph_index`: pointer to hyphenation codes for `cur_lang`.
    pub hyph_index: i32,
    /// §1594 `disc_ptr`: `array[copy_code..vsplit_code] of pointer`, list
    /// pointers (`tail_page_disc`, `page_disc`, `split_disc`).
    pub disc_ptr: PArray<i32>,
    /// pdftex.web §708 `last_tokens_string`: the number of the most
    /// recently string created by `tokens_to_string`.
    pub last_tokens_string: i32,
    /// pdftex.web §680 `epochseconds`: seconds part of the time
    /// `\pdfelapsedtime` counts from.
    pub epochseconds: i32,
    /// pdftex.web §680 `microseconds`: microseconds part of that time.
    pub microseconds: i32,
    /// System-dependent (§27): where files are opened (`host::FileSystem`).
    pub fs: FileSystem,
    /// System-dependent (§32–§33): what the terminal is.
    pub terminal: Terminal,
    /// Host option: record every `print_err` error in `error_records`.
    pub record_errors: bool,
    /// The recorded errors, oldest first; the host drains them.
    pub error_records: Vec<ErrorRecord>,
    /// The message of the error being reported, while it is printed.
    pub error_capture: Option<Vec<u8>>,
}

impl Globals {
    /// Allocates every global with its Pascal index range; values are
    /// zero/closed until `initialize` (§8) runs.
    /// Example: `Globals::new().mem.lo -> MEM_MIN`.
    pub fn new() -> Box<Globals> {
        let files = |lo: i32, hi: i32| PArray {
            lo,
            v: (lo..=hi).map(|_| AlphaFile::Closed).collect(),
        };
        Box::new(Globals {
            bad: 0,
            xord: PArray::new(0, 255, 0),
            xchr: PArray::new(0, 255, 0),
            name_of_file: PArray::new(1, 1, b' '), // sized per name (files.rs, §519)
            name_length: 0,
            buffer: PArray::new(0, BUF_SIZE, 0),
            first: 0,
            last: 0,
            max_buf_stack: 0,
            term_in: AlphaFile::Closed,
            term_out: AlphaFile::Closed,
            command_line: None,
            str_pool: PagedArray::zeroed(0, POOL_SIZE),
            str_start: PagedArray::zeroed(0, MAX_STRINGS),
            pool_ptr: 0,
            str_ptr: 0,
            init_pool_ptr: 0,
            init_str_ptr: 0,
            log_file: AlphaFile::Closed,
            selector: 0,
            dig: [0; 23],
            tally: 0,
            term_offset: 0,
            file_offset: 0,
            trick_buf: PArray::new(0, ERROR_LINE, 0),
            trick_count: 0,
            first_count: 0,
            interaction: 0,
            deletions_allowed: false,
            set_box_allowed: false,
            history: FATAL_ERROR_STOP,
            error_count: 0,
            help_line: [""; 6],
            help_ptr: 0,
            use_err_help: false,
            interrupt: 0,
            ok_to_interrupt: false,
            interrupt_signal: None,
            arith_error: false,
            remainder: 0,
            temp_ptr: 0,
            mem: PagedArray::zeroed(MEM_MIN, MEM_MAX),
            lo_mem_max: 0,
            hi_mem_min: 0,
            var_used: 0,
            dyn_used: 0,
            avail: 0,
            mem_end: 0,
            rover: 0,
            #[cfg(feature = "debug")]
            free: PArray::new(MEM_MIN, MEM_MAX, false),
            #[cfg(feature = "debug")]
            was_free: PArray::new(MEM_MIN, MEM_MAX, false),
            #[cfg(feature = "debug")]
            was_mem_end: 0,
            #[cfg(feature = "debug")]
            was_lo_max: 0,
            #[cfg(feature = "debug")]
            was_hi_min: 0,
            #[cfg(feature = "debug")]
            panicking: false,
            font_in_short_display: 0,
            depth_threshold: 0,
            breadth_max: 0,
            nest: PArray::new(0, NEST_SIZE, ListStateRecord::default()),
            nest_ptr: 0,
            max_nest_stack: 0,
            cur_list: ListStateRecord::default(),
            shown_mode: 0,
            old_setting: 0,
            sys_time: 0,
            sys_day: 0,
            sys_month: 0,
            sys_year: 0,
            eqtb: PArray::new(ACTIVE_BASE, EQTB_SIZE, MemoryWord(0)),
            xeq_level: PArray::new(INT_BASE, EQTB_SIZE, 0),
            hash: PArray::new(HASH_BASE, UNDEFINED_CONTROL_SEQUENCE - 1, MemoryWord(0)),
            hash_used: 0,
            no_new_control_sequence: false,
            cs_count: 0,
            save_stack: PArray::new(0, SAVE_SIZE, MemoryWord(0)),
            save_ptr: 0,
            max_save_stack: 0,
            cur_level: 0,
            cur_group: 0,
            cur_boundary: 0,
            mag_set: 0,
            cur_cmd: 0,
            cur_chr: 0,
            cur_cs: 0,
            cur_tok: 0,
            input_stack: PArray::new(0, STACK_SIZE, InStateRecord::default()),
            input_ptr: 0,
            max_in_stack: 0,
            cur_input: InStateRecord::default(),
            in_open: 0,
            open_parens: 0,
            input_file: files(1, MAX_IN_OPEN),
            line: 0,
            line_stack: PArray::new(1, MAX_IN_OPEN, 0),
            scanner_status: 0,
            warning_index: 0,
            def_ref: 0,
            param_stack: PArray::new(0, PARAM_SIZE, 0),
            param_ptr: 0,
            max_param_stack: 0,
            align_state: 0,
            base_ptr: 0,
            par_loc: 0,
            par_token: 0,
            force_eof: false,
            cur_mark: [0; 5],
            long_state: 0,
            pstack: [0; 9],
            cur_val: 0,
            cur_val_level: 0,
            radix: 0,
            cur_order: 0,
            read_file: files(0, 15),
            read_open: [0; 17],
            cond_ptr: 0,
            if_limit: 0,
            cur_if: 0,
            if_line: 0,
            skip_line: 0,
            cur_name: 0,
            cur_area: 0,
            cur_ext: 0,
            area_delimiter: 0,
            ext_delimiter: 0,
            quoted_filename: false,
            tex_format_default: PArray::new(1, FORMAT_DEFAULT_LENGTH, b' '),
            name_in_progress: false,
            job_name: 0,
            log_opened: false,
            dvi_file: ByteFile::Closed,
            output_file_name: 0,
            log_name: 0,
            tfm_file: ByteFile::Closed,
            font_info: PagedArray::zeroed(0, FONT_MEM_SIZE),
            fmem_ptr: 0,
            font_ptr: 0,
            font_check: PArray::new(FONT_BASE, FONT_MAX, MemoryWord(0)),
            font_size: PArray::new(FONT_BASE, FONT_MAX, 0),
            font_dsize: PArray::new(FONT_BASE, FONT_MAX, 0),
            font_params: PArray::new(FONT_BASE, FONT_MAX, 0),
            font_name: PArray::new(FONT_BASE, FONT_MAX, 0),
            font_area: PArray::new(FONT_BASE, FONT_MAX, 0),
            font_bc: PArray::new(FONT_BASE, FONT_MAX, 0),
            font_ec: PArray::new(FONT_BASE, FONT_MAX, 0),
            font_glue: PArray::new(FONT_BASE, FONT_MAX, 0),
            font_used: PArray::new(FONT_BASE, FONT_MAX, false),
            hyphen_char: PArray::new(FONT_BASE, FONT_MAX, 0),
            skew_char: PArray::new(FONT_BASE, FONT_MAX, 0),
            bchar_label: PArray::new(FONT_BASE, FONT_MAX, 0),
            font_bchar: PArray::new(FONT_BASE, FONT_MAX, 0),
            font_false_bchar: PArray::new(FONT_BASE, FONT_MAX, 0),
            char_base: PArray::new(FONT_BASE, FONT_MAX, 0),
            width_base: PArray::new(FONT_BASE, FONT_MAX, 0),
            height_base: PArray::new(FONT_BASE, FONT_MAX, 0),
            depth_base: PArray::new(FONT_BASE, FONT_MAX, 0),
            italic_base: PArray::new(FONT_BASE, FONT_MAX, 0),
            lig_kern_base: PArray::new(FONT_BASE, FONT_MAX, 0),
            kern_base: PArray::new(FONT_BASE, FONT_MAX, 0),
            exten_base: PArray::new(FONT_BASE, FONT_MAX, 0),
            param_base: PArray::new(FONT_BASE, FONT_MAX, 0),
            null_character: MemoryWord(0),
            total_pages: 0,
            max_v: 0,
            max_h: 0,
            max_push: 0,
            last_bop: 0,
            dead_cycles: 0,
            doing_leaders: false,
            c: 0,
            f: 0,
            rule_ht: 0,
            rule_dp: 0,
            rule_wd: 0,
            g: 0,
            lq: 0,
            lr: 0,
            dvi_buf: PArray::new(0, DVI_BUF_SIZE, 0),
            half_buf: 0,
            dvi_limit: 0,
            dvi_ptr: 0,
            dvi_offset: 0,
            dvi_gone: 0,
            down_ptr: 0,
            right_ptr: 0,
            dvi_h: 0,
            dvi_v: 0,
            cur_h: 0,
            cur_v: 0,
            dvi_f: 0,
            cur_s: 0,
            total_stretch: [0; 4],
            total_shrink: [0; 4],
            last_badness: 0,
            adjust_tail: 0,
            pack_begin_line: 0,
            empty_field: MemoryWord(0),
            null_delimiter: MemoryWord(0),
            cur_mlist: 0,
            cur_style: 0,
            cur_size: 0,
            cur_mu: 0,
            mlist_penalties: false,
            cur_f: 0,
            cur_c: 0,
            cur_i: MemoryWord(0),
            magic_offset: 0,
            cur_align: 0,
            cur_span: 0,
            cur_loop: 0,
            align_ptr: 0,
            cur_head: 0,
            cur_tail: 0,
            just_box: 0,
            passive: 0,
            printed_node: 0,
            pass_number: 0,
            active_width: [0; 7],
            cur_active_width: [0; 7],
            background: [0; 7],
            break_width: [0; 7],
            no_shrink_error_yet: false,
            cur_p: 0,
            second_pass: false,
            final_pass: false,
            threshold: 0,
            minimal_demerits: [0; 4],
            minimum_demerits: 0,
            best_place: [0; 4],
            best_pl_line: [0; 4],
            disc_width: 0,
            easy_line: 0,
            last_special_line: 0,
            first_width: 0,
            second_width: 0,
            first_indent: 0,
            second_indent: 0,
            best_bet: 0,
            fewest_demerits: 0,
            best_line: 0,
            actual_looseness: 0,
            line_diff: 0,
            hc: [0; 66],
            hn: 0,
            ha: 0,
            hb: 0,
            hf: 0,
            hu: [0; 64],
            hyf_char: 0,
            cur_lang: 0,
            init_cur_lang: 0,
            l_hyf: 0,
            r_hyf: 0,
            init_l_hyf: 0,
            init_r_hyf: 0,
            hyf_bchar: 0,
            hyf: [0; 65],
            init_list: 0,
            init_lig: false,
            init_lft: false,
            hyphen_passed: 0,
            cur_l: 0,
            cur_r: 0,
            cur_q: 0,
            lig_stack: 0,
            ligature_present: false,
            lft_hit: false,
            rt_hit: false,
            trie: PArray::new(0, TRIE_SIZE, MemoryWord(0)),
            hyf_distance: PArray::new(1, TRIE_OP_SIZE, 0),
            hyf_num: PArray::new(1, TRIE_OP_SIZE, 0),
            hyf_next: PArray::new(1, TRIE_OP_SIZE, 0),
            op_start: PArray::new(0, 255, 0),
            hyph_word: PArray::new(0, HYPH_SIZE, 0),
            hyph_list: PArray::new(0, HYPH_SIZE, 0),
            hyph_count: 0,
            trie_op_hash: PArray::new(-TRIE_OP_SIZE, TRIE_OP_SIZE, 0),
            trie_used: PArray::new(0, 255, 0),
            trie_op_lang: PArray::new(1, TRIE_OP_SIZE, 0),
            trie_op_val: PArray::new(1, TRIE_OP_SIZE, 0),
            trie_op_ptr: 0,
            trie_c: PArray::new(0, TRIE_SIZE, 0),
            trie_o: PArray::new(0, TRIE_SIZE, 0),
            trie_l: PArray::new(0, TRIE_SIZE, 0),
            trie_r: PArray::new(0, TRIE_SIZE, 0),
            trie_ptr: 0,
            trie_hash: PArray::new(0, TRIE_SIZE, 0),
            trie_taken: PArray::new(1, TRIE_SIZE, false),
            trie_min: PArray::new(0, 255, 0),
            trie_max: 0,
            trie_not_ready: false,
            best_height_plus_depth: 0,
            page_tail: 0,
            page_contents: 0,
            page_max_depth: 0,
            best_page_break: 0,
            least_page_cost: 0,
            best_size: 0,
            page_so_far: [0; 8],
            last_glue: 0,
            last_penalty: 0,
            last_kern: 0,
            insert_penalties: 0,
            output_active: false,
            main_f: 0,
            main_i: MemoryWord(0),
            main_j: MemoryWord(0),
            main_k: 0,
            main_p: 0,
            main_s: 0,
            bchar: 0,
            false_bchar: 0,
            cancel_boundary: false,
            ins_disc: false,
            cur_box: 0,
            after_token: 0,
            long_help_seen: false,
            format_ident: 0,
            fmt_file: WordFile::Closed,
            ready_already: 0,
            write_file: files(0, 15),
            write_open: [false; 18],
            write_loc: 0,
            last_node_type: 0,
            etex_mode: 0,
            eof_seen: PArray::new(1, MAX_IN_OPEN, false),
            lr_ptr: 0,
            lr_problems: 0,
            cur_dir: 0,
            pseudo_files: 0,
            grp_stack: PArray::new(0, MAX_IN_OPEN, 0),
            if_stack: PArray::new(0, MAX_IN_OPEN, 0),
            max_reg_num: 0,
            max_reg_help_line: "",
            sa_root: [0; 7],
            cur_ptr: 0,
            sa_null: MemoryWord(0),
            sa_chain: 0,
            sa_level: 0,
            last_line_fill: 0,
            do_last_line_fit: false,
            active_node_size: 0,
            fill_width: [0; 3],
            best_pl_short: [0; 4],
            best_pl_glue: [0; 4],
            hyph_start: 0,
            hyph_index: 0,
            disc_ptr: PArray::new(COPY_CODE, VSPLIT_CODE, 0),
            last_tokens_string: 0,
            epochseconds: 0,
            microseconds: 0,
            fs: FileSystem::default(),
            terminal: Terminal::Stdio,
            record_errors: false,
            error_records: Vec::new(),
            error_capture: None,
        })
    }

    /// §8 `initialize`: "this procedure gets things started properly";
    /// runs every `Set initial values of key variables` fragment and, as
    /// INITEX, every `Initialize table entries` fragment, in section order.
    /// Example: `g.initialize(); g.interaction -> error_stop_mode`.
    pub fn initialize(&mut self) {
        // ---- Set initial values of key variables ----
        // §21 xchr for the printable ASCII characters
        for i in 0o40..=0o176 {
            self.xchr[i] = i as u8;
        }
        // §23
        for i in 0..=0o37 {
            self.xchr[i] = b' ';
        }
        for i in 0o177..=0o377 {
            self.xchr[i] = b' ';
        }
        // §24
        for i in FIRST_TEXT_CHAR..=LAST_TEXT_CHAR {
            self.xord[i] = INVALID_CODE;
        }
        for i in 0o200..=0o377 {
            let c = self.xchr[i] as i32;
            self.xord[c] = i;
        }
        for i in 0..=0o176 {
            let c = self.xchr[i] as i32;
            self.xord[c] = i;
        }
        // §23/§24 system-dependent: every byte is a legal input character
        // standing for itself, as TeX Live and pdfTeX read input (§23's
        // "most permissive character set", web2c's tex.ch). Bytes
        // 0o200..0o377 are LaTeX's UTF-8 (which makes them active); bytes
        // 0..0o37 and 0o177 get their INITEX category codes (§232: tab is
        // other_char until a format makes it a spacer, `^^?` stays
        // invalid_char). PGF's sources contain tabs. xchr, and so §49's
        // printable test, stays as above.
        for i in (0..=0o37).chain(0o177..=0o377) {
            self.xord[i] = i;
        }
        // §74
        self.interaction = ERROR_STOP_MODE;
        // §77
        self.deletions_allowed = true;
        self.set_box_allowed = true;
        self.error_count = 0; // history is initialized elsewhere
        // §80
        self.help_ptr = 0;
        self.use_err_help = false;
        // §97
        self.interrupt = 0;
        self.ok_to_interrupt = true;
        // §166 (debug)
        #[cfg(feature = "debug")]
        {
            self.was_mem_end = MEM_MIN; // indicate that everything was previously free
            self.was_lo_max = MEM_MIN;
            self.was_hi_min = MEM_MAX;
            self.panicking = false;
        }
        // §215
        self.nest_ptr = 0;
        self.max_nest_stack = 0;
        self.cur_list.mode_field = VMODE;
        self.cur_list.head_field = CONTRIB_HEAD;
        self.cur_list.tail_field = CONTRIB_HEAD;
        self.cur_list.aux_field.set_sc(IGNORE_DEPTH); // prev_depth
        self.cur_list.ml_field = 0;
        self.cur_list.pg_field = 0;
        self.cur_list.etex_aux_field = NULL; // etex.ch: eTeX_aux:=null
        self.shown_mode = 0;
        // §991 Start a new current page
        self.page_contents = EMPTY;
        self.page_tail = PAGE_HEAD;
        self.set_link(PAGE_HEAD, NULL);
        self.last_glue = MAX_HALFWORD;
        self.last_penalty = 0;
        self.last_kern = 0;
        self.last_node_type = -1; // etex.ch
        self.page_so_far[7] = 0; // page_depth
        self.page_max_depth = 0;
        // §254
        for k in INT_BASE..=EQTB_SIZE {
            self.xeq_level[k] = LEVEL_ONE;
        }
        // §257
        self.no_new_control_sequence = true; // new identifiers are usually forbidden
        self.set_next(HASH_BASE, 0);
        self.set_text(HASH_BASE, 0);
        for k in HASH_BASE + 1..UNDEFINED_CONTROL_SEQUENCE {
            self.hash[k] = self.hash[HASH_BASE];
        }
        // §272
        self.save_ptr = 0;
        self.cur_level = LEVEL_ONE;
        self.cur_group = BOTTOM_LEVEL;
        self.cur_boundary = 0;
        self.max_save_stack = 0;
        // §287
        self.mag_set = 0;
        // §383
        self.cur_mark = [NULL; 5];
        // §439
        self.cur_val = 0;
        self.cur_val_level = INT_VAL;
        self.radix = 0;
        self.cur_order = NORMAL;
        // §481
        for k in 0..=16 {
            self.read_open[k] = CLOSED;
        }
        // §490
        self.cond_ptr = NULL;
        self.if_limit = NORMAL;
        self.cur_if = 0;
        self.if_line = 0;
        // §521
        for (k, &b) in TEX_FORMAT_DEFAULT.iter().enumerate() {
            self.tex_format_default[k as i32 + 1] = b;
        }
        // §551
        for k in FONT_BASE..=FONT_MAX {
            self.font_used[k] = false;
        }
        // §556
        self.null_character = MemoryWord::qqqq(
            MIN_QUARTERWORD,
            MIN_QUARTERWORD,
            MIN_QUARTERWORD,
            MIN_QUARTERWORD,
        );
        // §593
        self.total_pages = 0;
        self.max_v = 0;
        self.max_h = 0;
        self.max_push = 0;
        self.last_bop = -1;
        self.doing_leaders = false;
        self.dead_cycles = 0;
        self.cur_s = -1;
        // §596
        self.half_buf = DVI_BUF_SIZE / 2;
        self.dvi_limit = DVI_BUF_SIZE;
        self.dvi_ptr = 0;
        self.dvi_offset = 0;
        self.dvi_gone = 0;
        // §606
        self.down_ptr = NULL;
        self.right_ptr = NULL;
        // §648
        self.adjust_tail = NULL;
        self.last_badness = 0;
        // §662
        self.pack_begin_line = 0;
        // §685
        self.empty_field.set_rh(EMPTY);
        self.empty_field.set_lh(NULL);
        self.null_delimiter = MemoryWord::qqqq(0, MIN_QUARTERWORD, 0, MIN_QUARTERWORD);
        // §771
        self.align_ptr = NULL;
        self.cur_align = NULL;
        self.cur_span = NULL;
        self.cur_loop = NULL;
        self.cur_head = NULL;
        self.cur_tail = NULL;
        // §928
        for z in 0..=HYPH_SIZE {
            self.hyph_word[z] = 0;
            self.hyph_list[z] = NULL;
        }
        self.hyph_count = 0;
        // §990
        self.output_active = false;
        self.insert_penalties = 0;
        // §1033
        self.ligature_present = false;
        self.cancel_boundary = false;
        self.lft_hit = false;
        self.rt_hit = false;
        self.ins_disc = false;
        // §1267
        self.after_token = 0;
        // §1282
        self.long_help_seen = false;
        // §1300
        self.format_ident = 0;
        // §1343
        self.write_open = [false; 18];
        // §1437
        self.lr_ptr = NULL;
        self.lr_problems = 0;
        self.cur_dir = LEFT_TO_RIGHT;
        // §1486
        self.pseudo_files = NULL;
        // §1552
        self.sa_root[MARK_VAL as usize] = NULL; // sa_mark:=null
        self.sa_null.set_lh(NULL);
        self.sa_null.set_rh(NULL);
        // §1570
        self.sa_chain = NULL;
        self.sa_level = LEVEL_ZERO;
        // §1595
        self.disc_ptr[LAST_BOX_CODE] = NULL; // page_disc:=null
        self.disc_ptr[VSPLIT_CODE] = NULL; // split_disc:=null
        // pdftex.web §1584 (the timer of \pdfelapsedtime)
        (self.epochseconds, self.microseconds) = seconds_and_micros();

        // ---- Initialize table entries (done by INITEX only) ----
        // §164
        for k in MEM_BOT + 1..=LO_MEM_STAT_MAX {
            self.mem[k].set_sc(0); // all glue dimensions are zeroed
        }
        let mut k = MEM_BOT;
        while k <= LO_MEM_STAT_MAX {
            // set first words of glue specifications
            self.set_glue_ref_count(k, NULL + 1);
            self.set_stretch_order(k, NORMAL);
            self.set_shrink_order(k, NORMAL);
            k += GLUE_SPEC_SIZE;
        }
        self.set_stretch(FIL_GLUE, UNITY);
        self.set_stretch_order(FIL_GLUE, FIL);
        self.set_stretch(FILL_GLUE, UNITY);
        self.set_stretch_order(FILL_GLUE, FILL);
        self.set_stretch(SS_GLUE, UNITY);
        self.set_stretch_order(SS_GLUE, FIL);
        self.set_shrink(SS_GLUE, UNITY);
        self.set_shrink_order(SS_GLUE, FIL);
        self.set_stretch(FIL_NEG_GLUE, -UNITY);
        self.set_stretch_order(FIL_NEG_GLUE, FIL);
        self.rover = LO_MEM_STAT_MAX + 1;
        self.set_link(self.rover, EMPTY_FLAG); // now initialize the dynamic memory
        self.set_node_size(self.rover, 1000); // which is a 1000-word available node
        self.set_llink(self.rover, self.rover);
        self.set_rlink(self.rover, self.rover);
        self.lo_mem_max = self.rover + 1000;
        self.set_link(self.lo_mem_max, NULL);
        self.set_info(self.lo_mem_max, NULL);
        for k in HI_MEM_STAT_MIN..=MEM_TOP {
            self.mem[k] = self.mem[self.lo_mem_max]; // clear list heads
        }
        // Initialize the special list heads and constant nodes
        // §790
        self.set_info(OMIT_TEMPLATE, END_TEMPLATE_TOKEN); // link(omit_template)=null
        // §797
        self.set_link(END_SPAN, MAX_QUARTERWORD + 1);
        self.set_info(END_SPAN, NULL);
        // §820
        self.set_type(LAST_ACTIVE, HYPHENATED);
        self.set_info(LAST_ACTIVE + 1, MAX_HALFWORD); // §819 line_number(last_active)
        self.set_subtype(LAST_ACTIVE, 0); // the subtype is never examined by the algorithm
        // §981
        self.set_subtype(PAGE_INS_HEAD, qi(255));
        self.set_type(PAGE_INS_HEAD, SPLIT_UP);
        self.set_link(PAGE_INS_HEAD, PAGE_INS_HEAD);
        // §988
        self.set_type(PAGE_HEAD, GLUE_NODE);
        self.set_subtype(PAGE_HEAD, NORMAL);
        // end of special list heads
        self.avail = NULL;
        self.mem_end = MEM_TOP;
        self.hi_mem_min = HI_MEM_STAT_MIN; // initialize the one-word memory
        self.var_used = LO_MEM_STAT_MAX + 1 - MEM_BOT;
        self.dyn_used = HI_MEM_STAT_USAGE; // initialize statistics
        // §222
        self.set_eq_type(UNDEFINED_CONTROL_SEQUENCE, UNDEFINED_CS);
        self.set_equiv(UNDEFINED_CONTROL_SEQUENCE, NULL);
        self.set_eq_level(UNDEFINED_CONTROL_SEQUENCE, LEVEL_ZERO);
        for k in ACTIVE_BASE..UNDEFINED_CONTROL_SEQUENCE {
            self.eqtb[k] = self.eqtb[UNDEFINED_CONTROL_SEQUENCE];
        }
        // §228
        self.set_equiv(GLUE_BASE, ZERO_GLUE);
        self.set_eq_level(GLUE_BASE, LEVEL_ONE);
        self.set_eq_type(GLUE_BASE, GLUE_REF);
        for k in GLUE_BASE + 1..LOCAL_BASE {
            self.eqtb[k] = self.eqtb[GLUE_BASE];
        }
        self.set_glue_ref_count(
            ZERO_GLUE,
            self.glue_ref_count(ZERO_GLUE) + LOCAL_BASE - GLUE_BASE,
        );
        // §232
        self.set_equiv(PAR_SHAPE_LOC, NULL); // par_shape_ptr:=null
        self.set_eq_type(PAR_SHAPE_LOC, SHAPE_REF);
        self.set_eq_level(PAR_SHAPE_LOC, LEVEL_ONE);
        for k in ETEX_PEN_BASE..ETEX_PENS {
            // etex.ch: the penalties arrays start out like \parshape
            self.eqtb[k] = self.eqtb[PAR_SHAPE_LOC];
        }
        for k in OUTPUT_ROUTINE_LOC..=TOKS_BASE + 255 {
            self.eqtb[k] = self.eqtb[UNDEFINED_CONTROL_SEQUENCE];
        }
        self.set_box(0, NULL);
        self.set_eq_type(BOX_BASE, BOX_REF);
        self.set_eq_level(BOX_BASE, LEVEL_ONE);
        for k in BOX_BASE + 1..=BOX_BASE + 255 {
            self.eqtb[k] = self.eqtb[BOX_BASE];
        }
        self.set_equiv(CUR_FONT_LOC, NULL_FONT); // cur_font:=null_font
        self.set_eq_type(CUR_FONT_LOC, DATA);
        self.set_eq_level(CUR_FONT_LOC, LEVEL_ONE);
        for k in MATH_FONT_BASE..=MATH_FONT_BASE + 47 {
            self.eqtb[k] = self.eqtb[CUR_FONT_LOC];
        }
        self.set_equiv(CAT_CODE_BASE, 0);
        self.set_eq_type(CAT_CODE_BASE, DATA);
        self.set_eq_level(CAT_CODE_BASE, LEVEL_ONE);
        for k in CAT_CODE_BASE + 1..INT_BASE {
            self.eqtb[k] = self.eqtb[CAT_CODE_BASE];
        }
        for k in 0..=255 {
            self.set_equiv(CAT_CODE_BASE + k, OTHER_CHAR);
            self.set_equiv(MATH_CODE_BASE + k, hi(k));
            self.set_equiv(SF_CODE_BASE + k, 1000);
        }
        self.set_equiv(CAT_CODE_BASE + CARRIAGE_RETURN, CAR_RET);
        self.set_equiv(CAT_CODE_BASE + b' ' as i32, SPACER);
        self.set_equiv(CAT_CODE_BASE + b'\\' as i32, ESCAPE);
        self.set_equiv(CAT_CODE_BASE + b'%' as i32, COMMENT);
        self.set_equiv(CAT_CODE_BASE + INVALID_CODE, INVALID_CHAR);
        self.set_equiv(CAT_CODE_BASE + NULL_CODE, IGNORE);
        for k in b'0' as i32..=b'9' as i32 {
            self.set_equiv(MATH_CODE_BASE + k, hi(k + VAR_CODE));
        }
        for k in b'A' as i32..=b'Z' as i32 {
            let l = k + b'a' as i32 - b'A' as i32;
            self.set_equiv(CAT_CODE_BASE + k, LETTER);
            self.set_equiv(CAT_CODE_BASE + l, LETTER);
            self.set_equiv(MATH_CODE_BASE + k, hi(k + VAR_CODE + 0x100));
            self.set_equiv(MATH_CODE_BASE + l, hi(l + VAR_CODE + 0x100));
            self.set_equiv(LC_CODE_BASE + k, l);
            self.set_equiv(LC_CODE_BASE + l, l);
            self.set_equiv(UC_CODE_BASE + k, k);
            self.set_equiv(UC_CODE_BASE + l, k);
            self.set_equiv(SF_CODE_BASE + k, 999);
        }
        // §240
        for k in INT_BASE..DEL_CODE_BASE {
            self.eqtb[k].set_int(0);
        }
        self.set_mag(1000);
        self.set_tolerance(10000);
        self.set_hang_after(1);
        self.set_max_dead_cycles(25);
        self.set_escape_char(b'\\' as i32);
        self.set_end_line_char(CARRIAGE_RETURN);
        for k in 0..=255 {
            self.eqtb[DEL_CODE_BASE + k].set_int(-1);
        }
        self.eqtb[DEL_CODE_BASE + b'.' as i32].set_int(0); // this null delimiter is used in error recovery
        // §250
        for k in DIMEN_BASE..=EQTB_SIZE {
            self.eqtb[k].set_sc(0);
        }
        // §258
        self.hash_used = FROZEN_CONTROL_SEQUENCE; // nothing is used
        self.cs_count = 0;
        self.set_eq_type(FROZEN_DONT_EXPAND, DONT_EXPAND);
        self.set_text(FROZEN_DONT_EXPAND, self.s("notexpanded:"));
        // §552
        self.font_ptr = NULL_FONT;
        self.fmem_ptr = 7;
        self.font_name[NULL_FONT] = self.s("nullfont");
        self.font_area[NULL_FONT] = self.s("");
        self.hyphen_char[NULL_FONT] = b'-' as i32;
        self.skew_char[NULL_FONT] = -1;
        self.bchar_label[NULL_FONT] = NON_ADDRESS;
        self.font_bchar[NULL_FONT] = NON_CHAR;
        self.font_false_bchar[NULL_FONT] = NON_CHAR;
        self.font_bc[NULL_FONT] = 1;
        self.font_ec[NULL_FONT] = 0;
        self.font_size[NULL_FONT] = 0;
        self.font_dsize[NULL_FONT] = 0;
        self.char_base[NULL_FONT] = 0;
        self.width_base[NULL_FONT] = 0;
        self.height_base[NULL_FONT] = 0;
        self.depth_base[NULL_FONT] = 0;
        self.italic_base[NULL_FONT] = 0;
        self.lig_kern_base[NULL_FONT] = 0;
        self.kern_base[NULL_FONT] = 0;
        self.exten_base[NULL_FONT] = 0;
        self.font_glue[NULL_FONT] = NULL;
        self.font_params[NULL_FONT] = 7;
        self.param_base[NULL_FONT] = -1;
        for k in 0..=6 {
            self.font_info[k].set_sc(0);
        }
        // §946
        for k in -TRIE_OP_SIZE..=TRIE_OP_SIZE {
            self.trie_op_hash[k] = 0;
        }
        for k in 0..=255 {
            self.trie_used[k] = MIN_QUARTERWORD;
        }
        self.trie_op_ptr = 0;
        // §951
        self.trie_not_ready = true;
        self.trie_l[0] = 0; // trie_root
        self.trie_c[0] = si(0);
        self.trie_ptr = 0;
        // §1216
        self.set_text(FROZEN_PROTECTION, self.s("inaccessible"));
        // §1301
        self.format_ident = self.s(" (INITEX)");
        // §1369
        self.set_text(END_WRITE, self.s("endwrite"));
        self.set_eq_level(END_WRITE, LEVEL_ONE);
        self.set_eq_type(END_WRITE, OUTER_CALL);
        self.set_equiv(END_WRITE, NULL);
        // §1384
        self.etex_mode = 0; // initially we are in compatibility mode
        self.init_etex_compat_vars(); // §1547
        // §1553
        for i in INT_VAL..=TOK_VAL {
            self.sa_root[i as usize] = NULL;
        }
        // §1589
        self.trie_r[0] = 0; // hyph_root:=0
        self.hyph_start = 0;
    }
}
