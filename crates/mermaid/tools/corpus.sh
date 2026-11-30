#!/usr/bin/env bash
# Regenerates the mermaid corpus (flowchart + sequenceDiagram .mmd files) used by `gallery`, `compare`,
# the robustness test and the ignored corpus tests. Idempotent; shell + awk only.
#
#   crates/mermaid/tools/corpus.sh [cache-dir]
#
# Default cache dir: ~/.cache/gsdv-work/mermaid. Layout:
#   <cache>/src                 shallow clone of mermaid at $COMMIT (tag mermaid@11.12.0), reused when present
#   <cache>/corpus/flowchart    000.mmd …   (rebuilt from scratch every run, so the output is deterministic)
#   <cache>/corpus/sequence     000.mmd …
#
# Sources: ```mermaid / ```mermaid-example fences in the docs, template literals in the cypress and
# packages/mermaid/src *.spec.{js,ts} files, and <pre class="mermaid"> blocks in demos/*.html. Each block
# is classified by its first meaningful line (blank lines, %% lines and YAML frontmatter skipped), CRs are
# stripped, exact duplicates dropped, and files are numbered in sorted-source order.
# Reference renders are a separate, opt-in step: tools/mermaid-ref/render-refs.sh <cache>/corpus <cache>/ref.
#
# Example: crates/mermaid/tools/corpus.sh  ->  "flowchart 498, sequence 238" (at the pinned commit).
set -euo pipefail
TAG='mermaid@11.12.0'
COMMIT='0116b272b4b558f60ec292fb994148956287eaa1'
cache="${1:-$HOME/.cache/gsdv-work/mermaid}"
src="$cache/src"
out="$cache/corpus"
mkdir -p "$cache"

# Clone once; refuse to reuse a checkout at another commit (the corpus must match the pinned sources).
if [ ! -d "$src/.git" ]; then
  git clone -q --depth 1 --branch "$TAG" https://github.com/mermaid-js/mermaid.git "$src"
fi
head="$(git -C "$src" rev-parse HEAD)"
if [ "$head" != "$COMMIT" ]; then
  echo "error: $src is at $head, expected $COMMIT ($TAG); remove it and rerun" >&2
  exit 1
fi

raw="$(mktemp -d "$cache/raw.XXXXXX")"
trap 'rm -rf "$raw"' EXIT
id() { printf '%s' "$1" | shasum | cut -c1-12; }

# 1. ```mermaid / ```mermaid-example fences in Markdown docs.
find "$src/packages/mermaid/src/docs" "$src/docs" -name '*.md' 2>/dev/null | LC_ALL=C sort | while read -r f; do
  awk -v dir="$raw" -v id="$(id "$f")" '{ gsub(/\r/, "") }
    /^[ \t]*```+[ \t]*mermaid(-example)?[ \t]*$/ && !inb { inb = 1; buf = ""; next }
    inb && /^[ \t]*```/ { inb = 0; n++; p = dir "/md-" id "-" n; printf "%s", buf > p; close(p); next }
    inb { buf = buf $0 "\n" }' "$f"
done
# 2. Template literals in spec files (every second backtick-separated record is inside a literal).
find "$src/cypress" "$src/packages/mermaid/src" -type f \( -name '*.spec.js' -o -name '*.spec.ts' \) 2>/dev/null \
  | LC_ALL=C sort | while read -r f; do
  awk -v dir="$raw" -v id="$(id "$f")" 'BEGIN { RS = "`" } { gsub(/\r/, "") }
    NR % 2 == 0 { p = dir "/js-" id "-" NR; printf "%s\n", $0 > p; close(p) }' "$f"
done
# 3. <pre class="mermaid"> blocks in demo pages.
find "$src/demos" -name '*.html' 2>/dev/null | LC_ALL=C sort | while read -r f; do
  awk -v dir="$raw" -v id="$(id "$f")" '{ gsub(/\r/, "") }
    /<pre[^>]*class="mermaid"/ { inb = 1; buf = ""; sub(/.*<pre[^>]*>/, ""); if ($0 != "") buf = $0 "\n"; next }
    inb && /<\/pre>/ { inb = 0; n++; sub(/<\/pre>.*/, ""); buf = buf $0 "\n"; p = dir "/html-" id "-" n; printf "%s", buf > p; close(p); next }
    inb { buf = buf $0 "\n" }' "$f"
done

# Classify, dedupe, number.
rm -rf "$out"
mkdir -p "$out/flowchart" "$out/sequence"
seen="$raw/.seen"
: > "$seen"
nf=0
ns=0
for f in $(ls "$raw" | LC_ALL=C sort); do
  kind="$(awk 'BEGIN { fm = 0 }
    /^[ \t]*$/ { next }
    /^[ \t]*%%/ { next }
    /^[ \t]*---[ \t]*$/ { fm = !fm; next }
    fm { next }
    { t = $1; if (t ~ /^(flowchart|graph)/) print "flowchart"; else if (t ~ /^sequenceDiagram/) print "sequence"; exit }' "$raw/$f")"
  [ -n "$kind" ] || continue
  h="$(shasum < "$raw/$f" | cut -c1-40)"
  if grep -qx "$h" "$seen"; then
    continue
  fi
  echo "$h" >> "$seen"
  if [ "$kind" = flowchart ]; then
    cp "$raw/$f" "$out/flowchart/$(printf %03d "$nf").mmd"
    nf=$((nf + 1))
  else
    cp "$raw/$f" "$out/sequence/$(printf %03d "$ns").mmd"
    ns=$((ns + 1))
  fi
done
echo "flowchart $nf, sequence $ns"
