#!/usr/bin/env bash
# Open Live Panels survive a restart of gsdv: the real TUI is killed and started again on the same
# store. Covers: a killed gsdv (saved within 2 s), a normal quit right after a change, a panel the
# user closed staying closed, a running `gsdv watch` coming back interrupted with its last lines,
# the tab in front, a folded panel staying folded, and a broken file left alone.
# Example: bash tests/e2e/third_party/tui_panel_restore.sh [binary]
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
source "$repo_root/tests/e2e/fixtures/tmux_capture.sh"
binary="${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}"
binary="$(realpath "$binary")"
tmp_dir="$(mktemp -d /tmp/gsdv-prest.XXXXXX)"
test_home="$tmp_dir/home"
workspace="$tmp_dir/ws"
store="$tmp_dir/store.json"
socket_name="gsdv-tui-prest-$$"
target="restore:0.0"
pane_pid=""

cleanup() {
  [[ -z "$pane_pid" ]] || kill -KILL "$pane_pid" 2>/dev/null || true
  tmux -L "$socket_name" kill-server >/dev/null 2>&1 || true
  find "$tmp_dir" -depth -delete 2>/dev/null || true
}
trap cleanup EXIT

capture() { tmux_capture "$socket_name" "$target"; }
fail() { printf 'FAIL: %s\n' "$1" >&2; capture >&2 || true; exit 1; }
wait_for() {
  for _ in $(seq 1 400); do
    capture | grep -F -- "$1" >/dev/null && return 0
    sleep 0.025
  done
  fail "timed out waiting for $1"
}
absent() { ! capture | grep -F -- "$1" >/dev/null || fail "unexpected: $1"; }
panel_files() { find "$tmp_dir/workspaces" -path '*/panels/*.json' ! -name index.json 2>/dev/null | wc -l | tr -d ' '; }

# Start gsdv on the store in a fresh pane; sets pane_pid and endpoint.
start() {
  tmux -L "$socket_name" new-session -d -x 160 -y 48 -s restore \
    "cd '$workspace' && exec env -u XDG_RUNTIME_DIR HOME='$test_home' TMPDIR='$tmp_dir/t' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' '$binary' tui --fps 30"
  pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' | head -n 1)"
  endpoint="$tmp_dir/t/gsdv-$(id -u)/$pane_pid.sock"
  for _ in $(seq 1 200); do [[ -S "$endpoint" ]] && return 0; sleep 0.025; done
  fail "hook socket $endpoint missing"
}
gone() {
  for _ in $(seq 1 400); do kill -0 "$pane_pid" 2>/dev/null || { pane_pid=""; break; }; sleep 0.025; done
  [[ -z "$pane_pid" ]] || fail "gsdv did not end"
  tmux -L "$socket_name" kill-server >/dev/null 2>&1 || true
}
gsdv_client() { env HOME="$test_home" GSDV_STORE_PATH="$store" GSDV_HOOK_ENDPOINT="$endpoint" "$binary" "$@"; }

mkdir -p "$test_home/bin" "$workspace" "$tmp_dir/t"
for agent in codex claude; do
  printf '%s\n' '#!/bin/sh' 'while :; do sleep 1; done' >"$test_home/bin/$agent"
  chmod +x "$test_home/bin/$agent"
done
printf '# Bound file\n\nfirst text of the file\n' >"$workspace/plan.md"
jq -n --arg path "$workspace" '{
    active: 0, default_agent_kind: "codex", runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: $path, agent_kind: "codex", agent_id: "panel-agent"}]
  }' >"$store"

# 1. Four panels: one closed again, one bound to a file, one still running, one in front; killed.
start
sleep 0.5
gsdv_client panel open --id drop --title 'Closed one' --md 'closed text' >/dev/null
gsdv_client panel open --id bound --title 'Bound one' --md-file "$workspace/plan.md" >/dev/null
gsdv_client watch --panel --id run --title 'Running one' -- sh -c 'echo last line kept; exec sleep 60' >/dev/null 2>&1 &
wait_for 'last line kept'
gsdv_client panel send --id front '{"op":"layout","title":"Front one","layout":"right","blocks":[
  {"id":"t","type":"table","columns":["name","ms"],"rows":[["alpha","12"]]},
  {"id":"s","type":"stat","label":"total","value":"41"}]}' >/dev/null
gsdv_client panel append --id front --block t --rows '[["appended row","7"]]' >/dev/null
wait_for 'appended row'
gsdv_client panel close --id drop >/dev/null
sleep 2.6
[[ "$(panel_files)" == 3 ]] || fail "expected 3 panel files, found $(panel_files)"
kill -KILL "$pane_pid"
gone
start
wait_for 'Front one'
wait_for 'appended row'
wait_for 'total'
absent 'Closed one'
# The tab bar shows the tabs nearest to the front one; F6 walks through all of them.
tmux -L "$socket_name" send-keys -t "$target" F6
wait_for 'first text of the file'
tmux -L "$socket_name" send-keys -t "$target" F6
wait_for 'last line kept'
wait_for 'interrupted'
echo "PASS killed: open panels are back with their rows, the closed one is not, the running one is interrupted"

# 2. A change right before a normal quit; the panel is folded.
tmux -L "$socket_name" send-keys -t "$target" F6
wait_for 'appended row'
gsdv_client panel set --id front --block s --value 42 >/dev/null
wait_for '42'
tmux -L "$socket_name" send-keys -t "$target" F3
sleep 0.3
tmux -L "$socket_name" send-keys -t "$target" C-q
gone
start
sleep 1.5
absent 'appended row'
tmux -L "$socket_name" send-keys -t "$target" F3
wait_for 'appended row'
wait_for '42'
echo "PASS quit: the last change is there, a folded panel stays folded until F3"

# 3. A file that cannot be read is left alone, the others come back.
sleep 2.6
kill -KILL "$pane_pid"
gone
broken="$(grep -l 'Bound one' $(find "$tmp_dir/workspaces" -path '*/panels/*.json'))"
printf '{broken' >"$broken"
start
wait_for 'Front one'
sleep 2.6
absent 'Bound one'
[[ "$(cat "$broken")" == '{broken' ]] || fail "the broken file was touched"
echo "PASS broken: the unreadable file is kept, the rest is back"
echo "tui_panel_restore: ok"
