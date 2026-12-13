# rtex

A faithful, pure-Rust port of Knuth's `tex.web` (TeX 3.141592653) with
e-TeX 2.6 (`etex.ch`) and the five pdfTeX primitives that LaTeX needs
(`\expanded`, `\pdfstrcmp`, `\pdffilesize`, `\pdfelapsedtime`,
`\pdfshellescape`). The only specifications are `tex.web`, `etex.ch` and
(for those primitives) `pdftex.web`; the port keeps their data structures,
procedures and state transitions as they are, section by section. The
e-TeX part — modes, module split, work status and the map of every
etex.ch change block — is described in [`ETEX.md`](ETEX.md). rtex loads
the unmodified LaTeX kernel and typesets formulas exactly as TeX does
(section "LaTeX" below), and runs the unmodified PGF/TikZ (section
"PGF/TikZ").

## Porting principles

- **Faithful port.** tex.web's memory model stays: `mem` with `link`/`info`
  fields, `eqtb`, `hash`, `str_pool`/`str_start`, `save_stack`,
  `input_stack`, `nest`, `font_info`, `trie`, `dvi_buf`. Algorithms, integer
  arithmetic, overflow checks and error recovery are copied, not improved.
- **Section numbers.** Every Rust function, struct, field and constant names
  its section in its doc comment (`/// §366 expand`). Numbers are those of
  etex.web (tex.web merged with etex.ch): §1–§1378 are tex.web's own
  sections — a change by etex.ch is marked `(etex.ch)` — and §1379–§1601
  are e-TeX's chapter [53a]; the pdfTeX primitives cite `pdftex.web §N`.
  Rust function names are the WEB procedure names in snake_case.
- **Two constant sets, one switch.** `constants.rs` holds §11/§12 (and
  `packed.rs` §110's `max_halfword`). The default set is sized for LaTeX
  (mostly TeX Live's texmf.cnf values; each constant's doc comment gives
  tex.web's value and the reason): `mem_max=mem_top=5000000`,
  `buf_size=200000`, `stack_size=10000`, `max_in_open=15`, `font_max=max_font_max=9000`,
  `font_mem_size=8000000`, `param_size=10000`, `nest_size=500`,
  `max_strings=500000`, `pool_size=6250000`, `save_size=100000`,
  `hash_size=100000`/`hash_prime=84991`, `max_halfword=0xFFFFFFF`,
  `file_name_size=maxint` (web2c's tex.ch: no maximum; `name_of_file`
  is allocated for each name, §519/§523; PGF's file names reach 43
  characters); the other constants keep tex.web's values. Font numbers
  above 255 follow web2c's tex.ch: `max_font_max` sizes the frozen
  font identifiers (§222 `undefined_control_sequence=
  frozen_null_font+max_font_max+1`), §111 checks `font_max` against
  `font_base+max_font_max` instead of `max_quarterword`, a
  `char_node`'s `font` lives in its 16-bit `b0`, and §602/§621 write
  `fnt_def2`/`fnt2` for fonts above 256 (a document with 427 fonts
  ships one page; texware's DVItype decodes its `fnt_def2`/`fnt2`
  commands, though its own `max_widths` stops loading widths after
  about 100 fonts). The trip set keeps `max_font_max=256`, tex.web's
  layout. The cargo feature `trip` keeps
  tex.web's values everywhere except those tripman.tex prescribes
  (`mem_min=mem_bot=1`, `mem_top=mem_max=3000`, `error_line=64`,
  `half_error_line=32`, `max_print_line=72`). A feature is the single
  source because these values size arrays and feed other compile-time
  constants.
- **Pure Rust, no dependencies.** Only `std` (and, for the big arrays'
  pages, the C library's `mmap`/`munmap` that `std` links anyway;
  "Memory of one engine"). System-dependent parts
  (§25–§37 file and terminal I/O, §241 date and time, §1340+ extensions)
  use the standard library with tex.web semantics and nothing more; a
  program that embeds rtex can supply files, terminal and error reports
  itself (section "Host interface").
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
  does). Help lines are `[&'static str; 6]`, set with `self.help(&[..])` in
  WEB order (§79). Constants that tex.web stores as pool strings
  (`".tex"`, `"nullfont"`, `" (INITEX)"`, …) are listed in the `POOL`
  table of the module that uses them; `strings::POOL_STRINGS` joins all
  tables in chapter order, `self.s("…")` returns the compile-time number
  (`256+k`, as TANGLE would), and `get_strings_started` enters them in that
  order (§47/§51 stand-in for `TEX.POOL`), so they lie below
  `init_str_ptr`. Primitive names enter the pool through `primitive`
  (§264), which keeps `id_lookup`'s copy instead of the identical TANGLE
  constant; frozen copies (`text(frozen_relax):="relax"`) share it.
- **Non-local `goto`.** `goto end_of_TEX` / `goto final_end` (§6, §81)
  unwind with `std::panic::panic_any(errors::JumpOut(label))`;
  `Globals::tex_main` (§1332) catches it and continues at the label. Local
  `goto`s become labeled loops/blocks within the same function.
- **Pascal `var` files.** `self.fs.a_open_in(&mut file, path)` etc. take
  the file and the name explicitly (§27/§28; `fs` is the host's file
  system, section "Host interface"); `input_ln` names its file with
  `io::InFile` (`TermIn`, `Input(i)`, `Read(i)`).
- **Not yet ported code** calls `self.unported(N)` with the etex.web
  section number: a fatal stop that names the section, never silent output.
- **Integer overflow.** Pascal `integer` overflow (e.g. `\advance` past
  2^31-1, negating -2^31) wraps as in the 32-bit C implementations of TeX
  (`wrapping_*` in `arith.rs` and the scanner); tex.web's own overflow
  checks (`arith_error`, `Number too big`, …) are kept unchanged.
- **System-dependent choices** (each marked in its section): file areas
  use `/` (§516); a `"` quotes a file name, so that it may contain spaces,
  and is not part of it (§515/§516, as web2c's tex.ch; LaTeX quotes the
  names it opens); the standard areas are `TeXinputs/`, `TeXfonts/`,
  `TeXformats/plain.fmt` (§514, §520); `fix_date_and_time` reads the
  system clock in UTC (§241); the first line may come from the command line
  (§37); `xchr` is exactly §21–§23, and `xord` is §24 with every byte
  legal input standing for itself, as TeX Live and pdfTeX read input
  (§23's "most permissive character set", web2c's tex.ch): bytes 128–255
  are LaTeX's UTF-8 (which makes them active), so LaTeX reads Unicode;
  bytes 0–31 and 127 get their INITEX category codes (§232: a tab is
  `other_char` until a format makes it a spacer, as LaTeX does; byte 127
  stays `invalid_char`; PGF's sources contain tabs). §49's printable
  test is unchanged, so a byte below 32 or above 126 prints as `^^xx`,
  and §31 removes trailing spaces only; the terminal is
  stdout/stdin unless a host supplies it;
  the banner says `rtex` (§2 reserves `TeX` for systems that pass the trip
  test); §186 regards a `glue_set` as malformed (`?.?`) only when it is
  NaN, since the `int` view of an f64 `glue_ratio` (its low half) says
  nothing about its validity.
- **`init`/`stat`/`debug`.** rtex is INITEX with statistics (`init…tini`
  and `stat…tats` compiled in, as tripman requires); `debug…gubed` code
  (§165's globals `free`, `was_free`, `was_mem_end`, `was_lo_max`,
  `was_hi_min`, `panicking`, §167 `check_mem`, §172 `search_mem`, §1338
  `debug_help` and their calls) exists only with the cargo feature
  `debug`.

## Host interface

A program that embeds rtex (`crates/texmath`) replaces the operating
system's side of tex.web's system-dependent parts through
`Globals` fields (`host.rs`); the defaults are the command-line behavior
above, which every E2E script runs.

- **Files** (`Globals::fs`, `host::FileSystem`): §27's `a_open_in`,
  `b_open_in`, `w_open_in` look a name up in the engine's own in-memory
  files (`local`), then in files shared by every engine cloned from one
  snapshot (`shared`, an `Arc`), then on disk in `dir` (`None`: no disk).
  The `*_open_out` routines write to disk, discard
  (`OutputTarget::Discard`) or write into memory (`OutputTarget::Memory`,
  an `io::MemOut` holding the name and the bytes); §28's close routines
  are `FileSystem` methods too (`self.fs.a_close(&mut f)`), and closing an
  in-memory output file makes it the engine's own file `local[name]`,
  where later input and the host find it. So an INITEX run dumps its
  format (§1302–§1329, closed by `w_close`) without touching the disk
  (texmath's `build_format`). The format comes through `w_open_in` like
  any file, so §1303 `load_fmt_file` reads the host's bytes.
  `\pdffilesize` looks files up the same way. The in-memory files lie in
  the working directory, so a leading `./` names the same file (§516 is
  system-dependent; latex.ltx probes `./texsys.aux` right after writing
  `texsys.aux`, and sets `\@currdir` from it). Default: no memory files,
  disk in the working directory.
- **Interrupts** (`Globals::interrupt_signal`, an
  `Option<Arc<AtomicBool>>`): §96's `interrupt` is set by "some
  system-dependent interrupt routine"; here another thread of the host
  raises the signal, and `check_interrupt` (§96) turns it into
  `interrupt:=1` and lowers it. TeX then goes its own way: §98
  `pause_for_instructions` reports `! Interruption` in
  `error_stop_mode`, and §83 asks the terminal; a host terminal without
  lines is end of file, so §71 calls `fatal_error("End of file on the
  terminal!")` and §93 `succumb` jumps out (§81). The check runs where
  tex.web checks: §324 `end_token_list` (every macro expansion that
  ends, including the stack conservation of §390, so `\def\a{\a}\a`
  stops), §343 when a line ends, §1031 and the ligature loops. Only the
  places that read `interrupt` see it, as with an operating system's
  signal that arrives a little later. A clone (`Snapshot`) has no
  signal: it never shares the original's; its host attaches one.
- **Terminal** (`Globals::terminal`): `Terminal::Stdio`, or
  `Terminal::Host`, where §33's `t_open_in` reads the lines queued in
  `AlphaFile::TermLines` (none left: end of file) and `t_open_out` writes
  into `AlphaFile::TermBuffer`.
- **Error records** (`Globals::record_errors`, `error_records`): every
  error that starts with `print_err` (§73) becomes a `host::ErrorRecord`:
  the message (what is printed from `print_err` up to `error`, §82, or up
  to `show_context` or the next `print_err` for the few messages that do
  not end in `error`), the help (§79's lines, or the `\errhelp` text of
  §1283 printed nowhere and captured), and every line-reading input level
  as `show_context` (§311–§313) finds it: terminal, `\read`, pseudo file
  or file name, line number, `loc-start`, `limit-start`, and whether the
  file has no further line. Printing is unchanged.
- **Driving `main_control`**: `start_tex` is §1332–§1337 up to
  `main_control` (`tex_main` = `start_tex`, `main_control`,
  `final_cleanup` under `catch_jump`, which catches §81's `jump_out`).
  `host_terminal_line` is §360's terminal step with a line given by the
  host instead of `prompt_input`, so that a host can run `main_control`
  once per line in batch mode (where §360 would stop with `*** (job
  aborted, no legal \end found)`); the primitive `\end` with an empty page
  returns from `main_control` (§1054).
- **Snapshots** (`snapshot.rs`): `Globals` is `Clone` — the whole engine
  state, for snapshot and restore. An open disk file cannot be
  duplicated, so a clone requires every open file to be in memory or
  discarded (cloning an open disk file panics). The clone copies only the
  used ranges of the four big arrays (below).

**Memory of one engine.** With the default (LaTeX) constants the arrays
of a `Globals` have a capacity of about 116 MB (126 MB before the debug
bitmaps left the default build), nearly all of it in four
arrays sized for the largest job. These four are `PagedArray`s
(`paged.rs`, host layer): a Pascal index range like `PArray`, on
anonymous zero-fill pages of their own (`mmap`/`munmap` on macOS and
64-bit Linux, `alloc_zeroed` elsewhere), so a page becomes resident only
when TeX writes it, and a dropped engine gives its pages back. The
allocator is not used for them because macOS's `calloc` reuses a freed
large block from its cache and then writes zeros over all of it, which
made each restored engine fully resident again. `Globals::clone` copies
each of them over its used range only, into fresh pages; TeX writes
every element outside that range before reading it, so the clone is the
same state (the proof, range by range, with § references, is in
`snapshot.rs`):

| Array | Capacity | Copied by a clone | LaTeX snapshot (corpus preamble) |
|---|---|---|---|
| `font_info` | 8 000 001 words, 64 MB | `[0, fmem_ptr]` | 469 260 words, 3.75 MB |
| `mem` | 5 000 001 words, 40 MB | `[mem_min, lo_mem_max]`, `[hi_mem_min, mem_end]` | 1 021 + 332 795 words, 2.67 MB |
| `str_pool` | 6.25 MB | `[0, pool_ptr]` | 365 411 B, 0.37 MB |
| `str_start` | 500 001 × 4 B, 2 MB | `[0, str_ptr]` | 21 519 × 4 B, 0.09 MB |
| `free`, `was_free` (§165, debug) | 2 × 5 MB | only with the feature `debug` | 0 |
| `eqtb`, `hash`, `save_stack`, `buffer`, `xeq_level`, stacks, trie | ≈ 3.8 MB | whole | ≈ 3.8 MB |

`texmath_corpus.sh` measures the resident memory a further engine adds:
7–10 MiB in two runs (119.5 MiB before; the script requires less than
30 MiB); the snapshot itself takes 10.5–10.8 MiB. Creating an engine
takes 7 ms and restoring one 6 ms (110 ms and 40 ms before).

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
| `etex_mode` | [53a] e-TeX: modes, primitives, items | §1379–§1391, §1394–§1405 |
| `etex_trace` | [53a] e-TeX: group and conditional tracing | §1392–§1393, §1406–§1412, §1420–§1422, §1508–§1512 |
| `etex_tokens` | [53a] e-TeX: general texts, `\detokenize` | §1413–§1419 |
| `etex_texxet` | [53a] e-TeX: `\middle`, TeX--XeT | §1428–§1481 |
| `etex_pseudo` | [53a] e-TeX: `\scantokens`, `\readline` | §1482–§1496 |
| `etex_cond` | [53a] e-TeX: conditionals, `\protected` | §1497–§1507 |
| `etex_expr` | [53a] e-TeX: expressions | §1513–§1543 |
| `etex_sparse` | [53a] e-TeX: sparse arrays, mark classes | §1544–§1576 |
| `etex_para` | [53a] e-TeX: last line fit, hyph codes, discards, penalties | §1577–§1601 |
| `pdftex` | pdfTeX: `\expanded`, `\pdfstrcmp`, `\pdffilesize`, `\pdfelapsedtime`, `\pdfshellescape` | pdftex.web §442, §443, §450, §494–§498, §673, §680, §686, §687, §708, §1537, §1555, §1584 |
| `host` | Host interface: file system (memory, disk or discarded output), terminal, error records, `host_terminal_line` | §27, §28, §33, §73, §82, §311–§313, §360 |
| `paged` | Host layer: `PagedArray`, Pascal arrays on zero-fill pages of their own | — |
| `snapshot` | Host interface: `Clone` of `Globals` (used ranges of the big arrays) | §116–§125, §164, §425, §566–§580, §38–§44, §1311–§1312 |

## Progress

Every procedure of tex.web §1–§1379 is ported. The e-TeX port is in
progress; `ETEX.md` lists which etex.ch changes and [53a] procedures are
done (the others are `unported(N)` stubs reachable only in extended mode).
The tex.web chapters were ported in parallel and merged; this phase covered
§1–§538 (except the font, DVI and typesetting chapters), §1029–§1054
(`main_control` with the whole §1045 dispatch and the inner loop),
§1208–§1298 (`prefixed_command`, assignments, `\message`, `\show…`) and
§1330–§1337 (`initialize`, `init_prim` with all 325 primitives in WEB
order, `final_cleanup`, `close_files_and_terminate`), plus every fragment
that WEB splices into those procedures from later chapters (`print_cmd_chr`
cases, special list heads, `Set initial values`, …).

### Tests

`cargo test` (in `crates/rtex`) runs `tests/compare.rs`: each
`tests/cases/NAME.tex` is an INITEX-level input using primitives only; its
terminal output and transcript (after the banner line) must equal
`NAME.fot` and `NAME.log`. The cases cite the tex.web sections they
exercise (`catcodes`, `macros`, `expand`, `conditionals`, `groups`,
`registers`, `show`, `errors`). `RTEX_BLESS=1 cargo test` rewrites the
expected files.

`tests/e2e/third_party/rtex_tectonic.sh` reruns the cases with Tectonic
(XeTeX, plain format, `-Z continue-on-errors`): `catcodes`, `conditionals`,
`expand` and `macros` agree line for line; the other cases differ only
where XeTeX/e-TeX/plain.tex differ from tex.web INITEX (listed in the
script).

### Trip test

`tests/e2e/third_party/rtex_trip.sh` runs tripman.tex Appendix A with the
`--features trip` build: step 3 (empty `**` line, then `\input trip`,
dumping `trip.fmt`) against `tripin.log`/`tripin.fot`, step 4
(` &trip  trip `) against `trip.log`/`trip.fot`, plus the side files
`tripos.tex` and `8terminal.tex`. It needs `trip.tfm` made by PLtoTF from
`trip.pl` (`RTEX_TRIP_TFM`, default `~/.cache/gsdv-work/texware/trip.tfm`)
and the masters (`TRIP_REF`, default `~/.cache/gsdv-work/tex-ref/knuth`).
The terminal is a pipe, so the driver inserts the typed lines after their
`**` prompts (the masters show the terminal's echo).

All four files agree with the masters except where tripman step 5 allows:

- (a) the date: rtex prints the system date (§241), the masters
  `4 JUL 1776 12:00`; the program name in the banner (§2) is masked too.
- (b) glue set ratios: eight `\vbox` lines of `trip.log` print e.g.
  `16341.99998fil` where the master has `16342.0fil` (Knuth's single
  precision `real` versus rtex's f64; §658 computes the same quotient).
  The driver accepts a glue set within `0.00002+1e-5*|value|`.
- (f) string statistics: rtex preloads only the WEB constants used as
  `str_number` (README "Strings"), so `tripin.log` says `662 strings of
  total length 4958` (master: 1326/23633) and `trip.log`'s capacity lines
  say `out of 2338`/`out of 27042` (master: 1674/8367); the used counts
  (`47 strings`, `253 string characters`) agree.

Step 6 (`trip.typ`, DVItype output level 2 at 72.27 dpi) runs with
texware's DVItype, or with the command `RTEX_DVITYPE` names.

### e-TRIP test

`tests/e2e/third_party/rtex_etrip.sh` runs etripman.tex with the same
`--features trip` build (etripman: e-TRIPTEX has TRIPTEX's constants) and
the masters of `ETRIP_REF` (default `~/.cache/gsdv-work/tex-ref/etex/etrip`,
TeX Live's etex):

- steps 1–3: `rtex_trip.sh` (compatibility mode);
- step 4: the TRIP test in extended mode (`*\input trip`, then
  `&trip \toksdef\tokens=0 \input trip`). Its differences from rtex's own
  compatibility-mode run must be those `etrip.diffs` lists for
  `diff ctrip* xtrip*`; statistic lines are compared by their changes
  (38 more memory words dumped, 23 more buffer and 2 more save stack
  positions), and `trip.typ`/`tripos.tex` must not change;
- steps 6–10: PLtoTF `etrip.pl`, `*etrip` against `etripin.log`,
  `&etrip etrip` against `etrip.fot`/`etrip.log`, `etrip.out`, and
  DVItype against `etrip.typ`.

All files agree with the masters except where etripman step 9 allows,
each caused by TeX Live's web2c build:

- dates, program name and version tags, file names (`(./etrip.tex`), and
  the `.fot` banner's format (TeX Live ran VIRTEX with `etex.fmt`);
- string statistics (see the trip test) and capacities (`out of N`:
  TeX Live's `mem_top=3998`, `hyph_size=659`, `trie_op_size=35111`,
  `hash_size=15000`). etripman also asks for `max_strings>=3200`; rtex
  keeps tex.web's 3000, since its pool holds only the WEB constants used
  as `str_number` and the e-TRIP runs use fewer than 750 strings;
- memory statistics: TeX Live's SyncTeX adds two words to every box node,
  so `Memory usage before: 52&185` (a page with one box) reads `50&185`
  in rtex, and the words of memory used differ; `still untouched`
  depends on `mem_top`. dyn_used and the `after:` values agree;
- hyphenation exceptions at the end: `11` in rtex, `10` in the master.
  etrip.tex l.1133 enters `qqrpp` in language 3 again (l.102 did);
  tex.web §940 counts the repeated entry, TeX Live's tex.ch merges it;
- multiletter control sequences: the master counts TeX Live's
  `\synctex` (one more, in compatibility mode too), rtex's extended mode
  counts its five pdfTeX primitives (`pdftex_prims` in the script); rtex's
  count is the master's plus four, and its extended-minus-compatibility
  change is etrip.diffs' 66 plus five.

## LaTeX

rtex builds a LaTeX format from CTAN's unmodified sources (LaTeX
2021-11-15 PL1, expl3 2022-02-24, the TeX Live 2022 versions that
Tectonic's bundle v33 holds; `~/.cache/gsdv-work/tex-ref/latex/`, listed
in its `MANIFEST.tsv`) and typesets with it.

`tests/e2e/third_party/rtex_latex_format.sh` lays out the TeX tree in
`~/.cache/gsdv-work/tex-ref/latex-run/tree` (copies, nothing modified),
runs INITEX in extended mode on `*latex.ltx`, which dumps `latex.fmt`,
and then runs a document with `&latex`. The sources lie in the working
directory itself rather than in `TeXinputs/`: LaTeX probes every file
with `\openin` before it `\input`s it, and tex.web's `\openin` (§1275)
opens the name as given, with no `TEX_area` fallback like `\input`'s
(§537); latex.ltx undefines `\input@path`, which only texsys.cfg could
set. TFM files are in `TeXfonts/` (§563). Of TeX Live's `language.dat`
(80 languages whose patterns are not in the material) the tree keeps
the head up to the english block (`english hyphen.tex` and its
synonyms), so hyphen.cfg loads `hyphen.tex` as `\language0` and sets
`\lefthyphenmin=2 \righthyphenmin=3` as in TeX Live's formats (its
fallback without `language.dat` leaves them at 0, which hyphenates
`tex-t`). The format holds 18170 strings, 279830 memory words, 17693
multiletter control sequences and 28 fonts; it is built in about 0.3 s.

What LaTeX needed of rtex:

- capacities: the default constant set (see "Two constant sets" above);
- quoted file names (§515/§516, system-dependent): LaTeX passes
  `"name"` to `\openin` and `\input`;
- `\pdffilesize`: latex.ltx refuses to load expl3 unless one of
  `\pdffilesize`, `\filesize`, LuaTeX or pTeX exists;
- `\pdfelapsedtime`: expl3's fallback for engines without a timer calls
  `\msg_new:nnnn` before l3msg is loaded (expl3-code.tex l.7681);
- `\pdfshellescape`: expl3 reads `\tex_shellescape:D` in every job on all
  engines but LuaTeX, without a fallback (value 0: rtex never runs
  `\write18`);
- the Unicode data files `UnicodeData.txt`, `CaseFolding.txt` and
  `SpecialCasing.txt`, which expl3 reads while the format is built.

expl3's other pdfTeX primitives are not implemented: they are either
probed with `\cs_if_exist` (`\pdftexversion`, `\pdfuniformdeviate`,
`\pdfprimitive`, …) or used only inside functions that the kernel and
the corpus packages never call (`\pdfmdfivesum`, `\pdffiledump`,
`\pdffilemoddate` in `\file_mdfive_hash:n` and its kin). expl3 sees an
e-TeX engine (`\c_sys_engine_str` empty) and loads
`l3backend-dvips.def`; graphics/color choose `dvips.def`.

`tests/e2e/third_party/rtex_corpus.sh` (with `rtex_corpus.py`) typesets
the formula corpus (`~/.cache/gsdv-work/tex-ref/corpus`, 818 samples) in
the same documents and boxes as its XeTeX reference and compares sizes
(sp) and box dumps line by line; results go to `latex-run/corpus/`. On
the 669 normal samples coverage and size correctness are 100%; 659 box
dumps are identical, and the other 10 (every `\binom`/`\tbinom`/
`\genfrac` with delimiters) are amsmath's engine branch: amsmath.sty
l.244 builds them with `\atopwithdelims` unless `\XeTeXcharclass` is
defined, as in the XeTeX reference, which gets `\left…\right` boxes of
the same size. The script reruns each mismatch with that branch forced
and then gets the reference's dump byte for byte. The 61 truncated and
88 broken samples fail exactly where the reference fails, with the same
error message class, except the four raw UTF-8 samples: XeTeX reads them
as Unicode characters and only warns about missing glyphs, while rtex
reads 8-bit input and LaTeX's UTF-8 support reports `Package inputenc
Error: Unicode character α (U+03B1) not set up for use with LaTeX` (and
likewise for `≤`, `°`, `温`), as pdfLaTeX does. The seven `valid-prefix`
truncations typeset identically. 818 samples take about
30 s with 8 jobs.

## PGF/TikZ

rtex runs CTAN's unmodified PGF/TikZ 3.1.12 (2026-08-01; the TDS tree in
`~/.cache/gsdv-work/tex-ref/pgf/`, whose `SOURCE.txt` records the source
and the license: the TeX code is LPPL 1.3c and/or GPL 2, the manual GNU
FDL) on the LaTeX format above.

**What rtex looks like to PGF.** In LaTeX, PGF takes the system driver
`pgfsys-\Gin@driver` (`\pgfutil@guessdriver`, pgfutil-latex.def), and
graphics.cfg chooses `dvips.def` for an engine that is neither pdfTeX in
PDF mode (rtex has no `\pdfoutput`) nor XeTeX nor LuaTeX: rtex is a DVI
engine, PGF loads `pgfsys-dvips.def`, expl3 `l3backend-dvips.def`. A
document may set `\pgfsysdriver` before `\usepackage{tikz}`. The drivers
that could capture PGF's drawing on rtex:

| Driver | Drawing instructions | Primitives besides tex.web and e-TeX |
|---|---|---|
| `pgfsys-dvips.def` (PGF's choice) | `\special{ps:: …}`: PostScript, with PGF's own procedures (`pgfo`, `pgfs`, `pgfw`, …) defined in a `\special{! …}` page header; text boxes placed through PostScript's current point | none (`\special`, §1354); `\pdfsavepos`, `\pdflastxpos`, `\pdflastypos` only for `remember picture` (PGF tests `\ifx\pdfsavepos\@undefined`) |
| `pgfsys-dvipdfmx.def` | `\special{pdf:code …}`: PDF content-stream operators (`m l c re h S f W n q Q cm w d J j g G rg RG`); text boxes between `pdf:btrans matrix …` and `pdf:etrans`; shadings, patterns and fadings as XObjects (`pdf:bxobj`, `pdf:put @resources`) | none |
| `pgfsys-dvisvgm.def` | `\special{dvisvgm:raw …}`: SVG fragments with dvisvgm's placeholders (`{?x}`, `{?nl}`), bounding boxes through `dvisvgm:bbox` | none |
| `pgfsys-pdftex.def` | pdfTeX in PDF mode (`\pdfoutput=1`): `\pdfliteral`, `\pdfxform`/`\pdfrefxform`/`\pdflastxform`, `\pdfobj`/`\pdfrefobj`/`\pdflastobj`, `\pdfsavepos`/`\pdflastxpos`/`\pdflastypos`, `\pdfpagewidth`/`\pdfpageheight`, `\pdfpageresources`, `\pdfximage`; with `\pdfoutput>0` graphics, color and expl3 switch to their pdfTeX backends too (`\pdfcolorstack`, …) | about 20, and pdfTeX's PDF writer behind them |

So rtex needs no further pdfTeX primitive: the three DVI drivers produce
only `\special` whatsits (§1341), which stay in the box tree; texmath
reads their texts as §1368 `special_out` prints them. texmath's TikZ
snapshot uses gsdv's own `pgfsys-gsdv.def`, a DVI driver of the same
kind (PDF operators with their resources inline; texmath README, "PGF
driver").

**What PGF needed of rtex** (system-dependent parts of tex.web, set as
TeX Live sets them; nothing PGF-specific):

- tabs in the input: pgfrcs.code.tex indents with a tab, which tex.web's
  §23 character set read as `invalid_code` (`! Text line contains an
  invalid character`). Every byte is now legal input standing for
  itself ("System-dependent choices" above);
- file names longer than 40 characters
  (`pgfmathfunctions.integerarithmetics.code.tex`): `file_name_size` is
  `maxint`, TeX Live's value, with `name_of_file` allocated per name;
- (the format, not rtex) `language.dat`'s english block, so that
  `\lefthyphenmin=2 \righthyphenmin=3` as in TeX Live: TikZ nodes with
  `text width` break and hyphenate paragraphs.

No capacity was raised besides `file_name_size`. A document with TikZ,
the 37 libraries of texmath's `TIKZ_PREAMBLE` and the largest corpus
picture ends with 757 558 words of memory used (of 5 000 001), 37 204
multiletter control sequences (of 100 000), 20 184 strings and 449 990
string characters beyond the format's (of 481 830 and 5 931 333), and
stack positions `100i,5n,104p,473b,734s`.

`tests/e2e/third_party/rtex_tikz_corpus.sh` checks this: a TikZ document
on disk (`&latex`; PGF's own driver choice must be `pgfsys-dvips.def`,
no errors, one page of DVI), then texmath's acceptance on the TikZ
corpus (texmath README, "TikZ"): 241/241 pictures with both
`pgfsys-dvipdfmx.def` and `pgfsys-dvips.def` typeset, have the
reference's wd/ht/dp to the sp, and the same glyphs, rules and specials
(text and position in sp) as the reference's DVI, item by item; with
`pgfsys-gsdv.def`, 241/241 have the dvipdfmx reference's sizes and its
drawing instructions. The reference is Tectonic (XeTeX) with the same
pgf files and the driver forced (`~/.cache/gsdv-work/tex-ref/tikz/`,
its README).
