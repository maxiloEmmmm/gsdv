#!/usr/bin/env bash
# Drive the workspace router and overlay stack through a real terminal.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; all share one TUI and each
# starts and ends on the Agent view): column-browser, sidebar-palette, spotlight-routes,
# agent-actions, pane-header-palette, workspace-actions.
# Example: bash tests/e2e/third_party/tui_navigation.sh target/debug/gsdv
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"
source "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  column-browser 'New workspace column browser: browse past five columns, wheel back, blank click, Ctrl+N creates folders' \
  sidebar-palette 'footer right-click palette (modifier taps stay with the PTY), Collapse / Expand sidebar tile' \
  dir-columns 'Dir page: a file seven levels deep by clicks at 120x40 and 200x50, a long folder by wheel, path and Left back' \
  spotlight-routes 'F2 Spotlight, Alt+Down target, Dir / Workflow / Terminal / Helix / Back routes, terminal palette' \
  agent-actions 'Restart agent child + confirmation each closed by one Esc' \
  pane-header-palette 'right-click on the empty pane header opens pane operations (Add agent tab...)' \
  workspace-actions 'workspace right-click: Change directory draft survives palette and image gallery, Close workspace cancelled'

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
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
  tmux_capture "$socket" "$pane"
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
  tui_capture "$socket" "$pane"
  tui_locate "$label"
  row=$TUI_ROW
  col=$((TUI_COL + 1))
  tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<%d;%d;%dM\033[<%d;%d;%dm' "$button" "$col" "$row" "$button" "$col" "$row")"
}

# Cell (0-based) of `needle` on 1-based TUI_ROWS row `row`, in REPLY, e.g. cell_on 3 Dir.
cell_on() {
  tui_find_cell "${TUI_ROWS[$1 - 1]}" "$2"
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
if e2e_case column-browser; then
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
tui_capture "$socket" "$pane"
tui_locate 'dir-two ›'
col=$TUI_COL
row=$((TUI_ROW + 2))
tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<0;%d;%dM\033[<0;%d;%dm' "$col" "$row" "$col" "$row")"
wait_label yes '▸ Folder'
# The column header carries exactly one ▸, aligned with dir-two's column.
tui_capture "$socket" "$pane"
tui_locate '▸ Folder'
cell_on "$TUI_ROW" '▸'
header_cell=$REPLY
tui_find_cell "${TUI_ROWS[TUI_ROW - 1]}" '▸' $((header_cell + 1))
[[ $REPLY -eq -1 ]]
tui_locate 'dir-two ›'
cell_on "$TUI_ROW" 'dir-two ›'
[[ $header_cell -eq $REPLY ]]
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
fi

wait_label no '[⋯]'
wait_label no '[<]'
wait_label no '[>]'

# A blank footer right-click opens the generic palette. Modifier taps now stay with the PTY.
if e2e_case sidebar-palette; then
tmux -L "$socket" send-keys -t "$pane" -l $'\033[57443;3:1u\033[57443;1:3u'
sleep 0.12
wait_label no 'Quick actions'
tui_open_quick_actions "$socket" "$pane"
wait_label yes 'Quick actions'
wait_label yes 'Collapse sidebar'
# The sidebar caption sits in the first footer tile under the divider.
tui_capture "$socket" "$pane"
tui_locate 'Collapse sidebar'
[[ ${TUI_ROWS[TUI_ROW - 4]} == *├─* ]]
cell_on "$TUI_ROW" 'Collapse sidebar'
sidebar_cell=$REPLY
cell_on "$TUI_ROW" 'Dir'
[[ $sidebar_cell -lt $REPLY ]]
wait_label no 'Stop agent'
if [[ -n "${GSDV_QUICK_CAPTURE:-}" ]]; then
  tmux_capture "$socket" "$pane" -e > "$GSDV_QUICK_CAPTURE"
fi
tui_click_palette_tile "$socket" "$pane" 'Quick actions' 'Collapse sidebar'
wait_label no 'Quick actions'
tui_open_quick_actions "$socket" "$pane"
wait_label yes 'Expand sidebar'
tui_click_palette_tile "$socket" "$pane" 'Quick actions' 'Expand sidebar'
wait_label no 'Quick actions'
wait_label no '[⋯]'
fi

# The Dir columns follow the open folder; hidden ones come back by the path line and the keys.
if e2e_case dir-columns; then
deep="$workspace/lvl-1/lvl-2/lvl-3/lvl-4/lvl-5/lvl-6/lvl-7"
mkdir -p "$deep" "$workspace/many"
printf '# Deep file\n\ndeep-body-reached\n' >"$deep/target.md"
for number in $(seq -w 1 70); do printf '# %s\n' "$number" >"$workspace/many/note-$number.md"; done
for size in '120 40' '200 50'; do
  tmux -L "$socket" resize-window -t navigate -x "${size% *}" -y "${size#* }"
  tui_quick_action "$socket" "$pane" Dir
  wait_label yes '(Home Root)'
  click_label 'gsdv-tui-navigation.'
  wait_label yes 'many >'
  for level in 1 2 3 4 5 6 7; do
    wait_label yes "lvl-$level >"
    click_label "lvl-$level >"
  done
  wait_label yes 'target.md'
  click_label 'target.md'
  wait_label yes 'deep-body-reached'
  if [[ -n "${GSDV_DIR_CAPTURE:-}" ]]; then
    screen >"$GSDV_DIR_CAPTURE-${size% *}.txt"
  fi
  # The wheel sideways or the path leads back to the workspace; its long folder scrolls to the end.
  wait_label no 'many >'
  if [[ $size == 120* ]]; then
    for _ in 1 2 3 4 5 6 7 8; do tmux -L "$socket" send-keys -t "$pane" -l $'\033[<66;10;5M'; done
  else
    click_label 'Root ›'
  fi
  wait_label yes 'many >'
  click_label 'many >'
  wait_label yes 'note-01.md'
  wait_label no 'note-70.md'
  wait_label yes '▾'
  tui_capture "$socket" "$pane"
  tui_locate 'note-01.md'
  for _ in $(seq 1 25); do
    tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<65;%d;%dM' "$((TUI_COL + 1))" "$TUI_ROW")"
  done
  wait_label yes 'note-70.md'
  wait_label no 'note-01.md'
  tmux -L "$socket" send-keys -t "$pane" Escape
  wait_label yes 'FIXTURE_AGENT_READY'
done
tmux -L "$socket" resize-window -t navigate -x 120 -y 40
wait_label yes 'FIXTURE_AGENT_READY'
fi

if e2e_case spotlight-routes; then
tmux -L "$socket" send-keys -t "$pane" F2
wait_label yes 'Rank'
# Alt+Down moves the Spotlight target through core focus; keys typed right after reach that Agent.
tmux -L "$socket" send-keys -t "$pane" M-Down
tmux -L "$socket" send-keys -t "$pane" -l 'spotlight-typed'
tmux -L "$socket" send-keys -t "$pane" Enter
wait_label yes 'spotlight-typed'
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
fi

# The clicked Agent owns the palette. Each confirmation and child closes one level per Esc.
if e2e_case agent-actions; then
click_label 'FIXTURE_AGENT_READY' 2
wait_label yes '┌ Quick actions'
wait_label yes 'Stop agent'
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
fi

# The empty portion of the pane header exposes pane operations through the same grid.
if e2e_case pane-header-palette; then
tmux -L "$socket" send-keys -t "$pane" -l $'\033[<2;118;1M\033[<2;118;1m'
wait_label yes '┌ Quick actions'
wait_label yes 'Add agent tab...'
wait_label no 'Stop agent'
tmux -L "$socket" send-keys -t "$pane" Escape
wait_label no '┌ Quick actions'
fi

# A right click on the first workspace opens its actions. Cancel both draft and confirmation.
if e2e_case workspace-actions; then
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
fi
printf 'PASS: right-click precedence, stacked Agent actions, workspace routes and overlay cancellation\n'
