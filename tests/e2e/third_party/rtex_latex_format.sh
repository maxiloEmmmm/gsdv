#!/bin/sh
# rtex loads real LaTeX: INITEX in extended mode (`*latex.ltx`, etex.web
# §1379) reads CTAN's unmodified latex.ltx (2021-11-15 PL1) with expl3
# and dumps latex.fmt (§1302); then a document loads the format (`&latex`,
# §524) with article and amsmath and must run without errors.
#
# Layout of the TeX tree $LATEX_RUN/tree (rebuilt on every run, copies of
# $LATEX_SRC, nothing modified):
#   - every LaTeX source (latex.ltx, expl3-code.tex, .cls/.clo/.sty/.def/
#     .fd/.cfg, hyphen.tex, the Unicode data files) in the working
#     directory itself. LaTeX probes files with \openin before it \inputs
#     them, and tex.web's \openin (§1275) opens the name as given, with no
#     TeXinputs/ fallback like \input's (§537); latex.ltx undefines
#     \input@path and only texsys.cfg could set it. The working directory
#     is the one place both primitives search.
#   - TeXfonts/*.tfm: TEX_font_area (§514, §563).
#   - not copied: MANIFEST.tsv. language.dat is TeX Live's full list
#     (about 80 languages whose pattern files are not part of the
#     material); the tree gets its head up to the english block
#     (`english hyphen.tex` and its synonyms), the first entry of TeX
#     Live's hyphen-base language.dat. hyphen.cfg then loads hyphen.tex
#     as \language0 the way TeX Live's formats do, which also sets
#     \lefthyphenmin=2 \righthyphenmin=3 (without language.dat its
#     fallback leaves them at INITEX's 0, and paragraphs, e.g. in TikZ
#     nodes with `text width`, hyphenate differently).
# The format is $LATEX_RUN/tree/latex.fmt; rtex_corpus.sh typesets in the
# same tree.
#
# Usage: tests/e2e/third_party/rtex_latex_format.sh -> "PASS rtex_latex_format"
# Env: LATEX_SRC  LaTeX sources and TeXfonts/ (default
#                 ~/.cache/gsdv-work/tex-ref/latex, see its MANIFEST.tsv);
#      LATEX_RUN  work directory (default ~/.cache/gsdv-work/tex-ref/latex-run);
#      RTEX_BIN   a prebuilt rtex without the trip feature; otherwise the
#                 script builds one (release) under the cargo slot lock.
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
src=${LATEX_SRC:-$HOME/.cache/gsdv-work/tex-ref/latex}
run=${LATEX_RUN:-$HOME/.cache/gsdv-work/tex-ref/latex-run}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
tree="$run/tree"

[ -f "$src/latex.ltx" ] || { echo "FAIL rtex_latex_format: no $src/latex.ltx"; exit 1; }
[ -d "$src/TeXfonts" ] || { echo "FAIL rtex_latex_format: no $src/TeXfonts"; exit 1; }

bin=${RTEX_BIN:-}
if [ -z "$bin" ]; then
  (cd "$root" && /usr/bin/lockf -k "$lock" \
    cargo build -q --release --manifest-path crates/rtex/Cargo.toml --bin rtex \
    --target-dir "$root/target/rtex-latex")
  bin="$root/target/rtex-latex/release/rtex"
fi

rm -rf "${tree:?}"
mkdir -p "$tree/TeXfonts"
for f in "$src"/*; do
  case "${f##*/}" in
    MANIFEST.tsv | language.dat) ;;
    *) [ -f "$f" ] && cp "$f" "$tree/" ;;
  esac
done
sed -n '1,/^=american$/p' "$src/language.dat" > "$tree/language.dat"
grep -q '^english hyphen.tex' "$tree/language.dat" ||
  { echo "FAIL rtex_latex_format: no english entry in $src/language.dat"; exit 1; }
cp "$src"/TeXfonts/*.tfm "$tree/TeXfonts/"

# INITEX, extended mode, no terminal: an error stops the run (§71: the
# terminal's end of file is fatal), so a clean exit means no error.
status=0
(cd "$tree" && "$bin" '*latex.ltx' </dev/null >latex.fot 2>&1) || status=$?
fail=0
[ "$status" -eq 0 ] || { echo "rtex exit status $status"; fail=1; }
[ -f "$tree/latex.fmt" ] || { echo "no latex.fmt"; fail=1; }
grep -q '^Beginning to dump on file latex.fmt' "$tree/latex.log" ||
  { echo "no dump in latex.log"; fail=1; }
if grep -n '^! ' "$tree/latex.log"; then fail=1; fi
if [ "$fail" -ne 0 ]; then
  tail -n 20 "$tree/latex.fot"
  echo "FAIL rtex_latex_format: format"
  exit 1
fi
sed -n '/^Beginning to dump/,$p' "$tree/latex.log" | grep -E \
  'strings of total|memory locations|multiletter|words of font info|Hyphenation trie'

# The format at work: class, packages, a formula, \end{document}.
cat > "$tree/rtex-smoke.tex" <<'TEX'
\documentclass{article}
\usepackage{amsmath}
\begin{document}
\ExplSyntaxOn \typeout{SMOKE~\int_eval:n {6*7}} \ExplSyntaxOff
$\frac{a}{b}$ \[ \sum_{k=1}^n k = \frac{n(n+1)}{2} \]
\end{document}
TEX
status=0
(cd "$tree" && "$bin" '&latex rtex-smoke' </dev/null >rtex-smoke.fot 2>&1) || status=$?
if [ "$status" -ne 0 ] || grep -q '^! ' "$tree/rtex-smoke.log" ||
  ! grep -q '^SMOKE 42$' "$tree/rtex-smoke.log" ||
  ! grep -q '^Output written on rtex-smoke.dvi (1 page' "$tree/rtex-smoke.log"; then
  tail -n 20 "$tree/rtex-smoke.fot"
  echo "FAIL rtex_latex_format: document"
  exit 1
fi
rm -f "$tree"/rtex-smoke.*
echo "PASS rtex_latex_format"
