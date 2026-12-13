#!/usr/bin/env bash
# Close the middle of three workspaces, then change files on disk: the file check that runs when the
# terminal regains focus (outline + workflow) must land on the workspace that owns the files, not on
# the one that took its rail position. The workflow tree is the observable: its view redraws from the
# refreshed tree. Nothing watches the disk, so the change stays invisible until that moment.
# Closing also removes the workspace's shell history: beta's shell is running and a history file from an
# earlier run exists, and neither the file nor a fresh copy written when the shell exits may remain.
# Example: bash tests/e2e/third_party/tui_close_middle_workspace_refresh.sh target/debug/gsdv
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
# Keep the isolated Unix socket path within the native sockaddr limit on macOS.
scratch=$(mktemp -d "/tmp/gsdv-tui-close-mid.XXXXXXXX")
fixture_home="$scratch/home"
root="$scratch/ws"
socket="gsdv-tui-close-mid-$$"
pane=closemid:0.0

# Stop only the test's isolated terminal and remove its temporary workspaces.
cleanup() {
  tmux -L "$socket" kill-server 2>/dev/null || true
  rm -rf "$scratch"
}
trap cleanup EXIT

# Read the current rendered cells.
screen() {
  tmux -L "$socket" capture-pane -p -t "$pane"
}

# Await presence or disappearance of a rendered label, e.g. wait_label yes 'gamma-late'.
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

# Assert a label stays absent for a while, e.g. a refresh must not show another workspace's file.
stays_absent() {
  local label=$1
  for _ in $(seq 1 25); do
    if screen | grep -qF -- "$label"; then
      printf 'Unexpected %s\n%s\n' "$label" "$(screen)" >&2
      return 1
    fi
    sleep 0.04
  done
}

# Left- or right-click the first cell showing `label`, e.g. click_label '[Confirm]'.
click_label() {
  local label=$1 button=${2:-0} row col
  tui_capture "$socket" "$pane"
  tui_locate "$label"
  row=$TUI_ROW
  col=$((TUI_COL + 1))
  tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<%d;%d;%dM\033[<%d;%d;%dm' "$button" "$col" "$row" "$button" "$col" "$row")"
}

# Wait until the store lists exactly these workspace names in rail order, e.g. store_is alpha gamma.
store_is() {
  local want
  want=$(printf '%s\n' "$@" | jq -R . | jq -sc .)
  for _ in $(seq 1 250); do
    if jq -e --argjson want "$want" '[.workspaces[].path | split("/") | last] == $want' \
      "$scratch/store.json" >/dev/null 2>&1; then
      return 0
    fi
    sleep 0.04
  done
  printf 'Store workspaces are not %s\n' "$want" >&2
  jq '.workspaces | map(.path)' "$scratch/store.json" >&2
  return 1
}

mkdir -p "$fixture_home/bin" "$scratch/runtime"
for name in alpha beta gamma; do
  mkdir -p "$root/$name/gsdv-spec/ps/a111.$name-project"
  printf '# %s\n' "$name" >"$root/$name/gsdv-spec/r001.root.md"
  printf '# Project\n' >"$root/$name/gsdv-spec/ps/a111.$name-project/root.md"
  printf '# %s readme\n' "$name" >"$root/$name/README.md"
done
cat >"$fixture_home/bin/codex" <<'STUB'
#!/bin/sh
printf 'FIXTURE_AGENT_READY\n'
exec cat
STUB
# Workspace shell: reports its sidecar dir ($GWS) per workspace, then echoes input.
cat >"$fixture_home/bin/workspace-shell" <<'STUB'
#!/bin/sh
printf '%s' "$GWS" >"$TMPDIR/gws-${PWD##*/}"
printf 'FIXTURE_TERMINAL_READY\n'
exec cat
STUB
chmod +x "$fixture_home/bin/codex" "$fixture_home/bin/workspace-shell"
jq -n --arg root "$root" '{active:2, default_agent_kind:"codex",
  runtime_settings:{remote_server_enabled:false},
  workspaces:[
    {path:($root + "/alpha"),agent_kind:"codex",agent_id:"alpha-agent"},
    {path:($root + "/beta"),agent_kind:"codex",agent_id:"beta-agent"},
    {path:($root + "/gamma"),agent_kind:"codex",agent_id:"gamma-agent"}]}' >"$scratch/store.json"

tmux -L "$socket" -f /dev/null new-session -d -x 120 -y 40 -s closemid \
  env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
  GSDV_STORE_PATH="$scratch/store.json" PATH="$fixture_home/bin:$PATH" SHELL="$fixture_home/bin/workspace-shell" \
  "$binary" tui --fps 60
wait_label yes 'FIXTURE_AGENT_READY'
wait_label yes 'ws/beta'

# Start beta's shell, then plant the history an earlier run left behind; go back to gamma.
tmux -L "$socket" send-keys -t "$pane" -l $'\033[<0;2;2M\033[<0;2;2m'
tui_quick_action "$socket" "$pane" Terminal
wait_label yes 'FIXTURE_TERMINAL_READY'
for _ in $(seq 1 250); do [[ -s "$scratch/runtime/gws-beta" ]] && break; sleep 0.04; done
beta_history="$(cat "$scratch/runtime/gws-beta")/terminal.txt"
printf 'earlier beta history\n' >"$beta_history"
tui_quick_action "$socket" "$pane" Back
tmux -L "$socket" send-keys -t "$pane" -l $'\033[<0;2;3M\033[<0;2;3m'
wait_label yes 'FIXTURE_AGENT_READY'

# Close beta (rail row 2): gamma moves from rail position 2 to 1.
tmux -L "$socket" send-keys -t "$pane" -l $'\033[<2;2;2M\033[<2;2;2m'
wait_label yes 'Close workspace'
click_label 'Close workspace'
wait_label yes "Close workspace 'ws/beta'?"
click_label '[Confirm]'
wait_label no 'ws/beta'
store_is alpha gamma
if [[ -e "$beta_history" ]]; then
  printf 'Closed workspace kept its terminal history %s:\n%s\n' "$beta_history" "$(cat "$beta_history")" >&2
  exit 1
fi

# Workflow of the active gamma: a project added on disk appears; alpha's does not.
tui_quick_action "$socket" "$pane" Workflow
wait_label yes 'gamma-project'
mkdir -p "$root/alpha/gsdv-spec/ps/c333.alpha-late" "$root/gamma/gsdv-spec/ps/b222.gamma-late"
printf '# Project\n' >"$root/alpha/gsdv-spec/ps/c333.alpha-late/root.md"
printf '# Project\n' >"$root/gamma/gsdv-spec/ps/b222.gamma-late/root.md"
stays_absent 'gamma-late'
# Returning to the terminal (focus-in report) is the check moment.
tmux -L "$socket" send-keys -t "$pane" -l $'\033[I'
wait_label yes 'gamma-late'
stays_absent 'alpha-late'

# alpha (rail row 1 of the Agent view) got its own change, never gamma's.
tui_quick_action "$socket" "$pane" Back
wait_label yes 'ws/alpha'
tmux -L "$socket" send-keys -t "$pane" -l $'\033[<0;2;1M\033[<0;2;1m'
tui_quick_action "$socket" "$pane" Workflow
wait_label yes 'alpha-late'
stays_absent 'gamma-late'
printf 'PASS: closing the middle workspace drops its shell history; filesystem refreshes stay with their own workspace\n'
