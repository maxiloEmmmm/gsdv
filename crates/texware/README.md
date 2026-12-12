# texware

Faithful pure-Rust ports of the two TeXware programs that the trip test of
[`rtex`](../rtex/README.md) needs (tripman.tex):

- **PLtoTF** (`pltotf.web`, Version 3.6): `trip.pl` → `trip.tfm` (step 1).
- **DVItype** (`dvitype.web`, Version 3.6): `trip.dvi` → `trip.typ` (step 6).

They exist only for rtex's trip test and for cross-checks; they are not part
of the gsdv product. The crate is a workspace member but not a default
member, has no dependencies, and does not depend on rtex.

## Usage

```sh
cargo build --manifest-path crates/texware/Cargo.toml --bin pltotf
target/debug/pltotf trip.pl trip.tfm
```

`pltotf IN.pl OUT.tfm` prints the banner, the octal progress report of the
characters and any error messages on standard output (WEB's `output`), and
writes the TFM file when it has finished.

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
- **Control flow.** The only `goto` (`hash_input`'s `goto 30`) is an early
  `return`; `repeat … until` is `loop { …; if cond { break } }`.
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

## Tests

E2E only (`tests/e2e/third_party/`):

- `texware_pltotf.sh`: `pltotf trip.pl trip.tfm` must print exactly the
  banner, the progress report of the 23 characters and `.`; then rtex
  (INITEX, `read_font_info`) and Tectonic (XeTeX) load the TFM and print
  every `\fontdimen`, each character's width/height/depth/italic correction
  and every pair's kern or ligature width (with and without word
  boundaries); the two transcripts must agree line for line.
