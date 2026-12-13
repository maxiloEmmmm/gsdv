# texbundle

The TeX runtime that ships inside gsdv. With it, [texmath](../texmath/README.md)
typesets formulas and TikZ pictures, and the GUI draws them without any TeX
installation.

```rust
let snapshot = Arc::new(texbundle::snapshot()?);   // ≈ 0.27 s once (release)
let b = Engine::new(snapshot).typeset(r"\mathscr{L}", Mode::Inline)?;
let pfb = texbundle::pfb(&b.fonts[0].name);        // Type 1 font of the glyph

let tikz = Arc::new(texbundle::tikz_snapshot()?);  // ≈ 0.5 s once (release)
let p = Engine::new(tikz).typeset(r"\tikz \draw (0,0) -- (1,1);", Mode::Text)?;
let ops = texmath::pgf::parse(&p.draw_list(), &p.specials);
```

## Contents (`assets/`)

- `tex/`: the files that INITEX on `latex.ltx` and texmath's
  `DEFAULT_PREAMBLE` read: 58 LaTeX sources and `language.dat`, plus
  `tex/TeXfonts/` with the 103 TFMs that their font declarations can
  load. The keys are the names TeX opens (`amsmath.sty`,
  `TeXfonts/cmr10.tfm`).
- `tikz/`: PGF/TikZ 3.1.12 (CTAN), the 124 files that texmath's
  `TIKZ_PREAMBLE` and the TikZ corpus open
  (`crates/texmath/tex/tikz-files.txt`), flat under the names TeX opens
  (`tikz.sty`, `pgfcore.code.tex`). Only the TikZ snapshot reads them;
  gsdv's PGF driver `pgfsys-gsdv.def` comes with texmath.
- `fonts/`: one Type 1 font (`.pfb`) per TFM, from amsfonts and rsfs.
- `MANIFEST.tsv`: package, version, license, upstream and sha256 of every
  file. `LICENSES/` holds the license texts, and
  [`THIRD_PARTY.md`](THIRD_PARTY.md) has the summary and the decisions
  (rsfs fonts bundled, GPL-2 `mathrsfs.sty`/`ursfs.fd` not bundled).

Every file keeps its original name and is unmodified, except
`language.dat`: TeX Live's file cut after the english block (`english
hyphen.tex` and its synonyms), as `rtex_latex_format.sh` cuts it (the rest
names pattern files that are not bundled; the file is public domain).
With it hyphen.cfg loads hyphen.tex as `\language0` with
`\lefthyphenmin=2 \righthyphenmin=3`, as TeX Live's formats do; without
it both stay 0 and paragraphs (TikZ nodes with `text width`) hyphenate
differently from LaTeX. The selection is minimal. `examples/prune.rs` removes the files of the TeX Live tree one by
one, and keeps a removal only while the format bytes, the snapshot, the
818 corpus formulas and every declared font shape at 12 sizes stay
identical. Run it again when the LaTeX sources are updated. The pgf files are not
pruned: each of them is opened (the load trace that
`rtex_tikz_corpus.sh` checks).

## Regenerating the assets

Do this when the LaTeX sources, texmath's `DEFAULT_PREAMBLE`, PGF/TikZ
(`tikz-files.txt`) or the fonts change. Two inputs come from outside the
repository:

- `TREE`: a LaTeX source tree, with the sources at the top and
  `TeXfonts/*.tfm` below, laid out as `rtex_latex_format.sh` expects it
  (e.g. `~/.cache/gsdv-work/tex-ref/latex`, collected from TeX Live).
- `CORPUS`: the formula corpus (`corpus.jsonl`), e.g.
  `~/.cache/gsdv-work/tex-ref/corpus`.

`DL` and `KEEP` below are any scratch paths. No step runs anything that
was downloaded, and there is no Node.js.

```sh
# 1. Upstream fonts, PGF/TikZ and license texts (CTAN, tlnet), one directory per archive.
crates/texbundle/tools/fetch.sh DL                    # env CTAN= picks a mirror
# 2. Which files of TREE are needed (≈ 2 min, release).
cargo run --release --manifest-path crates/texbundle/Cargo.toml --example prune -- \
  --tree TREE --corpus CORPUS > KEEP
# 3. Copy the kept files, the head of language.dat, one pfb per TFM, the pgf
#    files of crates/texmath/tex/tikz-files.txt and the license texts into assets/.
crates/texbundle/tools/populate.sh TREE DL KEEP crates/texbundle/assets
# 4. MANIFEST.tsv. Every TFM and every pgf file must match its CTAN copy in
#    DL; a new source file needs a row in tools/manifest.py's PKG table.
python3 -I crates/texbundle/tools/manifest.py crates/texbundle/assets DL
# 5. Check.
cargo test --manifest-path crates/texbundle/Cargo.toml
tests/e2e/third_party/texbundle_corpus.sh
tests/e2e/third_party/texbundle_tikz.sh
```

`LICENSES/Knuth.txt`, `LICENSES/AMS-macro-files.txt` and
`LICENSES/pgf.txt` are written by hand; `populate.sh` leaves them alone. Update `THIRD_PARTY.md` whenever a
package or license changes. With the current inputs, steps 1–4 reproduce
`assets/` byte for byte.

## Embedding

- `build.rs` deflates `tex/` into one stream (miniz_oxide, level 6;
  sorted, so the output is reproducible): 4.31 MB → 0.75 MB.
  `mem_files()` inflates it once (≈ 20 ms) and keeps the files as
  shared `Arc`s.
- `build.rs` deflates `tikz/` into a second stream the same way:
  2.40 MB → 0.41 MB. `tikz_files()` inflates it once (≈ 11 ms) on top of
  `mem_files()`; the formula snapshot never inflates it.
- The Type 1 fonts are embedded as they are (2.94 MB). Deflate saves only
  about 9% on them, because their binary segments are eexec-encrypted.
  `pfb()` therefore returns `&'static` bytes: no inflate on first use and
  no second copy. TFM `lcircle10`/`lcirclew10` map to
  `lcircle1.pfb`/`lcirclew.pfb` (amsfonts' `latxfont.map`). Every other
  font has the same stem.
- In total the binary grows by ≈ 4.1 MB (formulas ≈ 3.7 MB, PGF/TikZ
  0.41 MB).

## API

| Item | Does |
|---|---|
| `mem_files()` | the tree as `texmath::MemFiles` |
| `latex_format(&files)` | INITEX in memory → `latex.fmt` bytes (≈ 0.18 s) |
| `snapshot()` | the process's one `latex_format(&mem_files())` (built on first use, shared with `tikz_snapshot()`), then `Snapshot::new(fmt, files, DEFAULT_PREAMBLE)` |
| `tikz_files()` | `mem_files()` plus the PGF/TikZ files |
| `tikz_snapshot()` | the same format, then `Snapshot::new(fmt, tikz_files(), TIKZ_PREAMBLE)` |
| `compressed_len()`, `tikz_compressed_len()` | embedded sizes of the two streams |
| `pfb(tfm)` | the Type 1 font of a TFM name, or `None` |
| `THIRD_PARTY`, `LICENSES` | the notices; gsdv shows them in About → Open-source licenses |

## Acceptance (`tests/e2e/third_party/texbundle_corpus.sh`)

The script runs texmath's corpus acceptance with only the bundle as input:
669/669 sizes equal to the XeTeX reference and 818/818 reuse = fresh. It
then checks that every glyph font of the corpus (25) and every bundled TFM
(103) has a pfb, that the `MANIFEST.tsv` sha256 values match the files,
and it reports the first-use latency. Measured: inflate 20 ms, format +
snapshot 245–260 ms, ≈ 0.27 s in total.

`tests/e2e/third_party/texbundle_tikz.sh` typesets the TikZ corpora
(241 pictures and the 15 of the driver corpus, each in a new document)
with `tikz_snapshot()` and with a snapshot of the disk tree that
`rtex_tikz_corpus.sh` uses (the full LaTeX tree with CTAN's pgf): 256/256
results identical (box dimensions, glyphs, rules, specials) and identical
`texmath::pgf` instruction lists, 0 unsupported. Every `tikz/` file equals
CTAN's. First use as the GUI meets it (release): inflate 17–20 ms + 10–13
ms, `tikz_snapshot()` 440–475 ms, new engine 8–10 ms, first picture 5 ms:
≈ 0.5 s; the snapshot adds ≈ 45 MiB resident while it is built. A picture
then takes 8.7 ms on average (p50 5 ms, p95 25 ms, max ≈ 0.1 s).
