# rtex

A faithful, pure-Rust port of Knuth's `tex.web` (TeX 3.141592653).
The only specification is `tex.web`; the port keeps its data structures,
procedures and state transitions as they are, section by section.

## Porting principles

- **Faithful port.** tex.web's memory model stays: `mem` with `link`/`info`
  fields, `eqtb`, `hash`, `str_pool`/`str_start`, `save_stack`,
  `input_stack`, `nest`, `font_info`, `trie`, `dvi_buf`. Algorithms, integer
  arithmetic, overflow checks and error recovery are copied, not improved.
- **Section numbers.** Every Rust function, struct, field and constant names
  its tex.web section in its doc comment (`/// §366 expand`). Rust function
  names are the WEB procedure names in snake_case.
- **Two constant sets, one switch.** `constants.rs` holds §11/§12. Default
  values are those printed in tex.web; the cargo feature `trip` applies the
  values tripman.tex prescribes (`mem_min=mem_bot=1`, `mem_top=mem_max=3000`,
  `error_line=64`, `half_error_line=32`, `max_print_line=72`). A feature is
  the single source because these values size arrays and feed other
  compile-time constants.
- **Pure Rust, no dependencies.** Only `std`. System-dependent parts
  (§25–§37 file and terminal I/O, §241 date and time, §1340+ extensions)
  use the standard library with tex.web semantics and nothing more.
- **References only in tests.** Expected outputs come from tex.web itself;
  Tectonic may be used as a cross-check in tests, never as a dependency.

## State and procedure conventions

- **One owner of all state.** `globals::Globals` holds every
  `@<Global variables@>` of tex.web as a public field with the WEB name.
  There is exactly one `Globals` value (`Globals::new()`), and every
  procedure is a method `impl Globals { pub fn get_next(&mut self) }` in the
  module of its chapter. Procedures call each other as `self.expand()`.
- **Types.** Pascal `integer` and all its subranges (`halfword`,
  `quarterword`, `pointer`, `scaled`, `str_number`, …) are `i32`;
  `boolean` is `bool`; `memory_word`/`two_halves`/`four_quarters` are
  `packed::MemoryWord` (one `u64` with overlapping views, see `packed.rs`);
  `glue_ratio` is `f64`.
- **Arrays** keep their Pascal index ranges through `packed::PArray<T>`,
  indexed with `i32`: `self.mem[p]`, `self.eqtb[int_base + n]`,
  `self.trie_op_hash[-k]`. Small fixed arrays (`dig`, `pstack`,
  `active_width[1..6]` as `[i32; 7]`) are Rust arrays.
- **Field macros.** Parameterized WEB macros over `mem`/`eqtb`/`hash`/
  `save_stack` become getter/setter pairs: `link(p)` → `self.link(p)` /
  `self.set_link(p, q)`; `type(p)` → `self.type_(p)` (`type` is a keyword);
  `box(n)` → `self.box_(n)`. They are declared with `mem_field!` and
  `eqtb_param!` in the module of the defining section.
- **Parameterless macros** that name a record field are expanded in place:
  `loc` → `self.cur_input.loc_field`, `tail` → `self.cur_list.tail_field`.
  Those that name an `eqtb` word are methods: `tracing_online` →
  `self.tracing_online()` (setter `set_tracing_online`).
- **Constants.** Every numeric `@d` becomes `pub const UPPER_NAME: i32` in
  its chapter module; `crate::prelude::*` re-exports all of them, so a
  module writes `use crate::prelude::*;` and uses WEB names directly.
- **Strings.** A WEB string constant passed where tex.web expects a
  `str_number` is a Rust `&'static str`; `strings::PStr` carries either kind
  (`print("=")` takes the one-character path of §59 just as TANGLE's output
  does). Help lines are `[&'static str; 6]`. Constants that tex.web stores
  as pool strings (primitive names, `".tex"`, `"nullfont"`, …) are entered
  into `str_pool` by `get_strings_started` (§47/§51 stand-in for
  `TEX.POOL`), so they lie below `init_str_ptr`.
- **Non-local `goto`.** `goto end_of_TEX` / `goto final_end` (§6, §81)
  unwind with `std::panic::panic_any(errors::JumpOut(label))`;
  `Globals::tex_main` (§1332) catches it and continues at the label. Local
  `goto`s become labeled loops/blocks within the same function.
- **Pascal `var` files.** `a_open_in(&mut file, path)` etc. take the file
  and the name explicitly (§27/§28); `input_ln` names its file with
  `io::InFile` (`TermIn`, `Input(i)`, `Read(i)`).
- **Not yet ported code** calls `self.unported(N)` with the tex.web section
  number: a fatal stop that names the section, never silent output.
- **`init`/`stat`/`debug`.** rtex is INITEX with statistics (`init…tini`
  and `stat…tats` compiled in, as tripman requires); `debug…gubed` code is
  behind the cargo feature `debug`.

## Module map

| Module | tex.web part | Sections |
|---|---|---|
| `constants` | [1] Introduction (constants) | §1–§16 |
| `globals` | all `Global variables`, `initialize` (§8) | — |
| `chars` | [2] The character set | §17–§24 |
| `io` | [3] Input and output | §25–§37 |
| `strings` | [4] String handling | §38–§53 |
| `printing` | [5] On-line and off-line printing | §54–§71 |
| `errors` | [6] Reporting errors | §72–§98 |
| `arith` | [7] Arithmetic with scaled dimensions | §99–§109 |
| `packed` | [8] Packed data | §110–§114 |
| `memory` | [9] Dynamic memory allocation | §115–§132 |
| `nodes` | [10] Data structures for boxes and their friends | §133–§161 |
| `mem_layout` | [11] Memory layout | §162–§172 |
| `display` | [12] Displaying boxes | §173–§198 |
| `destroy` | [13] Destroying boxes | §199–§202 |
| `copy` | [14] Copying boxes | §203–§206 |
| `commands` | [15] The command codes | §207–§210 |
| `nest` | [16] The semantic nest | §211–§219 |
| `eqtb` | [17] The table of equivalents | §220–§255 |
| `hash` | [18] The hash table | §256–§267 |
| `save` | [19] Saving and restoring equivalents | §268–§288 |
| `tokens` | [20] Token lists | §289–§296 |
| `syntax` | [21] Introduction to the syntactic routines | §297–§299 |
| `input_stack` | [22] Input stacks and states | §300–§320 |
| `input_maint` | [23] Maintaining the input stacks | §321–§331 |
| `scanner` | [24] Getting the next token | §332–§365 |
| `expand` | [25] Expanding the next token | §366–§401 |
| `scan` | [26] Basic scanning subroutines | §402–§463 |
| `build_tokens` | [27] Building token lists | §464–§486 |
| `conditional` | [28] Conditional processing | §487–§510 |
| `files` | [29] File names | §511–§538 |
| `tfm` | [30] Font metric data | §539–§582 |
| `dvi` | [31] Device-independent file format | §583–§591 |
| `shipout` | [32] Shipping pages out | §592–§643 |
| `pack` | [33] Packaging | §644–§679 |
| `math_struct` | [34] Data structures for math mode | §680–§698 |
| `math_sub` | [35] Subroutines for math mode | §699–§718 |
| `mlist` | [36] Typesetting math formulas | §719–§767 |
| `align` | [37] Alignment | §768–§812 |
| `linebreak` | [38] Breaking paragraphs into lines | §813–§861 |
| `linebreak_post` | [39] Breaking paragraphs into lines, continued | §862–§890 |
| `prehyph` | [40] Pre-hyphenation | §891–§899 |
| `posthyph` | [41] Post-hyphenation | §900–§918 |
| `hyphen` | [42] Hyphenation | §919–§941 |
| `trie_init` | [43] Initializing the hyphenation tables | §942–§966 |
| `vsplit` | [44] Breaking vertical lists into pages | §967–§979 |
| `page` | [45] The page builder | §980–§1028 |
| `main_control` | [46] The chief executive | §1029–§1054 |
| `build_boxes` | [47] Building boxes and lists | §1055–§1135 |
| `build_math` | [48] Building math lists | §1136–§1207 |
| `mode_indep` | [49] Mode-independent processing | §1208–§1298 |
| `dump` | [50] Dumping and undumping the tables | §1299–§1329 |
| `main_program` | [51] The main program | §1330–§1337 |
| `debug` | [52] Debugging | §1338–§1339 |
| `extensions` | [53] Extensions | §1340–§1378 |

## Progress

Skeleton: all global variables, the core data structures, every numeric
`@d` constant, the field accessors of §118–§159, §221–§247, §256, §268,
§200/§203, §214, §489, and a stub (`unported(N)`) for every tex.web
procedure.
