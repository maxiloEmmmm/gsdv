#!/bin/sh
# texware PLtoTF (pltotf.web) on the trip font, tripman.tex step 1.
#
# 1. pltotf trip.pl -> trip.tfm must succeed with exactly the banner, the
#    octal progress report of the 23 characters and the final `.` (trip.pl
#    is a valid PL file, so any other line is an error message).
# 2. The TFM is read by two TeX implementations: rtex (tex.web §560
#    read_font_info, INITEX) and Tectonic (XeTeX). The same primitives-only
#    input prints every \fontdimen, each character's width, height, depth
#    and italic correction, and for every ordered pair of characters the
#    kern (or ligature) width with and without word boundaries. Both
#    transcripts must agree line for line.
# Example: tests/e2e/third_party/texware_pltotf.sh -> "PASS texware_pltotf".
# Env: TRIP_PL overrides trip.pl; PLTOTF_BIN / RTEX_BIN override the
# binaries (default: built with cargo); OUT_TFM copies the produced
# trip.tfm there; KEEP=1 keeps the work directory.
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/texware_pltotf.XXXXXX")
trap '[ -n "${KEEP:-}" ] || rm -rf "${work:?}"' EXIT INT TERM
[ -z "${KEEP:-}" ] || echo "work: $work"

pl=${TRIP_PL:-$HOME/.cache/gsdv-work/tex-ref/knuth/trip.pl}
[ -f "$pl" ] || { echo "FAIL texware_pltotf: no trip.pl (set TRIP_PL)"; exit 1; }

lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
pltotf=${PLTOTF_BIN:-}
if [ -z "$pltotf" ]; then
  (cd "$root" && /usr/bin/lockf -k "$lock" \
    cargo build --manifest-path crates/texware/Cargo.toml --bin pltotf >/dev/null)
  pltotf="$root/target/debug/pltotf"
fi
rtex=${RTEX_BIN:-}
if [ -z "$rtex" ]; then
  (cd "$root" && /usr/bin/lockf -k "$lock" \
    cargo build --manifest-path crates/rtex/Cargo.toml --bin rtex >/dev/null)
  rtex="$root/target/debug/rtex"
fi

# Step 1: the conversion and its terminal output.
"$pltotf" "$pl" "$work/trip.tfm" > "$work/pltotf.out"
# (§108 ends each full line of codes with a blank: `print_ln(' ')`.)
printf '%s\n' "This is PLtoTF, Version 3.6" \
  "'000 '055 '057 '061 '062 '063 '064 '065 " \
  "'066 '067 '101 '102 '103 '115 '141 '142 " \
  "'160 '161 '162 '163 '164 '165 '202." > "$work/pltotf.expected"
diff "$work/pltotf.expected" "$work/pltotf.out" || {
  echo "FAIL texware_pltotf: unexpected PLtoTF messages"; exit 1; }
# lf (first halfword) words make the whole file.
size=$(wc -c < "$work/trip.tfm" | tr -d ' ')
lf=$(od -An -tu1 -N2 "$work/trip.tfm" | awk 'NF {print $1*256+$2}')
[ "$size" = $((lf * 4)) ] || {
  echo "FAIL texware_pltotf: size $size bytes, lf=$lf words"; exit 1; }
[ -z "${OUT_TFM:-}" ] || cp "$work/trip.tfm" "$OUT_TFM"

# Step 2: rtex and Tectonic read the TFM. The character list comes from the
# octal progress report of step 1.
codes=$(sed 1d "$work/pltotf.out" | tr ' .' '\n\n' | sed -n "s/^'//p")
{
  printf '\\def\\chars#1{'
  for o in $codes; do printf '#1{%d}' "$((0$o))"; done
  printf '}\n'
} > "$work/chars.tex"
cat > "$work/tfmdump.tex" <<'TEX'
\catcode`\{=1 \catcode`\}=2 \catcode`\#=6
\batchmode
\countdef\ca=10 \dimendef\dk=10 \dimendef\di=11
\def\sp{ }
\def\w#1{\immediate\write16{#1}}
\input chars
\font\trip=trip \trip
\immediate\write16{F \fontname\trip}
\ca=1
\def\params{\ifnum\ca<14 \w{P \the\ca\sp\the\fontdimen\ca\trip}%
  \advance\ca1 \expandafter\params\fi}
\params
\def\ch#1{\setbox0\hbox{\noboundary\char#1\noboundary}%
  \setbox2\hbox{\noboundary\char#1\noboundary\/}\di=\wd2 \advance\di-\wd0
  \w{C #1\sp\the\wd0 \sp\the\ht0 \sp\the\dp0 \sp\the\di}}
\chars\ch
\def\pairsfor#1{\def\pairwith##1{\pair{#1}{##1}}\chars\pairwith}
\def\pair#1#2{\setbox0\hbox{\noboundary\char#1\char#2\noboundary}\dk=\wd0
  \setbox2\hbox{\noboundary\char#1\noboundary}\advance\dk-\wd2
  \setbox2\hbox{\noboundary\char#2\noboundary}\advance\dk-\wd2
  \setbox4\hbox{\char#1\char#2}%
  \w{K #1\sp#2\sp\the\dk\sp\the\wd4}}
\chars\pairsfor
\shipout\hbox{}
\end
TEX
mkdir -p "$work/r/TeXfonts" "$work/x"
cp "$work/trip.tfm" "$work/r/TeXfonts/"
cp "$work/trip.tfm" "$work/x/"
for f in chars.tex tfmdump.tex; do cp "$work/$f" "$work/r/"; cp "$work/$f" "$work/x/"; done
(cd "$work/r" && "$rtex" tfmdump </dev/null >rtex.out 2>&1) || {
  cat "$work/r/rtex.out"; echo "FAIL texware_pltotf: rtex"; exit 1; }
(cd "$work/x" && tectonic --format plain --outfmt xdv --keep-logs tfmdump.tex >tectonic.out 2>&1) || {
  cat "$work/x/tectonic.out"; echo "FAIL texware_pltotf: tectonic"; exit 1; }
grep -E '^(F|P|C|K) ' "$work/r/tfmdump.log" > "$work/rtex.txt"
grep -E '^(F|P|C|K) ' "$work/x/tfmdump.log" > "$work/tectonic.txt"
n=$(wc -l < "$work/rtex.txt" | tr -d ' ')
[ "$n" = $((1 + 13 + 23 + 23 * 23)) ] || {
  echo "FAIL texware_pltotf: rtex printed $n metric lines"; exit 1; }
diff "$work/tectonic.txt" "$work/rtex.txt" || {
  echo "FAIL texware_pltotf: rtex and Tectonic read trip.tfm differently"; exit 1; }
echo "PASS texware_pltotf"
