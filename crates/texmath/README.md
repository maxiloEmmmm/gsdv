# texmath

Formula typesetting sessions on [rtex](../rtex/README.md) and real LaTeX:
give a formula's LaTeX source, get the exact box tree TeX builds — or an
error that says whether the input is **unfinished** (a stream that has not
been written to its end), **wrong**, or **fatal**. Pure Rust, no
dependencies besides rtex.

The use case is gsdv rendering formulas written by an LLM (formulas from
papers are rewritten into LaTeX by the LLM too): the input is not under
control and is often a stream cut in the middle.

```rust
let snapshot = Arc::new(Snapshot::new(latex_fmt, files, DEFAULT_PREAMBLE)?);
let mut engine = Engine::new(snapshot.clone());
match engine.typeset(r"\frac{a}{b}", Mode::Inline) {
    Ok(b) => draw(b.draw_list(), &b.fonts),          // glyphs and rules in sp
    Err(MathError::Incomplete(_)) => wait_for_more(),  // stream not finished
    Err(MathError::Error(d)) => highlight(d.position, &d.message),
    Err(MathError::Fatal(d)) => report(&d.message),    // engine already restored
}
```

## Lifecycle

- **Format** (`build_format(&files, "latex.ltx")`): optional, once per
  process when no prebuilt `latex.fmt` is at hand. rtex's INITEX in
  extended mode (`*latex.ltx`, as `rtex_latex_format.sh` runs it on disk)
  reads every file from `files` and dumps the format into memory (rtex's
  `OutputTarget::Memory`); the bytes go to `Snapshot::new`. Nothing
  touches the disk. The first error ends the run (`FormatError` with the
  terminal output and the errors), since there is no terminal to ask.
- **Snapshot** (`Snapshot::new(fmt, files, preamble)`): once per process.
  rtex loads the format (`latex.fmt` as dumped by rtex's INITEX, given as
  bytes) and reads the preamble and `\begin{document}` in batch mode. All
  input comes from `files` (`MemFiles`, keyed as TeX opens them:
  `amsmath.sty`, `TeXfonts/cmr10.tfm`); nothing is read from or written to
  disk, and no working directory is needed. The snapshot is read-only and
  `Send + Sync`; share it with `Arc`.
- **Engine** (`Engine::new(snapshot)`): one per document. It is a clone of
  the snapshot; the formulas of one document (one LLM answer, one paper)
  are typeset one after the other in the same LaTeX document, so a
  `\newcommand` in one formula is defined in the next (as in MathJax) and
  equation numbers count on.
- **New document** (`begin_document`): restores the snapshot.
- **Fatal errors** (Emergency stop, capacity exceeded, 100 errors, an
  `\end` inside a formula, a formula that leaves the document's state
  broken) restore the snapshot automatically; the call returns
  `MathError::Fatal`. Definitions made since the snapshot are gone; a host
  can carry counters over with `Engine::counter`.
- **Parallel documents**: one engine per document, each restored from the
  same snapshot once.
- **Interrupt** (`Engine::interrupt_handle()`, an `Arc<AtomicBool>`):
  another thread (a host's watchdog with a time limit) stores `true`
  while `typeset` runs; rtex takes it at its next interrupt check (§96;
  every macro expansion that ends checks), TeX reports `! Interruption`
  (§98) and, with no terminal to ask, stops (§71, §93). The call returns
  `MathError::Fatal` with the message `INTERRUPTED` (`Interruption (time
  limit)`) located where TeX was reading, and the snapshot is restored as
  for every fatal error. `typeset` lowers the signal when it starts, so a
  watchdog that fires after a call has returned does not stop the next
  one; the handle stays valid over restores (a restored engine gets the
  same signal; rtex's clone itself never shares one).

Measured by the corpus run (release build, one machine): the format in
memory (`build_format`) ≈ 0.2 s; snapshot (format + preamble) ≈ 60 ms; a new engine ≈ 7 ms; restoring an engine
≈ 6 ms; **typesetting one formula with a reused engine ≈ 0.05 ms** on
average (1073 calls on the 669 normal corpus samples, fonts already
loaded). Timings are recorded by `texmath_corpus.sh`, not optimized.

## Memory

An engine is one rtex `Globals`, whose arrays have the capacities of
rtex's LaTeX constant set (rtex README, "Two constant sets"), about
116 MB. An engine is a clone of the snapshot, and rtex's clone copies
only the used parts of the four big arrays into fresh zero-fill pages
(rtex README, "Memory of one engine"), so only those become resident:
**7–10 MiB resident per engine**, measured as the growth of the
process's resident set for a further engine (`texmath_corpus.sh`
requires less than 30 MiB):

| Array | Capacity | Resident in an engine |
|---|---|---|
| `font_info` | 64 MB | 3.75 MB (469 260 words: 28 format fonts + preamble fonts) |
| `mem` | 40 MB | 2.67 MB (333 816 words) |
| `str_pool` + `str_start` | 8.25 MB | 0.46 MB |
| `eqtb`, `hash`, `save_stack`, `buffer`, stacks, trie | ≈ 3.8 MB | ≈ 3.8 MB (copied whole) |

The snapshot holds one more such state (10.5–10.8 MiB). Fonts and macros a
formula loads or defines make its engine's pages resident as TeX writes
them; a restore (`begin_document`, or a fatal error) gives them back.

## Placement

Each formula is typeset exactly as the formula corpus's XeTeX reference
measures it (corpus README, "参照的生成方法"), so that sizes compare
sp for sp:

| `Mode` / source | Box 0 |
|---|---|
| `Inline` | `\setbox0\hbox{$tex$}` |
| `Display` | `\setbox0\vbox{\hsize=\linewidth` zero `\parskip` and display skips `\noindent \[tex\]}` |
| `Display`, source starts with a top-level display environment (below) | `\setbox0\vbox{… \noindent tex}` (the environment as it is) |
| `Text` (e.g. a `tikzpicture`) | `\setbox0\hbox{tex\unskip}`: `\unskip` takes off the space that the end of the source's last line makes (§362) |

Top-level display environments: `equation`, `align`, `gather`,
`multline`, `flalign`, `alignat`, `eqnarray` (also starred) and
`subequations`; LaTeX starts them in a paragraph, not inside `\[ \]`.

The formula is not pasted into the line: it is an in-memory file that the
placement line reads with the primitive `\input`, so that TeX's own end of
file marks where the formula ends (§362: a macro argument or definition
running into it is a runaway, `File ended while scanning…`; a skipped
conditional is `Incomplete \if…`). The placement line, which rtex reads as
a terminal line given by the host (`Globals::host_terminal_line`), is

```
\setbox0\hbox{$\texmathinput texmathsrc $\texmathfence}\texmathclose\texmathend
```

(`Text`: `\setbox0\hbox{\texmathinput texmathsrc \texmathfence\unskip}…`;
the fence expands to nothing, so `\unskip` meets the space's glue.)

- `\texmathfence` is an `\outer` macro that expands to nothing. A macro at
  the formula's end that reads arguments past the placement's first
  closing token stops at it (`Forbidden control sequence found`, §336)
  instead of eating the rest of the line. It comes after that first token
  (`$`, `\]`), so macros that look at the next token (amsmath's dots,
  `\\`'s `*` and `[`) see what the reference has there.
- `\texmathclose` closes every group the formula left open down to the
  document's level (e-TeX's `\currentgrouplevel` and `\currentgrouptype`,
  each group with its own closer: `}`, `\endgroup`, `$` or `$$`,
  `\right.`; at most 200). TeX's recovery from `\end` cannot leave
  internal vertical mode (§1054), so without it a group left open inside
  the `\vbox` placement would let TeX read past the line.
- `\texmathend` is the primitive `\end`: with an empty page it makes
  `main_control` return (§1054), and the engine waits for the next line.

After each formula the engine checks that the document is back at its
top level (no input level, group, conditional, mode or page material left
over, and the line read to its end); otherwise the formula is `Fatal`.

The setup after `\begin{document}` also gives `\newcommand`,
`\renewcommand`, `\providecommand`, `\newenvironment` and
`\renewenvironment` MathJax's scoping: they define globally, although each
formula is a box (a group). The kernel puts `\l@ngrel@x` before their
`\def`s; it gains `\global` (latex.ltx `\@star@or@long`), and `\@xargdef`
(commands with an optional argument) uses `\gdef`. `\def`, `\let` and
`\DeclareRobustCommand` keep TeX's scoping.

Input: tabs and carriage returns become blanks (offsets are kept; LaTeX
gives `^^I` catcode 10, and `\r\n` ends a line; rtex itself reads tabs
too, as files such as PGF's need). Bytes 128–255 are legal
input characters (rtex's 8-bit input), so LaTeX's UTF-8 support handles
Unicode: a character LaTeX knows typesets, others give LaTeX's
`Unicode character … not set up for use with LaTeX` error.

## MathBox

`MathBox { root: Node, fonts: Vec<Font>, specials: Vec<String> }` is
plain data. Every `Node` has a `kind` — `HBox`, `VBox`,
`Glyph { font, code }`, `Rule`, `Glue { leaders }`, `Kern`,
`Special(index)`, `Other(Math | Penalty | Whatsit | Mark | Insert |
Adjust | Discretionary | Unset)` — a reference point `(x, y)`
relative to its parent box's reference point, and `width`, `height`,
`depth`, all in sp. Positions follow `hlist_out` and `vlist_out`
(§619–§637): glue set with TeX's rounding of the running total
(`cur_g`, `cur_glue`), `shift_amount`, running rule dimensions resolved;
leaders are marked (`Leaders { kind, content }`, a box leader keeps its
box, positioned for one copy, as the glue's child; the tree does not
replicate it). `x` grows to the right, `y`
downwards; a node occupies `[x, x+width] × [y-height, y+depth]` (vertical
glue and kerns: their top, extending `depth` down). Fonts carry the TFM
name, design size and size. A `\special` (a whatsit of subtype
`special_node`, §1341; graphics drivers such as PGF's draw through them)
is `Special(i)` at the current point, with its text in `specials[i]`
exactly as §1368 `special_out` would write it to the DVI file
(`show_token_list` into the string pool); other whatsits are
`Other(Whatsit)`.

- `MathBox::draw_list()` flattens the tree into `DrawItem::Glyph { x, y,
  font, code }` (baseline-left), `DrawItem::Rule { x, y, width, height }`
  (top-left) and `DrawItem::Special { x, y, special }` (the current point)
  in absolute sp, in drawing order. Rules TeX would not draw
  (non-positive width or total height) are left out; rule leaders are one
  rule over their glue; box leaders repeat their box over the glue as
  `hlist_out`/`vlist_out` ship them (§626–§628, §635–§637: aligned copies
  start at a multiple of the box size from the enclosing box's edge,
  centered and expanded ones share out the rest), e.g. the shaft of
  amsmath's `\xrightarrow` and `\overrightarrow`.

TeX--XeT reversal (§1445–§1453) is not applied: LaTeX leaves
`\TeXXeTstate` at 0.

## MathError

`Incomplete(Diagnostic)`, `Error(Diagnostic)`, `Fatal(Diagnostic)`; a
`Diagnostic` has TeX's or LaTeX's `message`, its `help` lines and a
`position`: the character offset in the source up to which TeX had read
when it found the error (just after the offending token; a macro's
argument is read whole, so an error inside `\text{…}` points after the
argument; the source's length when the formula had been read completely).

rtex records every error that starts with `print_err` (§73) with the
input stack's line levels (`host::ErrorRecord`); the formula's file level
gives line and column. The **first error** decides:

1. Reported while TeX was still reading the formula, before its last
   non-blank character: **Error**. No continuation can undo it.
2. Reported at the formula's last non-blank character (the offending token
   is the last one): **Incomplete** only for `Undefined control sequence`
   when the source ends inside a control word (`\` and letters, nothing
   after) whose name can still grow into a defined control sequence
   (`\mat` → `\mathbf`; the hash table is searched, names that `\csname`
   made `\relax` do not count). Otherwise **Error**: an extra `}`, the
   wrong `\end{…}`, `&` out of place, a double superscript are wrong
   whatever follows.
3. Reported after the formula's file had ended, while TeX read the
   placement's tokens: **Incomplete** when the message says that something
   was still open or missing (`INCOMPLETE`): `File ended while scanning…`,
   `Forbidden control sequence found while scanning…`, `Incomplete \if…`,
   `Missing … inserted` (`}`, `{`, `$`, `\right.`, `\endcsname`, a number,
   a delimiter, …), `Illegal unit of measure`, `Extra }, or forgotten …`,
   `Argument of … has an extra }`, `Paragraph ended before…`, `Display
   math should end with $$`, LaTeX's `\begin{…} … ended by \end{…}`.
   Other messages: **Error**.
4. Reported before the formula was opened: **Error** at offset 0.

Without errors, the formula is **Incomplete** when `\texmathclose` had to
close a group (an environment or brace group still open that the
placement's own closers did not reach), or when the source ends with a
lone `\` (which TeX reads as a control space); otherwise it typesets.

## Acceptance (`tests/e2e/third_party/texmath_corpus.sh`)

The script builds `latex.fmt` with this tree's rtex (`rtex_latex_format.sh`)
and runs `examples/corpus` on the formula corpus (818 samples). The
checks are in `examples/corpus/accept.rs`. texbundle's
`texbundle_corpus.sh` runs the same checks with only the embedded files
and no disk tree. The
example builds the format again in memory (`build_format`) and typesets
with that one:

- the in-memory format and the disk-built one give the same results on
  all 818 samples (one engine each, box trees and errors); the summary
  reports how many format words differ (none in the same minute: only
  the time of the run, §241, which `\time` keeps in `eqtb`, and the date
  in the format's name can differ) and the INITEX time (≈ 0.2 s);
- 669/669 normal samples typeset, and 669/669 have the reference's
  wd/ht/dp to the sp (main box and, for displays, the `\displaystyle`
  hbox; the 7 displays whose hbox fails in the reference fail here too);
- one engine typesets all 818 samples in a row, and 818/818 results (box
  trees and errors) equal those of a new engine from the snapshot given
  the same equation counter;
- truncated samples (61): 54 Incomplete, 7 Ok (the `valid-prefix` ones);
  none is an Error;
- broken samples (88): 80 Error, 8 Incomplete. The eight are prefixes of
  valid formulas, which no classifier that sees only the text so far can
  tell from a stream that is still being written: `\left` without
  `\right` at the end (3), an argument missing at the very end
  (`\frac{a}{b}\frac`, `\color{red}x\color`, `\cancelto{0}`,
  `x + \sqrt[n]`), and `x \in \N` (`\N` may still grow into a defined
  name). The four raw-Unicode samples are Errors: LaTeX's UTF-8 support
  reads them and reports `Unicode character α (U+03B1) not set up for use
  with LaTeX` (and likewise for `≤`, `°`, `温`);
- `\def\a{\a\a}\a` (input stack overflow) and an `\end` inside a formula
  are Fatal, after which the engine typesets the next formula and the
  document's definitions are gone;
- `\def\a{\a}\a`, which loops without using memory, is stopped by a
  watchdog thread through the interrupt handle after 200 ms: Fatal
  `Interruption (time limit)` within 2 s, then `\frac{a}{b}` has the
  reference's size, also after a stale signal raised between calls.

## TikZ

`TIKZ_PREAMBLE` is `DEFAULT_PREAMBLE` plus CTAN's unmodified PGF/TikZ
3.1.12 (rtex README, "PGF/TikZ") with gsdv's own system driver,
`\def\pgfsysdriver{pgfsys-gsdv.def}` (next section), and 37 TikZ
libraries (`arrows.meta`, `positioning`, `calc`, `shapes.*`,
`decorations.*`, `backgrounds`, `fit`, `matrix`, `automata`, `quotes`,
`angles`, `intersections`, `patterns`, `shadings`, `fadings`,
`shadows`, `3d`, …). It is a separate snapshot
(`Snapshot::new(fmt, files, TIKZ_PREAMBLE)`, with pgf's files in
`files` under their plain names, e.g. `tikz.sty`,
`tikzlibrarycalc.code.tex`; the driver file comes with texmath, every
snapshot can read it), so formula sessions do not pay for PGF.
Pictures are typeset with `Mode::Text`: the `MathBox` holds the
picture's box with PGF's drawing instructions as `Special` nodes, and
`pgf::parse(&b.draw_list(), &b.specials)` turns them into drawing
instructions.

- Libraries belong in the preamble: `\usetikzlibrary` inside a picture
  (a group) loses the library's local definitions at the group's end,
  while PGF marks the library as loaded for good.
- PGF caches arrow tips document-wide, so the same picture set again in
  the same document can give other specials (and an empty `\glue` less)
  than in a new one, as in LaTeX.
- Costs (release build, `rtex_tikz_corpus.sh`): snapshot 0.27–0.35 s
  (formulas: 0.06 s); new engine 7–10 ms; restore 8–10 ms; typesetting a
  picture 9–12 ms on average (241 pictures, a new document each);
  resident memory 10–14 MiB for the snapshot and 10–14 MiB per further
  engine (formulas: 7–10 MiB). At the end of a TikZ document TeX has
  used 757 558 words of `mem` (LaTeX's formula snapshot: 333 816) and
  37 204 multiletter control sequences (17 693).
- Files: `tex/tikz-files.txt` lists the 124 pgf files (2.4 MB) that the
  preamble and the corpus pictures open (a load trace that
  `rtex_tikz_corpus.sh` checks). texbundle ships exactly these files
  (`texbundle::tikz_files`, `texbundle::tikz_snapshot`; pgf's TeX code
  is LPPL 1.3c and/or GPL 2, taken under LPPL 1.3c, unmodified), and
  `texbundle_tikz.sh` checks that the corpora typeset from the bundle
  equal this disk run.

## PGF driver (`tex/pgfsys-gsdv.def`, module `pgf`)

PGF draws through a system layer of `\pgfsys@…` hooks (pgfsys.code.tex;
pgfmanual, "The System Layer"). PGF's own drivers write PostScript
(dvips), SVG (dvisvgm) or PDF; the PDF ones name resources (ExtGState,
patterns, shadings, soft masks as form XObjects) that live in PGF's
page boxes `\pgfutil@abb` and `\pgfutil@abc` until the next
`\shipout`, outside the picture's box. gsdv's driver (MIT OR
Apache-2.0, written against the documented interface; PGF's files stay
unmodified) inputs PGF's `pgfsys-common-pdf.def` for the PDF operators
and writes every resource **inline, where it is used**, so a picture's
box carries everything it draws and nothing goes to the page boxes.
Every hook PGF calls is defined; what is not supported yet leaves a
`gsdv1:unsupported WHAT` special.

### Specials (protocol version 1)

Every special starts with `gsdv1:`, a kind and its arguments. Positions
are the specials' DVI positions (`DrawItem::Special`).

| Special | Written by | Meaning |
|---|---|---|
| `gsdv1:begin` … `gsdv1:end` | `\pgfsys@beginpicture`, `\pgfsys@endpicture` | A picture: a graphics-state scope whose user space (bp, y up) has its origin at the begin special |
| `gsdv1:pdf OPS` | `\pgfsys@invoke` (all protocolled literals) | PDF content-stream operators in the user space of the enclosing container, wherever TeX put the special (as dvipdfmx's `pdf:code`) |
| `gsdv1:box [a b c d e f]` … `gsdv1:ebox` | `\pgfsys@hbox`, `\pgfsys@hboxsynced` | A text box: the TeX material in between, relative to the box special, mapped by the matrix (e, f in bp; identity without operands), then by the current transformation |
| `gsdv1:shade W H <<dict>>` | the box `\pgfuseshading` places (`\pgfsys@horishading`, `…vertshading`, `…radialshading`, `…functionalshading`) | A shading (PDF shading dictionary, type 1/2/3) whose space has its origin at the special (the box's lower-left corner), clipped to `[0,W]×[0,H]` (sp) |
| `gsdv1:smask W H D` … `gsdv1:esmask` | `\pgfsys@usefading` (box from `\pgfsys@fadingfrombox`) | A soft mask: the luminosity of the material in between (relative to the special, under the current transformation, extent `[0,W]×[−D,H]` sp) becomes the graphics state's mask; not painted |
| `gsdv1:group LLX LLY URX URY I K` … `gsdv1:egroup` | `\pgfsys@transparencygroupfrombox` | A transparency group with its origin at the special: the material in between (relative to it) is composed on its own, then painted under the current transformation; bounding box in bp as pgfsys-dvipdfmx.def gives it, isolated and knockout as 0/1 |
| `gsdv1:mark NAME` | `\pgfsys@markposition` | A position mark (`remember picture`) |
| `gsdv1:unsupported WHAT` | images, animations, RDFa | Not supported yet |

Inline resources in the operators: `gs` takes the parameter dictionary
(`<</CA 0.5>> gs`, `<</ca 0.5>> gs`, `<</BM /Multiply>> gs`); `cs`
takes the color space (`[/Pattern /DeviceRGB] cs`, `/Pattern cs`);
`scn` takes the tiling pattern's dictionary with its cell's operators
as a string, `<</PatternType 1 /PaintType 2 /TilingType 1 /BBox […]
/XStep … /YStep … /Matrix […] /Stream (OPS)>> scn`. A type 4
(PostScript) function's code is `/Stream ({…})` likewise. The
dictionaries are those of PGF's PDF drivers, built by the same PGF
macros.

Text boxes start as PGF's PDF drivers start them: `0 J [] 0 d` and the
default color pushed (`color push gray 0` … `color pop`, the color
special of LaTeX's `dvips.def`; pgfsys-dvipdfmx.def: "We assume that
black is the default color"). LaTeX's own colors stay `color push …`/
`color pop` specials.

Not supported (each use leaves `gsdv1:unsupported …`): images
(`\pgfimage`; no image files are read, the box has the requested size)
and image masks (no effect without images); animations and RDFa (SVG
only). Deliberately nothing: `\pgfsys@papersize` (gsdv draws boxes, not
pages). Positions of other pictures (`remember picture` with
`overlay` across pictures) need a second run; `\pgfsys@getposition`
keeps PGF's "not available" (`\relax`), the marks are in the box.

### Instruction model (`pgf::parse`)

`pgf::parse(items, specials) -> Vec<pgf::Op>`: the box's draw list,
with containers nested. `Op`:

- path construction `MoveTo`, `LineTo`, `CurveTo` (`c`), `CurveToV`
  (`v`), `CurveToY` (`y`), `Rect`, `ClosePath`; painting `Stroke`,
  `CloseStroke`, `Fill(rule)`, `FillStroke(rule)`,
  `CloseFillStroke(rule)`, `EndPath`, `Clip(rule)` (nonzero, even-odd);
- graphics state `Save`, `Restore`, `Transform(matrix)`, `LineWidth`,
  `LineCap`, `LineJoin`, `MiterLimit`, `Dash { array, phase }`,
  `ExtGState { stroke_alpha, fill_alpha, blend_mode }`;
- colors `FillColor`/`StrokeColor` (gray, RGB, CMYK), `FillColorSpace`/
  `StrokeColorSpace`, `FillColorN`/`StrokeColorN { components, pattern }`
  with a `Pattern { paint_type, tiling_type, bbox, x_step, y_step,
  matrix, ops }`; the color stack `ColorPush(color)`, `ColorPop`,
  `ColorSet(color)` (dvips color specials, parsed by `color_special`:
  `rgb`, `cmyk`, `gray`, `hsb` as RGB; a push of a color not understood,
  such as a dvips name, is `Unsupported(text)` then `ColorPush(None)`,
  which pushes the current color again so that its pop matches);
- TeX material `Glyph { x, y, font, code }`, `Rule { x, y, width,
  height }`;
- containers `Picture { x, y, ops }`, `TextBox { x, y, matrix, ops }`,
  `SoftMask { x, y, width, height, depth, ops }`, `Group { x, y, bbox,
  isolated, knockout, ops }`; `Shading { x, y, width, height, shading }` with
  `Shading::{Function, Axial, Radial}` and `Function::{Exponential,
  Stitching, PostScript}`; `Mark { x, y, name }`;
- `Unsupported(text)`: an unknown special (another driver's, e.g.
  graphics' `ps:` rotation), a malformed or unbalanced gsdv special, an
  unknown operator with its operands, or `gsdv1:unsupported`.
  `pgf::unsupported(&ops)` lists them.

Operands are in bp, y up, in the enclosing container's user space; TeX
positions (`x`, `y`) are sp, y down, relative to the enclosing
container's origin, as in `MathBox`. A pattern's matrix maps to the top
level's space (PDF's page space). The model keeps the operators as PGF
wrote them (no transformation applied): a renderer keeps the graphics
state.

### Acceptance (`tests/e2e/third_party/rtex_tikz_corpus.sh`)

Example `tikz_corpus` on 241 pictures (`~/.cache/gsdv-work/tex-ref/tikz/`:
paths, styles, arrows, nodes and shapes, positioning, calc, matrices,
`\foreach`, trees, graphs, automata, decorations, backgrounds, fit,
shadings, patterns, fadings, shadows, opacity, basic-layer
`pgfpicture`s and LLM-style diagrams), each in a new document:

- `pgfsys-dvipdfmx.def` and `pgfsys-dvips.def` (PGF's drivers, kept as
  references): 241/241 typeset, 241/241 have the Tectonic reference's
  wd/ht/dp to the sp and the same glyphs, rules and specials (text and
  position in sp, in order) as the box the reference ships out.
- `pgfsys-gsdv.def`: 241/241 typeset with the dvipdfmx reference's
  wd/ht/dp to the sp; 241/241 have the same instruction list as the
  dvipdfmx reference: `pgf::parse` of gsdv's items equals `pgf::parse`
  of the reference's items after each dvipdfmx construct is rewritten
  into the gsdv special that means the same (`examples/tikz_corpus/translate.rs`;
  dvipdfmx's named resources resolved from PGF's page boxes, typeset
  after the same picture with dvipdfmx on rtex). Equal lists mean the
  same paths in the same coordinates under the same transformations,
  the same painting, colors, line widths, dashes, opacity, and text
  boxes at the same places with the same glyphs. Rewritten in the
  corpus: 267 pictures (`pdf:bcontent`/`econtent`), 413 text boxes
  (dvipdfmx's suspend/unsuspend sequences, whose `-1 0 0 -1 0 0 cm`
  pairs cancel, its `bcolor [1]`/`bcolor [0]` black reset, `btrans
  matrix`), 10 ExtGState names, 3 patterns, 6 shadings (XObjects of
  size W×H, BBox clip), 2 soft masks (XObjects with the fading's box).
- 0 unsupported instructions in the corpus.
- The same three runs and gates, 15/15 each and 0 unsupported, on the
  driver corpus
  (`~/.cache/gsdv-work/tex-ref/tikz-driver/`, 15 pictures for the hooks
  the main corpus does not reach: functional, vertical and horizontal
  shadings (also outside a picture), transparency and blend groups,
  fadings from a picture and with text, scope fading (which, in
  Tectonic and in rtex alike, writes no mask), an inherently
  colored pattern, text/draw/fill opacity, CMYK, a picture inside a
  rotated node, even-odd clip, `remember picture`, miter limit and
  dashes). gsdv's position marks have no dvipdfmx special
  (`\pdfsavepos` and a `\write` there) and are left out of the
  comparison.
- The load trace above equals `tex/tikz-files.txt`.

## Limits

- A formula that loops without using memory (`\def\a{\a}\a`) returns
  only when the host interrupts it (`Engine::interrupt_handle`); texmath
  sets no time limit itself.
