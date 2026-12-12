#!/bin/sh
# rtex vs. TeX (Tectonic, XeTeX engine, plain format) on the INITEX-level
# cases of crates/rtex/tests/cases (tex.web §332-§510, §1208-§1298).
#
# Tectonic is only a cross-check reference, never a dependency. Both runs
# continue after errors (rtex in \scrollmode, Tectonic with
# -Z continue-on-errors); the transcripts are compared from the line after
# `**` on, with the `Output written on` line removed (.dvi vs .xdv).
#
# STRICT cases must agree line for line. The other cases differ only where
# XeTeX/plain.tex differ from tex.web INITEX, so they are reported but not
# judged:
#   groups    Tectonic prints no \tracingrestores lines and adds e-TeX's
#             "### semi simple group ..." report at \end inside groups.
#   registers XeTeX error_line=79/half_error_line=50 (tex.web: 72/42),
#             e-TeX accepts registers up to 32767, and XeTeX says
#             "replaced with filll" where tex.web §454 says "replaced by".
#   show      plain.tex values (\tolerance=200, \hsize, \baselineskip,
#             \{ as a macro, box 0, \lefthyphenmin/\righthyphenmin) and the
#             wider XeTeX error context.
#   errors    e-TeX adds `\protected' to the prefix messages, and Tectonic
#             never waits for terminal input, so it has no Emergency stop.
# Cases named etex_* run rtex in e-TeX's extended mode (first line `*NAME`,
# etex.web §1379); Tectonic's XeTeX is always extended.
# Example: tests/e2e/third_party/rtex_tectonic.sh -> "PASS rtex_tectonic".
# Env: RTEX_BIN overrides the rtex binary (default: build it with cargo);
# KEEP=1 keeps the work directory with the *.diff files.
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/rtex_tectonic.XXXXXX")
trap '[ -n "${KEEP:-}" ] || rm -rf "${work:?}"' EXIT INT TERM

bin=${RTEX_BIN:-}
if [ -z "$bin" ]; then
  (cd "$root" && /usr/bin/lockf -k "$HOME/.cache/gsdv-work/cargo-slot.lock" \
    cargo build --manifest-path crates/rtex/Cargo.toml --bin rtex >/dev/null)
  bin="$root/target/debug/rtex"
fi

STRICT="catcodes conditionals expand macros etex_expand etex_show"
fail=0
for t in "$root"/crates/rtex/tests/cases/*.tex; do
  n=$(basename "$t" .tex)
  mkdir -p "$work/r/$n" "$work/x/$n"
  cp "$t" "$work/r/$n/"
  cp "$t" "$work/x/$n/"
  case $n in etex_*) first="*$n" ;; *) first=$n ;; esac
  (cd "$work/r/$n" && "$bin" "$first" </dev/null >"$n.fot" 2>&1) || true
  (cd "$work/x/$n" && tectonic --format plain -Z continue-on-errors --keep-logs \
    "$n.tex" >"$n.out" 2>&1) || true
  for side in r x; do
    awk 'f && !/^Output written on /; /^\*\*/{f=1}' "$work/$side/$n/$n.log" \
      > "$work/$side/$n/$n.norm"
  done
  if diff "$work/r/$n/$n.norm" "$work/x/$n/$n.norm" > "$work/$n.diff"; then
    echo "same     $n"
  else
    case " $STRICT " in
      *" $n "*) echo "DIFFERS  $n (strict)"; cat "$work/$n.diff"; fail=1 ;;
      *) echo "differs  $n (known XeTeX/plain differences, $(grep -c '^[<>]' "$work/$n.diff") lines)" ;;
    esac
  fi
done
[ "$fail" = 0 ] || { echo "FAIL rtex_tectonic"; exit 1; }
echo "PASS rtex_tectonic"
