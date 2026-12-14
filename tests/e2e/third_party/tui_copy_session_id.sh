#!/usr/bin/env bash
# The Agent's Quick actions offer "Copy session ID": with a recorded session it sends exactly that
# id through OSC 52 (read back from tmux, which turns OSC 52 into a paste buffer with
# set-clipboard on) and toasts "Session ID copied"; after "New session" clears it, only a dimmed
# "Copy session ID (after chat)" tile is left, and clicking it copies nothing, shows no toast and
# keeps the palette open.
# Private tmux server, HOME and GSDV_STORE_PATH; a stub `codex` stands in for the Agent.
# Example: bash tests/e2e/third_party/tui_copy_session_id.sh [gsdv binary]
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
# Keep the isolated Unix socket path within the native sockaddr limit on macOS.
scratch=$(mktemp -d "/tmp/gsdv-tui-copysid.XXXXXXXX")
fixture_home="$scratch/home"
workspace="$scratch/workspace"
socket="gsdv-tui-copysid-$$"
pane=copysid:0.0
session_id="s-tui-copy-7f3a"

# Stop the test's tmux server and remove the scratch directory.
cleanup() {
  tmux -L "$socket" kill-server 2>/dev/null || true
  rm -rf "$scratch"
}
trap cleanup EXIT

# Fail with the current screen, e.g. fail 'no copy'.
fail() {
  printf 'FAIL: %s\n' "$1" >&2
  tmux -L "$socket" capture-pane -p -t "$pane" >&2 || true
  exit 1
}

# Await presence of a rendered label, e.g. wait_label 'STUB_AGENT_READY'.
wait_label() {
  local label=$1 cells
  for _ in $(seq 1 250); do
    cells=$(tmux -L "$socket" capture-pane -p -t "$pane") || break
    [[ "$cells" == *"$label"* ]] && return 0
    sleep 0.04
  done
  fail "expected $label"
}

# Await absence of a rendered label, e.g. wait_gone 'Session ID copied' once the toast expired.
wait_gone() {
  local label=$1 cells
  for _ in $(seq 1 300); do
    cells=$(tmux -L "$socket" capture-pane -p -t "$pane") || break
    [[ "$cells" != *"$label"* ]] && return 0
    sleep 0.04
  done
  fail "$label still shown"
}

# Print the newest tmux paste buffer (what the TUI copied through OSC 52), or nothing.
# Example: after Copy session ID -> s-tui-copy-7f3a.
copied() {
  tmux -L "$socket" list-buffers -F '#{buffer_name}' 2>/dev/null | grep -q . || return 0
  tmux -L "$socket" show-buffer 2>/dev/null || true
}

# Right-click the Agent's output to open its Quick actions.
open_agent_actions() {
  tui_capture "$socket" "$pane"
  tui_locate 'STUB_AGENT_READY' || fail 'agent output not visible'
  tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<2;%d;%dM\033[<2;%d;%dm' "$((TUI_COL + 1))" "$TUI_ROW" "$((TUI_COL + 1))" "$TUI_ROW")"
  wait_label 'Quick actions'
}

mkdir -p "$fixture_home/bin" "$workspace" "$scratch/runtime"
cat >"$fixture_home/bin/codex" <<'STUB'
#!/bin/sh
printf 'STUB_AGENT_READY\n'
exec cat >/dev/null
STUB
chmod +x "$fixture_home/bin/codex"
jq -n --arg path "$workspace" --arg session "$session_id" '{active:0, default_agent_kind:"codex",
  language:"english", runtime_settings:{remote_server_enabled:false},
  workspaces:[{path:$path, agent_kind:"codex", agent_id:"copysid-agent", session_id:$session}]}' \
  >"$scratch/store.json"

tmux -L "$socket" -f /dev/null new-session -d -x 140 -y 40 -s copysid \
  env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
  GSDV_STORE_PATH="$scratch/store.json" PATH="$fixture_home/bin:$PATH" "$binary" tui --fps 60
# OSC 52 from the pane becomes a tmux paste buffer.
tmux -L "$socket" set -s set-clipboard on
wait_label 'STUB_AGENT_READY'
[[ -z "$(copied)" ]] || fail 'a buffer exists before any copy'

# 1. With a session: the enabled tile copies exactly the recorded id.
open_agent_actions
screen=$(tmux -L "$socket" capture-pane -p -t "$pane")
[[ "$screen" != *'Copy session ID ('* ]] || fail 'the (after chat) tile is shown although a session exists'
tui_click_palette_tile "$socket" "$pane" 'Quick actions' 'Copy session ID'
for _ in $(seq 1 100); do
  [[ -n "$(copied)" ]] && break
  sleep 0.04
done
[[ "$(copied)" == "$session_id" ]] || fail "copied '$(copied)', expected '$session_id'"
tmux -L "$socket" delete-buffer
wait_label 'Session ID copied'
wait_gone 'Session ID copied'

# 2. New session clears the id: only the dimmed "(after chat)" tile is left and it does nothing.
open_agent_actions
tui_click_palette_tile "$socket" "$pane" 'Quick actions' 'Restart agent'
tui_click_palette_tile "$socket" "$pane" 'Restart agent' 'New session'
wait_label 'Restart this Agent with a new session?'
tmux -L "$socket" send-keys -t "$pane" Enter
for _ in $(seq 1 250); do
  [[ "$(jq -r '.workspaces[0].session_id // empty' "$scratch/store.json")" == "" ]] && break
  sleep 0.04
done
[[ "$(jq -r '.workspaces[0].session_id // empty' "$scratch/store.json")" == "" ]] || fail 'New session kept the id'
wait_label 'STUB_AGENT_READY'
open_agent_actions
tui_capture "$socket" "$pane"
tui_palette_tile 'Quick actions' 'Copy session ID (' || fail 'no (after chat) tile without a session'
row=$TUI_ROW
# The disabled caption is drawn in the dimmed ink (100,116,139).
styled=$(tmux -L "$socket" capture-pane -p -e -t "$pane" | sed -n "${row}p")
[[ "$styled" == *'38;2;100;116;139'* ]] || fail 'the (after chat) tile is not dimmed'
tui_click_palette_tile "$socket" "$pane" 'Quick actions' 'Copy session ID ('
sleep 0.5
[[ -z "$(copied)" ]] || fail "the disabled tile copied '$(copied)'"
screen=$(tmux -L "$socket" capture-pane -p -t "$pane")
[[ "$screen" != *'Session ID copied'* ]] || fail 'the disabled tile showed the copied toast'
tui_capture "$socket" "$pane"
tui_palette_tile 'Quick actions' 'Copy session ID (' || fail 'clicking the disabled tile closed the palette'
echo "PASS: Copy session ID sent '$session_id' over OSC 52 with the 'Session ID copied' toast;" \
  "without a session the dimmed '(after chat)' tile copies nothing and keeps Quick actions open"
