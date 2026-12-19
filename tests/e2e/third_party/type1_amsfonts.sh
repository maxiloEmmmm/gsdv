#!/bin/sh
# crates/type1 on real Type 1 fonts: the AMS Type 1 fonts (amsfonts, SIL OFL
# 1.1) and rsfs (Taco Hoekwater's Type 1 conversion), driven through
# crates/type1/examples/check.rs:
#   golden  spec vectors: §6.6/§7.3 "C" charstring encoding and 4330
#           encryption, the 5015 App. E Symbol eexec vector, §6.6 "C" through
#           a synthetic PFA (hex eexec) and PFB (binary eexec), the §8.3 flex
#           example with §8.1 hint replacement, a synthetic seac glyph, and
#           cmr10 `one` (flex serif) and `parenleft` (no flex) against the AFM;
#   verify  every glyph of every pfb:
#           - path, advance and bbox equal to an independent interpreter
#             (fontTools, type1_bounds.py), point for point;
#           - bbox (true cubic extrema) equal to AFM `B` (non-integer extrema:
#             AFM rounds outward), advance equal to `WX`, Encoding equal to
#             `C`/`N`; an AFM value that differs while fontTools agrees with
#             type1 is listed as afm-stale (the Euler AFMs), not a failure;
#           - |advance - TFM width*1000| <= 1 (TFM read by texware's TFtoPL);
#             a TFM that differs while the font's own AFM WX equals hsbw is
#             listed as tfm-data (font data, not interpreter);
#   fuzz    random truncations and byte changes (raw file and decrypted
#           program) of a few fonts: errors allowed, panics not.
#
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them): golden, verify, fuzz
# (only verify needs the fontTools reference and the extra TFMs).
# Usage: tests/e2e/third_party/type1_amsfonts.sh -> report and "PASS type1_amsfonts"
# Needs: python3 with fontTools (pip install fonttools) for the reference.
# Env: TYPE1_FONTS  font cache (default ~/.cache/gsdv-work/tex-ref/fonts); the
#                   amsfonts and rsfs packages and the CM/LaTeX TFMs missing from
#                   TYPE1_TFM are fetched from CTAN into it when absent; the
#                   fontTools reference is cached there too;
#      TYPE1_TFM    LaTeX's TFM set (default ~/.cache/gsdv-work/tex-ref/latex/TeXfonts).
set -eu
. "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  golden 'spec vectors: charstring encoding / eexec encryption, synthetic PFA / PFB, flex and hint replacement, seac, cmr10 glyphs against the AFM' \
  verify 'every glyph of every amsfonts / rsfs pfb: path, advance and bbox equal to fontTools, bbox / WX / Encoding equal to the AFM, advance equal to the TFM' \
  fuzz 'random truncations and byte changes of a few fonts (raw and decrypted): errors allowed, panics not'

root=$(cd "$(dirname "$0")/../../.." && pwd)
fonts=${TYPE1_FONTS:-$HOME/.cache/gsdv-work/tex-ref/fonts}
texfonts=${TYPE1_TFM:-$HOME/.cache/gsdv-work/tex-ref/latex/TeXfonts}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
ams="$fonts/amsfonts"
rsfs="$fonts/rsfs"
ctan=https://mirrors.ctan.org

# Downloads are data only: each package unpacks into its own directory.
mkdir -p "$fonts/dl"
if [ ! -d "$ams/fonts/type1" ]; then
  curl -fsSL -o "$fonts/dl/amsfonts.tds.zip" "$ctan/install/fonts/amsfonts.tds.zip"
  mkdir -p "$ams"
  unzip -q -o "$fonts/dl/amsfonts.tds.zip" 'fonts/type1/*' 'fonts/afm/*' 'fonts/tfm/*' 'fonts/map/*' \
    'doc/fonts/amsfonts/OFL.txt' 'doc/fonts/amsfonts/README' -d "$ams"
fi
if [ ! -d "$rsfs/rsfs/type1" ]; then
  curl -fsSL -o "$fonts/dl/rsfs.zip" "$ctan/fonts/rsfs.zip"
  mkdir -p "$rsfs"
  unzip -q -o "$fonts/dl/rsfs.zip" 'rsfs/type1/*' 'rsfs/README' -d "$rsfs"
fi
mkdir -p "$fonts/cm-tfm"
for f in cmdunh10 cmff10 cmfi10 cmfib8 cminch cmssq8 cmssqi8 cmtex10 cmtex8 cmtex9 cmvtt10; do
  [ -s "$fonts/cm-tfm/$f.tfm" ] || curl -fsSL -o "$fonts/cm-tfm/$f.tfm" "$ctan/fonts/cm/tfm/$f.tfm"
done
for f in lcmss8 lcmssb8 lcmssi8; do
  [ -s "$fonts/cm-tfm/$f.tfm" ] || curl -fsSL -o "$fonts/cm-tfm/$f.tfm" "$ctan/fonts/latex/tfm/$f.tfm"
done

# Reference outlines from fontTools (about a minute), regenerated when the script changes.
if e2e_case verify; then
bounds_py="$root/tests/e2e/third_party/type1_bounds.py"
ref="$fonts/type1_reference.txt"
python3 -E -c 'import fontTools' 2>/dev/null || {
  echo "FAIL type1_amsfonts: python3 lacks fontTools (pip install fonttools)"; exit 1; }
if [ ! -s "$ref" ] || [ "$bounds_py" -nt "$ref" ]; then
  find "$ams/fonts/type1" "$rsfs/rsfs/type1" -name '*.pfb' | sort > "$ref.list"
  # shellcheck disable=SC2046
  python3 -E "$bounds_py" $(cat "$ref.list") > "$ref.tmp"
  mv "$ref.tmp" "$ref"
fi
fi

(cd "$root" && /usr/bin/lockf -k "$lock" \
  cargo build -q --release --manifest-path crates/type1/Cargo.toml --example check)
check="$root/target/release/examples/check"
t1="$ams/fonts/type1/public/amsfonts"

if e2e_case golden; then
"$check" golden --cmr10 "$t1/cm/cmr10.pfb" --cmr10-afm "$ams/fonts/afm/public/amsfonts/cm/cmr10.afm"
fi
if e2e_case verify; then
"$check" verify --pfb "$ams/fonts/type1" --pfb "$rsfs/rsfs/type1" \
  --afm "$ams/fonts/afm" --afm "$rsfs/rsfs/type1/afm" \
  --tfm "$texfonts" --tfm "$ams/fonts/tfm" --tfm "$fonts/cm-tfm" --reference "$ref"
fi
if e2e_case fuzz; then
"$check" fuzz --rounds 2000 "$t1/cm/cmr10.pfb" "$t1/cm/cmmi10.pfb" "$t1/cm/cmex10.pfb" \
  "$t1/symbols/msam10.pfb" "$t1/euler/eufm10.pfb" "$rsfs/rsfs/type1/rsfs10.pfb"
fi
echo "PASS type1_amsfonts"
