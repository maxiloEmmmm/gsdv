#!/usr/bin/env bash
# Verifies ```chart blocks that reference external files in the real TUI Markdown preview:
# `file=` specs (.json and .json5, reused with a merged body), fetch CSV / JSON data, live reload
# after a data / spec file changes, and inline errors for a missing file and a path escape.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one TUI): report-files
# (render, live reload, scroll), file-errors.
# Example: bash tests/e2e/third_party/tui_chart_files.sh [binary] [capture-dir]
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"
source "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  report-files 'file= specs (.json / .json5, merged body) and fetched CSV / JSON data render without chrome; live reload after a data / spec file changes (focus-in); scroll to more charts' \
  file-errors 'inline chart errors name the file: missing file, path outside the allowed directory'

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
binary="${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}"
binary="$(realpath "$binary")"
capture_dir="${2:-}"
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/gsdv-tui-chartref.XXXXXX")"
test_home="$tmp_dir/home"
workspace="$tmp_dir/workspace"
store="$tmp_dir/store.json"
socket_name="chartref-$$"
session_name="chartref"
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

open_file() {
  read -r file_col file_row < <(capture | locate "$1" 1)
  click "$file_col" "$file_row"
}

mkdir -p "$test_home/bin" "$workspace"
cp -R "$repo_root/examples/charts/." "$workspace/"
printf 'outside\n' >"$tmp_dir/secret.json"
fence='```'
printf '# Broken refs\n\n%schart file=charts/missing.json\n%s\n\n%schart file=../secret.json\n%s\n' \
  "$fence" "$fence" "$fence" "$fence" >"$workspace/errors.md"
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
    workspaces: [{path: $path, agent_kind: "codex", agent_id: "chartref-agent"}]
  }' >"$store"

tmux -L "$socket_name" new-session -d -x 150 -y 60 -s "$session_name" \
  "cd '$workspace' && exec env HOME='$test_home' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' '$binary' tui --fps 30"
wait_for '[Ctrl+Q]'

tui_quick_action "$socket_name" "$target" Dir
wait_for 'Root'
click 1 2
wait_for 'report.md'
if e2e_case report-files; then
open_file 'report.md'
wait_for 'API latency (ms)'
sleep 1
snapshot 01-report
screen="$(capture)"
if grep -E '\[(Copy|Source)\]|chart  charts/' <<<"$screen" >/dev/null; then
  printf 'FAIL: chart block still has header chrome\n%s\n' "$screen" >&2
  exit 1
fi
for needle in '━ p99' 'p95 only'; do
  grep -F -- "$needle" <<<"$screen" >/dev/null || { printf 'FAIL: missing %s\n%s\n' "$needle" "$screen" >&2; exit 1; }
done

# Live reload: a new spec title and new data rows show up without touching report.md, once the
# terminal regains focus (nothing watches the disk).
python3 - "$workspace" <<'EOF'
import json, sys
root = sys.argv[1]
path = f"{root}/charts/latency.json"
spec = json.load(open(path))
spec["title"] = "API latency v2"
json.dump(spec, open(path, "w"))
with open(f"{root}/data/latency.csv", "a") as f:
    f.write("2026-11-29,90,400,900\n")
EOF
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[I'
wait_for 'API latency v2'
sleep 1
snapshot 02-reloaded
capture | grep -F '400' >/dev/null || { printf 'FAIL: reloaded data missing\n' >&2; capture >&2; exit 1; }

# Scroll (wheel over the prose at the top of the preview) to the throughput and scatter charts.
read -r col row < <(capture | locate 'Edit any of those files' 0)
for _ in $(seq 1 20); do
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<65;'"$col;$row"'M'
  sleep 0.05
done
wait_for 'p95 vs p50 (ms)'
sleep 1
snapshot 03-throughput
fi

if e2e_case file-errors; then
# Inline errors name the file and the reason (after report-files, leave its Markdown view first).
if e2e_case report-files; then
  read -r exit_col exit_row < <(capture | locate '[Exit Markdown]' 1)
  click "$exit_col" "$exit_row"
fi
wait_for 'errors.md'
open_file 'errors.md'
wait_for 'chart error · charts/missing.json'
wait_for 'charts/missing.json: file not found'
wait_for 'outside the allowed directory'
snapshot 04-errors
fi
printf 'PASS: tui chart files\n'
