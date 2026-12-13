#!/bin/sh
# Downloads the upstream archives the bundle's fonts and license texts come
# from, each into its own directory under DL, and unpacks them there.
# Downloads are data: nothing from DL is executed.
#
#   DL/amsfonts/     install/fonts/amsfonts.tds.zip (TFMs, pfbs, OFL.txt)
#   DL/rsfs/         fonts/rsfs.zip (pfbs, READMEs)
#   DL/rsfs-tl/      TeX Live's rsfs.tar.xz (the rsfs TFMs, generated from MF)
#   DL/cm/           fonts/cm/tfm.zip (Computer Modern TFMs)
#   DL/latex-fonts/  fonts/latex.zip (lasy, line, lcircle TFMs, legal.txt)
#   DL/pgf/          install/graphics/pgf/base/pgf.tds.zip (PGF/TikZ TeX code)
#   DL/licenses/     LPPL 1.3c, Unicode License v3, CC0 1.0, Unlicense
#
# Usage: crates/texbundle/tools/fetch.sh DL -> "fetched into DL"
# Env: CTAN  mirror base (default https://mirrors.ctan.org).
set -eu

[ $# -eq 1 ] || { echo "usage: $0 DL"; exit 2; }
dl=$1
ctan=${CTAN:-https://mirrors.ctan.org}
mkdir -p "$dl"

# get URL DIR FILE: download URL to DL/DIR/FILE (a fresh directory).
get() {
  rm -rf "${dl:?}/$2"
  mkdir -p "$dl/$2"
  curl -fsSL -o "$dl/$2/$3" "$1"
}

get "$ctan/install/fonts/amsfonts.tds.zip" amsfonts amsfonts.tds.zip
(cd "$dl/amsfonts" && unzip -q amsfonts.tds.zip)
get "$ctan/fonts/rsfs.zip" rsfs rsfs.zip
(cd "$dl/rsfs" && unzip -q rsfs.zip)
get "$ctan/systems/texlive/tlnet/archive/rsfs.tar.xz" rsfs-tl rsfs.tar.xz
(cd "$dl/rsfs-tl" && tar -xJf rsfs.tar.xz)
get "$ctan/fonts/cm/tfm.zip" cm tfm.zip
(cd "$dl/cm" && unzip -q tfm.zip)
get "$ctan/fonts/latex.zip" latex-fonts latex.zip
(cd "$dl/latex-fonts" && unzip -q latex.zip)
get "$ctan/install/graphics/pgf/base/pgf.tds.zip" pgf pgf.tds.zip
(cd "$dl/pgf" && unzip -q pgf.tds.zip)

get https://www.latex-project.org/lppl/lppl-1-3c.txt licenses LPPL-1.3c.txt
curl -fsSL -o "$dl/licenses/Unicode-3.0.txt" https://www.unicode.org/license.txt
curl -fsSL -o "$dl/licenses/CC0-1.0.txt" https://creativecommons.org/publicdomain/zero/1.0/legalcode.txt
curl -fsSL -o "$dl/licenses/Unlicense.txt" https://unlicense.org/UNLICENSE
echo "fetched into $dl"
