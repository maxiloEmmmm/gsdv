# Third-party code and fonts in gsdv-typst

`gsdv-typst` is the sidecar executable that compiles and renders gsdv's
```` ```typst ```` blocks. It links the Typst compiler as a library and embeds
the fonts Typst ships for its defaults. The gsdv binary itself links none of
this: it starts `gsdv-typst` on demand and talks to it over stdin/stdout
(`crates/typst-protocol`). The TeX side (formulas, TikZ) is in
`crates/texbundle/THIRD_PARTY.md`.

## Typst

| Crates | Version | License | Upstream |
|---|---|---|---|
| `typst`, `typst-library`, `typst-layout`, `typst-render`, `typst-eval`, `typst-realize`, `typst-html`, `typst-syntax`, `typst-utils`, `typst-macros`, `typst-timing` | 0.15.1 | Apache-2.0 | https://github.com/typst/typst |
| `typst-assets` | 0.15.1 | Apache-2.0 (crate); bundled files under the licenses below | https://github.com/typst/typst-assets |

Their own dependencies (comemo, rustybuzz, ttf-parser, tiny-skia, hayro,
syntect, …) are ordinary crates.io dependencies under permissive licenses,
listed in `Cargo.lock`.

## Fonts embedded through `typst-assets` (feature `fonts`)

The fonts are embedded unmodified (no glyphs added or removed, not renamed).
The full license texts are in `typst-assets`' `NOTICE` file, which ships
with the crate source (`typst-assets-0.15.1/NOTICE` in the cargo registry).

| Files | License | Notes |
|---|---|---|
| `LibertinusSerif-*.otf` (6) | SIL OFL 1.1 | Reserved Font Names "Linux Libertine", "Biolinum", "STIX Fonts" — not used for anything else |
| `NewCMMath-{Book,Regular,Bold}.otf`, `NewCM10-{Bold,Italic,BoldItalic}.otf` | GUST Font License 1.0 (LPPL 1.3c terms) | unmodified, original names |
| `NewCM10-Regular.otf` | GPL 3 or later with Font Exception and Distribution Exception | see Decisions |
| `DejaVuSansMono*.ttf` (4) | Bitstream Vera license + public domain (DejaVu changes) + Arev license | |
| `Foxit*.pfb` (14, PDF standard fonts, used only for PDF images inside blocks) | BSD-3-Clause (PDFium) | |
| ICC profiles (`*-v4.icc`) | CC0 1.0 | |

## Decisions

- **NewCM10-Regular is bundled.** Its license is GPL 3 or later plus the
  Distribution Exception: distributing the font unmodified inside a program
  whose license is GPL-3-compatible does not by itself make the program
  GPL. gsdv-typst is MIT OR Apache-2.0, both GPL-3-compatible, and the font is
  embedded byte-for-byte as `typst-assets` ships it.
- **No system fonts, no packages, no files.** The sidecar's Typst `World`
  (`src/world.rs`) serves only the block source and the
  embedded fonts, so nothing else is loaded or downloaded; `typst-kit`
  (system fonts, package downloads) is not a dependency.
