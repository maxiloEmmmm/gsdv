#!/bin/sh
# texbundle ships the TeX runtime inside gsdv: everything below comes from
# the bundle alone (crates/texbundle/assets, embedded in the binary), with
# no LaTeX tree on disk. crates/texbundle/examples/corpus:
#   - first use: inflate the tree, INITEX latex.ltx in memory, snapshot
#     with texmath's DEFAULT_PREAMBLE (each timed);
#   - texmath's corpus acceptance (crates/texmath/examples/corpus/accept.rs)
#     on the bundle's files: 669/669 normal samples typeset with the
#     reference's wd/ht/dp, 818/818 reuse = fresh, classification of the
#     truncated and broken samples, fatal reset, interrupt, memory gate;
#   - every font a glyph of the corpus uses, and every TFM of the bundle,
#     has a Type 1 font (texbundle::pfb);
#   - embedded sizes (deflated tree, pfb bytes).
# Then every file of assets/MANIFEST.tsv must have its sha256.
#
# Usage: tests/e2e/third_party/texbundle_corpus.sh -> summary and "PASS texbundle_corpus"
# Env: CORPUS  the corpus (default ~/.cache/gsdv-work/tex-ref/corpus);
#      OUT     output directory (default ~/.cache/gsdv-work/tex-ref/latex-run/texbundle).
set -eu

root=$(cd "$(dirname "$0")/../../.." && pwd)
corpus=${CORPUS:-$HOME/.cache/gsdv-work/tex-ref/corpus}
out=${OUT:-$HOME/.cache/gsdv-work/tex-ref/latex-run/texbundle}
lock="$HOME/.cache/gsdv-work/cargo-slot.lock"
target="$root/target/texbundle"
assets="$root/crates/texbundle/assets"

[ -f "$corpus/corpus.jsonl" ] || { echo "FAIL texbundle_corpus: no $corpus/corpus.jsonl"; exit 1; }

(cd "$root" && /usr/bin/lockf -k "$lock" \
  cargo build -q --release --manifest-path crates/texbundle/Cargo.toml --example corpus \
  --target-dir "$target")

rm -rf "${out:?}"
status=0
"$target/release/examples/corpus" --corpus "$corpus" --out "$out" || status=$?

# MANIFEST.tsv: file <tab> … <tab> sha256 (last column); comments start with #.
bad=$(grep -v '^#' "$assets/MANIFEST.tsv" | tail -n +2 | while IFS="$(printf '\t')" read -r file _ _ _ _ sum; do
  got=$(shasum -a 256 "$assets/$file" | cut -c1-64)
  [ "$got" = "$sum" ] || echo "$file"
done)
if [ -n "$bad" ]; then
  echo "sha256 differs from MANIFEST.tsv:"
  echo "$bad"
  status=1
fi

if [ "$status" -eq 0 ]; then
  echo "PASS texbundle_corpus"
else
  echo "FAIL texbundle_corpus (details in $out)"
  exit 1
fi
