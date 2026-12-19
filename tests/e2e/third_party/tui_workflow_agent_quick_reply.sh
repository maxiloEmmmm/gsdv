#!/usr/bin/env bash
# The Workflow page's agent area in the TUI has the quick-reply strip (`agent_quick_replies`,
# default "ok · next") on its bottom row, as the Agents page and the NMK view do; a chip types its
# reply and Enter into that Workflow Agent. Private tmux server, isolated HOME / GSDV_STORE_PATH,
# a stub codex that records its input.
#
# Proves (prints PASS): after Workflow -> core -> alpha -> right-click "First step" -> Agent... ->
# Enter, the workbench's last row reads "ok · next" under the agent's pane, and clicking "next"
# makes the agent read the line "next".
# Example: bash tests/e2e/third_party/tui_workflow_agent_quick_reply.sh [gsdv binary]
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
binary="${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}"
binary="$(realpath "$binary")"
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/gsdv-tui-wf-qr.XXXXXX")"
test_home="$tmp_dir/home"
workspace="$tmp_dir/workspace"
store="$tmp_dir/store.json"
agent_input="$tmp_dir/agent-input.txt"
socket_name="gsdv-tui-wf-qr-$$"
session_name="wf-qr"
target="$session_name:0.0"

# Stops only this test's isolated tmux server and process tree.
cleanup() {
  pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' 2>/dev/null | head -n 1 || true)"
  if [[ -n "$pane_pid" ]]; then
    pkill -TERM -P "$pane_pid" 2>/dev/null || true
    kill "$pane_pid" 2>/dev/null || true
  fi
  tmux -L "$socket_name" kill-server >/dev/null 2>&1 || true
  rm -rf -- "$tmp_dir"
}
trap cleanup EXIT

# Print the screen and stop, e.g. fail 'no strip'.
fail() {
  printf 'FAIL: %s\nscreen:\n' "$1" >&2
  tmux_capture "$socket_name" "$target" >&2 || true
  exit 1
}

# Wait up to 10 s until the screen shows `label`, then set TUI_COL / TUI_ROW to it.
# Example: wait_locate 'First step'.
wait_locate() {
  for _ in $(seq 1 250); do
    tui_capture "$socket_name" "$target"
    tui_locate "$1" && return 0
    sleep 0.04
  done
  fail "never showed $1"
}

# One SGR click with button code `button` at 1-based (col, row), e.g. click 0 23 2.
click() {
  tmux -L "$socket_name" send-keys -t "$target" -l "$(printf '\033[<%d;%d;%dM\033[<%d;%d;%dm' "$1" "$2" "$3" "$1" "$2" "$3")"
}

mkdir -p "$test_home/bin" "$workspace/gsdv-spec/ps/p001.core"
printf '# Root\n' >"$workspace/gsdv-spec/r001.root.md"
printf '# Core\n' >"$workspace/gsdv-spec/ps/p001.core/root.md"
printf '# Alpha\n\n## [ ]c77e01 First step\nOne.\n\n## [ ]c77e02 Second step\nTwo.\n' \
  >"$workspace/gsdv-spec/ps/p001.core/t001.task-alpha.md"
printf '#!/bin/sh\nexec cat >%q\n' "$agent_input" >"$test_home/bin/codex"
chmod +x "$test_home/bin/codex"

jq -n --arg path "$workspace" '{
  active: 0,
  language: "english",
  default_agent_kind: "codex",
  runtime_settings: {remote_server_enabled: false},
  workspaces: [{path: $path, agent_kind: "codex", agent_id: "wf-qr-agent"}]
}' >"$store"

tmux -L "$socket_name" new-session -d -x 140 -y 40 -s "$session_name" \
  "cd '$workspace' && exec env HOME='$test_home' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' LANG=en_US.UTF-8 '$binary' tui --fps 60"
wait_locate '[Ctrl+Q]'

# Workflow -> project core -> task alpha -> right-click the step -> Agent... -> Enter.
tui_quick_action "$socket_name" "$target" Workflow
wait_locate 'core'
click 0 "$TUI_COL" "$TUI_ROW"
wait_locate 'alpha'
click 0 "$TUI_COL" "$TUI_ROW"
wait_locate 'First step'
click 0 "$TUI_COL" "$TUI_ROW"
click 2 "$TUI_COL" "$TUI_ROW"
wait_locate 'Agent...'
click 0 "$TUI_COL" "$TUI_ROW"
wait_locate 'Workflow Agent'
tmux -L "$socket_name" send-keys -t "$target" Enter

# The strip is the workbench's last row (the one above the status bar), right of the columns.
strip=''
for _ in $(seq 1 250); do
  tui_capture "$socket_name" "$target"
  rows=${#TUI_ROWS[@]}
  last="${TUI_ROWS[rows - 2]}"
  if [[ "$last" == *'ok · next'* ]]; then
    strip=$last
    break
  fi
  sleep 0.04
done
[[ -n "$strip" ]] || fail 'no "ok · next" strip on the Workflow Agent area'
tui_find_cell "$strip" 'next'
next_col=$((REPLY + 1))
printf 'PASS strip: %s\n' "$(sed 's/  */ /g' <<<"$strip")"

# next types "next" + Enter into the Workflow Agent; retry while its terminal starts.
for _ in $(seq 1 100); do
  click 0 "$next_col" $((rows - 1))
  sleep 0.2
  if [[ -f "$agent_input" ]] && grep -qx 'next' "$agent_input"; then
    printf 'PASS reply: the Workflow Agent read "%s"\n' "$(head -n 1 "$agent_input")"
    exit 0
  fi
done
fail "the Workflow Agent did not read next: $(cat "$agent_input" 2>/dev/null || true)"
