# texware

Faithful pure-Rust ports of the three TeXware programs that the trip test
of [`rtex`](../rtex/README.md) needs (tripman.tex):

- **PLtoTF** (`pltotf.web`, Version 3.6): `trip.pl` → `trip.tfm` (step 1).
- **TFtoPL** (`tftopl.web`, Version 3.3): `trip.tfm` → `tmp.pl`, which must
  equal `trip.pl` (step 1, the partial test of PLtoTF).
- **DVItype** (`dvitype.web`, Version 3.6): `trip.dvi` → `trip.typ` (step 6).

They exist only for rtex's trip test and for cross-checks; they are not part
of the gsdv product. The crate is a workspace member but not a default
member, has no dependencies, and does not depend on rtex.

## Usage

```sh
cargo build --manifest-path crates/texware/Cargo.toml --bin pltotf --bin tftopl
target/debug/pltotf trip.pl trip.tfm
target/debug/tftopl trip.tfm tmp.pl && diff trip.pl tmp.pl
```

`pltotf IN.pl OUT.tfm` and `tftopl IN.tfm OUT.pl` print the banner, the
octal progress report of the characters and any error messages on
standard output (WEB's `output`), and write their output file when they
have finished (TFtoPL also after `goto final_end`, with what it had
written so far).

```sh
cargo build --manifest-path crates/texware/Cargo.toml --bin dvitype
printf '2\n*.*.*.*.*.*.*.*.*.*\n\n7227/100\n\n' | target/debug/dvitype trip.dvi > trip.typ
```

`dvitype FILE.dvi` keeps the WEB dialog (§50–§55): it asks for the output
level, starting page, maximum number of pages, resolution and new
magnification, reading one answer per line from standard input (an empty
line takes the default, invalid answers are asked again). The prompts go
to standard error (`term_out`), the listing to standard output (`output`).
The line above gives tripman.tex step 6: output level 2, starting page
`*.*.*.*.*.*.*.*.*.*`, the default 1000000 pages, resolution 7227/100 (one
point per pixel) and new magnification 0. Fonts are read from
`TeXfonts/NAME.tfm` (relative to the current directory) when the DVI file
gives no area. The exit status is 1 when DVItype stops at `final_end`
through `jump_out` (`Bad DVI file`), else 0.

## Porting principles

These follow rtex's conventions (see `crates/rtex/README.md`):

- **Faithful port.** The WEB data structures (`memory`/`link` lists,
  `lig_kern`, `exten`, `header_bytes`, the keyword `dictionary` and hash,
  the ligature-cycle hash of TFtoPL) and algorithms are copied, not
  improved; messages are the WEB strings.
- **Section numbers.** Every function, struct, field and constant names its
  WEB section in its doc comment; function names are the WEB procedure
  names in snake_case. Named modules (`@<Read a label step@>`) that the WEB
  splices into a procedure become private methods named after the module.
- **One owner of all state.** `pltotf::globals::Globals` holds every
  `@<Globals in the outer block@>` under its WEB name; `initialize` (§2)
  runs every `@<Set initial values@>` fragment in WEB order. Locals that
  the WEB declares in a procedure stay locals.
- **Types.** Pascal `integer`, `byte` and all subranges are `i32`;
  `boolean` is `bool`; records (`four_bytes`, `label_table` entries) are
  small structs. Arrays keep their Pascal bounds through `parray::PArray`
  (indexed with `i32`: `self.buffer[self.loc]`, `self.param[1]`).
- **Macros.** Parameterized WEB macros become methods (`err_print`,
  `skip_error`, `backup`, `check_existence`, `out_size`, `bchar_label`);
  the `load3`…`load20` keyword macros of §46 become `load(b"NAME", code)`,
  which fills the tail of `cur_name` exactly as the macros do.
- **Control flow.** `repeat … until` is `loop { …; if cond { break } }`.
  Local `goto`s become early `return`s (`hash_input`'s `goto 30`),
  `Result` (`in_TFM`'s 9997/9998), labeled `loop`s that ask again
  (`dialog`'s labels 1..5), or, in DVItype's interpreter, a `Label` enum:
  each piece of `do_page`/`special_cases` returns the label it would
  `goto`, and the code at that label runs next in WEB order. The one
  non-local `goto` (DVItype's `jump_out` to `final_end`, §7) unwinds with
  `std::panic::panic_any(JumpOut)`; the `dvitype` binary catches it (as
  rtex does for `end_of_TEX`).
- **Integer arithmetic.** Pascal `div`/`mod` are Rust `/`/`%` (truncating,
  as in the C implementations). Where 32-bit `integer` arithmetic can
  overflow on unusual input (`min_cover`'s `l+d`, `memory[p]-l` against the
  "infinite" `memory[0]`, the check sum), it wraps as in the C
  implementations (`wrapping_*`).
- **System-dependent parts** (`pascal_io`): text files are read with Unix
  semantics (lines end at `'\n'`; `eoln` is also true at the end of a last
  line without `'\n'`); `xord` maps the visible ASCII characters to
  themselves and every other byte, including 128..255, to `invalid_code`;
  `write(x:w)` and `write(r:w:d)` are `int`/`real`; Pascal `round` rounds
  halves away from zero. PLtoTF takes its file names from the command line
  (§148) and writes the TFM bytes collected by `out` at the end of the run.
  DVItype reads binary files with `set_pos`/`cur_pos` (`random_reading` is
  true), reads 0 past the end of a file, takes `term_in`/`term_out` as
  standard input/error, uses the font area `TeXfonts/` (Unix form of
  `TeXfonts:`, same length) and keeps the case of font names with suffix
  `.tfm` (§66; Unix names are case-sensitive). Where DVItype's 32-bit
  arithmetic can overflow before its own checks (`h+p` in pixel rounding,
  `-h`, `abs(h)`), it wraps. TFtoPL's `goto final_end` (in `organize` and
  in the ligature-cycle check, both inside the main program) becomes a
  `false`/`Err` return; its PL text is written when the program ends.

## Module map

### PLtoTF (`src/pltotf/`)

| Module | pltotf.web part | Sections |
|---|---|---|
| `intro` | [1] Introduction | §1–§4 |
| `pl_format` | [2] Property list description of font metric data | §5–§16 |
| `input` | [3] Basic input routines | §17–§29 |
| `scanning` | [4] Basic scanning routines | §30–§35 |
| `names` | [5] Scanning property names | §36–§49 |
| `numeric` | [6] Scanning numeric data | §50–§66 |
| `store` | [7] Storing the property values | §67–§80 |
| `input_phase` | [8] The input phase | §81–§108 |
| `check` | [9] The checking and massaging phase | §109–§126 |
| `output` | [10] The output phase | §127–§145 |
| `main_program` | [11] The main program, [12] System-dependent changes | §146–§148 |
| `globals` | all globals, `initialize` (§2) | — |

### TFtoPL (`src/tftopl/`)

| Module | tftopl.web part | Sections |
|---|---|---|
| `intro` | [1] Introduction | §1–§5 |
| `tfm_format` | [2] Font metric data | §6–§17 |
| `unpacked` | [3] Unpacked representation | §18–§25 |
| `output_subs` | [4] Basic output subroutines | §26–§43 |
| `doing_it` | [5] Doing it | §44–§87 |
| `lig_loops` | [6] Checking for ligature loops | §88–§95 |
| `main_program` | [7] The main program, [8] System-dependent changes | §96–§100 |
| `globals` | all globals, `initialize` (§2) | — |

### DVItype (`src/dvitype/`)

| Module | dvitype.web part | Sections |
|---|---|---|
| `intro` | [1] Introduction | §1–§7 |
| `chars` | [2] The character set | §8–§12 |
| `dvi_format` | [3] Device-independent file format | §13–§20 |
| `binary_input` | [4] Input from binary files | §21–§28 |
| `font_info` | [5] Reading the font information | §29–§40 |
| `options` | [6] Optional modes of output | §41–§56 |
| `fonts` | [7] Defining fonts | §57–§66 |
| `low_output` | [8] Low level output routines | §67–§70 |
| `translate` | [9] Translation to symbolic form | §71–§94 |
| `skip` | [10] Skipping pages | §95–§99 |
| `backpointers` | [11] Using the backpointers | §100–§102 |
| `postamble` | [12] Reading the postamble | §103–§106 |
| `main_program` | [13] The main program, [14] System-dependent changes | §107–§112 |
| `globals` | all globals, `initialize` (§3) | — |

Shared: `parray` (Pascal arrays), `pascal_io` (text, byte and terminal
files, `output`, number formatting).

## Tests

E2E only (`tests/e2e/third_party/`):

- `texware_pltotf.sh`: `pltotf trip.pl trip.tfm` must print exactly the
  banner, the progress report of the 23 characters and `.`; `tftopl
  trip.tfm tmp.pl` must give `trip.pl` back byte for byte (tripman step 1);
  Tectonic's `cmr10.tfm` (METAFONT output) through TFtoPL and PLtoTF must
  come back identical except for the two by-design changes (TFtoPL
  upper-cases the coding scheme, PLtoTF sets the seven-bit-safe flag
  METAFONT leaves 0); then rtex
  (INITEX, `read_font_info`) and Tectonic (XeTeX) load the TFM and print
  every `\fontdimen`, each character's width/height/depth/italic correction
  and every pair's kern or ligature width (with and without word
  boundaries); the two transcripts must agree line for line.
- `texware_dvitype.sh`: (1) rtex typesets a two-page cmr10 sample
  (ligatures, kerns, rules, `\special`, `\raise`); DVItype lists it at
  levels 4 and 2 without any error or warning; (2) Tectonic's XDV of the
  same sample lists at level 2 with exactly the two "identification … should
  be 2" lines (XDV's id byte is 7; Tectonic cannot write plain DVI);
  (3) `examples/typ2dvi.rs` reassembles trip.dvi from Knuth's master
  `trip.typ` (every command must land on the byte address the listing
  shows; font check sum and design size from pltotf's trip.tfm), and
  DVItype with the tripman options must reproduce `trip.typ` byte for byte.
