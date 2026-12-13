#!/bin/sh
# texpaint draws TikZ pictures as a PDF viewer does: every picture of the
# TikZ corpus (241, ~/.cache/gsdv-work/tex-ref/tikz), of the driver
# corpus (15, tikz-driver: functional/axial/radial shadings, transparency
# and blend groups, fadings, colored and uncolored patterns, opacity,
# CMYK, nested pictures, even-odd clips, dashes) and of the paint corpus
# (13, tikz-paint: valid PostScript calculator functions, knockout and
# nested groups, all 16 blend modes, transformed patterns and fadings,
# clipped text, thinnest lines, the dvips color stack with HSB and named
# colors) is typeset by texmath
# with gsdv's PGF driver (TIKZ_PREAMBLE, format and snapshot built in
# memory from the tree rtex_tikz_corpus.sh leaves), its instructions
# (texmath::pgf::parse) rendered by texpaint::render_picture with
# texbundle's Type 1 fonts, and compared with the reference: the same
# picture typeset by Tectonic with PGF's dvipdfmx driver into a PDF,
# rendered by macOS CoreGraphics (texpaint_tikz_reference.py: TFM
# /Widths, CMYK as PostScript's RGB, patterns anchored at the box's
# reference point; reference tools for diffing only).
#
#   - at 4 px/pt (the raster gate), per picture: coverage-weighted IoU
#     per RGB channel >= 0.95 and ink bounding boxes (darkness >= 32)
#     within 2 px; no glyph may be missing; the distribution and the
#     worst cases are printed, pictures that stroke listed apart;
#   - at 2.8 px/pt (a 14px body on a 2x display): render p50 < 5 ms per
#     picture (release, fonts already parsed, fastest of 3 renders).
#
# The reference is treated as texpaint_stroke.sh treats its own
# (texpaint_tikz_reference.py explains each with its measurement):
# CoreGraphics drawn 4x supersampled and box-averaged (its antialiasing
# is not exact area for sub-pixel features such as TikZ's 0.8 px help
# lines), `0 w` as one gate pixel, dashed curves as fine chords
# (CoreGraphics dashes them on a coarse flattening). What keeps the IoU
# below 1 (the ink centroids agree to 0.003 px in the median, the ink to
# 0.2%): glyph ink (CoreGraphics' glyphs are a little lighter, as in
# texpaint_corpus.sh), conflation where two strokes share an edge
# (tikz-137: a red arrow drawn exactly over a black line; per-pixel
# coverage compositing lets the black show at the antialiased edges, the
# supersampled reference much less: 0.95), and knockout groups, which
# CoreGraphics composites as ordinary groups (texpaint follows ISO
# 32000-1 §11.4.8; paint corpus tikz-004, 0.974).
#
# Writes our images, the references and diff images of the worst cases
# (red: reference only, blue: ours only) under $OUT.
#
# Usage: tests/e2e/third_party/texpaint_tikz.sh -> summary and "PASS texpaint_tikz"
# Env: TIKZ_CORPUS        the corpus (default ~/.cache/gsdv-work/tex-ref/tikz);
#      TIKZ_DRIVER_CORPUS the driver corpus (default ~/.cache/gsdv-work/tex-ref/tikz-driver);
#      TIKZ_PAINT_CORPUS  the paint corpus (default ~/.cache/gsdv-work/tex-ref/tikz-paint);
#      TIKZ_TREE          LaTeX + pgf tree (default $TIKZ_CORPUS/run/tree, from rtex_tikz_corpus.sh);
#      OUT                output directory (default ~/.cache/gsdv-work/tex-ref/latex-run/texpaint-tikz).
# Needs tectonic, python3 with pyobjc (Quartz), pypdf and numpy (reference side only).
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
corpus=${TIKZ_CORPUS:-$HOME/.cache/gsdv-work/tex-ref/tikz}
driver_corpus=${TIKZ_DRIVER_CORPUS:-$HOME/.cache/gsdv-work/tex-ref/tikz-driver}
paint_corpus=${TIKZ_PAINT_CORPUS:-$HOME/.cache/gsdv-work/tex-ref/tikz-paint}
tree=${TIKZ_TREE:-$corpus/run/tree}
out=${OUT:-$HOME/.cache/gsdv-work/tex-ref/latex-run/texpaint-tikz}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
target="$root/target/texpaint"
tfm="$HOME/.cache/gsdv-work/tex-ref/latex/TeXfonts"
pgf_flat="$corpus/work/pgf-flat"

for f in "$corpus/corpus.jsonl" "$driver_corpus/corpus.jsonl" "$paint_corpus/corpus.jsonl"; do
  [ -f "$f" ] || { echo "FAIL texpaint_tikz: no $f"; exit 1; }
done
[ -f "$tree/tikz.sty" ] && [ -f "$tree/latex.ltx" ] ||
  { echo "FAIL texpaint_tikz: no LaTeX + pgf tree in $tree (run rtex_tikz_corpus.sh first)"; exit 1; }

(cd "$root" && /usr/bin/lockf -k "$lock" \
  cargo build -q --release --manifest-path crates/texpaint/Cargo.toml --example tikz \
  --target-dir "$target")
bin="$target/release/examples/tikz"

rm -rf "${out:?}"
mkdir -p "$out"
status=0
for name in main driver paint; do
  case $name in
    main) dir=$corpus ;;
    driver) dir=$driver_corpus ;;
    paint) dir=$paint_corpus ;;
  esac
  echo "== references: $name corpus (Tectonic + dvipdfmx -> CoreGraphics, 4 px/pt)"
  python3 -E "$root/tests/e2e/third_party/texpaint_tikz_reference.py" \
    "$dir" "$pgf_flat" "$tfm" "$out/ref-$name" 4
  echo "== raster gate: $name corpus (4 px/pt)"
  "$bin" --corpus "$dir" --tree "$tree" --px-per-pt 4 --reference "$out/ref-$name" \
    --out "$out/ours-$name" --gate-raster || status=1
done
echo "== perf gate: main corpus (2.8 px/pt)"
"$bin" --corpus "$corpus" --tree "$tree" --px-per-pt 2.8 --repeat 3 --gate-perf || status=1

if [ "$status" -eq 0 ]; then
  echo "PASS texpaint_tikz"
else
  echo "FAIL texpaint_tikz (details above, images in $out)"
  exit 1
fi
