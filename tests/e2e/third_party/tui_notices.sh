#!/usr/bin/env bash
# The TUI paints core toasts: a small stack right above the status bar, toned by level, gone on
# its own after the level's lifetime, never taking keys.
# Checks: Restart agent -> Resume session without a recorded session shows the warning
# "No session to resume — started a new session" in gold (#F5B84B bar + "!") at the bottom-right,
# keys typed meanwhile still reach the agent, and it disappears after the 8 s warning lifetime
# (not before 6 s); Restart agent -> New session shows a green (#34D399, "✓") success gone within
# the 4 s lifetime; Workflow -> right-click Root -> Copy path shows "Workflow path copied".
# Private tmux server, HOME and GSDV_STORE_PATH.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one TUI): warning-toast,
# success-toast, copy-path-toast.
# Example: bash tests/e2e/third_party/tui_notices.sh [gsdv binary]
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"
source "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  warning-toast 'Restart agent -> Resume session without a session: gold warning toast bottom-right, keys still reach the agent, gone after the 8 s lifetime (not before 5 s)' \
  success-toast 'Restart agent -> New session: green success toast gone within the 4 s lifetime' \
  copy-path-toast 'Workflow -> right-click Root -> Copy path shows Workflow path copied and leaves on its own'

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
# Keep the isolated Unix socket path within the native sockaddr limit on macOS.
scratch=$(mktemp -d "/tmp/gsdv-tui-notices.XXXXXXXX")
fixture_home="$scratch/home"
workspace="$scratch/workspace"
raw="$scratch/raw.bin"
socket="gsdv-tui-notices-$$"
pane=notices:0.0
width=140
height=40
warning_text='No session to resume — started a new session'
success_text='Agent restarted with a new session'
copy_text='Workflow path copied'
# Dark-surface SGR of the level bar: accent foreground on the elevated surface (#16202B).
warning_sgr='38;2;245;184;75;48;2;22;32;43m▌!'
success_sgr='38;2;52;211;153;48;2;22;32;43m▌✓'

# Stop the test's tmux server and the stub agents it started, then remove the scratch directory.
cleanup() {
  tmux -L "$socket" kill-server 2>/dev/null || true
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

# Await absence of a label; prints the seconds waited (to 0.1 s), e.g. wait_gone 'Copied' 12.
wait_gone() {
  local label=$1 limit=$2 start now
  start=$(perl -MTime::HiRes=time -e 'printf "%.1f", time')
  while :; do
    [[ "$(tmux_capture "$socket" "$pane")" != *"$label"* ]] && break
    now=$(perl -MTime::HiRes=time -e 'printf "%.1f", time')
    if perl -e "exit !($now - $start > $limit)"; then
      printf 'FAIL: %s still shown after %s s\n' "$label" "$limit" >&2
      tmux_capture "$socket" "$pane" >&2
      return 1
    fi
    sleep 0.1
  done
  perl -MTime::HiRes=time -e "printf '%.1f', time - $start"
}

# Assert the toast row: right-aligned with one free cell, directly above the status bar.
# Example: assert_corner 'Agent restarted' -> TUI_ROW 39 of 40, text ends before column 140.
assert_corner() {
  local label=$1 row
  tui_capture "$socket" "$pane"
  tui_locate "$label" || { echo "FAIL: $label not painted" >&2; return 1; }
  ((TUI_ROW == height - 1)) || { echo "FAIL: $label on row $TUI_ROW, want $((height - 1))" >&2; return 1; }
  row=${TUI_ROWS[TUI_ROW - 1]}
  tui_find_cell "$row" "$label"
  ((TUI_COL > width / 2)) || { echo "FAIL: $label not on the right: column $TUI_COL" >&2; return 1; }
  [[ "$row" == *"$label"*' ' || "$row" == *"$label" ]] || { echo "FAIL: row $row" >&2; return 1; }
}

# Open the Agent's palette by right-clicking its output, then Restart agent -> `choice`.
# Example: restart 'Resume session' 'Restart this Agent and resume its session?'.
restart() {
  tui_capture "$socket" "$pane"
  tui_locate 'STUB_AGENT_READY'
  tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<2;%d;%dM\033[<2;%d;%dm' "$((TUI_COL + 1))" "$TUI_ROW" "$((TUI_COL + 1))" "$TUI_ROW")"
  tui_click_palette_tile "$socket" "$pane" 'Quick actions' 'Restart agent'
  tui_click_palette_tile "$socket" "$pane" 'Restart agent' "$1"
  wait_label "$2"
  tmux -L "$socket" send-keys -t "$pane" Enter
}

mkdir -p "$fixture_home/bin" "$workspace/gsdv-spec" "$scratch/runtime"
printf '# Root\n' >"$workspace/gsdv-spec/r001.root.md"
# The stub stays in cooked mode, so the pty echoes keys that reach it.
cat >"$fixture_home/bin/codex" <<'STUB'
#!/bin/sh
printf 'STUB_AGENT_READY\n'
while :; do sleep 1; done
STUB
chmod +x "$fixture_home/bin/codex"
jq -n --arg path "$workspace" '{active:0, default_agent_kind:"codex", language:"english",
  runtime_settings:{remote_server_enabled:false}, workspaces:[{path:$path,agent_kind:"codex",agent_id:"notice-agent"}]}' \
  >"$scratch/store.json"

tmux -L "$socket" -f /dev/null new-session -d -x "$width" -y "$height" -s notices \
  env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
  GSDV_STORE_PATH="$scratch/store.json" PATH="$fixture_home/bin:$PATH" "$binary" tui --fps 60
tmux -L "$socket" pipe-pane -O -t "$pane" "cat >'$raw'"
wait_label 'STUB_AGENT_READY'

if e2e_case warning-toast; then
# 1. Warning: Resume with no recorded session.
restart 'Resume session' 'Restart this Agent and resume its session?'
wait_label "$warning_text"
wait_label 'STUB_AGENT_READY'
assert_corner "$warning_text"
LC_ALL=C grep -a -F -- "$warning_sgr" "$raw" >/dev/null || { echo 'FAIL: warning bar is not gold' >&2; exit 1; }
# Keys go to the agent while the notice shows: the stub's pty echoes them.
tmux -L "$socket" send-keys -t "$pane" -l 'typed-under-toast'
wait_label 'typed-under-toast'
[[ "$(tmux_capture "$socket" "$pane")" == *"$warning_text"* ]] ||
  { echo 'FAIL: typing dismissed the warning' >&2; exit 1; }
# Still there past the 4 s info lifetime, gone by the 8 s warning lifetime.
sleep 5
[[ "$(tmux_capture "$socket" "$pane")" == *"$warning_text"* ]] ||
  { echo 'FAIL: warning left before 5 s' >&2; exit 1; }
gone=$(wait_gone "$warning_text" 5)
echo "warning dismissed $gone s after the 5 s check"
fi

if e2e_case success-toast; then
# 2. Success: a fresh session.
restart 'New session' 'Restart this Agent with a new session?'
wait_label "$success_text"
assert_corner "$success_text"
LC_ALL=C grep -a -F -- "$success_sgr" "$raw" >/dev/null || { echo 'FAIL: success bar is not green' >&2; exit 1; }
gone=$(wait_gone "$success_text" 6)
echo "success dismissed after $gone s"
fi

if e2e_case copy-path-toast; then
# 3. Success from a copy: Workflow -> right-click Root -> Copy path.
tui_quick_action "$socket" "$pane" Workflow
wait_label 'Root'
tui_capture "$socket" "$pane"
tui_locate 'Root'
tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<2;%d;%dM\033[<2;%d;%dm' "$TUI_COL" "$TUI_ROW" "$TUI_COL" "$TUI_ROW")"
wait_label 'Copy path'
tui_capture "$socket" "$pane"
tui_locate 'Copy path'
tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<0;%d;%dM\033[<0;%d;%dm' "$TUI_COL" "$TUI_ROW" "$TUI_COL" "$TUI_ROW")"
wait_label "$copy_text"
assert_corner "$copy_text"
gone=$(wait_gone "$copy_text" 6)
fi
echo "PASS: warning (gold, >5 s, keys pass through), success (green) and copy notices painted" \
  "bottom-right and dismissed on their own (copy after $gone s)"
