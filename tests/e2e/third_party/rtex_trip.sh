#!/bin/sh
# Knuth's trip test (tripman.tex, Appendix A) for rtex.
#
# Steps as tripman prescribes:
#   2. INITEX with mem_min=mem_bot=1, mem_top=mem_max=3000, error_line=64,
#      half_error_line=32, max_print_line=72: `cargo build --features trip`
#      (crates/rtex/src/constants.rs).
#   3. Answer the first `**` with a carriage return, then `\input trip`:
#      the transcript must match tripin.log (Appendix D), the terminal
#      tripin.fot; trip.fmt is dumped.
#   4. Run again with ` &trip  trip ` (the spaces are part of the test):
#      trip.log (Appendix E), trip.fot (Appendix H); trip.dvi, tripos.tex
#      and an empty 8terminal.tex are written.
#   5. trip.log may differ from the master only as step 5 allows:
#      a) dates (and file names), d) capacity values, f) the number and
#      length of strings, g) memory usage statistics if the memory or DVI
#      logic differs. (a) and (f) are masked and (b) gets a small numeric
#      tolerance; rtex keeps tex.web's memory layout and capacities, and
#      its string pool holds only the WEB constants used as str_number
#      (README "Strings"), not TANGLE's pool. b) glue set ratios: Knuth's
#      single precision real prints 16342.0fil where an f64 prints
#      16341.99998fil. Accent kerns (c) are compared exactly.
#   6. DVItype (output level 2, start page *.*.*.*.*.*.*.*.*.*,
#      resolution 7227/100, new mag 0) of trip.dvi must match trip.typ
#      (Appendix F); its preamble comment holds the date (5a).
#
# The terminal is a pipe, so the operating system does not echo what is
# "typed"; the driver inserts each input line after its `**` prompt
# before comparing with the .fot masters (which show the echo).
#
# Usage: tests/e2e/third_party/rtex_trip.sh -> "PASS rtex_trip" or a diff.
# Env: RTEX_TRIP_TFM   trip.tfm made by PLtoTF from trip.pl (step 1;
#                      default ~/.cache/gsdv-work/texware/trip.tfm);
#      TRIP_REF        directory with trip.tex and the masters
#                      (default ~/.cache/gsdv-work/tex-ref/knuth);
#      RTEX_TRIP_BIN   a prebuilt `--features trip` rtex;
#      RTEX_DVITYPE    DVItype command line set to the step 6 options; the
#                      script appends `trip.dvi` (step 6 is skipped without it);
#      KEEP=1          keep the work directory (diffs in *.diff).
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
ref=${TRIP_REF:-$HOME/.cache/gsdv-work/tex-ref/knuth}
tfm=${RTEX_TRIP_TFM:-$HOME/.cache/gsdv-work/texware/trip.tfm}
work=$(mktemp -d "${TMPDIR:-/tmp}/rtex_trip.XXXXXX")
trap '[ -n "${KEEP:-}" ] || rm -rf "${work:?}"' EXIT INT TERM

[ -f "$tfm" ] || { echo "FAIL rtex_trip: no trip.tfm (set RTEX_TRIP_TFM)"; exit 1; }
for f in trip.tex tripin.log tripin.fot trip.log trip.fot; do
  [ -f "$ref/$f" ] || { echo "FAIL rtex_trip: no $ref/$f"; exit 1; }
done

# Step 2: the trip build of INITEX, in its own target directory so the
# default-constant binary of the other rtex scripts stays intact.
bin=${RTEX_TRIP_BIN:-}
if [ -z "$bin" ]; then
  (cd "$root" && /usr/bin/lockf -k "$HOME/.cache/gsdv-work/cargo-slot.lock" \
    cargo build --manifest-path crates/rtex/Cargo.toml --features trip --bin rtex \
    --target-dir "$root/target/rtex-trip" >/dev/null)
  bin="$root/target/rtex-trip/debug/rtex"
fi

mkdir -p "$work/TeXfonts"
cp "$ref/trip.tex" "$work/"
cp "$tfm" "$work/TeXfonts/trip.tfm" # §563: TEX_font_area for `\font\rip=trip`

# echo_input FILE LINE...: puts LINE after the n-th `**` prompt of FILE, as
# a terminal echoes what the user types (tripman steps 3 and 4).
echo_input() {
  f=$1
  shift
  awk -v n="$#" 'BEGIN { for (i = 1; i < ARGC; i++) { in_[i] = ARGV[i]; ARGV[i] = "" }; ARGC = 1; k = 1 }
    { line = $0; out = ""
      while (k <= n && substr(line, 1, 2) == "**") {
        out = out "**" in_[k] "\n"; k++; line = substr(line, 3) }
      if (out != "" && line == "") { printf "%s", out } else { print out line } }' \
    "$@" <"$f" >"$f.echo"
  mv "$f.echo" "$f"
}

# Step 3: INITEX, empty first line, then \input trip; trip.fmt is dumped.
(cd "$work" && printf '\n\\input trip\n' | "$bin" >tripin.fot 2>&1) || true
[ -f "$work/trip.log" ] && [ -f "$work/trip.fmt" ] ||
  { tail -n 20 "$work/tripin.fot"; echo "FAIL rtex_trip: step 3 wrote no trip.log/trip.fmt"; exit 1; }
mv "$work/trip.log" "$work/tripin.log"
echo_input "$work/tripin.fot" "" '\input trip'

# Step 4: ` &trip  trip ` loads trip.fmt and reads trip.tex again.
(cd "$work" && printf ' &trip  trip \n' | "$bin" >trip.fot 2>&1) || true
echo_input "$work/trip.fot" ' &trip  trip '

# Step 5 masks: (a) the date in the banner, the format identifier and the
# DVI comment; (f) string statistics. The program name and the e-TeX
# version suffix in the banner are masked too: tex.web §2 reserves "TeX"
# for systems that pass this test.
normalize() {
  sed -E \
    -e '1s/^This is [A-Za-z]+, Version 3\.141592653(-[0-9.]+)?/This is TeX, Version 3.141592653/' \
    -e '1s/  [0-9]{1,2} [A-Z]{3} [0-9]+ [0-9]{2}:[0-9]{2}$/  DATE/' \
    -e 's/\(preloaded format=([^ ]*) [0-9]+\.[0-9]+\.[0-9]+\)/(preloaded format=\1 DATE)/' \
    -e "s/^' TeX output [0-9.]+:[0-9]+'\$/' TeX output DATE'/" \
    -e 's/^[0-9]+ strings of total length [0-9]+$/N strings of total length N/' \
    -e 's/^ [0-9]+ strings out of [0-9]+$/ N strings out of N/' \
    -e 's/^ [0-9]+ string characters out of [0-9]+$/ N string characters out of N/' \
    "$1"
}

# Step 5b: `glue set` values at the end of a box line may deviate slightly
# (system-dependent real rounding). A got line that differs from the want
# line at the same position only in its glue set value, by at most
# 0.00002+1e-5*|value|, is replaced by the want line before the diff.
glue_tolerance() {
  awk -v want="$1" '
    function gs(s) { return match(s, /glue set (- )?[0-9]+\.[0-9]+/) ? \
      substr(s, RSTART + 9, RLENGTH - 9) : "" }
    function num(s) { sub(/^- /, "-", s); return s + 0 }
    function abs(x) { return x < 0 ? -x : x }
    { w = ""; if ((getline w < want) <= 0) w = ""
      a = gs(w); b = gs($0)
      if ($0 != w && a != "" && b != "") {
        x = w; y = $0; sub(/glue set (- )?[0-9]+\.[0-9]+/, "", x)
        sub(/glue set (- )?[0-9]+\.[0-9]+/, "", y)
        if (x == y && abs(num(a) - num(b)) <= 0.00002 + 0.00001 * abs(num(a))) {
          print w; next } }
      print }' "$2"
}

# Step 6: DVI movement amounts (down/y/z, right/w/x) may be "a little off due
# to floating-point rounding discrepancies" (tripman step 6). A got line that
# differs from the want line at the same position only in the amount of such
# a command, by at most 1e-6*|amount|, is replaced by the want line.
move_tolerance() {
  awk -v want="$1" '
    function abs(x) { return x < 0 ? -x : x }
    { w = ""; if ((getline w < want) <= 0) w = ""
      if ($0 != w && match(w, /(down|y|z|right|w|x)[0-4] -?[0-9]+/)) {
        n = split(w, a, " "); m = split($0, b, " ")
        if (n == m && n >= 3) {
          same = 1
          for (i = 1; i < n; i++) if (a[i] != b[i]) same = 0
          if (same && abs(a[n] - b[n]) <= 0.000001 * abs(a[n])) { print w; next } } }
      print }' "$2"
}

fail=0
compare() {
  normalize "$ref/$1" >"$work/$1.want"
  case "$1" in
    *.typ) normalize "$work/$1" | move_tolerance "$work/$1.want" - >"$work/$1.got" ;;
    *) normalize "$work/$1" | glue_tolerance "$work/$1.want" - >"$work/$1.got" ;;
  esac
  if diff "$work/$1.want" "$work/$1.got" >"$work/$1.diff"; then
    echo "ok   $1"
  else
    echo "DIFF $1 ($(grep -c '^[<>]' "$work/$1.diff") lines, $work/$1.diff)"
    fail=1
  fi
}
compare tripin.log
compare tripin.fot
compare trip.log
compare trip.fot

# Step 4 side files: tripos.tex (three lines, the first empty) and an empty
# 8terminal.tex.
[ -f "$work/tripos.tex" ] && [ "$(wc -l <"$work/tripos.tex")" -eq 3 ] &&
  [ -z "$(head -n 1 "$work/tripos.tex")" ] || { echo "DIFF tripos.tex"; fail=1; }
[ -f "$work/8terminal.tex" ] && [ ! -s "$work/8terminal.tex" ] ||
  { echo "DIFF 8terminal.tex"; fail=1; }

# Step 6. Without RTEX_DVITYPE the driver builds texware's DVItype and answers
# its dialog with the step 6 options (level 2, all pages, 7227/100, mag 0).
if [ -z "${RTEX_DVITYPE:-}" ] && [ -f "$root/crates/texware/Cargo.toml" ]; then
  /usr/bin/lockf -k "$HOME/.cache/gsdv-work/cargo-slot.lock" \
    cargo build -q --release --manifest-path "$root/crates/texware/Cargo.toml" --bin dvitype
  cat >"$work/dvitype-trip.sh" <<EOF
#!/bin/sh
printf '2\n*.*.*.*.*.*.*.*.*.*\n\n7227/100\n\n' | "$root/target/release/dvitype" "\$1" 2>/dev/null
EOF
  chmod +x "$work/dvitype-trip.sh"
  RTEX_DVITYPE="$work/dvitype-trip.sh"
fi
if [ -n "${RTEX_DVITYPE:-}" ] && [ -f "$ref/trip.typ" ]; then
  # $RTEX_DVITYPE is a command line with the step 6 options; it gets the
  # DVI file name appended and writes the typ text to stdout.
  # shellcheck disable=SC2086
  (cd "$work" && $RTEX_DVITYPE trip.dvi >trip.typ 2>&1) || true
  compare trip.typ
else
  echo "skip trip.typ (no RTEX_DVITYPE)"
fi

if [ "$fail" -ne 0 ]; then
  [ -n "${KEEP:-}" ] || echo "(set KEEP=1 to keep $work)"
  echo "FAIL rtex_trip"
  exit 1
fi
echo "PASS rtex_trip"
