#!/bin/sh
# texpaint draws the formula corpus like the TeX reference does: the 669
# normal samples are typeset by texmath (format built in memory from the
# LaTeX tree), glyphs drawn from the AMS/rsfs Type 1 fonts through
# texpaint::FontStore, and every formula is compared with the corpus's
# Tectonic PDF (page 1, box 0 shipped out raw) rendered by macOS
# CoreGraphics (texpaint_reference.py, PDF /Widths set to the exact TFM
# widths, see there):
#   - at 8 px/pt (the raster gate): coverage-weighted ink IoU >= 0.97 and
#     ink bounding boxes (pixels >= 50%) within 1 px for every sample but
#     the colour category (texmath's draw list carries no colour); the IoU
#     of 50% masks is reported, not gated (see MIN_SOFT_IOU in
#     crates/texpaint/examples/render/main.rs); no glyph may be missing;
#   - at 2.8 px/pt (a 14px body on a 2x display): render p50 < 0.3 ms per
#     formula (release, fonts already parsed).
# Writes our images, the references and diff images of the worst cases
# (red: reference only, blue: ours only) under $OUT.
#
# Usage: tests/e2e/third_party/texpaint_corpus.sh -> summary and "PASS texpaint_corpus"
# Env: CORPUS     the corpus (default ~/.cache/gsdv-work/tex-ref/corpus);
#      FONTS      PFB directories root (default ~/.cache/gsdv-work/tex-ref/fonts,
#                 its amsfonts/ and rsfs/ are searched);
#      LATEX_RUN  as in rtex_latex_format.sh (its tree/ is used, built if missing);
#      OUT        output directory (default $LATEX_RUN/texpaint).
# Needs python3 with pyobjc (Quartz), pypdf and numpy (reference side only).
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
corpus=${CORPUS:-$HOME/.cache/gsdv-work/tex-ref/corpus}
fonts=${FONTS:-$HOME/.cache/gsdv-work/tex-ref/fonts}
run=${LATEX_RUN:-$HOME/.cache/gsdv-work/tex-ref/latex-run}
out=${OUT:-$run/texpaint}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
target="$root/target/texpaint"
tree="$run/tree"

[ -f "$corpus/corpus.jsonl" ] || { echo "FAIL texpaint_corpus: no $corpus/corpus.jsonl"; exit 1; }
[ -d "$fonts/amsfonts" ] || { echo "FAIL texpaint_corpus: no $fonts/amsfonts"; exit 1; }
if [ ! -f "$tree/latex.ltx" ]; then
  LATEX_RUN="$run" sh "$root/tests/e2e/third_party/rtex_latex_format.sh"
fi

(cd "$root" && /usr/bin/lockf -k "$lock" \
  cargo build -q --release --manifest-path crates/texpaint/Cargo.toml --example render \
  --target-dir "$target")
bin="$target/release/examples/render"

rm -rf "${out:?}"
mkdir -p "$out"
python3 -E "$root/tests/e2e/third_party/texpaint_reference.py" \
  "$corpus" "$tree/TeXfonts" "$out/ref" 8

status=0
echo "== raster gate (8 px/pt)"
"$bin" --tree "$tree" --corpus "$corpus" --fonts "$fonts/amsfonts" --fonts "$fonts/rsfs" \
  --px-per-pt 8 --reference "$out/ref" --out "$out/pgm" --gate-raster || status=1
echo "== perf gate (2.8 px/pt)"
"$bin" --tree "$tree" --corpus "$corpus" --fonts "$fonts/amsfonts" --fonts "$fonts/rsfs" \
  --px-per-pt 2.8 --gate-perf || status=1

if [ "$status" -eq 0 ]; then
  echo "PASS texpaint_corpus"
else
  echo "FAIL texpaint_corpus (details above, images in $out)"
  exit 1
fi
