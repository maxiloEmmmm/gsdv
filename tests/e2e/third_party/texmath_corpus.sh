#!/bin/sh
# texmath's formula sessions on the formula corpus. rtex_latex_format.sh
# first builds latex.fmt with the rtex of this tree; the example
# crates/texmath/examples/corpus then loads the LaTeX tree into memory,
# builds latex.fmt again there (in-memory INITEX, texmath::build_format,
# timed) and typesets with it (nothing is read from or written to disk),
# and checks:
#   - the in-memory format and the disk-built one give the same results
#     on all 818 samples (box trees and errors); the format words that
#     differ (the time of the run) are reported;
#   - the 669 normal samples typeset through Engine::typeset, and their
#     box sizes (wd/ht/dp in sp, main box and, where the reference has it,
#     the \displaystyle hbox) equal reference.jsonl;
#   - one engine typesets all 818 samples in a row, and every result (box
#     tree or error) equals that of a new engine from the snapshot, given
#     the sequential run's equation counter;
#   - the truncated (61) and broken (88) samples' classification
#     (Ok / Incomplete / Error / Fatal) with every misjudgment listed; no
#     truncated sample may be an Error or Fatal;
#   - a fatal formula (input stack overflow, an \end inside the formula)
#     restores the engine, and the next formula typesets;
#   - a watchdog thread stops \def\a{\a}\a through Engine::interrupt_handle
#     after 200 ms (Fatal "Interruption (time limit)" within 2 s), the next
#     \frac{a}{b} has the reference's size, and a stale signal raised
#     between calls stops nothing;
#   - timings (snapshot, restore, typeset with a reused engine), recorded;
#   - resident memory: snapshot and first engine recorded; each further
#     engine (a clone of the snapshot) must add less than 30 MiB.
#
# Usage: tests/e2e/third_party/texmath_corpus.sh -> summary and "PASS texmath_corpus"
# Env: CORPUS     the corpus (default ~/.cache/gsdv-work/tex-ref/corpus);
#      LATEX_SRC, LATEX_RUN  as in rtex_latex_format.sh;
#      RTEX_BIN   a prebuilt rtex (release, no trip feature) for the format.
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
corpus=${CORPUS:-$HOME/.cache/gsdv-work/tex-ref/corpus}
run=${LATEX_RUN:-$HOME/.cache/gsdv-work/tex-ref/latex-run}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
target="$root/target/texmath"

[ -f "$corpus/corpus.jsonl" ] || { echo "FAIL texmath_corpus: no $corpus/corpus.jsonl"; exit 1; }

bin=${RTEX_BIN:-}
(cd "$root" && /usr/bin/lockf -k "$lock" \
  cargo build -q --release --manifest-path crates/texmath/Cargo.toml --example corpus \
  --target-dir "$target")
if [ -z "$bin" ]; then
  (cd "$root" && /usr/bin/lockf -k "$lock" \
    cargo build -q --release --manifest-path crates/rtex/Cargo.toml --bin rtex \
    --target-dir "$target")
  bin="$target/release/rtex"
fi

RTEX_BIN="$bin" LATEX_RUN="$run" sh "$root/tests/e2e/third_party/rtex_latex_format.sh"

out="$run/texmath"
rm -rf "${out:?}"
if "$target/release/examples/corpus" --corpus "$corpus" --tree "$run/tree" --out "$out"; then
  echo "PASS texmath_corpus"
else
  echo "FAIL texmath_corpus (details in $out)"
  exit 1
fi
