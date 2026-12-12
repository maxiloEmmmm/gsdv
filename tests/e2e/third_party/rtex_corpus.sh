#!/bin/sh
# rtex typesets the formula corpus with real LaTeX and is compared with the
# XeTeX reference (corpus README "参照的生成方法"): the same preamble, the
# same \hbox{$..$} / display \vbox (\linewidth, zero \parskip and display
# skips) / \hbox{$\displaystyle..$} boxes, the same \number\wd0 report and
# raw-\shipout box dump. rtex_corpus.py does the runs (one document per
# sample, `rtex '&latex JOB'` with no terminal, so the first error stops a
# run as Tectonic's does) and the comparison.
#
# Reported (OUT/summary.txt, OUT/results.jsonl, OUT/boxes/):
#   - coverage: normal samples (llm, paper: 669) typeset without error;
#   - correctness: wd/ht/dp in sp equal to reference.jsonl (main box and,
#     where the reference has it, the display-hbox), 1-2 sp cases listed;
#   - box dumps line by line against ref/boxes/, with the first difference;
#     each mismatch is rerun with amsmath's XeTeX \genfrac branch, and one
#     that then agrees is the reference-side difference of amsmath.sty l.244;
#   - truncated (61) and broken (88) samples: rtex's first error grouped by
#     message class, and whether the reference failed with the same class.
# Accepted when every normal sample is typeset, every size agrees and every
# dump difference is explained.
#
# Usage: tests/e2e/third_party/rtex_corpus.sh -> summary and "PASS rtex_corpus"
# Env: CORPUS     the corpus (default ~/.cache/gsdv-work/tex-ref/corpus);
#      LATEX_SRC, LATEX_RUN, RTEX_BIN  as in rtex_latex_format.sh, which
#                 this script runs first (the format must match the binary);
#      JOBS       parallel documents (default 8).
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
corpus=${CORPUS:-$HOME/.cache/gsdv-work/tex-ref/corpus}
run=${LATEX_RUN:-$HOME/.cache/gsdv-work/tex-ref/latex-run}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"

[ -f "$corpus/corpus.jsonl" ] || { echo "FAIL rtex_corpus: no $corpus/corpus.jsonl"; exit 1; }

bin=${RTEX_BIN:-}
if [ -z "$bin" ]; then
  (cd "$root" && /usr/bin/lockf -k "$lock" \
    cargo build -q --release --manifest-path crates/rtex/Cargo.toml --bin rtex \
    --target-dir "$root/target/rtex-latex")
  bin="$root/target/rtex-latex/release/rtex"
fi

RTEX_BIN="$bin" LATEX_RUN="$run" sh "$root/tests/e2e/third_party/rtex_latex_format.sh"

out="$run/corpus"
rm -rf "${out:?}"
if python3 -I "$root/tests/e2e/third_party/rtex_corpus.py" --rtex "$bin" --tree "$run/tree" \
  --corpus "$corpus" --out "$out" --jobs "${JOBS:-8}"; then
  echo "PASS rtex_corpus"
else
  echo "FAIL rtex_corpus (details in $out)"
  exit 1
fi
