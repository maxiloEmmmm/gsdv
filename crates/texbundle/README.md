# texbundle

The TeX runtime that ships inside gsdv. With it, [texmath](../texmath/README.md)
typesets formulas, and the GUI draws them without any TeX installation.

```rust
let snapshot = Arc::new(texbundle::snapshot()?);   // ≈ 0.27 s once (release)
let b = Engine::new(snapshot).typeset(r"\mathscr{L}", Mode::Inline)?;
let pfb = texbundle::pfb(&b.fonts[0].name);        // Type 1 font of the glyph
```

## Contents (`assets/`)

- `tex/`: the files that INITEX on `latex.ltx` and texmath's
  `DEFAULT_PREAMBLE` read: 58 LaTeX sources, plus `tex/TeXfonts/` with the
  103 TFMs that their font declarations can load. The keys are the names
  TeX opens (`amsmath.sty`, `TeXfonts/cmr10.tfm`).
- `fonts/`: one Type 1 font (`.pfb`) per TFM, from amsfonts and rsfs.
- `MANIFEST.tsv`: package, version, license, upstream and sha256 of every
  file. `LICENSES/` holds the license texts, and
  [`THIRD_PARTY.md`](THIRD_PARTY.md) has the summary and the decisions
  (rsfs fonts bundled, GPL-2 `mathrsfs.sty`/`ursfs.fd` not bundled).

Every file is unmodified and keeps its original name. The selection is
minimal. `examples/prune.rs` removes the files of the TeX Live tree one by
one, and keeps a removal only while the format bytes, the snapshot, the
818 corpus formulas and every declared font shape at 12 sizes stay
identical. Run it again when the LaTeX sources are updated.

## Regenerating the assets

Do this when the LaTeX sources, texmath's `DEFAULT_PREAMBLE` or the fonts
change. Two inputs come from outside the repository:

- `TREE`: a LaTeX source tree, with the sources at the top and
  `TeXfonts/*.tfm` below, laid out as `rtex_latex_format.sh` expects it
  (e.g. `~/.cache/gsdv-work/tex-ref/latex`, collected from TeX Live).
- `CORPUS`: the formula corpus (`corpus.jsonl`), e.g.
  `~/.cache/gsdv-work/tex-ref/corpus`.

`DL` and `KEEP` below are any scratch paths. No step runs anything that
was downloaded, and there is no Node.js.

```sh
# 1. Upstream fonts and license texts (CTAN, tlnet), one directory per archive.
crates/texbundle/tools/fetch.sh DL                    # env CTAN= picks a mirror
# 2. Which files of TREE are needed (≈ 2 min, release).
cargo run --release --manifest-path crates/texbundle/Cargo.toml --example prune -- \
  --tree TREE --corpus CORPUS > KEEP
# 3. Copy the kept files, one pfb per TFM and the license texts into assets/.
crates/texbundle/tools/populate.sh TREE DL KEEP crates/texbundle/assets
# 4. MANIFEST.tsv. Every TFM must match a CTAN copy in DL; a new source
#    file needs a row in tools/manifest.py's PKG table.
python3 -I crates/texbundle/tools/manifest.py crates/texbundle/assets DL
# 5. Check.
cargo test --manifest-path crates/texbundle/Cargo.toml
tests/e2e/third_party/texbundle_corpus.sh
```

`LICENSES/Knuth.txt` and `LICENSES/AMS-macro-files.txt` are written by
hand; `populate.sh` leaves them alone. Update `THIRD_PARTY.md` whenever a
package or license changes. With the current inputs, steps 1–4 reproduce
`assets/` byte for byte.

## Embedding

- `build.rs` deflates `tex/` into one stream (miniz_oxide, level 6;
  sorted, so the output is reproducible): 4.31 MB → 0.75 MB.
  `mem_files()` inflates it once (≈ 20 ms) and keeps the files as
  shared `Arc`s.
- The Type 1 fonts are embedded as they are (2.94 MB). Deflate saves only
  about 9% on them, because their binary segments are eexec-encrypted.
  `pfb()` therefore returns `&'static` bytes: no inflate on first use and
  no second copy. TFM `lcircle10`/`lcirclew10` map to
  `lcircle1.pfb`/`lcirclew.pfb` (amsfonts' `latxfont.map`). Every other
  font has the same stem.
- In total the binary grows by ≈ 3.7 MB.

## API

| Item | Does |
|---|---|
| `mem_files()` | the tree as `texmath::MemFiles` |
| `latex_format(&files)` | INITEX in memory → `latex.fmt` bytes (≈ 0.18 s) |
| `snapshot()` | both, then `Snapshot::new(fmt, files, DEFAULT_PREAMBLE)` |
| `pfb(tfm)` | the Type 1 font of a TFM name, or `None` |
| `THIRD_PARTY`, `LICENSES` | the notices, for an About view |

## Acceptance (`tests/e2e/third_party/texbundle_corpus.sh`)

The script runs texmath's corpus acceptance with only the bundle as input:
669/669 sizes equal to the XeTeX reference and 818/818 reuse = fresh. It
then checks that every glyph font of the corpus (25) and every bundled TFM
(103) has a pfb, that the `MANIFEST.tsv` sha256 values match the files,
and it reports the first-use latency. Measured: inflate 20 ms, format +
snapshot 245–260 ms, ≈ 0.27 s in total.
