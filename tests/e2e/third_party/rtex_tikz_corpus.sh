#!/bin/sh
# rtex runs the real, unmodified PGF/TikZ (CTAN pgf, cached tree; nothing
# is fetched): the TikZ corpus typesets through texmath exactly as the
# Tectonic reference typesets it, and gsdv's own PGF driver
# (crates/texmath/tex/pgfsys-gsdv.def) draws the same as PGF's dvipdfmx
# driver.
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
#   3. Load trace: a document on disk with texmath's TIKZ_PREAMBLE (the
#      reference's preamble with the gsdv driver) and every corpus
#      picture, each in \setbox0\hbox{…}. The pgf files it opens (the
#      "(name" entries of its log) must equal the list recorded in
#      crates/texmath/tex/tikz-files.txt (what a bundle of TikZ needs).
#   4. crates/texmath/examples/tikz_corpus loads the tree into memory,
#      builds the format there and, for pgfsys-dvipdfmx.def,
#      pgfsys-dvips.def and pgfsys-gsdv.def (texmath's TIKZ_PREAMBLE),
#      makes a snapshot and typesets every sample of
#      $TIKZ_CORPUS/corpus.jsonl with Mode::Text in a new document.
#      Gates: every sample typesets; wd/ht/dp equal reference-<driver>.jsonl
#      to the sp (gsdv: the dvipdfmx reference); dvipdfmx and dvips: the
#      glyphs, rules and specials (text and position, sp) equal the
#      reference's DVI item by item; gsdv: texmath::pgf's instruction list
#      equals that of the dvipdfmx reference translated into the gsdv
#      driver's terms (dvipdfmx's resources taken from PGF's page boxes),
#      and no instruction is unsupported. Snapshot time and memory,
#      restore and typeset timings are printed.
#   5. The same on the driver corpus ($TIKZ_DRIVER_CORPUS): pictures for
#      the driver hooks the main corpus does not reach (functional
#      shadings, transparency and blend groups, fadings from pictures,
#      colored patterns, remember picture, …).
#
# Usage: tests/e2e/third_party/rtex_tikz_corpus.sh -> summary and
#        "PASS rtex_tikz_corpus (dvipdfmx N/N, dvips N/N, gsdv N/N equivalent, 0 unsupported, M pgf files; driver corpus …)"
# Env: TIKZ_CORPUS corpus and references (default ~/.cache/gsdv-work/tex-ref/tikz,
#                  see its tools/: build_corpus.py, run_reference.py);
#      TIKZ_DRIVER_CORPUS the driver corpus (default ~/.cache/gsdv-work/tex-ref/tikz-driver,
#                  same format, made with the same tools);
#      PGF_SRC     pgf's TDS tree (default ~/.cache/gsdv-work/tex-ref/pgf);
#      TIKZ_RUN    work directory (default $TIKZ_CORPUS/run);
#      LATEX_SRC   as in rtex_latex_format.sh;
#      RTEX_BIN    a prebuilt rtex (release, no trip feature).
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
corpus=${TIKZ_CORPUS:-$HOME/.cache/gsdv-work/tex-ref/tikz}
driver_corpus=${TIKZ_DRIVER_CORPUS:-$HOME/.cache/gsdv-work/tex-ref/tikz-driver}
pgf=${PGF_SRC:-$HOME/.cache/gsdv-work/tex-ref/pgf}
run=${TIKZ_RUN:-$corpus/run}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
target="$root/target/texmath"
recorded="$root/crates/texmath/tex/tikz-files.txt"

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

# 3. load trace of TIKZ_PREAMBLE and the corpus pictures
cp "$root/crates/texmath/tex/pgfsys-gsdv.def" "$tree/"
python3 -I - "$corpus" "$tree/rtex-tikzfiles.tex" <<'PY'
import json, sys
corpus, out = sys.argv[1], sys.argv[2]
meta = json.loads(open(corpus + "/reference-dvipdfmx.jsonl").readline())
pre = meta["preamble"].replace("pgfsys-dvipdfmx.def", "pgfsys-gsdv.def")
pics = ["\\setbox0\\hbox{" + json.loads(l)["tex"] + "\\unskip}"
        for l in open(corpus + "/corpus.jsonl") if l.strip()]
open(out, "w").write(pre + "\\begin{document}\n" + "\n".join(pics) + "\n\\end{document}\n")
PY
status=0
(cd "$tree" && "$bin" '&latex rtex-tikzfiles' </dev/null >rtex-tikzfiles.fot 2>&1) || status=$?
if [ "$status" -ne 0 ] || grep -q '^! ' "$tree/rtex-tikzfiles.log" ||
  ! grep -q '^Driver file for pgf: pgfsys-gsdv.def' "$tree/rtex-tikzfiles.log"; then
  tail -n 20 "$tree/rtex-tikzfiles.fot"
  echo "FAIL rtex_tikz_corpus: load trace document"
  exit 1
fi
tr -d '\n' <"$tree/rtex-tikzfiles.log" >"$run/tikzfiles-log.txt"
(cd "$pgf" && find tex/latex/pgf tex/generic/pgf -type f ! -name '*.lua') | sort |
  while read -r f; do
    if grep -qF "(${f##*/}" "$run/tikzfiles-log.txt"; then echo "$f"; fi
  done >"$run/tikz-files.txt"
rm -f "$tree"/rtex-tikzfiles.* "$run/tikzfiles-log.txt"
nfiles=$(wc -l <"$run/tikz-files.txt" | tr -d ' ')
if ! grep -v '^#' "$recorded" | diff - "$run/tikz-files.txt"; then
  echo "FAIL rtex_tikz_corpus: pgf files opened != $recorded (trace in $run/tikz-files.txt)"
  exit 1
fi
echo "load trace: $nfiles pgf files opened, as recorded in crates/texmath/tex/tikz-files.txt"

# 4./5. the corpora through texmath: "corpus_run NAME CORPUS" runs the
# example into $run/NAME and sets $status and $summary.
corpus_run() {
  out="$run/$1"
  rm -rf "${out:?}"
  status=0
  "$target/release/examples/tikz_corpus" --corpus "$2" --tree "$tree" --out "$out" || status=$?
  counts=$(grep -E '^(== driver|items )' "$out/summary.txt" |
    sed -n 's/^== driver pgfsys-\(.*\)\.def$/\1/p; s/^items .*: \([0-9]*\/[0-9]*\) .*/\1/p' |
    grep -v '^gsdv$' | paste -d' ' - - | paste -sd, - | sed 's/,/, /g')
  equal=$(sed -n 's/^pictures with equal instruction lists: \([0-9]*\/[0-9]*\) .*/\1/p' "$out/summary.txt")
  unsupported=$(sed -n 's/^unsupported instructions (gsdv): \([0-9]*\) .*/\1/p' "$out/summary.txt")
  summary="$counts, gsdv $equal equivalent, $unsupported unsupported"
}
corpus_run texmath "$corpus"
main_status=$status
main_summary="$summary, $nfiles pgf files"
if [ -f "$driver_corpus/corpus.jsonl" ]; then
  corpus_run texmath-driver "$driver_corpus"
  [ "$main_status" -eq 0 ] || status=$main_status
  main_summary="$main_summary; driver corpus: $summary"
else
  echo "FAIL rtex_tikz_corpus: no $driver_corpus/corpus.jsonl"
  status=1
fi
if [ "$status" -eq 0 ]; then
  echo "PASS rtex_tikz_corpus ($main_summary)"
else
  echo "FAIL rtex_tikz_corpus ($main_summary; details in $run/texmath*)"
  exit 1
fi
