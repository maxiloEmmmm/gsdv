#!/usr/bin/env bash
# Verifies ```chart blocks in the real TUI Markdown preview: rendering, hover tooltip, legend filter,
# click-to-focus + wheel zoom, preview scrolling/clipping, enter animation and inline spec errors.
# Example: bash tests/e2e/third_party/tui_markdown_charts.sh [binary] [capture-dir]
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
target_dir="$(cd "$repo_root" && cargo metadata --no-deps --format-version 1 | jq -r '.target_directory')"
binary="${1:-$target_dir/release/gsdv}"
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
  tmux -L "$socket_name" capture-pane -p -t "$target"
}

# Saves the current screen when a capture directory was given.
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

tmux -L "$socket_name" new-session -d -x 140 -y 48 -s "$session_name" \
  "cd '$workspace' && exec env HOME='$test_home' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' '$binary' tui --fps 30"
wait_for '[Ctrl+Q]'

# Open Dir, select the workspace root, then charts.md.
tui_quick_action "$socket_name" "$target" Dir
wait_for 'Root'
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

# Click the "Strategy" legend item: legendFilter hides its bar and hollows the legend marker.
read -r legend_col legend_row < <(capture | locate '■ Strategy' 2)
click "$legend_col" "$legend_row"
sleep 0.5
snapshot 03-legend
capture | grep -F '○ Strategy' >/dev/null || {
  printf 'FAIL: legend click did not filter Strategy\n' >&2
  capture >&2
  exit 1
}
click "$legend_col" "$legend_row"
sleep 0.3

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

# Click focuses the line chart; then the wheel zooms its x axis instead of scrolling.
capture | grep -F '22.5' >/dev/null || { printf 'FAIL: line chart x axis missing\n' >&2; capture >&2; exit 1; }
click "$line_col" "$line_row"
wait_for 'wheel zoom · ←→ · Esc'
for _ in 1 2 3; do
  wheel 64 "$line_col" "$line_row"
done
sleep 0.5
snapshot 04-zoomed
capture | grep -F 'Charts in Markdown' >/dev/null || { printf 'FAIL: wheel on the focused chart scrolled the preview\n' >&2; capture >&2; exit 1; }
if capture | grep -F '22.5' >/dev/null; then
  printf 'FAIL: wheel on the focused chart did not zoom\n' >&2
  capture >&2
  exit 1
fi
tmux -L "$socket_name" send-keys -t "$target" Escape
sleep 0.3
if capture | grep -F 'wheel zoom · ←→ · Esc' >/dev/null; then
  printf 'FAIL: Esc did not release chart focus\n' >&2
  exit 1
fi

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

printf 'PASS: TUI Markdown charts render, hover, legend filter, focus+wheel zoom, scroll clipping, animation and spec errors\n'
