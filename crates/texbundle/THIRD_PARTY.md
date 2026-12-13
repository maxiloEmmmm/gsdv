# Third-party files in texbundle

gsdv typesets formulas and TikZ pictures with real LaTeX and PGF/TikZ
and draws them with the original Type 1 fonts. `crates/texbundle/assets/`
holds every file the program needs for that, and the binary embeds them
all. The LaTeX sources and TFMs are deflated into one stream, PGF/TikZ
into another. The Type 1 fonts are stored as they are. Every file keeps
its original name, and no file is modified except `language.dat` (see
Decisions).

`assets/MANIFEST.tsv` lists each file with its package, version, license,
upstream and sha256. The license texts are in `assets/LICENSES/`.

## Licenses

| Files | Package | License | Text |
|---|---|---|---|
| 29 kernel sources (`latex.ltx`, `fontmath.ltx`, `.fd`, `.def`, `article.cls`, `size10.clo`, …) | latex-base 2021-11-15 PL1 | LPPL 1.3c | `LPPL-1.3c.txt` |
| `expl3.ltx`, `expl3-code.tex`, `l3backend-dvips.def` | l3kernel, l3backend 2022-02 | LPPL 1.3c | `LPPL-1.3c.txt` |
| `amsmath.sty`, `amsbsy.sty`, `amsgen.sty`, `amsopn.sty`, `amstext.sty` | amsmath | LPPL 1.3c | `LPPL-1.3c.txt` |
| `mathtools.sty`, `mhsetup.sty` | mathtools | LPPL 1.3c | `LPPL-1.3c.txt` |
| `bm.sty`, `calc.sty` | tools | LPPL 1.3c | `LPPL-1.3c.txt` |
| `graphics.sty`, `graphicx.sty`, `keyval.sty`, `trig.sty` | graphics | LPPL 1.3c | `LPPL-1.3c.txt` |
| `dvips.def` | graphics-def | LPPL 1.3c | `LPPL-1.3c.txt` |
| `xcolor.sty` | xcolor | LPPL 1.3c | `LPPL-1.3c.txt` |
| `latex2e-first-aid-for-external-files.ltx` | firstaid | LPPL 1.3c | `LPPL-1.3c.txt` |
| `hyphen.cfg` | babel | LPPL 1.3 or later | `LPPL-1.3c.txt` |
| `color.cfg` | graphics-cfg | CC0 1.0 | `CC0-1.0.txt` |
| `cancel.sty` | cancel | public domain (Unlicense where PD is not recognized) | `Unlicense.txt` |
| `amsfonts.sty`, `amssymb.sty`, `ueuf.fd`, `umsa.fd`, `umsb.fd` | amsfonts | AMS: copy unmodified, rename if modified | `AMS-macro-files.txt` |
| `hyphen.tex` | hyphen-base | Knuth: copy unmodified, rename if modified | `Knuth.txt` |
| `language.dat` (head) | hyphen-base (TeX Live 2022's generated file) | public domain (file header) | — |
| `UnicodeData.txt` | unicode-data (Unicode 14.0.0) | Unicode License v3 | `Unicode-3.0.txt` |
| 64 Computer Modern TFMs (`cm*.tfm`) | cm | Knuth | `Knuth.txt` |
| 25 AMS TFMs (`cmex7-9`, `cmmib5-9`, `cmbsy5-9`, `eufm`/`eufb` 5, 7, 10, `msam`/`msbm` 5, 7, 10) | amsfonts 3.04 | SIL OFL 1.1 | `OFL-1.1-amsfonts.txt` |
| 11 LaTeX font TFMs (`lasy*`, `lcircle*`, `line*`) | latex-fonts | LPPL 1.2 or later; renderings (TFM, PFB) may be distributed | `latex-fonts-legal.txt`, `LPPL-1.3c.txt` |
| `rsfs5/7/10.tfm` | rsfs | Ralph Smith: use and distribute; rename and credit if modified | `rsfs-README.txt` |
| 100 Type 1 fonts (`fonts/*.pfb`: CM, AMS, Euler, LaTeX fonts) | amsfonts 3.04 | SIL OFL 1.1, Reserved Font Names (not renamed, not modified) | `OFL-1.1-amsfonts.txt` |
| 124 PGF/TikZ files (`tikz/`: `tikz.sty`, `pgfcore.code.tex`, libraries, …) | pgf 3.1.12 (2026-08-01) | LPPL 1.3c and/or GPL 2; taken under LPPL 1.3c, unmodified | `pgf.txt`, `LPPL-1.3c.txt` |
| `rsfs5/7/10.pfb` | rsfs (Type 1 by Taco Hoekwater) | public domain (README), METAFONT terms of Ralph Smith apply | `rsfs-type1-README.txt`, `rsfs-README.txt` |

## Decisions

- **rsfs is bundled.** CTAN classifies rsfs as "other-free". TeX Live
  ships it in collection-fontsrecommended, and Debian distributes it in
  main (texlive-fonts-recommended). The Type 1 README places the
  conversion in the public domain and keeps Ralph Smith's METAFONT terms
  (use and distribute; rename and credit if modified). The pfb's
  `/Notice (… All rights reserved.)` line is boilerplate from the
  conversion tool. It does not restrict these terms.
- **`mathrsfs.sty` and `ursfs.fd` are not bundled.** They are by Jörg
  Knappen (TeX Live package jknapltx) and licensed under GPL-2, while gsdv
  is MIT OR Apache-2.0. texmath's `DEFAULT_PREAMBLE` declares `\mathscr`
  with the same NFSS interface calls and the same size mapping
  (`\DeclareFontFamily`, `\DeclareFontShape`, `\DeclareSymbolFont`,
  `\DeclareSymbolFontAlphabet`), at the package's place in the
  preamble. The results are identical to loading mathrsfs: all 818
  corpus samples, and `\mathscr` at 14 sizes, give the same box trees
  and errors.
- **The selection is minimal.** `examples/prune.rs` removes each file of
  the TeX Live tree in turn and keeps the removal when the run with
  `DEFAULT_PREAMBLE` is unchanged. The INITEX format bytes must stay the
  same, the snapshot must still build, and one engine must give the same
  result on the 818 corpus formulas and on every declared font shape at
  12 sizes. Two Unicode tables (CaseFolding, SpecialCasing), babel's
  language files, driver files for other engines, and xcolor's named
  color sets were removed this way. So were 12 Euler/AMS TFMs that no
  `.fd` file references (`eufm`/`eufb`/`msam`/`msbm` 6, 8, 9).
- **PGF/TikZ is bundled under LPPL 1.3c.** pgf's code is dual-licensed
  (LPPL 1.3c and/or GPL 2; the CTAN catalogue also lists the FDL for
  the manual, which is not bundled). gsdv is MIT OR Apache-2.0, so the
  LPPL is the license to take. `tikz/` holds exactly the 124 files that
  `TIKZ_PREAMBLE` and the corpus open, unmodified, sha256-identical to
  CTAN's `pgf.tds.zip` 3.1.12. A part of a Work is a Derived Work under
  LPPL clause 6: no file is modified or renamed, the selection is the
  only change (listed in `MANIFEST.tsv`, explained in `LICENSES/pgf.txt`),
  and the complete Work is on CTAN (clause 6d). gsdv's driver
  `pgfsys-gsdv.def` is gsdv's own code (texmath), not a modified pgf file.
  Only the TikZ snapshot reads these files (a separate stream): formulas
  never pay for PGF.
- **`language.dat` is cut after the english block.** TeX Live's file
  lists about 80 languages whose pattern files are not bundled; the
  bundle keeps its head up to `=american` (`english hyphen.tex` and its
  synonyms), as `rtex_latex_format.sh` and `prune.rs` cut it. hyphen.cfg
  then sets `\lefthyphenmin=2 \righthyphenmin=3` as TeX Live's formats
  do, so paragraphs (TikZ nodes with `text width`) break as in LaTeX. The
  file says it is public domain; the cut is recorded in `MANIFEST.tsv`.
- **TFM → Type 1 file names** follow amsfonts' `latxfont.map`:
  `lcircle10` → `lcircle1.pfb` and `lcirclew10` → `lcirclew.pfb`. Every
  other font uses the same stem.

LPPL note: these are unmodified files of LPPL works, taken from TeX Live
2022 (Tectonic bundle v33) and, for PGF/TikZ, from CTAN. Each package is
complete on CTAN at the upstream link in the manifest.
