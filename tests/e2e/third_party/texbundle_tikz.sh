#!/bin/sh
# texbundle ships PGF/TikZ inside gsdv: the TikZ corpora typeset from the
# bundle alone (crates/texbundle/assets, embedded in the binary) give
# exactly the results of a disk TeX tree.
#
# Steps:
#   1. The disk tree, as rtex_tikz_corpus.sh step 1 makes it:
#      rtex_latex_format.sh (the LaTeX tree with the head of language.dat,
#      latex.fmt), then every file of CTAN's pgf (tex/latex/pgf,
#      tex/generic/pgf, without the Lua code) copied flat beside it.
#   2. crates/texbundle/examples/tikz_corpus: first use as the GUI meets
#      it (inflate the formula tree and PGF, texbundle::tikz_snapshot, a
#      new engine, its first picture), timed; the formula tree holds no
#      pgf file; every picture of $TIKZ_CORPUS and $TIKZ_DRIVER_CORPUS,
#      each in a new document, with the bundle's snapshot and with the
#      disk tree's: both typeset, identical results (box dimensions,
#      glyphs, rules, specials) and identical texmath::pgf instruction
#      lists, no unsupported instruction; typeset times per picture; the
#      embedded sizes.
#   3. Every tikz/ row of assets/MANIFEST.tsv: the file has its sha256,
#      and it equals CTAN's file at its path in
#      crates/texmath/tex/tikz-files.txt ($PGF_SRC, pgf 3.1.12, see its
#      SOURCE.txt).
#
# Usage: tests/e2e/third_party/texbundle_tikz.sh -> summary and "PASS texbundle_tikz (…)"
# Env: TIKZ_CORPUS        (default ~/.cache/gsdv-work/tex-ref/tikz);
#      TIKZ_DRIVER_CORPUS (default ~/.cache/gsdv-work/tex-ref/tikz-driver);
#      PGF_SRC            pgf's TDS tree (default ~/.cache/gsdv-work/tex-ref/pgf);
#      OUT                work directory (default ~/.cache/gsdv-work/tex-ref/latex-run/texbundle-tikz);
#      LATEX_SRC, RTEX_BIN as in rtex_latex_format.sh.
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
corpus=${TIKZ_CORPUS:-$HOME/.cache/gsdv-work/tex-ref/tikz}
driver_corpus=${TIKZ_DRIVER_CORPUS:-$HOME/.cache/gsdv-work/tex-ref/tikz-driver}
pgf=${PGF_SRC:-$HOME/.cache/gsdv-work/tex-ref/pgf}
out=${OUT:-$HOME/.cache/gsdv-work/tex-ref/latex-run/texbundle-tikz}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
target="$root/target/texbundle"
assets="$root/crates/texbundle/assets"
list="$root/crates/texmath/tex/tikz-files.txt"

for c in "$corpus" "$driver_corpus"; do
  [ -f "$c/corpus.jsonl" ] || { echo "FAIL texbundle_tikz: no $c/corpus.jsonl"; exit 1; }
done
[ -f "$pgf/tex/latex/pgf/frontendlayer/tikz.sty" ] ||
  { echo "FAIL texbundle_tikz: no pgf tree in $pgf"; exit 1; }

(cd "$root" && /usr/bin/lockf -k "$lock" \
  cargo build -q --release --manifest-path crates/texbundle/Cargo.toml --example tikz_corpus \
  --target-dir "$target")

# 1. the disk tree
rm -rf "${out:?}"
mkdir -p "$out"
LATEX_RUN="$out/latex-run" sh "$root/tests/e2e/third_party/rtex_latex_format.sh" >"$out/format.txt" ||
  { cat "$out/format.txt"; echo "FAIL texbundle_tikz: disk format"; exit 1; }
tree="$out/latex-run/tree"
find "$pgf/tex/latex/pgf" "$pgf/tex/generic/pgf" -type f ! -name '*.lua' -exec cp {} "$tree/" \;

# 2. bundle against disk
status=0
"$target/release/examples/tikz_corpus" --corpus "$corpus" --corpus "$driver_corpus" \
  --tree "$tree" --out "$out/run" || status=$?

# 3. MANIFEST rows of tikz/: file <tab> … <tab> sha256 (last column)
rows=0
bad=$(grep '^tikz/' "$assets/MANIFEST.tsv" | while IFS="$(printf '\t')" read -r file _ _ _ _ sum; do
  got=$(shasum -a 256 "$assets/$file" | cut -c1-64)
  upstream=$(grep -v '^#' "$list" | grep "/${file#tikz/}\$" || true)
  [ "$got" = "$sum" ] || echo "$file: sha256 differs from MANIFEST.tsv"
  [ -n "$upstream" ] && cmp -s "$assets/$file" "$pgf/$upstream" ||
    echo "$file: differs from CTAN's $upstream"
done)
rows=$(grep -c '^tikz/' "$assets/MANIFEST.tsv")
if [ -n "$bad" ] || [ "$rows" -ne "$(grep -vc '^#' "$list")" ]; then
  echo "$bad"
  echo "MANIFEST tikz rows: $rows, tikz-files.txt: $(grep -vc '^#' "$list")"
  status=1
fi

latency=$(sed -n 's/^first use: .*; total \([0-9]*\) ms.*/\1 ms/p' "$out/run/summary.txt")
sizes=$(sed -n 's/^embedded: formula tree \([0-9.]*\) MB deflated, PGF \([0-9.]*\) MB deflated.*/PGF \2 MB deflated/p' "$out/run/summary.txt")
pics=$(sed -n 's/^bundle result = disk result.*: \([0-9]*\/[0-9]*\) .*/\1/p' "$out/run/summary.txt" | paste -sd+ -)
if [ "$status" -eq 0 ]; then
  echo "PASS texbundle_tikz (identical to disk: $pics pictures; $rows pgf files = CTAN; $sizes; first use $latency)"
else
  echo "FAIL texbundle_tikz (details in $out/run/summary.txt)"
  exit 1
fi
