#!/bin/sh
# rtex TFM loading (tex.web §560 read_font_info, §554/§557 font macros)
# against TeX itself: Tectonic prints cmr10's fontdimens, character
# dimensions and pair kerns at three sizes, and crates/rtex/tests/tfm_read.rs
# must print the same lines from its own read_font_info.
# Example: tests/e2e/third_party/rtex_tfm.sh -> "PASS rtex_tfm".
# Env: RTEX_CMR10_TFM overrides the cmr10.tfm taken from Tectonic's cache.
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/rtex_tfm.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT INT TERM

tfm=${RTEX_CMR10_TFM:-}
if [ -z "$tfm" ]; then
  tfm=$(find "$HOME/Library/Caches/TectonicProject.Tectonic" "$HOME/.cache/Tectonic" \
    -name cmr10.tfm 2>/dev/null | head -n 1)
fi
[ -n "$tfm" ] || { echo "FAIL rtex_tfm: no cmr10.tfm (set RTEX_CMR10_TFM)"; exit 1; }
cp "$tfm" "$work/cmr10.tfm"

# Reference: one line per value, in the order tfm_read.rs prints them.
cat > "$work/ref.tex" <<'TEX'
\documentclass{article}
\newcount\ca \newcount\cb \newdimen\dk
\def\dump#1#2{%
  \immediate\write16{S #1}%
  \ca=1 \loop \immediate\write16{P \the\ca\space\the\fontdimen\ca#2}%
    \advance\ca1 \ifnum\ca<8 \repeat
  \ca=0 \loop \immediate\write16{C \the\ca\space\the\fontcharwd#2\ca\space%
      \the\fontcharht#2\ca\space\the\fontchardp#2\ca\space\the\fontcharic#2\ca}%
    \advance\ca1 \ifnum\ca<256 \repeat
  \ca=0 \loop {\cb=0 \loop \setbox0\hbox{#2\char\ca\char\cb}\dk=\wd0
      \advance\dk-\fontcharwd#2\ca \advance\dk-\fontcharwd#2\cb
      \immediate\write16{K \the\ca\space\the\cb\space\the\dk}%
      \advance\cb1 \ifnum\cb<128 \repeat}%
    \advance\ca1 \ifnum\ca<128 \repeat}
\font\fd=cmr10 \font\fa=cmr10 at 200pt \font\fs=cmr10 scaled 1500
\begin{document}
\dump{d}\fd \dump{at}\fa \dump{sc}\fs
x
\end{document}
TEX
(cd "$work" && tectonic --keep-logs ref.tex >tectonic.out 2>&1) || {
  cat "$work/tectonic.out"; echo "FAIL rtex_tfm: tectonic"; exit 1; }
grep -E '^(S|P|C|K) ' "$work/ref.log" > "$work/ref.txt"

cd "$root"
RTEX_TFM_DIR="$work" RTEX_TFM_REF="$work/ref.txt" \
  /usr/bin/lockf -k "$HOME/.cache/gsdv-work/cargo-slot.lock" \
  cargo test --manifest-path crates/rtex/Cargo.toml --test tfm_read -- --ignored --nocapture
echo "PASS rtex_tfm"
