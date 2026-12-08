#!/usr/bin/env bash
# Drive the workspace router and overlay stack through a real terminal.
# Example: bash tests/e2e/third_party/tui_navigation.sh target/debug/gsdv
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"

binary=$(realpath "${1:?pass the gsdv binary to exercise}")
repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
# Keep the isolated Unix socket path within the native sockaddr limit on macOS.
scratch=$(mktemp -d "/tmp/gsdv-tui-navigation.XXXXXXXX")
fixture_home="$scratch/home"
workspace="$scratch/workspace"
socket="gsdv-tui-navigation-$$"
pane=navigate:0.0

# Stop only the test's isolated terminal and remove its temporary workspace.
cleanup() {
  tmux -L "$socket" kill-server 2>/dev/null || true
  rm -rf "$scratch"
}
trap cleanup EXIT

# Read the current rendered cells, e.g. "[Settings]" in the bottom row.
screen() {
  tmux -L "$socket" capture-pane -p -t "$pane"
}

# Await presence or disappearance of a rendered label, e.g. wait_label yes '[Exit]'.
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

# Send SGR mouse press/release at a painted button, e.g. tui_quick_action "$socket" "$pane" Terminal.
click_label() {
  local label=$1 button=${2:-0} row col
  read -r row col < <(screen | LC_ALL=C awk -v text="$label" 'index($0,text) && !row {row=NR;col=index($0,text)} END{if(row) print row,col+1}')
  tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<%d;%d;%dM\033[<%d;%d;%dm' "$button" "$col" "$row" "$button" "$col" "$row")"
}

mkdir -p "$fixture_home/bin" "$workspace/gsdv-spec/ps/a111.route-project" "$scratch/runtime"
printf '# Navigation\n' >"$workspace/gsdv-spec/r001.root.md"
printf '# Project\n' >"$workspace/gsdv-spec/ps/a111.route-project/root.md"
cat >"$fixture_home/bin/codex" <<'STUB'
#!/bin/sh
printf 'FIXTURE_AGENT_READY\n'
exec cat
STUB
cat >"$fixture_home/bin/workspace-shell" <<'STUB'
#!/bin/sh
printf 'FIXTURE_TERMINAL_READY\n'
while IFS= read -r command; do printf 'terminal-received:%s\n' "$command"; done
STUB
cat >"$fixture_home/bin/hx" <<'STUB'
#!/bin/sh
if [ "${1:-}" = "--version" ]; then
  printf 'helix fixture\n'
  exit 0
fi
printf 'FIXTURE_HELIX_READY\n'
exec cat
STUB
chmod +x "$fixture_home/bin/codex" "$fixture_home/bin/workspace-shell" "$fixture_home/bin/hx"
jq -n --arg path "$workspace" '{active:0, default_agent_kind:"codex", spotlight_agents:{"test-agent":2},
  runtime_settings:{remote_server_enabled:false}, workspaces:[{path:$path,agent_kind:"codex",agent_id:"test-agent"}]}' > "$scratch/store.json"

tmux -L "$socket" -f /dev/null new-session -d -x 120 -y 40 -s navigate \
  env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
  GSDV_STORE_PATH="$scratch/store.json" PATH="$fixture_home/bin:$PATH" SHELL="$fixture_home/bin/workspace-shell" \
  "$binary" tui --fps 60
wait_label yes 'FIXTURE_AGENT_READY'

# The key-down and chord are processed by the live app before the standalone release opens the panel.
tmux -L "$socket" send-keys -t "$pane" -l $'\033[57443;3:1u'
sleep 0.12
wait_label no 'Quick actions'
tmux -L "$socket" send-keys -t "$pane" -l $'\033[120;3:1u\033[120;3:3u\033[57443;1:3u'
sleep 0.12
wait_label no 'Quick actions'
tmux -L "$socket" send-keys -t "$pane" -l $'\033[57449;3:1u\033[57449;1:3u'
wait_label yes 'Quick actions'
wait_label yes 'Sidebar'
if [[ -n "${GSDV_QUICK_CAPTURE:-}" ]]; then
  tmux -L "$socket" capture-pane -e -p -t "$pane" > "$GSDV_QUICK_CAPTURE"
fi
tmux -L "$socket" send-keys -t "$pane" Enter
wait_label no 'Quick actions'
tui_quick_action "$socket" "$pane" Sidebar
wait_label yes '[Alt]'

tmux -L "$socket" send-keys -t "$pane" F2
wait_label yes 'Rank'
tui_quick_action "$socket" "$pane" Dir
wait_label yes 'Root'
tui_quick_action "$socket" "$pane" Workflow
wait_label yes 'route-project'
tui_quick_action "$socket" "$pane" Terminal
wait_label yes 'FIXTURE_TERMINAL_READY'
tmux -L "$socket" send-keys -t "$pane" -l 'routing-ok'
tmux -L "$socket" send-keys -t "$pane" Enter
wait_label yes 'terminal-received:routing-ok'
tui_quick_action "$socket" "$pane" Helix
wait_label yes 'FIXTURE_HELIX_READY'
tui_quick_action "$socket" "$pane" Back
wait_label yes 'Rank'
tmux -L "$socket" send-keys -t "$pane" F2
wait_label no 'Rank'

# A right click on the first workspace opens its actions. Cancel both draft and confirmation.
tmux -L "$socket" send-keys -t "$pane" -l $'\033[<2;2;1M\033[<2;2;1m'
wait_label yes 'Change directory...'
click_label 'Change directory...'
wait_label yes 'Change Workspace Directory'
tmux -L "$socket" send-keys -t "$pane" -l 'cancel-me'
wait_label yes 'cancel-me'
# A palette above a form captures keys and restores exactly the same draft.
tmux -L "$socket" send-keys -t "$pane" -l $'\033[57443;3:1u\033[57443;1:3u'
wait_label yes 'Quick actions'
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no 'Quick actions'
wait_label yes 'cancel-me'
# The gallery arrives asynchronously while a form already owns an editable draft.
pane_pid=$(tmux -L "$socket" display-message -p -t "$pane" '#{pane_pid}')
endpoint="$scratch/runtime/gsdv/$pane_pid.sock"
env HOME="$fixture_home" GSDV_STORE_PATH="$scratch/store.json" "$binary" hook-client \
  --endpoint "$endpoint" --key image.show --data "$repo_root/assets/gsdv-icon.png"
wait_label yes 'Image Gallery'
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no 'Image Gallery'
wait_label yes 'cancel-me'
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no 'Change Workspace Directory'
tmux -L "$socket" send-keys -t "$pane" -l $'\033[<2;2;1M\033[<2;2;1m'
wait_label yes 'Close workspace'
click_label 'Close workspace'
wait_label yes "Close workspace '"
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no "Close workspace '"
wait_label yes 'FIXTURE_AGENT_READY'
jq -e --arg path "$workspace" '.workspaces | length == 1 and .[0].path == $path' "$scratch/store.json" >/dev/null
# Isolate a recognized Mac terminal and verify its two physical Command keys, Option and a chord.
pane=mac:0.0
mkdir "$scratch/mac-runtime"
cp "$scratch/store.json" "$scratch/mac-store.json"
tmux -L "$socket" new-session -d -x 120 -y 40 -s mac \
  env -u GSDV_HOOK_ENDPOINT -u WT_SESSION TERM_PROGRAM=iTerm.app HOME="$fixture_home" \
  XDG_RUNTIME_DIR="$scratch/mac-runtime" TMPDIR="$scratch/mac-runtime" \
  GSDV_STORE_PATH="$scratch/mac-store.json" PATH="$fixture_home/bin:$PATH" "$binary" tui --fps 60
wait_label yes '[⌘]'
wait_label no '[Alt]'
tmux -L "$socket" send-keys -t "$pane" -l $'\033[57443;3:1u\033[57443;1:3u\033[57444;9:1u\033[120;9:1u\033[120;9:3u\033[57444;1:3u'
sleep 0.12
wait_label no 'Quick actions'
tmux -L "$socket" send-keys -t "$pane" -l $'\033[57444;9:1u'
sleep 0.12
wait_label no 'Quick actions'
tmux -L "$socket" send-keys -t "$pane" -l $'\033[57444;1:3u'
wait_label yes 'Quick actions'
tmux -L "$socket" send-keys -t "$pane" -l $'\033[57450;9:1u\033[57450;1:3u'
wait_label no 'Quick actions'
printf 'PASS: workspace routes, terminal input, Spotlight restoration and both overlay cancellations\n'
