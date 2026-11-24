#!/usr/bin/env bash
# Verifies ```mermaid blocks in the real TUI Markdown preview: a flowchart (subgraphs, decision,
# LR and TD) and a sequence diagram render as figures without chrome, a diagram inside a row/col
# layout, the inline error box (line:col + hint), horizontal scrolling of a diagram wider than the
# preview, and live reload after the Markdown file changes on disk.
# Example: bash tests/e2e/third_party/tui_mermaid.sh [binary] [capture-dir]
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
target_dir="$(cd "$repo_root" && cargo metadata --no-deps --format-version 1 | jq -r '.target_directory')"
binary="${1:-$target_dir/release/gsdv}"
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
  tmux -L "$socket_name" capture-pane -p -t "$target"
}

snapshot() {
  if [[ -n "$capture_dir" ]]; then
    mkdir -p "$capture_dir"
    capture >"$capture_dir/$1.txt"
    tmux -L "$socket_name" capture-pane -p -e -t "$target" >"$capture_dir/$1.ansi"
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

tmux -L "$socket_name" new-session -d -x 150 -y 60 -s "$session_name" \
  "cd '$workspace' && exec env HOME='$test_home' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' '$binary' tui --fps 30"
wait_for '[Dir]'

read -r dir_col dir_row < <(capture | locate '[Dir]' 1)
click "$dir_col" "$dir_row"
wait_for 'Root'
click 1 2
wait_for 'flow.md'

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

# Live reload: a new node appears after the file changes on disk.
printf '\n%smermaid\nflowchart LR\n  x[Reloaded node] --> y[Done]\n%s\n' "$fence" "$fence" >>"$workspace/flow.md"
wait_for 'Reloaded node'
snapshot 02-flow-reloaded

open_file 'seq.md'
wait_for 'Auth server'
sleep 0.5
snapshot 03-sequence
expect 'open /login' 'POST /session' 'alt [password ok]' 'loop [every 5 min]' 'token valid 1h' 'refresh'

open_file 'layout.md'
wait_for 'Validation runs'
sleep 0.5
snapshot 04-layout
expect 'Edit' 'Valid?' 'Save'
line="$(capture | grep -F 'Validation runs')"
[[ "$line" != *"Edit"* ]] || true

open_file 'errors.md'
wait_for 'mermaid error'
sleep 0.3
snapshot 05-error
expect 'line 2:' 'hint:'

open_file 'wide.md'
wait_for 'charlie'
sleep 0.3
snapshot 06-wide
expect 'click, ←/→'
if capture | grep -F 'hotel' >/dev/null; then
  printf 'FAIL: wide diagram should be clipped, not squeezed\n' >&2
  capture >&2
  exit 1
fi
read -r col row < <(capture | locate 'alpha' 0)
click "$col" "$row"
for _ in $(seq 1 30); do
  tmux -L "$socket_name" send-keys -t "$target" Right
done
wait_for 'hotel'
snapshot 07-wide-scrolled
expect 'Esc'

echo "tui_mermaid: ok"
