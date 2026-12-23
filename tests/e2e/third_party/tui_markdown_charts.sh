#!/usr/bin/env bash
# Verifies ```chart blocks in the real TUI Markdown preview: rendering, hover tooltip, legend filter,
# clicks that never take the keyboard, keyboard mode through the ` keys ` badge (wheel zoom, arrows
# move the tooltip, Esc leaves), preview scrolling/clipping, enter animation and inline spec errors;
# and a Live Panel md chart beside the agent terminal whose clicks leave the keys with the terminal.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them): preview-charts (one
# scroll sequence through charts.md), panel-chart (Live Panel chart beside the agent terminal).
# Example: bash tests/e2e/third_party/tui_markdown_charts.sh [binary] [capture-dir]
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"
source "$(dirname "$0")/../fixtures/tui_graph_keys.sh"
source "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  preview-charts 'charts.md in the preview: no chrome or source, hover tooltip, legend filter, plain wheel scrolls, clicks lock the tooltip without the keyboard, keys badge (wheel zoom, arrow tooltip, Esc), scroll clipping, enter animation, inline spec error' \
  panel-chart 'Live Panel md chart beside the agent terminal: clicks keep the keys with the terminal; the keys badge takes chart keys, Esc leaves'

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
binary="${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}"
binary="$(realpath "$binary")"
capture_dir="${2:-}"
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/gsdv-tui-charts.XXXXXX")"
test_home="$tmp_dir/home"
workspace="$tmp_dir/workspace"
store="$tmp_dir/store.json"
socket_name="gsdv-tui-charts-$$"
session_name="charts"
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

# Saves the current screen when a capture directory was given.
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

# Moves the pointer to cell ($1, $2) without pressing.
hover() {
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<35;'"$1;$2"'M'
}

key() {
  tmux -L "$socket_name" send-keys -t "$target" "$@"
}

wait_gone() {
  for _ in $(seq 1 300); do
    capture | grep -F -- "$1" >/dev/null || return 0
    sleep 0.02
  done
  printf 'FAIL: %s did not disappear\n' "$1" >&2
  capture >&2
  exit 1
}

absent() {
  if capture | grep -F -- "$1" >/dev/null; then
    printf 'FAIL: unexpected %s\n' "$1" >&2
    capture >&2
    exit 1
  fi
}

# Wheel: $1 = 64 (up) or 65 (down).
wheel() {
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<'"$1;$2;$3"'M'
}

mkdir -p "$test_home/bin" "$workspace"
cp "$repo_root/docs/charts.md" "$workspace/charts.md"
printf '%s\n' '#!/bin/sh' 'while :; do sleep 1; done' >"$test_home/bin/codex"
chmod +x "$test_home/bin/codex"
jq -n \
  --arg path "$workspace" \
  '{
    active: 0,
    default_agent_kind: "codex",
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: $path, agent_kind: "codex", agent_id: "charts-agent"}]
  }' >"$store"

mkdir -p "$tmp_dir/t"
tmux -L "$socket_name" new-session -d -x 140 -y 48 -s "$session_name" \
  "cd '$workspace' && exec env -u XDG_RUNTIME_DIR HOME='$test_home' TMPDIR='$tmp_dir/t' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' '$binary' tui --fps 30"
wait_for '[Ctrl+Q]'
pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' | head -n 1)"
endpoint="$tmp_dir/t/gsdv-$(id -u)/$pane_pid.sock"
gsdv_client() { env HOME="$test_home" GSDV_STORE_PATH="$store" GSDV_HOOK_ENDPOINT="$endpoint" "$binary" "$@"; }

if e2e_case preview-charts; then
# Open Dir, select the workspace root, then charts.md.
tui_quick_action "$socket_name" "$target" Dir
wait_for 'Root'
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

click 1 2
wait_for 'charts.md'
read -r file_col file_row < <(capture | locate 'charts.md' 1)
click "$file_col" "$file_row"
wait_for 'Game sales'
sleep 1
snapshot 01-open
screen="$(capture)"
if grep -E '\[(Copy|Source)\]' <<<"$screen" >/dev/null; then
  printf 'FAIL: chart block still has header chrome\n%s\n' "$screen" >&2
  exit 1
fi
grep -F 'Shooter' <<<"$screen" >/dev/null || { printf 'FAIL: bar axis labels missing\n%s\n' "$screen" >&2; exit 1; }
if grep -F '"genre"' <<<"$screen" >/dev/null; then
  printf 'FAIL: chart source leaked into the preview\n%s\n' "$screen" >&2
  exit 1
fi

# Hover a bar: the tooltip box with the hovered value appears.
read -r bar_col bar_row < <(capture | locate '██████████████' 3)
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<35;'"$bar_col;$bar_row"'M'
sleep 0.5
snapshot 02-hover
capture | grep -F '╭' >/dev/null || { printf 'FAIL: hover tooltip missing\n' >&2; capture >&2; exit 1; }

# In full screen a click on the "Strategy" legend item (legendFilter) hides its bar and hollows the
# legend marker; the chart in the text stays as it is.
read -r legend_col legend_row < <(capture | locate '■ Strategy' 2)
full "$legend_col" "$legend_row"
read -r legend_col legend_row < <(capture | locate '■ Strategy' 2)
click "$legend_col" "$legend_row"
sleep 0.5
snapshot 03-legend
capture | grep -F '○ Strategy' >/dev/null || {
  printf 'FAIL: legend click did not filter Strategy\n' >&2
  capture >&2
  exit 1
}
leave_full
wait_for '■ Strategy'

# Plain wheel over the unfocused line chart scrolls the preview (down then back up).
read -r line_col line_row < <(capture | locate '━ sin' 0)
line_row=$((line_row + 4))
wheel 65 "$line_col" "$line_row"
sleep 0.3
if capture | grep -F 'Charts in Markdown' >/dev/null; then
  printf 'FAIL: wheel over an unfocused chart did not scroll the preview\n' >&2
  capture >&2
  exit 1
fi
wheel 64 "$line_col" "$line_row"
wait_for 'Charts in Markdown'

# A look at the line chart in full screen does not take the keyboard: no keyboard mode, and the wheel still scrolls the preview.
capture | grep -F '22.5' >/dev/null || { printf 'FAIL: line chart x axis missing\n' >&2; capture >&2; exit 1; }
full "$line_col" "$line_row"
leave_full
absent ' keys · Esc'
wheel 65 "$line_col" "$line_row"
sleep 0.3
if capture | grep -F 'Charts in Markdown' >/dev/null; then
  printf 'FAIL: a click put the chart in keyboard mode (wheel did not scroll the preview)\n' >&2
  capture >&2
  exit 1
fi
wheel 64 "$line_col" "$line_row"
wait_for 'Charts in Markdown'

# The ` keys ` badge enters keyboard mode (hint lists the keys). With the pointer off the chart its
# hover tooltip goes, and → shows the keyboard cursor's tooltip.
tui_graph_keys "$socket_name" "$target" "$line_col" "$line_row"
wait_for 'wheel zoom · ←→↑↓ · Enter'
read -r head_col head_row < <(capture | locate 'Charts in Markdown' 0)
hover "$head_col" "$head_row"
wait_gone '╭'
key Right
wait_for '╭'
snapshot 04-keyboard-tooltip
# The wheel now zooms the x axis instead of scrolling.
for _ in 1 2 3; do
  wheel 64 "$line_col" "$line_row"
done
sleep 0.5
snapshot 04b-zoomed
capture | grep -F 'Charts in Markdown' >/dev/null || { printf 'FAIL: wheel on the focused chart scrolled the preview\n' >&2; capture >&2; exit 1; }
if capture | grep -F '22.5' >/dev/null; then
  printf 'FAIL: wheel on the focused chart did not zoom\n' >&2
  capture >&2
  exit 1
fi
# Esc clears the cursor and the zoom and leaves keyboard mode.
key Escape
wait_gone ' keys · Esc'
wait_for '22.5'
wait_gone '╭'

# Scroll a few rows: the bar chart is clipped at the top and no stale tooltip remains.
for _ in $(seq 1 4); do
  wheel 65 80 20
done
sleep 0.5
snapshot 05-scrolled
if capture | grep -F 'Charts in Markdown' >/dev/null || capture | grep -F '╭' >/dev/null; then
  printf 'FAIL: preview did not scroll or tooltip went stale\n' >&2
  capture >&2
  exit 1
fi

# Scroll to the end: the animated chart starts its enter animation when it appears.
for _ in $(seq 1 40); do
  wheel 65 80 20
done
wait_for 'chart spec error'
sleep 0.4
snapshot 06-animating
early="$(capture)"
sleep 2.5
snapshot 07-end
late="$(capture)"
[[ "$early" != "$late" ]] || { printf 'FAIL: enter animation did not play\n' >&2; exit 1; }
grep -F '✗ invalid JSON' <<<"$late" >/dev/null || { printf 'FAIL: spec error message missing\n' >&2; exit 1; }
grep -F '{"type": "interval"}' <<<"$late" >/dev/null || { printf 'FAIL: plain json code block missing\n' >&2; exit 1; }
fi

if e2e_case panel-chart; then
# Live Panel beside the agent terminal: after a look in full screen the keys are the terminal's (the
# chart keys `+` `-` and → echo there); the badge's keyboard mode takes them (letters still reach
# the terminal), Esc leaves without reaching it.
key Escape
sleep 0.3
fence='```'
cat >"$workspace/sales.md" <<EOF
# Sales

${fence}chart
{"type": "interval", "height": 12, "data": [{"k": "Kiwi", "v": 37}, {"k": "Lime", "v": 52},
 {"k": "Mango", "v": 18}], "encode": {"x": "k", "y": "v"}}
${fence}
EOF
(cd "$workspace" && gsdv_client panel open --id sales --title 'Sales' --layout right --md-file sales.md)
wait_for 'Mango'
sleep 0.5
snapshot 08-panel
read -r kiwi_col kiwi_row < <(capture | locate 'Kiwi' 1)
full "$kiwi_col" "$((kiwi_row - 2))"
leave_full
absent ' keys · Esc'
key -l 'x+-x'
key Right
wait_for 'x+-x^[[C'
snapshot 09-panel-clicked
tui_graph_keys "$socket_name" "$target" "$kiwi_col" "$((kiwi_row - 2))"
key -l 'q+-q'
key Right
key Escape
wait_gone ' keys · Esc'
key -l 'zdonez'
wait_for 'x+-x^[[Cqqzdonez'
snapshot 10-panel-done
fi

printf 'PASS: TUI Markdown charts render, hover, legend filter, clicks keep the keyboard, keys badge (wheel zoom, keyboard tooltip, Esc), scroll clipping, animation, spec errors and a Live Panel chart beside the agent\n'
