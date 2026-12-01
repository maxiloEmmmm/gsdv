#!/usr/bin/env bash
# Regenerate the G6 option corpus (not in git): site demo options and G6 SVG-snapshot options.
# Output goes to $GSDV_G6_WORK (default ~/.cache/gsdv-work/g6; macOS cleans /tmp, do not use it).
# A step whose output already exists is skipped; once a step really runs, every later selected step
# reruns too (its input changed).
#
#   regen.sh                  fill in missing steps (nothing to do when everything is cached)
#   regen.sh --force          redo everything
#   regen.sh --force resolve  redo resolve and what follows it (inventory)
set -euo pipefail

usage() {
  cat <<'EOF'
usage: regen.sh [--force] [step ...]

Generates the G6 corpus into $GSDV_G6_WORK (default ~/.cache/gsdv-work/g6). Steps with existing
output are skipped; after a step runs, every later selected step reruns. --force <step>: redo that step
and every step after it (--force alone = all).

steps (in order):
  clone      shallow clone of G6 into G6/, pinned at $G6_COMMIT
             (default deb6698f64fad527071a21bf4b51fd4ba40a243a, @antv/g6 5.1.1)
  deps       npm deps (@antv/g6@5.1.1, esbuild, acorn) into harness/
  site       run.mjs site: capture site demo options      -> harness/site-raw/
  tests      run.mjs tests: run G6 spec files, capture     -> harness/tests-raw/
  resolve    resolve.mjs: callbacks -> expressions          -> site/, site-unsupported.json,
                                                               tests/, tests/index.tsv
  inventory  inventory.mjs                                  -> inventory.txt

Tool sources (g6-examples/*.mjs, mocks/, package.json, and convert.mjs / jsfree.mjs from
crates/termchart/tools/g2-examples) are synced into harness/ on every invocation; a source change
does not rerun anything by itself, use --force <step>. Needs git, node, npm; no browser.
EOF
}

TOOLS=$(cd "$(dirname "$0")" && pwd)
G2TOOLS="$TOOLS/../../../termchart/tools/g2-examples"
G6W=${GSDV_G6_WORK:-$HOME/.cache/gsdv-work/g6}
G6_COMMIT=${G6_COMMIT:-deb6698f64fad527071a21bf4b51fd4ba40a243a}
ALL=(clone deps site tests resolve inventory)

force=0
selected=()
for a in "$@"; do
  case "$a" in
    -h | --help) usage; exit 0 ;;
    --force) force=1 ;;
    *)
      [[ " ${ALL[*]} " == *" $a "* ]] || { echo "unknown step: $a" >&2; usage >&2; exit 2; }
      selected+=("$a")
      ;;
  esac
done
if [ ${#selected[@]} -eq 0 ]; then
  selected=("${ALL[@]}")
elif [ "$force" = 1 ]; then
  # --force <step>: that step and every step after it (their input changes).
  for i in "${!ALL[@]}"; do
    [[ " ${selected[*]} " == *" ${ALL[$i]} "* ]] && { selected=("${ALL[@]:$i}"); break; }
  done
fi

mkdir -p "$G6W"
ran=0

has_json() { [ -d "$1" ] && [ -n "$(find "$1" -maxdepth 1 -name '*.json' -print -quit)" ]; }

# want <step> <output exists: 1|0>: returns 0 when the step must run.
want() {
  local step=$1 done=$2
  [[ " ${selected[*]} " == *" $step "* ]] || return 1
  if [ "$force" = 1 ] || [ "$ran" = 1 ] || [ "$done" != 1 ]; then
    echo "== $step"
    ran=1
    return 0
  fi
  echo "== $step: output exists, skipped"
  return 1
}
exists() { if "$@"; then echo 1; else echo 0; fi; }

clone_ok() { [ "$(git -C "$G6W/G6" rev-parse HEAD 2>/dev/null)" = "$G6_COMMIT" ]; }
if want clone "$(exists clone_ok)"; then
  if [ ! -d "$G6W/G6/.git" ]; then
    rm -rf "$G6W/G6"
    git init -q "$G6W/G6"
    git -C "$G6W/G6" remote add origin https://github.com/antvis/G6
  fi
  git -C "$G6W/G6" fetch -q --depth 1 origin "$G6_COMMIT"
  git -C "$G6W/G6" -c advice.detachedHead=false checkout -q "$G6_COMMIT"
fi

# Tool copy: node scripts resolve node_modules and their siblings relative to themselves.
mkdir -p "$G6W/harness/mocks"
sync() { cmp -s "$1" "$2" || { cp "$1" "$2"; echo "   synced $(basename "$1")"; }; }
for f in "$TOOLS"/*.mjs "$TOOLS/package.json" "$G2TOOLS/convert.mjs" "$G2TOOLS/jsfree.mjs"; do
  sync "$f" "$G6W/harness/$(basename "$f")"
done
for f in "$TOOLS"/mocks/*; do sync "$f" "$G6W/harness/mocks/$(basename "$f")"; done

deps_ok() { [ -f "$G6W/harness/node_modules/@antv/g6/package.json" ] && [ -d "$G6W/harness/node_modules/esbuild" ]; }
if want deps "$(exists deps_ok)"; then
  (cd "$G6W/harness" && npm install --no-audit --no-fund --ignore-scripts)
fi

run_capture() {
  rm -rf "$G6W/harness/$1-raw" "$G6W/harness/build/$1"
  (cd "$G6W/harness" && WORK="$G6W/harness" G6_REPO="$G6W/G6" node run.mjs "$1")
}
if want site "$(exists has_json "$G6W/harness/site-raw")"; then run_capture site; fi
if want tests "$(exists has_json "$G6W/harness/tests-raw")"; then run_capture tests; fi

if want resolve "$(exists test -s "$G6W/tests/index.tsv")"; then
  rm -rf "$G6W/site" "$G6W/tests"
  (cd "$G6W/harness" && WORK="$G6W/harness" OUT="$G6W" G6_REPO="$G6W/G6" node resolve.mjs)
fi

if want inventory "$(exists test -s "$G6W/inventory.txt")"; then
  (cd "$G6W/harness" && OUT="$G6W" node inventory.mjs) > "$G6W/inventory.txt"
fi

count() { find "$1" -name '*.json' 2>/dev/null | wc -l | tr -d ' '; }
status() { [ -f "$G6W/tests/index.tsv" ] && awk -F'\t' -v s="$1" 'NR > 1 && $4 == s' "$G6W/tests/index.tsv" | wc -l | tr -d ' ' || echo 0; }
cat <<EOF

G6 commit        $(git -C "$G6W/G6" rev-parse HEAD 2>/dev/null || echo '?')
site options     $G6W/site  ($(count "$G6W/site") files)
  failures       $G6W/site-unsupported.json
test options     $G6W/tests  ($(count "$G6W/tests") files; initial $(status initial), mutated $(status mutated), no-demo $(status no-demo), failed $(status failed))
  index          $G6W/tests/index.tsv
inventory        $G6W/inventory.txt
EOF
