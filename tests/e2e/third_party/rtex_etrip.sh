#!/bin/sh
# e-TeX's e-TRIP test (etripman.tex; TeX Live's etriptest with the
# acceptable differences of etrip.diffs) for rtex.
#
# The build is e-TRIPTEX: etripman asks for TRIPTEX's constants
# (tripman: mem_min=mem_bot=1, mem_top=mem_max=3000, error_line=64,
# half_error_line=32, max_print_line=72), i.e. `cargo build --features trip`.
#
# Steps as etripman prescribes:
#   1-3. The TRIP test in compatibility mode: rtex_trip.sh with the same
#        binary (tripman steps 1-7).
#   4.   The TRIP test again in extended mode: `*\input trip` dumps
#        trip.fmt, `&trip \toksdef\tokens=0 \input trip` reads it. The
#        results are compared with rtex's own compatibility-mode run: the
#        differences must be those etrip.diffs lists for `diff ctrip*
#        xtrip*` (etripman step 4: `entering extended mode`, the six
#        `Bad register code (256)` lines, 38 more memory words dumped, 66
#        more control sequences, the unfinished-group report, the missing
#        `{restoring ...}` lines, `, display` on ten boxes, 23 more buffer
#        and 2 more save stack positions); trip.typ and tripos.tex must not
#        change.
#   6.   PLtoTF etrip.pl -> etrip.tfm; TFtoPL must give etrip.pl back.
#   7.   `*etrip` (INITEX, extended mode) dumps etrip.fmt: etripin.log.
#   8.   `&etrip etrip`: etrip.fot, etrip.log, etrip.dvi, etrip.out.
#   9.   etrip.log against the master, without `Emergency stop` or `Bug in
#        your e-TeX implementation` lines.
#   10.  DVItype (output level 2, start page *.*.*.*.*.*.*.*.*.*,
#        resolution 7227/100, new mag 0) of etrip.dvi against etrip.typ.
#
# The etrip masters come from TeX Live's etex (web2c). Differences that
# etripman step 9 allows, and their TeX Live causes, are masked:
#   - dates, the program name and version tags in banners, file names
#     (TeX Live prints `(./etrip.tex`, rtex `(etrip.tex`, §537);
#   - the .fot banner's format: TeX Live ran its VIRTEX with etex.fmt
#     preloaded, rtex is always INITEX (README);
#   - string statistics (rtex's pool holds only the WEB constants used as
#     str_number, README "Strings");
#   - capacities (`out of N`: TeX Live's mem_top=3998, hyph_size=659,
#     trie_op_size=35111, hash_size=15000);
#   - memory statistics where the packing differs: TeX Live's SyncTeX
#     enlarges box nodes by two words, so `Memory usage before: N&` (the
#     shipped page holds one box) and the words of memory used differ;
#     `still untouched` depends on mem_top. dyn_used and `after:` are
#     compared;
#   - the number of hyphenation exceptions at the end: TeX Live's tex.ch
#     merges a repeated exception (etrip.tex l.1133 repeats l.102's
#     `qqrpp` in language 3), tex.web §940 enters it again;
#   - multiletter control sequences: TeX Live has `\synctex` (one more,
#     also in compatibility mode), rtex's extended mode has the
#     `pdftex_prims` pdfTeX primitives of pdftex.rs (`\expanded`,
#     `\pdfstrcmp`, `\pdffilesize`, `\pdfelapsedtime`, `\pdfshellescape`),
#     so rtex's count is the master's plus `pdftex_prims-1` (plus
#     `pdftex_prims` against etrip.diffs' deltas).
#
# Usage: tests/e2e/third_party/rtex_etrip.sh -> "PASS rtex_etrip" or a diff.
# Env: ETRIP_REF     directory with etrip.tex, etrip.pl, the etrip masters
#                    and etrip.diffs (default ~/.cache/gsdv-work/tex-ref/etex/etrip);
#      TRIP_REF      directory with trip.tex and the TRIP masters
#                    (default ~/.cache/gsdv-work/tex-ref/knuth);
#      RTEX_TRIP_TFM trip.tfm (default ~/.cache/gsdv-work/texware/trip.tfm);
#      RTEX_TRIP_BIN a prebuilt `--features trip` rtex;
#      KEEP=1        keep the work directory (diffs in *.diff).
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
eref=${ETRIP_REF:-$HOME/.cache/gsdv-work/tex-ref/etex/etrip}
tref=${TRIP_REF:-$HOME/.cache/gsdv-work/tex-ref/knuth}
tfm=${RTEX_TRIP_TFM:-$HOME/.cache/gsdv-work/texware/trip.tfm}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
work=$(mktemp -d "${TMPDIR:-/tmp}/rtex_etrip.XXXXXX")
trap '[ -n "${KEEP:-}" ] || rm -rf "${work:?}"' EXIT INT TERM

[ -f "$tfm" ] || { echo "FAIL rtex_etrip: no trip.tfm (set RTEX_TRIP_TFM)"; exit 1; }
for f in etrip.tex etrip.pl etripin.log etrip.log etrip.fot etrip.typ etrip.diffs; do
  [ -f "$eref/$f" ] || { echo "FAIL rtex_etrip: no $eref/$f"; exit 1; }
done
[ -f "$tref/trip.tex" ] || { echo "FAIL rtex_etrip: no $tref/trip.tex"; exit 1; }

# e-TRIPTEX, in the target directory rtex_trip.sh uses.
bin=${RTEX_TRIP_BIN:-}
if [ -z "$bin" ]; then
  (cd "$root" && /usr/bin/lockf -k "$lock" \
    cargo build --manifest-path crates/rtex/Cargo.toml --features trip --bin rtex \
    --target-dir "$root/target/rtex-trip" >/dev/null)
  bin="$root/target/rtex-trip/debug/rtex"
fi
/usr/bin/lockf -k "$lock" cargo build -q --release \
  --manifest-path "$root/crates/texware/Cargo.toml" --bin pltotf --bin tftopl --bin dvitype
tw="$root/target/release"

fail=0

# rtex's pdfTeX primitives in extended mode (pdftex.rs): \expanded,
# \pdfstrcmp, \pdffilesize, \pdfelapsedtime, \pdfshellescape.
pdftex_prims=5

# Steps 1-3: compatibility mode is Knuth's TRIP test.
if RTEX_TRIP_BIN="$bin" RTEX_TRIP_TFM="$tfm" TRIP_REF="$tref" \
  sh "$root/tests/e2e/third_party/rtex_trip.sh" >"$work/trip.out" 2>&1; then
  echo "ok   trip (compatibility mode)"
else
  cat "$work/trip.out"
  echo "DIFF trip (compatibility mode)"
  fail=1
fi

# Step 4: the TRIP test in both modes, side by side.
for m in c x; do
  mkdir -p "$work/$m/TeXfonts"
  cp "$tref/trip.tex" "$work/$m/"
  cp "$tfm" "$work/$m/TeXfonts/trip.tfm" # §563: TEX_font_area
done
(cd "$work/c" && printf '\n\\input trip\n' | "$bin" >tripin.fot 2>&1) || true
(cd "$work/x" && printf '\n*\\input trip\n' | "$bin" >tripin.fot 2>&1) || true
for m in c x; do
  [ -f "$work/$m/trip.fmt" ] || { echo "FAIL rtex_etrip: $m: no trip.fmt"; exit 1; }
  mv "$work/$m/trip.log" "$work/$m/tripin.log"
done
(cd "$work/c" && printf ' &trip  trip \n' | "$bin" >trip.fot 2>&1) || true
(cd "$work/x" && printf '&trip \\toksdef\\tokens=0 \\input trip\n' | "$bin" >trip.fot 2>&1) || true
for m in c x; do
  printf '2\n*.*.*.*.*.*.*.*.*.*\n\n7227/100\n\n' |
    "$tw/dvitype" "$work/$m/trip.dvi" >"$work/$m/trip.typ" 2>/dev/null || true
done

# expected_diff NAME: the output of `diff ctripNAME xtripNAME` in etrip.diffs.
expected_diff() {
  awk -v h="+ diff c$1 x$1" '
    $0 == h { on = 1; next }
    on && /^([0-9]+(,[0-9]+)?[acd][0-9]+(,[0-9]+)?|---|[<>]( .*)?)$/ { print; next }
    on { exit }' "$eref/etrip.diffs"
}

# canon_diff ADJ: reads a normal diff and prints it without line numbers.
# File names lose `./`; string statistics and `Memory usage` lines are
# dropped (allowed differences, see above); capacities become CAP. Within a
# hunk, an old and a new line that differ only in their numbers become one
# line `~ TEMPLATE : DELTAS`; ADJ is added to the delta of the
# multiletter control sequence counts.
canon_diff() {
  awk -v adj="$1" '
    function tmpl(s) { gsub(/[0-9]+/, "#", s); return s }
    function nums(s, a,   n) { n = 0
      while (match(s, /[0-9]+/)) { a[++n] = substr(s, RSTART, RLENGTH) + 0
        s = substr(s, RSTART + RLENGTH) }
      return n }
    function flush(   i, j, n, a, b, d) {
      for (i = 1; i <= no || i <= nn; i++) {
        if (i <= no && i <= nn && old[i] != new[i] && tmpl(old[i]) == tmpl(new[i])) {
          n = nums(old[i], a); nums(new[i], b); d = ""
          for (j = 1; j <= n; j++) {
            x = b[j] - a[j]
            if (j == 1 && old[i] ~ /multiletter control sequences/) x += adj
            d = d " " x }
          print "~ " tmpl(old[i]) " :" d
        } else {
          if (i <= no) print "< " old[i]
          if (i <= nn) print "> " new[i] } }
      no = 0; nn = 0 }
    function keep(s) {
      return s !~ /strings of total length|strings out of|string characters out of|^Memory usage before/ }
    function clean(s) { gsub(/\(\.\//, "(", s)
      if (s ~ /^ [0-9]/) sub(/ out of .*$/, " out of CAP", s)
      return s }
    /^[0-9]/ { flush(); next }
    /^---$/ { next }
    /^< / { s = clean(substr($0, 3)); if (keep(s)) old[++no] = s; next }
    /^> / { s = clean(substr($0, 3)); if (keep(s)) new[++nn] = s; next }
    END { flush() }'
}

# compare_modes NAME ADJ: rtex's compatibility/extended diff of NAME against
# etrip.diffs.
compare_modes() {
  expected_diff "$1" | canon_diff "$2" >"$work/x$1.want"
  diff "$work/c/$1" "$work/x/$1" | canon_diff 0 >"$work/x$1.got" || true
  if diff "$work/x$1.want" "$work/x$1.got" >"$work/x$1.diff"; then
    echo "ok   x$1 (extended mode)"
  else
    echo "DIFF x$1 (extended mode, $work/x$1.diff)"
    fail=1
  fi
}
compare_modes tripin.log "$pdftex_prims"
compare_modes trip.fot "$pdftex_prims"
compare_modes trip.log "$pdftex_prims"
for f in trip.typ tripos.tex; do
  if cmp -s "$work/c/$f" "$work/x/$f"; then
    echo "ok   x$f (extended mode)"
  else
    echo "DIFF x$f (extended mode)"
    fail=1
  fi
done

# Step 6: etrip.tfm.
e="$work/e"
mkdir -p "$e/TeXfonts"
"$tw/pltotf" "$eref/etrip.pl" "$e/TeXfonts/etrip.tfm" >"$e/pltotf.out" 2>&1 ||
  { cat "$e/pltotf.out"; echo "FAIL rtex_etrip: PLtoTF etrip.pl"; exit 1; }
"$tw/tftopl" "$e/TeXfonts/etrip.tfm" "$e/etrip.pl" >/dev/null 2>&1 ||
  { echo "FAIL rtex_etrip: TFtoPL etrip.tfm"; exit 1; }
if diff "$eref/etrip.pl" "$e/etrip.pl" >"$work/etrip.pl.diff"; then
  echo "ok   etrip.pl"
else
  echo "DIFF etrip.pl ($work/etrip.pl.diff)"
  fail=1
fi
cp "$eref/etrip.tex" "$e/"

# Steps 7 and 8, with the terminal lines of etrip2.in and etrip3.in.
(cd "$e" && printf '*etrip\n' | "$bin" >etripin.fot 2>&1) || true
[ -f "$e/etrip.log" ] && [ -f "$e/etrip.fmt" ] ||
  { tail -n 20 "$e/etripin.fot"; echo "FAIL rtex_etrip: step 7 wrote no etrip.log/etrip.fmt"; exit 1; }
mv "$e/etrip.log" "$e/etripin.log"
(cd "$e" && printf '&etrip etrip\n' | "$bin" >etrip.fot 2>&1) || true
printf '2\n*.*.*.*.*.*.*.*.*.*\n\n7227/100\n\n' |
  "$tw/dvitype" "$e/etrip.dvi" >"$e/etrip.typ" 2>/dev/null || true

# normalize FILE ADD: the step 9 masks (see above); ADD is added
# to the multiletter control sequence counts (for the master).
normalize() {
  sed -E \
    -e '1s/^This is [A-Za-z-]+, Version 3\.14159265[0-9]*(-[0-9.]+)?( \(TeX Live [^)]*\))?/This is e-TeX, Version 3.141592653-2.6/' \
    -e '1s/  [0-9]{1,2} [A-Z]{3} [0-9]+ [0-9]{2}:[0-9]{2}$/  DATE/' \
    -e 's/\(preloaded format=([^ )]*) [0-9]+\.[0-9]+\.[0-9]+\)/(preloaded format=\1 DATE)/' \
    -e "s/^' TeX output [0-9.]+:[0-9]+'\$/' TeX output DATE'/" \
    -e '1s/^This is DVItype, Version 3\.6.*/This is DVItype, Version 3.6/' \
    -e 's/\(\.\//(/g' \
    -e 's/^[0-9]+ strings of total length [0-9]+$/N strings of total length N/' \
    -e 's/^ [0-9]+ strings out of [0-9]+$/ N strings out of N/' \
    -e 's/^ [0-9]+ string characters out of [0-9]+$/ N string characters out of N/' \
    -e 's/^Memory usage before: [0-9]+&/Memory usage before: N\&/' \
    -e 's/still untouched: [0-9]+$/still untouched: N/' \
    -e 's/^ [0-9]+ words of memory out of [0-9]+$/ N words of memory out of N/' \
    -e 's/^( [0-9]+ multiletter control sequences) out of .*$/\1 out of N/' \
    -e 's/^ [0-9]+ hyphenation exceptions? out of [0-9]+$/ N hyphenation exceptions out of N/' \
    -e 's/^(Hyphenation trie of length [0-9]+ has [0-9]+ ops?) out of [0-9]+$/\1 out of N/' \
    "$1" |
    awk -v m="$2" 'm && /^ ?[0-9]+ multiletter control sequences/ {
        match($0, /[0-9]+/)
        $0 = substr($0, 1, RSTART - 1) (substr($0, RSTART, RLENGTH) + m) substr($0, RSTART + RLENGTH) }
      { print }'
}

# fot_banner: the .fot banner ends with the format rtex (INITEX) and TeX
# Live's VIRTEX (`preloaded format=etex`) start with.
fot_banner() {
  sed -E '1s/ \((INITEX|preloaded format=[^)]*)\)$/ (FORMAT)/'
}

compare() {
  normalize "$eref/$1" $((pdftex_prims - 1)) >"$work/$1.want"
  normalize "$e/$1" 0 >"$work/$1.got"
  case "$1" in
    *.fot)
      fot_banner <"$work/$1.want" >"$work/$1.tmp" && mv "$work/$1.tmp" "$work/$1.want"
      fot_banner <"$work/$1.got" >"$work/$1.tmp" && mv "$work/$1.tmp" "$work/$1.got" ;;
  esac
  if diff "$work/$1.want" "$work/$1.got" >"$work/$1.diff"; then
    echo "ok   $1"
  else
    echo "DIFF $1 ($(grep -c '^[<>]' "$work/$1.diff") lines, $work/$1.diff)"
    fail=1
  fi
}
compare etripin.log
compare etrip.fot
compare etrip.log
compare etrip.typ

# Step 9: no emergency stop and no bug report in etrip.log.
if grep -q 'Emergency stop\|Bug in your e-TeX implementation' "$e/etrip.log"; then
  echo "DIFF etrip.log reports an emergency stop or a bug"
  fail=1
fi

# Step 8 side file: etrip.out as written by etrip.tex l.425-426 (TeX
# Live's master etrip.out: four lines, each ending with a space).
printf '\\endgroup \n\\fi \n\\bgroup \n\\iffalse \\else \n' >"$work/etrip.out.want"
if cmp -s "$work/etrip.out.want" "$e/etrip.out"; then
  echo "ok   etrip.out"
else
  echo "DIFF etrip.out"
  fail=1
fi

if [ "$fail" -ne 0 ]; then
  [ -n "${KEEP:-}" ] || echo "(set KEEP=1 to keep $work)"
  echo "FAIL rtex_etrip"
  exit 1
fi
echo "PASS rtex_etrip"
