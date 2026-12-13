#!/bin/sh
# rtex runs the real, unmodified PGF/TikZ (CTAN pgf, cached tree; nothing
# is fetched): the TikZ corpus typesets through texmath exactly as the
# Tectonic reference typesets it.
#
# Steps:
#   1. rtex_latex_format.sh builds latex.fmt in $TIKZ_RUN/tree with this
#      tree's rtex; then every file of pgf's tex/latex/pgf and
#      tex/generic/pgf (minus the graph drawing Lua code) is copied flat
#      into that working directory (LaTeX \openin's a name as given,
#      rtex_latex_format.sh explains why the sources lie there).
#   2. A document on disk, `rtex '&latex rtex-tikz'`: \usepackage{tikz}
#      without \pgfsysdriver, one picture, one page. PGF must pick
#      pgfsys-dvips.def (rtex looks like a DVI engine with graphics'
#      dvips.def), the run must be free of errors, and the statistics
#      that \tracingstats prints at the end are shown.
#   3. crates/texmath/examples/tikz_corpus loads the tree into memory,
#      builds the format there and, for pgfsys-dvipdfmx.def (texmath's
#      TIKZ_PREAMBLE) and pgfsys-dvips.def, makes a snapshot and typesets
#      every sample of $TIKZ_CORPUS/corpus.jsonl with Mode::Text in a new
#      document. Gates: every sample typesets; wd/ht/dp equal
#      reference-<driver>.jsonl to the sp; the glyphs, rules and specials
#      (text and position, sp) equal the reference's DVI item by item.
#      Snapshot time and memory, restore and typeset timings are printed.
#
# Usage: tests/e2e/third_party/rtex_tikz_corpus.sh -> summary and
#        "PASS rtex_tikz_corpus (dvipdfmx N/N, dvips N/N)"
# Env: TIKZ_CORPUS corpus and references (default ~/.cache/gsdv-work/tex-ref/tikz,
#                  see its tools/: build_corpus.py, run_reference.py);
#      PGF_SRC     pgf's TDS tree (default ~/.cache/gsdv-work/tex-ref/pgf);
#      TIKZ_RUN    work directory (default $TIKZ_CORPUS/run);
#      LATEX_SRC   as in rtex_latex_format.sh;
#      RTEX_BIN    a prebuilt rtex (release, no trip feature).
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
corpus=${TIKZ_CORPUS:-$HOME/.cache/gsdv-work/tex-ref/tikz}
pgf=${PGF_SRC:-$HOME/.cache/gsdv-work/tex-ref/pgf}
run=${TIKZ_RUN:-$corpus/run}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
target="$root/target/texmath"

[ -f "$corpus/corpus.jsonl" ] || { echo "FAIL rtex_tikz_corpus: no $corpus/corpus.jsonl"; exit 1; }
[ -f "$pgf/tex/latex/pgf/frontendlayer/tikz.sty" ] ||
  { echo "FAIL rtex_tikz_corpus: no pgf tree in $pgf"; exit 1; }

(cd "$root" && /usr/bin/lockf -k "$lock" \
  cargo build -q --release --manifest-path crates/texmath/Cargo.toml --example tikz_corpus \
  --target-dir "$target")
bin=${RTEX_BIN:-}
if [ -z "$bin" ]; then
  (cd "$root" && /usr/bin/lockf -k "$lock" \
    cargo build -q --release --manifest-path crates/rtex/Cargo.toml --bin rtex \
    --target-dir "$target")
  bin="$target/release/rtex"
fi

# 1. the format, then pgf beside the LaTeX sources
RTEX_BIN="$bin" LATEX_RUN="$run" sh "$root/tests/e2e/third_party/rtex_latex_format.sh"
tree="$run/tree"
find "$pgf/tex/latex/pgf" "$pgf/tex/generic/pgf" -type f ! -name '*.lua' \
  -exec cp {} "$tree/" \;

# 2. TikZ on disk with PGF's own driver choice
cat > "$tree/rtex-tikz.tex" <<'TEX'
\documentclass{article}
\usepackage{tikz}
\usetikzlibrary{arrows.meta,positioning}
\tracingstats=1
\begin{document}
\begin{tikzpicture}
\node[draw, circle] (a) {$a$};
\node[draw, right=of a] (b) {b};
\draw[-{Stealth}] (a) -- (b);
\end{tikzpicture}
\end{document}
TEX
status=0
(cd "$tree" && "$bin" '&latex rtex-tikz' </dev/null >rtex-tikz.fot 2>&1) || status=$?
if [ "$status" -ne 0 ] || grep -q '^! ' "$tree/rtex-tikz.log" ||
  ! grep -q '^Driver file for pgf: pgfsys-dvips.def' "$tree/rtex-tikz.log" ||
  ! grep -q '^Output written on rtex-tikz.dvi (1 page' "$tree/rtex-tikz.log"; then
  tail -n 20 "$tree/rtex-tikz.fot"
  echo "FAIL rtex_tikz_corpus: TikZ document on disk"
  exit 1
fi
echo "disk run: PGF chose pgfsys-dvips.def; TeX's memory at the end:"
sed -n '/^Here is how much/,/^Output written/p' "$tree/rtex-tikz.log" | sed '$d'
rm -f "$tree"/rtex-tikz.*

# 3. the corpus through texmath
out="$run/texmath"
rm -rf "${out:?}"
status=0
"$target/release/examples/tikz_corpus" --corpus "$corpus" --tree "$tree" --out "$out" || status=$?
counts=$(grep -E '^(== driver|items )' "$out/summary.txt" |
  sed -n 's/^== driver pgfsys-\(.*\)\.def$/\1/p; s/^items .*: \([0-9]*\/[0-9]*\) .*/\1/p' |
  paste -d' ' - - | paste -sd, - | sed 's/,/, /g')
if [ "$status" -eq 0 ]; then
  echo "PASS rtex_tikz_corpus ($counts)"
else
  echo "FAIL rtex_tikz_corpus ($counts; details in $out)"
  exit 1
fi
