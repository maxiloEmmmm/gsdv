#!/usr/bin/env bash
# Reference renders of the mermaid corpus for the compare harness.
#
#   crates/termdiagram/tools/mermaid-ref/render-refs.sh [corpus-dir] [out-dir] [jobs]
#
# Defaults: corpus /tmp/mermaid-corpus/{flowchart,sequence} (*.mmd), output /tmp/mermaid-ref/{flowchart,sequence},
# 4 parallel browsers. Needs Node >= 20 and network access for the first `npm install`.
#
# What it does:
#   - installs the pinned mermaid CLI (@mermaid-js/mermaid-cli 11.12.0 with mermaid 11.17.2, see package.json) into a work dir
#     next to the output (not inside the repo), with PUPPETEER_SKIP_DOWNLOAD set; Chromium comes from
#     $CHROME or a Playwright cache (render.mjs `chrome()`), otherwise set CHROME=/path/to/chrome;
#   - renders every .mmd with the CLI's own renderMermaid(): default theme, deviceScaleFactor 1 and
#     useMaxWidth off, so the PNG is 1:1 with the SVG's units (fixed scale, no shrink-to-fit);
#   - extracts structure from the CLI's SVG (node / cluster / actor / note boxes, edge and message paths,
#     text boxes) into NAME.json — the tolerant (structure-level) score uses it;
#   - skips files that are already rendered, so it can be resumed.
#
# Then score our renderer against it:
#   cargo run --release -p eguidiagram --features offscreen --example compare -- \
#     --corpus /tmp/mermaid-corpus --refs /tmp/mermaid-ref --out /tmp/tdlib/compare
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
corpus="${1:-/tmp/mermaid-corpus}"
out="${2:-/tmp/mermaid-ref}"
jobs="${3:-4}"
work="$out/.tool"
mkdir -p "$work"
cp "$here/package.json" "$here/render.mjs" "$work/"
if [ ! -d "$work/node_modules/@mermaid-js/mermaid-cli" ]; then
  (cd "$work" && PUPPETEER_SKIP_DOWNLOAD=1 npm install --no-audit --no-fund >/dev/null)
fi
for kind in flowchart sequence; do
  [ -d "$corpus/$kind" ] || continue
  mkdir -p "$out/$kind"
  ls "$corpus/$kind"/*.mmd | awk -v n="$jobs" -v p="$work/$kind.part." '{ print > (p (NR % n)) }'
  for ((i = 0; i < jobs; i++)); do
    [ -f "$work/$kind.part.$i" ] || continue
    (cd "$work" && xargs node render.mjs "$out/$kind" < "$kind.part.$i" > "$kind.log.$i" 2>&1) &
  done
  wait
  echo "$kind: $(ls "$out/$kind"/*.json | wc -l) rendered, $(grep -l '"ok":false' "$out/$kind"/*.json | wc -l) rejected by mermaid"
done
