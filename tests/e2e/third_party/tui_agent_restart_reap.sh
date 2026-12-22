#!/usr/bin/env bash
# Restarting a plain Agent ends its old process even when that process ignores SIGHUP.
# A stub `codex` ignores SIGHUP (as Claude was seen to) and logs its pid, argv and GSDV_AGENT_LAUNCH.
# Checks: the launch carries --no-daemon and a launch id; Restart agent -> Resume session without a
# recorded session starts a new one (its warning toast is covered by tui_notices.sh and
# crates/gsdv-gui/tests/agent_restart_resume_kittest.rs) with a new launch id; the old process
# survives the hangup at first and is gone (SIGKILL of its group) within a few seconds.
# Then Ctrl+Q while the new agent runs, one that prints a goodbye on the hangup and has started a
# process that keeps its terminal open: gsdv exits within seconds and the agent is gone (macOS keeps
# such an agent exiting until its output is read; gsdv hung waiting for it).
# Private tmux server, HOME and GSDV_STORE_PATH.
# Example: bash tests/e2e/third_party/tui_agent_restart_reap.sh [gsdv binary]
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
# Keep the isolated Unix socket path within the native sockaddr limit on macOS.
scratch=$(mktemp -d "/tmp/gsdv-tui-reap.XXXXXXXX")
fixture_home="$scratch/home"
workspace="$scratch/workspace"
launches="$scratch/launches"
socket="gsdv-tui-reap-$$"
pane=reap:0.0

# Stop the test's tmux server and any stub still alive, then remove the scratch directory.
cleanup() {
  tmux -L "$socket" kill-server 2>/dev/null || true
  if [[ -f "$launches" ]]; then
    while IFS='|' read -r pid _; do kill -9 "$pid" 2>/dev/null || true; done <"$launches"
  fi
  rm -rf "$scratch"
}
trap cleanup EXIT

# Await presence of a rendered label, e.g. wait_label 'STUB_AGENT_READY'.
wait_label() {
  local label=$1 cells
  for _ in $(seq 1 250); do
    cells=$(tmux_capture "$socket" "$pane") || break
    [[ "$cells" == *"$label"* ]] && return 0
    sleep 0.04
  done
  printf 'FAIL: expected %s\n%s\n' "$label" "${cells:-TUI closed}" >&2
  return 1
}

# Await the nth stub launch and print its log line "pid|launch|argv", e.g. nth_launch 2.
nth_launch() {
  for _ in $(seq 1 250); do
    if [[ -f "$launches" ]] && (($(wc -l <"$launches") >= $1)); then
      sed -n "${1}p" "$launches"
      return 0
    fi
    sleep 0.04
  done
  echo "FAIL: no launch $1" >&2
  return 1
}

mkdir -p "$fixture_home/bin" "$workspace" "$scratch/runtime"
cat >"$fixture_home/bin/codex" <<STUB
#!/bin/sh
trap '' HUP
printf '%s|%s|%s\n' "\$\$" "\$GSDV_AGENT_LAUNCH" "\$*" >>'$launches'
if [ "\$(wc -l <'$launches')" -gt 1 ]; then
  sleep 30 &
  trap 'echo STUB_GOODBYE; exit 0' HUP
fi
printf 'STUB_AGENT_READY\n'
while :; do sleep 1; done
STUB
chmod +x "$fixture_home/bin/codex"
jq -n --arg path "$workspace" '{active:0, default_agent_kind:"codex", language:"english",
  runtime_settings:{remote_server_enabled:false}, workspaces:[{path:$path,agent_kind:"codex",agent_id:"reap-agent"}]}' \
  >"$scratch/store.json"

tmux -L "$socket" -f /dev/null new-session -d -x 140 -y 40 -s reap \
  env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
  GSDV_STORE_PATH="$scratch/store.json" PATH="$fixture_home/bin:$PATH" "$binary" tui --fps 60
wait_label 'STUB_AGENT_READY'
first=$(nth_launch 1)
IFS='|' read -r old_pid old_launch old_args <<<"$first"
[[ " $old_args " == *" --no-daemon "* ]] || { echo "FAIL: launch lacks --no-daemon: $old_args" >&2; exit 1; }
[[ -n "$old_launch" ]] || { echo "FAIL: launch has no GSDV_AGENT_LAUNCH" >&2; exit 1; }

# Right-clicking the Agent's output opens its own palette.
tui_capture "$socket" "$pane"
tui_locate 'STUB_AGENT_READY'
tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<2;%d;%dM\033[<2;%d;%dm' "$((TUI_COL + 1))" "$TUI_ROW" "$((TUI_COL + 1))" "$TUI_ROW")"
tui_click_palette_tile "$socket" "$pane" 'Quick actions' 'Restart agent'
tui_click_palette_tile "$socket" "$pane" 'Restart agent' 'Resume session'
wait_label 'Restart this Agent and resume its session?'
tmux -L "$socket" send-keys -t "$pane" Enter
second=$(nth_launch 2)
restarted=$(date +%s)
IFS='|' read -r new_pid new_launch new_args <<<"$second"
[[ "$new_pid" != "$old_pid" ]] || { echo "FAIL: no new process" >&2; exit 1; }
[[ -n "$new_launch" && "$new_launch" != "$old_launch" ]] ||
  { echo "FAIL: launch id not renewed: $old_launch -> $new_launch" >&2; exit 1; }
[[ " $new_args " != *" resume "* ]] || { echo "FAIL: resumed without a session: $new_args" >&2; exit 1; }

# The stub ignores the hangup: still alive right after the restart, gone after the grace.
sleep 0.5
kill -0 "$old_pid" 2>/dev/null || { echo "FAIL: old agent ended on SIGHUP; the stub did not test the kill" >&2; exit 1; }
for _ in $(seq 1 100); do
  kill -0 "$old_pid" 2>/dev/null || break
  sleep 0.1
done
if kill -0 "$old_pid" 2>/dev/null; then
  echo "FAIL: old agent $old_pid (ignores SIGHUP) still alive 10 s after the restart" >&2
  exit 1
fi
kill -0 "$new_pid" 2>/dev/null || { echo "FAIL: the new agent is not running" >&2; exit 1; }

# Quit with the new agent running.
gsdv_pid=$(tmux -L "$socket" display-message -p -t "$pane" '#{pane_pid}')
sleep 1
quit_at=$(date +%s)
tmux -L "$socket" send-keys -t "$pane" C-q
for _ in $(seq 1 100); do
  kill -0 "$gsdv_pid" 2>/dev/null || kill -0 "$new_pid" 2>/dev/null || break
  sleep 0.1
done
if kill -0 "$gsdv_pid" 2>/dev/null; then
  echo "FAIL: gsdv $gsdv_pid still runs 10 s after Ctrl+Q; its children:" >&2
  ps -axo pid,ppid,stat,command | awk -v p="$gsdv_pid" '$2 == p' >&2
  kill -9 "$gsdv_pid"
  exit 1
fi
kill -0 "$new_pid" 2>/dev/null && { echo "FAIL: the agent $new_pid outlived gsdv" >&2; exit 1; }
quit_secs=$(($(date +%s) - quit_at))
echo "PASS: launch ${old_launch} -> ${new_launch} with --no-daemon; Resume without a session started a new one;" \
  "old agent $old_pid ignored SIGHUP and was killed $(($(date +%s) - restarted))s after the restart; Ctrl+Q ended gsdv and an agent that prints while exiting within ${quit_secs}s"
