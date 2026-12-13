#!/bin/sh
# egui 0.38 mechanism behind gsdv's inline formulas: a placeholder character
# in a font family without fonts reaches a Lowest-priority GlyphRasterizer,
# whose advance (= the requested font size) is the formula's width.
#
# crates/gsdv-gui/examples/egui_strut_probe.rs lays out `a<char>b` with
# eframe's SystemFontProvider installed (as the native app has it) and the
# app's strut rasterizer, for several widths:
#   - U+0091 (the strut, a C1 control; epaint never asks font providers
#     about control characters) must advance exactly the requested width;
#   - U+FFFC is printed for the record: the system font provider resolves it
#     to a system font before the rasterizer is asked (advance 0 on macOS),
#     which is why the strut is not U+FFFC.
#
# Usage: tests/e2e/third_party/egui_strut_fallback.sh -> advances and "PASS egui_strut_fallback"
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"

(cd "$root" && /usr/bin/lockf -k "$lock" \
  cargo build -q --manifest-path crates/gsdv-gui/Cargo.toml --example egui_strut_probe)
probe="$root/target/debug/examples/egui_strut_probe"

fail=0
for width in 37.25 5.125 0.125 480.5; do
  out=$("$probe" "$width")
  echo "$out"
  strut=$(echo "$out" | sed -n 's/^U+0091 advance=\([^ ]*\) requested=\(.*\)$/\1 \2/p')
  set -- $strut
  if [ "$#" -ne 2 ] || [ "$1" != "$2" ]; then
    echo "U+0091 advance ${1:-?} != requested ${2:-?}"
    fail=1
  fi
  fffc=$(echo "$out" | sed -n 's/^U+FFFC advance=\([^ ]*\) .*$/\1/p')
  [ "$fffc" = "$2" ] && echo "note: U+FFFC also reaches the rasterizer here"
done

if [ "$fail" -ne 0 ]; then
  echo "FAIL egui_strut_fallback"
  exit 1
fi
echo "PASS egui_strut_fallback"
