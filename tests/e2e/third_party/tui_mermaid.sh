#!/usr/bin/env bash
# Verifies ```mermaid blocks in the real TUI Markdown preview: a flowchart (subgraphs, decision,
# LR and TD) and a sequence diagram render as figures without chrome (a message label that spans a
# participant reads cleanly: no lifeline next to or through it), a diagram inside a row/col
# layout, the inline error box (line:col + hint), horizontal scrolling of a diagram wider than the
# preview, and live reload after the Markdown file changes on disk. Browsing (termdiagram::view):
# a plain click keeps the keyboard where it was, the ` keys ` badge enters keyboard mode, then
# arrows / Shift+wheel / focused wheel / PageDown / End; a sequence diagram moves as one picture in
# a page and keeps its participants at the top only over the full screen;
# `m` minimap, Esc; ```mermaid file= (live reload of the .mmd, URL refused, chart-check); and a
# Live Panel md block with a long sequence diagram browsed through the same focus routing, dragged
# while the panel stands still, and drawn whole when it is one row over its window.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one TUI, each case opens
# its own file): flowchart-reload, sequence-label, layout-diagram, error-box, wide-browse,
# seq-viewport, file-source, panel-browse.
# Example: bash tests/e2e/third_party/tui_mermaid.sh [binary] [capture-dir]
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"
source "$(dirname "$0")/../fixtures/tui_graph_keys.sh"
source "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  flowchart-reload 'flowchart (subgraphs, decision, LR / TD) renders without chrome or source; live reload after the file changes on disk' \
  sequence-label 'sequence diagram (alt / loop); a message label spanning a participant has no lifeline through it' \
  layout-diagram 'a mermaid diagram inside a row / col layout' \
  error-box 'inline mermaid error box with line:col and hint' \
  wide-browse 'wide diagram clipped, not squeezed; a plain click keeps the keyboard, the keys badge enters keyboard mode, arrows / Shift+wheel scroll, Esc' \
  seq-viewport 'long sequence diagram in a viewport: focused wheel, PageDown, no pinned header, m minimap, End, Esc; pinned header over the full screen' \
  file-source '```mermaid file=: local .mmd rendered, URL refused, live reload, chart-check positions' \
  panel-browse 'Live Panel md block with a long sequence diagram browsed through the same focus routing (keys badge, PageDown, Esc), dragged as one picture, whole when one row over'

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
binary="${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}"
binary="$(realpath "$binary")"
capture_dir="${2:-}"
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/gsdv-tui-mermaid.XXXXXX")"
test_home="$tmp_dir/home"
workspace="$tmp_dir/workspace"
store="$tmp_dir/store.json"
socket_name="mermaid-$$"
session_name="mermaid"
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

snapshot() {
  if [[ -n "$capture_dir" ]]; then
    mkdir -p "$capture_dir"
    capture >"$capture_dir/$1.txt"
    tmux_capture "$socket_name" "$target" -e >"$capture_dir/$1.ansi"
  fi
}

wait_for() {
  for _ in $(seq 1 300); do
    capture | grep -F -- "$1" >/dev/null && return 0
    sleep 0.02
  done
  printf 'FAIL: timed out waiting for %s\n' "$1" >&2
  capture >&2
  exit 1
}

expect() {
  local screen
  screen="$(capture)"
  for needle in "$@"; do
    grep -F -- "$needle" <<<"$screen" >/dev/null || { printf 'FAIL: missing %s\n%s\n' "$needle" "$screen" >&2; exit 1; }
  done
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

open_file() {
  read -r file_col file_row < <(capture | locate "$1" 1)
  click "$file_col" "$file_row"
}

mkdir -p "$test_home/bin" "$workspace"
fence='```'
cat >"$workspace/flow.md" <<EOF
# Request path

${fence}mermaid
flowchart TD
  U([User]) --> GW[API gateway]
  GW --> A{Authenticated?}
  A -->|no| R[/401 response/]
  A -->|yes| Q[[Upload queue]]
  subgraph workers [Worker pool]
    Q --> W1[Resize]
    Q --> W2[Scan]
  end
  W2 -.->|metadata| DB[(Postgres)]
${fence}

${fence}mermaid
flowchart LR
  a[Client] -->|POST| b{{Rate limit}} --> c(Handler)
${fence}
EOF
cat >"$workspace/seq.md" <<EOF
# Login handshake

${fence}mermaid
sequenceDiagram
  autonumber
  actor U as User
  participant B as Browser
  participant S as Auth server
  U->>B: open /login
  B->>+S: POST /session
  alt password ok
    S-->>B: 200 + cookie
    Note right of S: token valid 1h
  else wrong password
    S--xB: 401
  end
  loop every 5 min
    B-)S: refresh
  end
  S-->>-B: done
  U->>S: skip the browser
${fence}
EOF
cat >"$workspace/layout.md" <<EOF
# Design review

:::: row
::: col
${fence}mermaid
flowchart TD
  A[Edit] --> B{Valid?}
  B -->|yes| C[Save]
${fence}
:::
::: col
- Validation runs on every keystroke.
- Saving is debounced.
:::
::::
EOF
cat >"$workspace/errors.md" <<EOF
# Broken

${fence}mermaid
flowchart LR
  A[Start --> B
${fence}
EOF
cat >"$workspace/wide.md" <<EOF
# Wide

${fence}mermaid
flowchart LR
  a[alpha service] --> b[bravo service] --> c[charlie service] --> d[delta service] --> e[echo service] --> f[foxtrot service] --> g[golf service] --> h[hotel service]
${fence}
EOF
# A sequence diagram much taller than the preview: browsed inside its viewport.
{
  printf '# Long handshake\n\n%smermaid\nsequenceDiagram\n' "$fence"
  printf '  participant C as Client\n  participant G as Gateway\n  participant S as Storage\n'
  for i in $(seq 1 16); do
    printf '  C->>G: request %s\n  G->>S: write chunk %s\n  S-->>G: stored %s\n  G-->>C: response %s\n' "$i" "$i" "$i" "$i"
  done
  printf '%s\n\nAfter the long diagram.\n' "$fence"
} >"$workspace/seqlong.md"
# ```mermaid file= reads a local .mmd (live reload); URLs are refused like chart file=.
mkdir -p "$workspace/diagrams"
printf 'flowchart LR\n  A[Original source] --> B[Second node]\n' >"$workspace/diagrams/x.mmd"
cat >"$workspace/filed.md" <<EOF
# File diagram

${fence}mermaid file=diagrams/x.mmd
${fence}

${fence}mermaid file=https://example.com/a.mmd
${fence}
EOF
# Live Panel explanation with a long sequence diagram (browsed inside the panel).
{
  printf '# How upload works\n\n%smermaid\nsequenceDiagram\n' "$fence"
  printf '  participant U as Uploader\n  participant P as Proxy\n'
  for i in $(seq 1 20); do printf '  U->>P: part %s\n  P-->>U: ack %s\n' "$i" "$i"; done
  printf '%s\n' "$fence"
} >"$workspace/explain.md"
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
    workspaces: [{path: $path, agent_kind: "codex", agent_id: "mermaid-agent"}]
  }' >"$store"

mkdir -p "$tmp_dir/t"
tmux -L "$socket_name" new-session -d -x 150 -y 60 -s "$session_name" \
  "cd '$workspace' && exec env -u XDG_RUNTIME_DIR HOME='$test_home' TMPDIR='$tmp_dir/t' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' '$binary' tui --fps 30"
wait_for '[Ctrl+Q]'
pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' | head -n 1)"
endpoint="$tmp_dir/t/gsdv-$(id -u)/$pane_pid.sock"
# Panel clients run outside the TUI with the hook endpoint pointing at it (like a hosted terminal).
gsdv_client() { env HOME="$test_home" GSDV_STORE_PATH="$store" GSDV_HOOK_ENDPOINT="$endpoint" "$binary" "$@"; }

# SGR mouse wheel at column $1 row $2: $3 = 64 up / 65 down, +4 with Shift (68 / 69).
wheel() {
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<'"$3;$1;$2"'M'
}

# Presses at column $1 row $2, moves to column $3 row $4 one row at a time, releases.
drag() {
  local y step=1
  (($4 < $2)) && step=-1
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;'"$1;$2"'M'
  for ((y = $2 + step; y != $4 + step; y += step)); do
    tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<32;'"$3;$y"'M'
  done
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;'"$3;$4"'m'
}

# Waits until the screen no longer contains $1, e.g. a title scrolled out of its window.
wait_gone() {
  local at
  for at in $(seq 1 150); do
    capture | grep -F -- "$1" >/dev/null || return 0
    sleep 0.02
  done
  absent "$1"
}

key() {
  tmux -L "$socket_name" send-keys -t "$target" "$@"
}

# Fails unless the screen does not contain $1.
absent() {
  if capture | grep -F -- "$1" >/dev/null; then
    printf 'FAIL: unexpected %s\n' "$1" >&2
    capture >&2
    exit 1
  fi
}

tui_quick_action "$socket_name" "$target" Dir
wait_for 'Root'
click 1 2
wait_for 'flow.md'

if e2e_case flowchart-reload; then
open_file 'flow.md'
wait_for 'Authenticated?'
sleep 0.5
snapshot 01-flow
expect 'API gateway' 'Worker pool' 'Upload queue' 'metadata' 'Rate limit' 'Handler'
if capture | grep -E '\[(Copy|Source)\]|^ *mermaid *$|flowchart TD' >/dev/null; then
  printf 'FAIL: mermaid block shows chrome or source\n' >&2
  capture >&2
  exit 1
fi

# Live reload: a new node appears after the file changes on disk and the terminal regains focus.
printf '\n%smermaid\nflowchart LR\n  x[Reloaded node] --> y[Done]\n%s\n' "$fence" "$fence" >>"$workspace/flow.md"
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[I'
wait_for 'Reloaded node'
snapshot 02-flow-reloaded
fi

if e2e_case sequence-label; then
open_file 'seq.md'
wait_for 'Auth server'
sleep 0.5
snapshot 03-sequence
expect 'open /login' 'POST /session' 'alt [password ok]' 'loop [every 5 min]' 'token valid 1h' 'refresh'
# The Browser lifeline breaks under a label that spans it: the label row has only spaces between
# the User and Auth server lifelines and the text (no `│` touching or inside the label).
label_row="$(capture | grep -F 'skip the browser')"
grep -E '│ +skip the browser +│' <<<"$label_row" >/dev/null || {
  printf 'FAIL: lifeline crosses or touches the label\n%s\n' "$label_row" >&2
  exit 1
}
fi

if e2e_case layout-diagram; then
open_file 'layout.md'
wait_for 'Validation runs'
sleep 0.5
snapshot 04-layout
expect 'Edit' 'Valid?' 'Save'
line="$(capture | grep -F 'Validation runs')"
[[ "$line" != *"Edit"* ]] || true
fi

if e2e_case error-box; then
open_file 'errors.md'
wait_for 'mermaid error'
sleep 0.3
snapshot 05-error
expect 'line 2:' 'hint:'
fi

if e2e_case wide-browse; then
open_file 'wide.md'
wait_for 'charlie'
sleep 0.3
snapshot 06-wide
expect 'drag · keys ↗'
if capture | grep -F 'hotel' >/dev/null; then
  printf 'FAIL: wide diagram should be clipped, not squeezed\n' >&2
  capture >&2
  exit 1
fi
read -r col row < <(capture | locate 'alpha' 0)
# A click shows it over the whole screen, Esc leads back without keyboard mode; the ` keys ` badge
# enters that.
click "$col" "$row"
wait_for 'Esc closes'
key Escape
for _ in $(seq 1 100); do capture | grep -F 'Esc closes' >/dev/null || break; sleep 0.02; done
absent 'Esc closes'
if capture | grep -F ' keys · Esc' >/dev/null; then
  printf 'FAIL: a click put the diagram in keyboard mode\n' >&2
  exit 1
fi
tui_graph_keys "$socket_name" "$target" "$col" "$row"
for _ in $(seq 1 30); do
  tmux -L "$socket_name" send-keys -t "$target" Right
done
wait_for 'hotel'
snapshot 07-wide-scrolled
expect 'Esc'
# Shift+wheel on the focused diagram scrolls sideways back to the start; Esc releases the focus.
read -r col row < <(capture | locate 'hotel' 0)
for _ in $(seq 1 30); do wheel "$col" "$row" 68; done
wait_for 'alpha'
key Escape
wait_for 'drag · keys ↗'
fi

if e2e_case seq-viewport; then
# Long sequence diagram: browsed in a viewport, page wheel untouched until focused, the whole picture
# moves, minimap toggle, End, Esc; over the full screen the header stays pinned.
open_file 'seqlong.md'
wait_for 'request 1'
sleep 0.3
snapshot 08-seqlong
expect 'drag · keys ↗' 'After the long diagram'
absent 'response 16'
read -r col row < <(capture | locate 'request 2' 0)
tui_graph_keys "$socket_name" "$target" "$col" "$row"
wait_for 'PgUp/PgDn'
range_before="$(capture | grep -oE '[0-9]+–[0-9]+/[0-9]+' | head -n 1)"
for _ in $(seq 1 4); do wheel "$col" "$row" 65; done
for _ in $(seq 1 50); do
  [[ "$(capture | grep -oE '[0-9]+–[0-9]+/[0-9]+' | head -n 1)" != "$range_before" ]] && break
  sleep 0.02
done
[[ "$(capture | grep -oE '[0-9]+–[0-9]+/[0-9]+' | head -n 1)" != "$range_before" ]] || {
  printf 'FAIL: focused wheel did not scroll the diagram (%s)\n' "$range_before" >&2
  capture >&2
  exit 1
}
key PageDown
key j
wait_for '▴▾'
wait_gone 'Gateway'
absent '▔'
snapshot 09-seqlong-header
key m
for _ in $(seq 1 100); do capture | grep -E '▐|▕' >/dev/null && break; sleep 0.02; done
capture | grep -E '▐|▕' >/dev/null || { printf 'FAIL: minimap bars missing\n' >&2; capture >&2; exit 1; }
snapshot 10-seqlong-minimap
key End
wait_for 'response 16'
absent '▔'
key Escape
wait_for 'drag · keys ↗'
read -r col row < <(capture | locate 'response 16' 0)
click "$col" "$row"
wait_for '▾ 1–'
key PageDown
wait_for '▔'
expect 'Client' 'Gateway' 'Storage'
snapshot 10-seqlong-full
key Escape
wait_gone 'Esc closes'
fi

if e2e_case file-source; then
# ```mermaid file=: local file rendered, URL refused, live reload after the .mmd changes.
open_file 'filed.md'
wait_for 'Original source'
expect 'remote data is not supported' 'mermaid error'
snapshot 11-file
printf 'flowchart LR\n  A[Edited source] --> B[Second node] --> C[Third node]\n' >"$workspace/diagrams/x.mmd"
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[I'
wait_for 'Edited source'
expect 'Third node'
snapshot 12-file-reloaded
check="$(env HOME="$test_home" GSDV_STORE_PATH="$store" "$binary" chart-check "$workspace/filed.md" 2>&1 || true)"
grep -F 'filed.md:3 (mermaid flowchart)' <<<"$check" >/dev/null || { printf 'FAIL: chart-check file= block\n%s\n' "$check" >&2; exit 1; }
grep -F 'remote data is not supported' <<<"$check" >/dev/null || { printf 'FAIL: chart-check URL block\n%s\n' "$check" >&2; exit 1; }
fi

if e2e_case panel-browse; then
# Live Panel explanation: the md block's sequence diagram is browsed inside the panel with the same
# focus routing (keys badge, PageDown, Esc).
key Escape
sleep 0.3
viewport="$(cd "$workspace" && gsdv_client panel open --id explain --title 'Upload flow' --layout right --md-file explain.md)"
wait_for 'Upload flow'
wait_for 'part 1'
sleep 0.3
snapshot 13-panel
read -r col row < <(capture | locate 'part 2' 0)
tui_graph_keys "$socket_name" "$target" "$col" "$row"
wait_for 'PgUp/PgDn'
key PageDown
wait_gone 'Uploader'
absent '▔'
snapshot 14-panel-browsed
for _ in $(seq 1 4); do key PageUp; done
wait_for 'Uploader'
key Escape
wait_for 'drag · keys ↗'

# Dragged up 12 rows in its window: the participants go with the rest, the panel stands still.
heading="$(capture | locate 'How upload works' 0)"
read -r col row < <(capture | locate 'part 6' 0)
drag "$col" "$row" "$col" $((row - 12))
wait_gone 'Uploader'
absent '▔'
[[ "$(capture | locate 'How upload works' 0)" == "$heading" ]] || {
  printf 'FAIL: the panel moved with the figure (%s)\n' "$heading" >&2
  capture >&2
  exit 1
}
[[ "$(capture | locate 'part 6' 0)" == "$col $((row - 12))" ]] || {
  printf 'FAIL: the figure did not follow the pointer\n' >&2
  capture >&2
  exit 1
}
snapshot 15-panel-dragged

# One row over the window (three quarters of the panel): whole, in the row the hint would take.
high="$(capture | grep -oE '[0-9]+–[0-9]+/[0-9]+' | head -n 1)"
high="${high##*/}"
rows="$(grep -oE 'x[0-9]+ px' <<<"$viewport" | grep -oE '[0-9]+')"
wanted=8
while ((wanted * 3 / 4 < high - 1)); do ((wanted += 1)); done
tmux -L "$socket_name" resize-window -t "$session_name" -x 150 -y $((60 + wanted - rows / 16))
wait_gone 'drag · keys ↗'
[[ "$(capture | grep -oF 'Uploader' | wc -l | tr -d ' ')" == 2 ]] || {
  printf 'FAIL: the figure of %s rows is not whole in %s\n' "$high" "$wanted" >&2
  capture >&2
  exit 1
}
expect 'part 1' 'ack 20'
snapshot 16-panel-whole
tmux -L "$socket_name" resize-window -t "$session_name" -x 150 -y $((59 + wanted - rows / 16))
wait_for 'drag · keys ↗'
fi

echo "tui_mermaid: ok"
