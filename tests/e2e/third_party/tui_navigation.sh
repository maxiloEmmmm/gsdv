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

# Browse past five columns, scroll back to an ancestor, and create in its contents column.
mkdir -p "$workspace/dir-one/dir-two/dir-three/dir-four/dir-five/dir-six/dir-seven"
tui_quick_action "$socket" "$pane" 'New workspace'
wait_label yes '▸ Root'
tmux -L "$socket" send-keys -t "$pane" Down
for name in one two three four five six seven; do
  wait_label yes "dir-$name ›"
  tmux -L "$socket" send-keys -t "$pane" Right
done
wait_label no 'Home Root ›'
tmux -L "$socket" send-keys -t "$pane" -l $'\033[57441;2:1u'
for _ in {1..6}; do tmux -L "$socket" send-keys -t "$pane" -l $'\033[<68;50;15M'; done
wait_label yes 'Home Root ›'
wait_label no 'dir-seven ›'
for _ in {1..6}; do tmux -L "$socket" send-keys -t "$pane" -l $'\033[<69;50;15M'; done
wait_label yes 'dir-seven ›'
tmux -L "$socket" send-keys -t "$pane" -l $'\033[57441;1:3u'
for _ in {1..6}; do tmux -L "$socket" send-keys -t "$pane" -l $'\033[<66;50;15M'; done
wait_label yes 'Home Root ›'

# Click the blank cells below dir-two; this keeps its descendants open and moves focus.
read -r col row < <(screen | python3 -c '
import sys
for y, line in enumerate(sys.stdin, 1):
    if "dir-two ›" in line:
        print(line.index("dir-two ›") + 1, y + 2)
        break')
tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<0;%d;%dM\033[<0;%d;%dm' "$col" "$row" "$col" "$row")"
wait_label yes '▸ Folder'
screen | python3 -c '
import sys
lines = sys.stdin.read().splitlines()
header = next(line for line in lines if "▸ Folder" in line)
entry = next(line for line in lines if "dir-two ›" in line)
assert header.count("▸") == 1 and header.index("▸") == entry.index("dir-two ›")
'
tmux -L "$socket" send-keys -t "$pane" C-n
wait_label yes 'Create New Folder'
tmux -L "$socket" send-keys -t "$pane" -l 'sibling'
tmux -L "$socket" send-keys -t "$pane" Enter
wait_label yes 'sibling ›'
[[ -d "$workspace/dir-one/sibling" ]]
# Right focuses the empty contents column. The next folder is created inside sibling.
tmux -L "$socket" send-keys -t "$pane" Right
tmux -L "$socket" send-keys -t "$pane" C-n
wait_label yes 'Create New Folder'
tmux -L "$socket" send-keys -t "$pane" -l 'child'
tmux -L "$socket" send-keys -t "$pane" Enter
wait_label yes 'child ›'
[[ -d "$workspace/dir-one/sibling/child" ]]
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no 'Open workspace'

wait_label no '[⋯]'
wait_label no '[<]'
wait_label no '[>]'

# A blank footer right-click opens the generic palette. Modifier taps now stay with the PTY.
tmux -L "$socket" send-keys -t "$pane" -l $'\033[57443;3:1u\033[57443;1:3u'
sleep 0.12
wait_label no 'Quick actions'
tui_open_quick_actions "$socket" "$pane"
wait_label yes 'Quick actions'
wait_label yes 'Collapse sidebar'
# The sidebar caption sits in the first footer tile under the divider.
screen | python3 -c '
import sys
rows = sys.stdin.read().splitlines()
row = next(i for i, line in enumerate(rows) if "Collapse sidebar" in line)
assert "├─" in rows[row - 3]
assert rows[row].index("Collapse sidebar") < rows[row].index("Dir")
'
wait_label no 'Stop agent'
if [[ -n "${GSDV_QUICK_CAPTURE:-}" ]]; then
  tmux -L "$socket" capture-pane -e -p -t "$pane" > "$GSDV_QUICK_CAPTURE"
fi
tui_click_palette_tile "$socket" "$pane" 'Quick actions' 'Collapse sidebar'
wait_label no 'Quick actions'
tui_open_quick_actions "$socket" "$pane"
wait_label yes 'Expand sidebar'
tui_click_palette_tile "$socket" "$pane" 'Quick actions' 'Expand sidebar'
wait_label no 'Quick actions'
wait_label no '[⋯]'

tmux -L "$socket" send-keys -t "$pane" F2
wait_label yes 'Rank'
tui_quick_action "$socket" "$pane" Dir
wait_label yes 'Root'
tui_quick_action "$socket" "$pane" Workflow
wait_label yes 'route-project'
tui_quick_action "$socket" "$pane" Terminal
wait_label yes 'FIXTURE_TERMINAL_READY'
click_label 'FIXTURE_TERMINAL_READY' 2
wait_label yes '┌ Quick actions'
wait_label no 'Stop agent'
wait_label no 'Collapse sidebar'
wait_label no 'Expand sidebar'
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no '┌ Quick actions'
tmux -L "$socket" send-keys -t "$pane" -l 'routing-ok'
tmux -L "$socket" send-keys -t "$pane" Enter
wait_label yes 'terminal-received:routing-ok'
tui_quick_action "$socket" "$pane" Helix
wait_label yes 'FIXTURE_HELIX_READY'
tui_quick_action "$socket" "$pane" Back
wait_label yes 'Rank'
tmux -L "$socket" send-keys -t "$pane" F2
wait_label no 'Rank'

# The clicked Agent owns the palette. Each confirmation and child closes one level per Esc.
click_label 'FIXTURE_AGENT_READY' 2
wait_label yes '┌ Quick actions'
wait_label yes 'Stop agent'
# Each common Agent action renders its own glyph directly above its caption.
screen | python3 -c '
import sys
rows = sys.stdin.read().splitlines()
for caption, glyph in {
    "Stop agent": "■",
    "Spotlight registration": "★",
    "Restart agent": "↻",
    "Set model...": "┤M├",
    "Set model provider...": "●─●",
    "Set work-dir...": "└─┘",
    "Set Code work-dir...": "└#┘",
    "Effort": "▂▄▆",
    "Fast mode": "»»",
    "Switch agent": "→",
    "Layout": "┌┬┐",
}.items():
    row = next(i for i, line in enumerate(rows) if caption in line)
    center = rows[row].index(caption) + len(caption) // 2
    if not any(glyph in line[center - 3:center + 4] for line in rows[row - 2:row]):
        sys.exit(f"Missing glyph {glyph} above {caption}")
'
tui_click_palette_tile "$socket" "$pane" 'Quick actions' 'Restart agent'
wait_label yes '┌ Restart agent'
tui_click_palette_tile "$socket" "$pane" 'Restart agent' 'Resume session'
wait_label yes 'Restart this Agent and resume its session?'
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no 'Restart this Agent and resume its session?'
wait_label yes '┌ Restart agent'
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no '┌ Restart agent'
wait_label yes '┌ Quick actions'
# Clicking the parent tile selected it before opening its child. Enter opens the same child again.
tmux -L "$socket" send-keys -t "$pane" Enter
wait_label yes '┌ Restart agent'
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no '┌ Restart agent'
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no '┌ Quick actions'
wait_label yes 'FIXTURE_AGENT_READY'

# The empty portion of the pane header exposes pane operations through the same grid.
tmux -L "$socket" send-keys -t "$pane" -l $'\033[<2;118;1M\033[<2;118;1m'
wait_label yes '┌ Quick actions'
wait_label yes 'Add agent tab...'
wait_label no 'Stop agent'
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no '┌ Quick actions'

# A right click on the first workspace opens its actions. Cancel both draft and confirmation.
tmux -L "$socket" send-keys -t "$pane" -l $'\033[<2;2;1M\033[<2;2;1m'
wait_label yes 'Change directory...'
wait_label no 'Quick actions'
click_label 'Change directory...'
wait_label yes 'Change Workspace Directory'
tmux -L "$socket" send-keys -t "$pane" -l 'cancel-me'
wait_label yes 'cancel-me'
# A palette above a form captures keys and restores exactly the same draft.
tui_open_quick_actions "$socket" "$pane"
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
printf 'PASS: right-click precedence, stacked Agent actions, workspace routes and overlay cancellation\n'
