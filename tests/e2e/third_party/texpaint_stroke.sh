#!/bin/sh
# texpaint strokes paths as PDF does: a sheet of stroke cases (caps x
# joins, miter limits around their switch angles, dashes and phases incl.
# odd arrays and zero-length dashes, curves incl. loops, cusps and widths
# beyond the curvature radius, tiny/zero/huge widths, closed vs open,
# degenerate subpaths, reversals, non-uniform CTMs; >= 60 cases, see
# texpaint_stroke.py) is written as PDF content streams, rendered by macOS
# CoreGraphics (the reference, for diffing only) and by texpaint
# (texpaint::stroke in user space, mapped by the CTM, Rasterizer) at
# 4 px/bp, and every case must reach:
#   - coverage-weighted IoU >= 0.98,
#   - ink bounding box (coverage >= 50%) within 1 px;
# then stroking a 200-segment path (lines and cubics) with dashes must take
# < 200 µs (release). Diff images of failures (red: reference only, blue:
# ours only) go to $OUT/diff.
#
# Usage: tests/e2e/third_party/texpaint_stroke.sh -> table and "PASS texpaint_stroke"
# Env: OUT  output directory (default ~/.cache/gsdv-work/texpaint-stroke).
# Needs python3 with pyobjc (Quartz) and numpy (reference side only).
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
here="$root/tests/e2e/third_party"
out=${OUT:-$HOME/.cache/gsdv-work/texpaint-stroke}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
target="$root/target/texpaint"
ppb=4

(cd "$root" && /usr/bin/lockf -k "$lock" \
  cargo build -q --release --manifest-path crates/texpaint/Cargo.toml --example stroke_sheet \
  --target-dir "$target")
bin="$target/release/examples/stroke_sheet"

rm -rf "${out:?}"
mkdir -p "$out"
python3 -E "$here/texpaint_stroke.py" cases "$out/cases.txt"
python3 -E "$here/texpaint_stroke.py" reference "$out/cases.txt" "$out/ref" "$ppb"
"$bin" render "$out/cases.txt" "$out/ours" "$ppb"

status=0
echo "== raster gate ($ppb px/bp)"
python3 -E "$here/texpaint_stroke.py" compare "$out/cases.txt" "$out/ref" "$out/ours" "$out/diff" 0.98 1 ||
  status=1
echo "== perf gate"
"$bin" perf || status=1

if [ "$status" -eq 0 ]; then
  echo "PASS texpaint_stroke"
else
  echo "FAIL texpaint_stroke (details above, images in $out)"
  exit 1
fi
