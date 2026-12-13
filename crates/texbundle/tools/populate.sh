#!/bin/sh
# Fills the bundle's assets: the files prune.rs kept, copied unmodified
# from the LaTeX tree, the head of the tree's language.dat up to the
# english block (as rtex_latex_format.sh and prune.rs cut it; the rest
# names pattern files that are not bundled), a Type 1 font for every
# kept TFM, the pgf files of
# the TikZ snapshot (crates/texmath/tex/tikz-files.txt, from CTAN's pgf
# in DL/pgf, flat under their names in tikz/), and the license texts
# downloaded by fetch.sh. LICENSES/Knuth.txt, LICENSES/AMS-macro-files.txt
# and LICENSES/pgf.txt are written by hand and left as they are.
#
# Usage: crates/texbundle/tools/populate.sh TREE DL KEEP ASSETS
#   TREE    LaTeX sources and TeXfonts/*.tfm (as given to prune.rs --tree)
#   DL      fetch.sh's directory
#   KEEP    prune.rs's output (lines `keep KEY` / `drop KEY`)
#   ASSETS  crates/texbundle/assets
# -> "populated: N sources, N TFMs, N pfbs, N pgf files"; exit 1 when a TFM has no pfb.
set -eu

[ $# -eq 4 ] || { echo "usage: $0 TREE DL KEEP ASSETS"; exit 2; }
tree=$1 dl=$2 keep=$3 assets=$4
tikz_list="$(cd "$(dirname "$0")/../../texmath/tex" && pwd)/tikz-files.txt"

rm -rf "${assets:?}/tex" "${assets:?}/fonts" "${assets:?}/tikz"
mkdir -p "$assets/tex/TeXfonts" "$assets/fonts" "$assets/tikz" "$assets/LICENSES"
for k in $(sed -n 's/^keep //p' "$keep"); do
  case $k in
    TeXfonts/*) cp "$tree/$k" "$assets/tex/TeXfonts/" ;;
    *) cp "$tree/$k" "$assets/tex/" ;;
  esac
done

sed -n '1,/^=american$/p' "$tree/language.dat" > "$assets/tex/language.dat"
grep -q '^english hyphen.tex' "$assets/tex/language.dat" ||
  { echo "no english entry in $tree/language.dat"; exit 1; }

# TFM -> pfb: amsfonts' latxfont.map renames the two circle fonts.
missing=0
for t in "$assets"/tex/TeXfonts/*.tfm; do
  n=$(basename "$t" .tfm)
  case $n in lcircle10) p=lcircle1 ;; lcirclew10) p=lcirclew ;; *) p=$n ;; esac
  f=""
  for c in "$dl"/amsfonts/fonts/type1/public/amsfonts/*/"$p.pfb" "$dl/rsfs/rsfs/type1/$p.pfb"; do
    [ -f "$c" ] && f=$c
  done
  if [ -n "$f" ]; then cp "$f" "$assets/fonts/"; else echo "no pfb for $n"; missing=1; fi
done

# pgf: the files TIKZ_PREAMBLE and the TikZ corpus open (their TDS paths), flat.
for p in $(grep -v '^#' "$tikz_list"); do cp "$dl/pgf/$p" "$assets/tikz/"; done

cp "$dl"/licenses/*.txt "$assets/LICENSES/"
cp "$dl/amsfonts/doc/fonts/amsfonts/OFL.txt" "$assets/LICENSES/OFL-1.1-amsfonts.txt"
cp "$dl/latex-fonts/latex/legal.txt" "$assets/LICENSES/latex-fonts-legal.txt"
cp "$dl/rsfs/rsfs/README" "$assets/LICENSES/rsfs-README.txt"
cp "$dl/rsfs/rsfs/type1/README" "$assets/LICENSES/rsfs-type1-README.txt"
chmod 644 "$assets"/LICENSES/* "$assets"/fonts/* "$assets"/tex/TeXfonts/* "$assets"/tikz/*
find "$assets/tex" -maxdepth 1 -type f -exec chmod 644 {} +

echo "populated: $(find "$assets/tex" -maxdepth 1 -type f | wc -l | tr -d ' ') sources," \
  "$(ls "$assets/tex/TeXfonts" | wc -l | tr -d ' ') TFMs, $(ls "$assets/fonts" | wc -l | tr -d ' ') pfbs," \
  "$(ls "$assets/tikz" | wc -l | tr -d ' ') pgf files"
exit $missing
