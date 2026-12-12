#!/bin/sh
# texware DVItype (dvitype.web) on real DVI files.
#
# 1. rtex (INITEX) typesets a small cmr10 sample (ligature, kerns, rules,
#    \special, \raise, two pages) into sample.dvi; DVItype lists it at
#    output level 4 (the works: postamble first, backpointers) and level 2
#    (mnemonics, postamble last). Both runs must end normally, with no
#    error or warning lines, and must show the expected text and commands.
# 2. Tectonic (XeTeX) typesets the same sample with plain.tex into an XDV
#    file. XDV is DVI with identification byte 7, so DVItype at level 2
#    must report exactly the two identification lines and otherwise list
#    the file like a DVI file (Tectonic cannot write identification 2).
# Example: tests/e2e/third_party/texware_dvitype.sh -> "PASS texware_dvitype".
# Env: DVITYPE_BIN / RTEX_BIN override the binaries (default: built with
# cargo); RTEX_CMR10_TFM overrides cmr10.tfm from Tectonic's cache;
# KEEP=1 keeps the work directory.
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/texware_dvitype.XXXXXX")
trap '[ -n "${KEEP:-}" ] || rm -rf "${work:?}"' EXIT INT TERM
[ -z "${KEEP:-}" ] || echo "work: $work"

lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
dvitype=${DVITYPE_BIN:-}
if [ -z "$dvitype" ]; then
  (cd "$root" && /usr/bin/lockf -k "$lock" \
    cargo build --manifest-path crates/texware/Cargo.toml --bin dvitype >/dev/null)
  dvitype="$root/target/debug/dvitype"
fi
rtex=${RTEX_BIN:-}
if [ -z "$rtex" ]; then
  (cd "$root" && /usr/bin/lockf -k "$lock" \
    cargo build --manifest-path crates/rtex/Cargo.toml --bin rtex >/dev/null)
  rtex="$root/target/debug/rtex"
fi
tfm=${RTEX_CMR10_TFM:-}
if [ -z "$tfm" ]; then
  tfm=$(find "$HOME/Library/Caches/TectonicProject.Tectonic" "$HOME/.cache/Tectonic" \
    -name cmr10.tfm 2>/dev/null | head -n 1)
fi
[ -n "$tfm" ] || { echo "FAIL texware_dvitype: no cmr10.tfm (set RTEX_CMR10_TFM)"; exit 1; }

fail() { echo "FAIL texware_dvitype: $*"; exit 1; }

# The sample: primitives only, so INITEX and plain.tex both accept it.
cat > "$work/sample.tex" <<'TEX'
\catcode`\{=1 \catcode`\}=2 \catcode`\#=6
\font\tenrm=cmr10 \tenrm
\setbox0\vbox{\hbox{Hello, world! AVATAR fi ffl}%
  \hrule height 1pt
  \hbox{\kern3pt x\raise2pt\hbox{y}\lower1pt\hbox{z}}}
\shipout\box0
\count1=7 \count2=-3
\shipout\hbox{\special{test special}\vrule width 2pt height 3pt depth 1pt A}
\end
TEX
mkdir -p "$work/r/TeXfonts" "$work/x"
cp "$tfm" "$work/r/TeXfonts/cmr10.tfm"
cp "$work/sample.tex" "$work/r/"
cp "$work/sample.tex" "$work/x/"
(cd "$work/r" && "$rtex" sample </dev/null >rtex.out 2>&1) || {
  cat "$work/r/rtex.out"; fail "rtex"; }
[ -f "$work/r/sample.dvi" ] || fail "rtex wrote no sample.dvi"

# Runs DVItype in directory $1 on file $2 with the dialog answers $3.
typ() {
  (cd "$1" && printf "$3" | "$dvitype" "$2" 2>dialog.err)
}

# Step 1: the rtex DVI at levels 4 and 2.
typ "$work/r" sample.dvi '4\n*\n\n7227/100\n\n' > "$work/r4.typ" || {
  cat "$work/r4.typ"; fail "dvitype level 4 stopped"; }
typ "$work/r" sample.dvi '2\n*.*.*\n\n\n\n' > "$work/r2.typ" || {
  cat "$work/r2.typ"; fail "dvitype level 2 stopped"; }
for f in r4 r2; do
  if grep -v "^\[" "$work/$f.typ" | grep -nE '!|warning|should be|doesn.t match|not loaded|really'; then
    fail "$f.typ reports problems"
  fi
done
grep -q '^Font 0: cmr10---loaded at size 655360 DVI units' "$work/r4.typ" ||
  fail "level 4: no font line"
grep -q '^\[Hello, world' "$work/r4.typ" || fail "level 4: no text line"
grep -q "xxx 'test special'" "$work/r4.typ" || fail "level 4: no special"
grep -q 'beginning of page 0.7.-3' "$work/r2.typ" || fail "level 2: no page 0.7.-3"
grep -q 'setrule height 262144, width 131072' "$work/r2.typ" || fail "level 2: no rule"
grep -q '^maxv=.*totalpages=2$' "$work/r2.typ" || fail "level 2: no postamble summary"

# Step 2: Tectonic's XDV of the same sample at level 2.
(cd "$work/x" && tectonic --format plain --outfmt xdv sample.tex >tectonic.out 2>&1) || {
  cat "$work/x/tectonic.out"; fail "tectonic"; }
mkdir -p "$work/x/TeXfonts"
cp "$tfm" "$work/x/TeXfonts/cmr10.tfm"
typ "$work/x" sample.xdv '2\n*\n\n\n\n' > "$work/x2.typ" || {
  cat "$work/x2.typ"; fail "dvitype on XDV stopped"; }
probs=$(grep -v "^\[" "$work/x2.typ" | grep -cE '!|warning|doesn.t match|not loaded|really' || true)
[ "$probs" = 2 ] || { grep -nE '!|warning' "$work/x2.typ"; fail "XDV: $probs problem lines"; }
grep -q '^identification in byte 1 should be 2!$' "$work/x2.typ" || fail "XDV: preamble id"
grep -qE '^identification in byte [0-9]+ should be 2!$' "$work/x2.typ" || fail "XDV: postamble id"
grep -q '^\[Hello, world' "$work/x2.typ" || fail "XDV: no text line"

# Step 3: Knuth's master trip.typ (tripman.tex appendix F). The example
# typ2dvi reassembles trip.dvi from it (each command must land on the byte
# address the listing gives; font data from trip.tfm made by pltotf); then
# DVItype with the options of tripman step 6 must reproduce trip.typ
# byte for byte.
knuth=${TEX_REF:-$HOME/.cache/gsdv-work/tex-ref/knuth}
[ -f "$knuth/trip.typ" ] && [ -f "$knuth/trip.pl" ] || fail "no trip.typ/trip.pl in $knuth (set TEX_REF)"
(cd "$root" && /usr/bin/lockf -k "$lock" \
  cargo build --manifest-path crates/texware/Cargo.toml --bin pltotf --example typ2dvi >/dev/null)
mkdir -p "$work/t/TeXfonts"
"$root/target/debug/pltotf" "$knuth/trip.pl" "$work/t/TeXfonts/trip.tfm" > "$work/t/pltotf.out"
"$root/target/debug/examples/typ2dvi" "$knuth/trip.typ" "$work/t/TeXfonts/trip.tfm" \
  "$work/t/trip.dvi" || fail "typ2dvi could not rebuild trip.dvi"
typ "$work/t" trip.dvi '2\n*.*.*.*.*.*.*.*.*.*\n\n7227/100\n\n' > "$work/trip.typ" || {
  tail "$work/trip.typ"; fail "dvitype stopped on trip.dvi"; }
diff "$knuth/trip.typ" "$work/trip.typ" || fail "trip.typ differs from the master"
echo "PASS texware_dvitype"
