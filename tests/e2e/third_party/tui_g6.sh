#!/usr/bin/env bash
# Verifies ```g6 blocks in the real TUI Markdown preview: a dagre service map with the static
# plugins drawn into the figure (title + subtitle, legend by a data field, hull label) and no
# chrome or source; interaction through termdiagram::interact (hover highlights, click selects,
# a second click on the same cell folds a tree node); G6 legend interaction (hover an item: its
# category active, the other items dim; `trigger: click`: an item toggles its category selected,
# also from the keyboard); clicking a graph never takes the keyboard, only the ` keys ` badge enters
# keyboard mode (Tab / `c` / Esc); the inline error box with line:col; a graph wider than the
# preview browsed in place; the G6 minimap plugin turning the terminal minimap on; ```g6 file=
# (live reload, chart-check with positioned warnings); and a Live Panel md block with a graph
# whose clicks leave the keys with the agent terminal.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one TUI, each case opens
# its own file): service-map, tree-fold, legend-click, error-box, wide-browse, minimap-plugin,
# file-source, panel-keys.
# Example: bash tests/e2e/third_party/tui_g6.sh [binary] [capture-dir]
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"
source "$(dirname "$0")/../fixtures/tui_graph_keys.sh"
source "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  service-map 'dagre service map with title / subtitle / legend / hull label, no chrome; hover highlights neighbours, click selects without taking keys, keys badge, legend hover dims others' \
  tree-fold 'indented tree: a second click on the same cell folds (+2) / unfolds; keyboard mode Tab / Shift+Tab and c fold' \
  legend-click 'legend trigger: click toggles a category selected; keyboard Tab / Space on legend items' \
  error-box 'inline g6 error box with line:col (invalid JSON)' \
  wide-browse 'graph wider than the preview browsed in place; minimap off until m; a plain click does not take arrows' \
  minimap-plugin 'G6 minimap plugin turns the terminal minimap on (maskStyle border color); m hides it; a minimap click only moves the view' \
  file-source '```g6 file=: rendered from JSON, live reload on focus-in, chart-check positioned warnings' \
  panel-keys 'Live Panel md block graph: clicks select but keys stay with the agent terminal; the badge keyboard mode takes them'

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
binary="${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}"
binary="$(realpath "$binary")"
capture_dir="${2:-}"
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/gsdv-tui-g6.XXXXXX")"
test_home="$tmp_dir/home"
workspace="$tmp_dir/workspace"
store="$tmp_dir/store.json"
socket_name="g6-$$"
session_name="g6"
target="$session_name:0.0"

# Stops only this test's isolated tmux server and process tree.
cleanup() {
  pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' 2>/dev/null | head -n 1 || true)"
  if [[ -n "$pane_pid" ]]; then
    pkill -TERM -P "$pane_pid" 2>/dev/null || true
    kill "$pane_pid" 2>/dev/null || true
  fi
  tmux -L "$socket_name" kill-server >/dev/null 2>&1 || true
  find "$tmp_dir" -depth -delete
}
trap cleanup EXIT

capture() {
  tmux_capture "$socket_name" "$target"
}

capture_ansi() {
  tmux_capture "$socket_name" "$target" -e
}

snapshot() {
  if [[ -n "$capture_dir" ]]; then
    mkdir -p "$capture_dir"
    capture >"$capture_dir/$1.txt"
    capture_ansi >"$capture_dir/$1.ansi"
  fi
}

wait_for() {
  for _ in $(seq 1 400); do
    capture | grep -F -- "$1" >/dev/null && return 0
    sleep 0.02
  done
  printf 'FAIL: timed out waiting for %s\n' "$1" >&2
  capture >&2
  exit 1
}

wait_gone() {
  for _ in $(seq 1 400); do
    capture | grep -F -- "$1" >/dev/null || return 0
    sleep 0.02
  done
  printf 'FAIL: %s did not disappear\n' "$1" >&2
  capture >&2
  exit 1
}

# Waits until the colored screen contains the SGR fragment $1 (a style the graph decorates with).
wait_style() {
  for _ in $(seq 1 400); do
    capture_ansi | grep -F -- "$1" >/dev/null && return 0
    sleep 0.02
  done
  printf 'FAIL: timed out waiting for style %q\n' "$1" >&2
  capture_ansi | head -n 40 >&2
  exit 1
}

expect() {
  local screen
  screen="$(capture)"
  for needle in "$@"; do
    grep -F -- "$needle" <<<"$screen" >/dev/null || { printf 'FAIL: missing %s\n%s\n' "$needle" "$screen" >&2; exit 1; }
  done
}

absent() {
  if capture | grep -F -- "$1" >/dev/null; then
    printf 'FAIL: unexpected %s\n' "$1" >&2
    capture >&2
    exit 1
  fi
}

# Waits until the colored row showing $1 (plain text) carries the SGR fragment $2.
wait_row_style() {
  local plain colored row
  for _ in $(seq 1 400); do
    plain="$(capture)"
    colored="$(capture_ansi)"
    row="$(grep -n -F -- "$1" <<<"$plain" | head -n 1 | cut -d: -f1)"
    if [[ -n "$row" ]] && sed -n "${row}p" <<<"$colored" | grep -F -- "$2" >/dev/null; then
      return 0
    fi
    sleep 0.02
  done
  printf 'FAIL: row with %s never had style %q\n' "$1" "$2" >&2
  capture_ansi | head -n 40 >&2
  exit 1
}

# Waits until no colored row carries the SGR fragment $1.
wait_no_style() {
  for _ in $(seq 1 400); do
    capture_ansi | grep -F -- "$1" >/dev/null || return 0
    sleep 0.02
  done
  printf 'FAIL: style %q stayed\n' "$1" >&2
  capture_ansi | head -n 40 >&2
  exit 1
}

# Enters the keyboard mode of the graph under cell ($1, $2) through its ` keys ` badge.
graph_keys() {
  tui_graph_keys "$socket_name" "$target" "$1" "$2"
}

# Prints "column row" (1-based display cells, for SGR mouse) of the first match of $1, column + $2.
locate() {
  python3 -c '
import sys, unicodedata
needle, offset = sys.argv[1], int(sys.argv[2])
for row, line in enumerate(sys.stdin.read().split("\n"), 1):
    index = line.find(needle)
    if index >= 0:
        col = sum(2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in line[:index])
        print(col + 1 + offset, row)
        break
' "$1" "$2"
}

click() {
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;'"$1;$2"'M'
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;'"$1;$2"'m'
}

# SGR mouse move without buttons (hover).
hover() {
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<35;'"$1;$2"'M'
}

key() {
  tmux -L "$socket_name" send-keys -t "$target" "$@"
}

open_file() {
  read -r file_col file_row < <(capture | locate "$1" 1)
  click "$file_col" "$file_row"
}

mkdir -p "$test_home/bin" "$workspace/graphs"
fence='```'
cat >"$workspace/graph.md" <<EOF
# Services

${fence}g6
{
  "data": {
    "nodes": [
      {"id": "gateway", "data": {"team": "edge"}},
      {"id": "auth", "data": {"team": "core"}},
      {"id": "orders", "data": {"team": "core"}},
      {"id": "billing", "data": {"team": "payments"}},
      {"id": "ledger", "data": {"team": "payments"}}
    ],
    "edges": [
      {"source": "gateway", "target": "auth"},
      {"source": "gateway", "target": "orders"},
      {"source": "orders", "target": "billing"},
      {"source": "billing", "target": "ledger"}
    ]
  },
  "node": {"style": {"labelText": {"expr": "d.id"}}, "palette": {"field": "team"}},
  "layout": {"type": "dagre", "rankdir": "LR"},
  "plugins": [
    {"type": "title", "title": "Service map", "subtitle": "owners by team"},
    {"type": "legend"},
    {"type": "hull", "members": ["billing", "ledger"], "labelText": "money path"}
  ]
}
${fence}

After the graph.
EOF
cat >"$workspace/tree.md" <<EOF
# Modules

${fence}g6
{
  "data": {
    "id": "app",
    "children": [
      {"id": "ui", "children": [{"id": "panels"}, {"id": "editor"}]},
      {"id": "core", "children": [{"id": "store"}, {"id": "events"}]}
    ]
  },
  "node": {"style": {"labelText": {"expr": "d.id"}, "labelPlacement": "right"}},
  "edge": {"type": "polyline"},
  "layout": {"type": "indented", "direction": "LR", "indent": 60, "getHeight": {"expr": "16"}, "getWidth": {"expr": "16"}}
}
${fence}
EOF
cat >"$workspace/errors.md" <<EOF
# Broken

${fence}g6
{
  "data": {"nodes": [{"id": "a"}]},
  "layout": {"type": "grid",}
}
${fence}
EOF
{
  printf '# Wide\n\n%sg6\n{"data": {"nodes": [' "$fence"
  for i in $(seq 1 24); do
    [[ $i -gt 1 ]] && printf ', '
    printf '{"id": "service-%02d"}' "$i"
  done
  printf ']}, "node": {"style": {"labelText": {"expr": "d.id"}}}, "layout": {"type": "grid", "rows": 1}, "width": 2600}\n%s\n' "$fence"
} >"$workspace/wide.md"
# The same wide graph with the G6 minimap plugin (red mask border).
sed 's|"width": 2600}|"width": 2600, "plugins": [{"type": "minimap", "maskStyle": {"border": "1px solid #ff0000"}}]}|' \
  "$workspace/wide.md" >"$workspace/minimap.md"
cat >"$workspace/graphs/deps.json" <<'EOF'
{"data": {"nodes": [{"id": "parser"}, {"id": "layout"}], "edges": [{"source": "parser", "target": "layout"}]},
 "node": {"style": {"labelText": {"expr": "d.id"}}}, "layout": {"type": "dagre", "rankdir": "LR"}}
EOF
cat >"$workspace/filed.md" <<EOF
# File graph

${fence}g6 file=graphs/deps.json
${fence}

${fence}g6
{
  "data": {"nodes": [{"id": "a"}]},
  "nodez": [],
  "plugins": ["fisheye"]
}
${fence}
EOF
cat >"$workspace/explain.md" <<EOF
# Ownership

${fence}g6
{"data": {"nodes": [{"id": "panel-api", "data": {"t": "a"}}, {"id": "panel-ui", "data": {"t": "b"}}],
 "edges": [{"source": "panel-api", "target": "panel-ui"}]},
 "node": {"style": {"labelText": {"expr": "d.id"}}, "palette": {"field": "t"}},
 "layout": {"type": "dagre", "rankdir": "LR"}}
${fence}
EOF
cat >"$workspace/legend.md" <<EOF
# Tiers

${fence}g6
{"data": {"nodes": [{"id": "gateway", "data": {"tier": "api"}}, {"id": "postgres", "data": {"tier": "db"}},
   {"id": "redis", "data": {"tier": "db"}}],
 "edges": [{"source": "gateway", "target": "postgres"}, {"source": "gateway", "target": "redis"}]},
 "node": {"style": {"labelText": {"expr": "d.id"}}, "palette": {"field": "tier"}},
 "layout": {"type": "dagre", "rankdir": "LR"},
 "plugins": [{"type": "legend", "trigger": "click"}]}
${fence}
EOF
for agent in codex claude; do
  printf '%s\n' '#!/bin/sh' 'while :; do sleep 1; done' >"$test_home/bin/$agent"
  chmod +x "$test_home/bin/$agent"
done
jq -n \
  --arg path "$workspace" \
  '{
    active: 0,
    default_agent_kind: "codex",
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: $path, agent_kind: "codex", agent_id: "g6-agent"}]
  }' >"$store"

mkdir -p "$tmp_dir/t"
tmux -L "$socket_name" new-session -d -x 150 -y 60 -s "$session_name" \
  "cd '$workspace' && exec env -u XDG_RUNTIME_DIR HOME='$test_home' TMPDIR='$tmp_dir/t' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' '$binary' tui --fps 30"
wait_for '[Ctrl+Q]'
pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' | head -n 1)"
endpoint="$tmp_dir/t/gsdv-$(id -u)/$pane_pid.sock"
gsdv_client() { env HOME="$test_home" GSDV_STORE_PATH="$store" GSDV_HOOK_ENDPOINT="$endpoint" "$binary" "$@"; }

tui_quick_action "$socket_name" "$target" Dir
# A click on a figure in a text or panel shows it over the whole screen; Esc leads back.
# Example: full 40 12; …; leave_full.
full() {
  click "$1" "$2"
  wait_for 'Esc closes'
  sleep 0.4
}
leave_full() {
  key Escape
  wait_gone 'Esc closes'
}

wait_for 'Root'
click 1 2
wait_for 'graph.md'

if e2e_case service-map; then
# Service map: title, subtitle, node labels, legend entries and the hull label are in the figure;
# no block chrome or JSON source.
open_file 'graph.md'
wait_for 'Service map'
sleep 0.5
snapshot 01-graph
expect 'owners by team' 'gateway' 'orders' 'ledger' '● edge' '● core' '● payments' 'money path' 'After the graph.'
if capture | grep -E '\[(Copy|Source)\]|"data"|labelText|^ *g6 *$' >/dev/null; then
  printf 'FAIL: g6 block shows chrome or source\n' >&2
  capture >&2
  exit 1
fi

# Hover a node: it and its neighbours turn bold accent blue (#2563EB).
read -r col row < <(capture | locate 'orders' 0)
hover "$col" "$((row - 1))"
wait_style '38;2;37;99;235'
snapshot 02-graph-hover
# Full screen: a click on a node selects it (light blue background, #DBEAFE); one Esc leads back to
# the text, where nothing is selected.
full "$col" "$((row - 1))"
absent 'After the graph.'
read -r ncol nrow < <(capture | locate 'orders' 0)
click "$ncol" "$((nrow - 1))"
wait_style '48;2;219;234;254'
snapshot 03-graph-selected
leave_full
wait_for 'After the graph.'
wait_no_style '48;2;219;234;254'
# The badge enters keyboard mode, Esc leaves it.
graph_keys "$col" "$((row - 1))"
key Escape
wait_gone ' keys · Esc'

# Legend (default `trigger: hover`): hovering an item makes its category active (accent) and dims
# the other items; moving off restores them.
read -r col row < <(capture | locate '● core' 2)
hover "$col" "$row"
wait_row_style 'auth' '38;2;37;99;235'
wait_row_style '● edge' $'\e[2m'
snapshot 03b-legend-hover
read -r hcol hrow < <(capture | locate 'Services' 0)
hover "$hcol" "$hrow"
wait_no_style '38;2;37;99;235'
fi

if e2e_case tree-fold; then
# Indented tree, in full screen: clicking a node twice on the same cell folds its subtree (`+2`
# marker), the same again unfolds it; Tab / Shift+Tab move the cursor and `c` folds its node.
open_file 'tree.md'
wait_for 'panels'
sleep 0.4
snapshot 04-tree
expect 'app' 'ui' 'editor' 'core' 'store' 'events'
read -r col row < <(capture | locate ' ui' 1)
full "$((col - 2))" "$row"
read -r col row < <(capture | locate ' ui' 1)
for _ in 1 2; do click "$((col - 2))" "$row"; done
# Folding animates (children collapse into `ui`): wait for the end state, not the first frame.
wait_gone 'panels'
wait_gone 'editor'
wait_for '+2'
expect 'core' 'store'
snapshot 05-tree-folded
# The smaller graph stands in the middle again: the node is elsewhere.
sleep 0.4
read -r col row < <(capture | locate '+2' 0)
for _ in 1 2; do click "$col" "$row"; done
wait_for 'panels'
expect 'editor'
# The click left the keyboard cursor on `ui` (kept across the relayout by element id). Shift+Tab
# moves it to the root, `c` folds everything under it, `c` again unfolds.
key BTab
key c
wait_gone 'store'
wait_for '+6'
snapshot 06-tree-root-folded
key c
wait_for 'store'
leave_full
snapshot 07-tree-unfolded
fi

if e2e_case legend-click; then
# Legend with `trigger: click`, in full screen: clicking an item selects its category and dims the
# other items, a second click toggles it back. The clicks left the keyboard cursor on `api`: Tab
# moves it to the next legend item (`db`) and Space clicks it.
open_file 'legend.md'
wait_for '● api'
sleep 0.4
read -r col row < <(capture | locate '● api' 2)
full "$col" "$row"
read -r col row < <(capture | locate '● api' 2)
click "$col" "$row"
wait_row_style 'gateway' '48;2;219;234;254'
wait_row_style '● db' $'\e[2m'
snapshot 07b-legend-click
click "$col" "$row"
wait_no_style '48;2;219;234;254'
key Tab
key Space
wait_row_style 'postgres' '48;2;219;234;254'
wait_row_style '● api' $'\e[2m'
snapshot 07c-legend-keyboard
leave_full
wait_no_style '48;2;219;234;254'
fi

if e2e_case error-box; then
open_file 'errors.md'
wait_for 'g6 error'
sleep 0.2
snapshot 08-error
expect 'line 3:' 'invalid JSON'
fi

if e2e_case wide-browse; then
open_file 'wide.md'
wait_for 'service-01'
sleep 0.3
snapshot 09-wide
expect 'drag · keys ↗'
absent 'service-24'
# Without the minimap plugin the terminal minimap is off until `m`.
absent '▄'
read -r col row < <(capture | locate 'service-01' 0)
# A look at it in full screen does not take the keyboard: arrows do not browse.
full "$col" "$row"
leave_full
for _ in $(seq 1 10); do key Right; done
sleep 0.4
absent 'service-24'
graph_keys "$col" "$row"
for _ in $(seq 1 40); do key Right; done
wait_for 'service-24'
snapshot 10-wide-browsed
key Escape
wait_gone ' keys · Esc'
fi

if e2e_case minimap-plugin; then
# G6 `minimap` plugin: the terminal minimap is on without pressing `m` (a one-row graph gets its
# scrollbar form), its visible-region mark in the maskStyle border color; `m` hides it.
open_file 'minimap.md'
wait_for 'service-01'
wait_style '38;2;255;0;0'
expect '▄'
snapshot 10b-minimap
# A click on the minimap only moves the view; it does not select the element under it.
read -r col row < <(capture | locate '▄' 0)
click "$col" "$row"
sleep 0.4
absent 'Esc closes'
if capture_ansi | grep -F '48;2;219;234;254' >/dev/null; then
  printf 'FAIL: a click on the minimap selected an element\n' >&2
  capture >&2
  exit 1
fi
read -r col row < <(capture | locate 'service-01' 0)
graph_keys "$col" "$row"
key m
wait_no_style '38;2;255;0;0'
absent '▄'
key Escape
wait_gone ' keys · Esc'
fi

if e2e_case file-source; then
# ```g6 file=: rendered from the JSON file, reloaded after it changes; chart-check reports the
# second block's unknown option and unsupported plugin at their lines.
open_file 'filed.md'
wait_for 'parser'
expect 'layout'
snapshot 11-file
cat >"$workspace/graphs/deps.json" <<'EOF'
{"data": {"nodes": [{"id": "parser"}, {"id": "checker"}, {"id": "layout"}],
 "edges": [{"source": "parser", "target": "checker"}, {"source": "checker", "target": "layout"}]},
 "node": {"style": {"labelText": {"expr": "d.id"}}}, "layout": {"type": "dagre", "rankdir": "LR"}}
EOF
# File checks run on explicit moments (focus returning, …), not while idle: report focus-in.
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[I'
wait_for 'checker'
snapshot 12-file-reloaded
check="$(env HOME="$test_home" GSDV_STORE_PATH="$store" "$binary" chart-check "$workspace/filed.md" 2>&1 || true)"
grep -F 'filed.md:3 (g6)' <<<"$check" >/dev/null || { printf 'FAIL: chart-check file= block\n%s\n' "$check" >&2; exit 1; }
grep -F 'line 9, column 3: unknown option `nodez`' <<<"$check" >/dev/null || { printf 'FAIL: chart-check position of unknown option\n%s\n' "$check" >&2; exit 1; }
grep -F 'line 10, column 15: plugin `fisheye` is not supported' <<<"$check" >/dev/null || { printf 'FAIL: chart-check position of plugin\n%s\n' "$check" >&2; exit 1; }
if [[ -n "$capture_dir" ]]; then printf '%s\n' "$check" >"$capture_dir/13-chart-check.txt"; fi
fi

if e2e_case panel-keys; then
# Live Panel beside the agent terminal: after a look in full screen the keys are the terminal's
# (graph keys `j` `k` `c` `m` Tab echo there); the badge's keyboard mode takes them.
key Escape
sleep 0.3
(cd "$workspace" && gsdv_client panel open --id owners --title 'Owners' --layout right --md-file explain.md)
wait_for 'Owners'
wait_for 'panel-api'
sleep 0.3
snapshot 14-panel
read -r col row < <(capture | locate 'panel-ui' 0)
full "$col" "$((row - 1))"
leave_full
key -l 'xjkcmx'
wait_for 'xjkcmx'
snapshot 15-panel-selected
graph_keys "$col" "$((row - 1))"
key -l 'qjcq'
key Escape
wait_gone ' keys · Esc'
wait_no_style '48;2;219;234;254'
absent 'qjcq'
key -l 'zdonez'
wait_for 'zdonez'
fi

echo "tui_g6: ok"
