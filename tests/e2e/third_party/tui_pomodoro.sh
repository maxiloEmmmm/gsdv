#!/usr/bin/env bash
# Pomodoro in a real terminal: the core clock drives the TUI rest screen, which owns all input
# while resting (typed text never reaches the Agent) and gives it back after Esc.
# Example: bash tests/e2e/third_party/tui_pomodoro.sh target/debug/gsdv
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
# Keep the isolated Unix socket path within the native sockaddr limit on macOS.
scratch=$(mktemp -d "/tmp/gsdv-tui-pomodoro.XXXXXXXX")
fixture_home="$scratch/home"
workspace="$scratch/workspace"
socket="gsdv-tui-pomodoro-$$"
pane=pomodoro:0.0

# Stop only the test's isolated terminal and remove its temporary workspace.
cleanup() {
  tmux -L "$socket" kill-server 2>/dev/null || true
  rm -rf "${scratch:?}"
}
trap cleanup EXIT

# Read the current rendered cells, e.g. "Esc close" in the Pomodoro panel.
screen() {
  tmux -L "$socket" capture-pane -p -t "$pane"
}

# Await presence or disappearance of a rendered label, e.g. wait_label yes 'Esc close'.
wait_label() {
  local expected=$1 label=$2 cells
  for _ in $(seq 1 250); do
    cells=$(screen) || break
    case "$cells" in
      *"$label"*) [[ "$expected" == yes ]] && return 0 ;;
      *) [[ "$expected" == no ]] && return 0 ;;
    esac
    sleep 0.04
  done
  printf 'Expected %s = %s\n%s\n' "$label" "$expected" "${cells:-TUI closed}" >&2
  return 1
}

mkdir -p "$fixture_home/bin" "$workspace" "$scratch/runtime"
printf '# Pomodoro\n' >"$workspace/README.md"
cat >"$fixture_home/bin/codex" <<'STUB'
#!/bin/sh
printf 'FIXTURE_AGENT_READY\n'
exec cat
STUB
chmod +x "$fixture_home/bin/codex"
jq -n --arg path "$workspace" '{active:0, default_agent_kind:"codex",
  runtime_settings:{remote_server_enabled:false, pomodoro_enabled:true},
  workspaces:[{path:$path,agent_kind:"codex",agent_id:"pomodoro-agent"}]}' > "$scratch/store.json"

tmux -L "$socket" -f /dev/null new-session -d -x 120 -y 40 -s pomodoro \
  env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
  GSDV_STORE_PATH="$scratch/store.json" PATH="$fixture_home/bin:$PATH" \
  "$binary" tui --fps 60
wait_label yes 'FIXTURE_AGENT_READY'

# The palette's Pomodoro tile opens the native controls in Working.
tui_quick_action "$socket" "$pane" Pomodoro
wait_label yes 'Esc close'
wait_label yes 'WORK'

# R starts the rest: the full-screen rest layer covers the controls and the Agent.
tmux -L "$socket" send-keys -t "$pane" r
wait_label yes 'Esc · return to work'
wait_label no 'FIXTURE_AGENT_READY'
wait_label no 'Esc close'

# Typing while resting stays with the rest screen (the core clock waits for quiet instead).
tmux -L "$socket" send-keys -t "$pane" -l 'blocked-input'
tmux -L "$socket" send-keys -t "$pane" Enter
sleep 0.5
wait_label yes 'Esc · return to work'

# Esc returns to work: the rest layer leaves and the controls opened before it are back on top.
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no 'Esc · return to work'
wait_label yes 'Esc close'
wait_label yes 'WORK'
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no 'Esc close'

# Input reaches the Agent again, and nothing typed during the rest ever did.
tmux -L "$socket" send-keys -t "$pane" -l 'after-rest'
tmux -L "$socket" send-keys -t "$pane" Enter
wait_label yes 'after-rest'
wait_label no 'blocked-input'
printf 'PASS: core pomodoro clock drives the TUI rest screen and its input capture\n'
