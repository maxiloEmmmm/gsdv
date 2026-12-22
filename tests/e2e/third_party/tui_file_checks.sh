#!/usr/bin/env bash
# gsdv never watches or polls the disk: it stats what is visible at explicit moments only.
# Drives the real TUI through each moment and proves the idle silence:
#   1. an external edit stays invisible until the terminal regains focus (focus-in report);
#   2. a new Markdown file shows in the Dir view after switching views (the M2 Dir bug);
#   3. a project added on disk shows in the Workflow view after the Refresh quick action;
#   4. Claude's PostToolUse hook (real `gsdv agent-status-hook`, stub agent) reloads the preview;
#   5. an agent's turn end (OSC 7501: working, then done, one report cut in two) reloads the preview;
#   6. a chart's `file=` spec changes on focus;
#   7. with nothing happening for several seconds no stat pass runs (GSDV_PERF_LOG notes);
#   8. the hook files behind cases 4 and 5: a gsdv started with a private HOME takes the busy / idle
#      hooks an older one wrote out of ~/.claude and ~/.codex and leaves the user's entries alone.
# Cases 1-8 (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; all share one TUI):
# focus-reload, dir-new-file, workflow-refresh, claude-hook, turn-end, chart-file-focus,
# idle-silence, hook-files. A case run alone first opens the view it needs (Dir view, README preview).
# Example: bash tests/e2e/third_party/tui_file_checks.sh target/debug/gsdv
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"
source "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  focus-reload 'an external edit stays invisible until the terminal regains focus (focus-in report)' \
  dir-new-file 'a new Markdown file shows in the Dir view only after switching views' \
  workflow-refresh 'a project added on disk shows in the Workflow view after the Refresh quick action' \
  claude-hook "Claude's PostToolUse Write hook (agent-status-hook) reloads the open preview" \
  turn-end 'an agent turn end (OSC 7501) reloads the visible file' \
  chart-file-focus "a chart's file= spec reloads on focus" \
  idle-silence 'no stat pass while idle for 6 s (GSDV_PERF_LOG); focus-in runs one' \
  hook-files 'a start takes the retired hooks of an older gsdv out of the user files, and only those'

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
# Keep the isolated Unix socket path within the native sockaddr limit on macOS.
scratch=$(mktemp -d "/tmp/gsdv-tui-file-checks.XXXXXXXX")
fixture_home="$scratch/home"
workspace="$scratch/ws"
socket="gsdv-tui-file-checks-$$"
pane=filechecks:0.0
notes=/tmp/gsdv-repaint-causes.log

# Stop only the test's isolated terminal and remove its temporary workspace.
cleanup() {
  tmux -L "$socket" kill-server 2>/dev/null || true
  rm -rf "$scratch"
}
trap cleanup EXIT

# Read the current rendered cells.
screen() {
  tmux_capture "$socket" "$pane"
}

# Await presence or disappearance of a rendered label, e.g. wait_label yes 'Version two'.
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

# Assert a label stays absent for 1.5 s: no watcher or poller picks the change up on its own.
stays_absent() {
  local label=$1
  for _ in $(seq 1 30); do
    if screen | grep -qF -- "$label"; then
      printf 'Unexpected %s before a check moment\n%s\n' "$label" "$(screen)" >&2
      return 1
    fi
    sleep 0.05
  done
}

# Left-click the first cell showing `label`, e.g. click_label 'README.md'.
click_label() {
  local label=$1 row col
  tui_capture "$socket" "$pane"
  tui_locate "$label"
  row=$TUI_ROW
  col=$((TUI_COL + 1))
  tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<0;%d;%dM\033[<0;%d;%dm' "$col" "$row" "$col" "$row")"
}

# Expand the workspace root (second row of the Dir view's Root column).
expand_root() {
  tmux -L "$socket" send-keys -t "$pane" -l $'\033[<0;1;2M\033[<0;1;2m'
}

# The terminal reports that it regained focus (what a real terminal sends on window switch).
focus_in() {
  tmux -L "$socket" send-keys -t "$pane" -l $'\033[I'
}

# Run the installed agent hook exactly as Claude / Codex would, with the agent terminal's env.
# Example: agent_hook '{"hook_event_name":"SessionStart","session_id":"s1"}'.
agent_hook() {
  (
    set -a
    # shellcheck disable=SC1091
    source "$scratch/agent.env"
    set +a
    # gsdv blanks these for its Agents; a runner started from Codex / Claude must not leak them.
    unset CODEX_THREAD_ID CLAUDE_PID
    printf '%s' "$1" | "$binary" agent-status-hook
  )
}

# Make the stub agent print TEXT (printf escapes) and wait until it did.
# Example: agent_prints '\033]7501;state=idle\007'.
agent_prints() {
  printf '%s' "$1" >"$scratch/report.new"
  mv "$scratch/report.new" "$scratch/report"
  for _ in $(seq 1 100); do
    [[ -e "$scratch/report" ]] || return 0
    sleep 0.05
  done
  echo 'FAIL: the stub agent printed nothing' >&2
  return 1
}

# Lines this gsdv logged for a stat pass after `since` (ms), e.g. stat_notes 1765000000000.
stat_notes() {
  awk -v since="$1" -v pid="pid=$gsdv_pid" '$1 > since && $2 ~ /^fs\.check/ && $3 == pid' "$notes" 2>/dev/null || true
}

now_ms() {
  python3 -c 'import time; print(int(time.time() * 1000))'
}

# Wait until a stat pass of this app started after `since` (ms): proof that a check moment was
# processed, e.g. the click that opens a file. Example: wait_check_since "$before_click".
wait_check_since() {
  for _ in $(seq 1 250); do
    [[ -n "$(stat_notes "$1")" ]] && return 0
    sleep 0.02
  done
  printf 'FAIL: no stat pass after %s\n' "$1" >&2
  return 1
}

mkdir -p "$fixture_home/bin" "$workspace/gsdv-spec/ps/a111.first-project" "$workspace/charts" "$scratch/runtime"
printf '# Checks\n' >"$workspace/gsdv-spec/r001.root.md"
printf '# Project\n' >"$workspace/gsdv-spec/ps/a111.first-project/root.md"
cat >"$workspace/charts/spec.json" <<'JSON'
{"type": "interval", "title": "Spec Alpha", "data": [{"k": "a", "v": 3}, {"k": "b", "v": 5}],
 "encode": {"x": "k", "y": "v"}}
JSON
fence='```'
# Rewrite README.md with `text` above its file= chart and remember it as `current`.
# Example: write_readme 'Version two' -> README.md shows "Version two", current='Version two'.
write_readme() {
  printf '# Readme\n\n%s\n\n%schart file=charts/spec.json\n%s\n' "$1" "$fence" "$fence" >"$workspace/README.md"
  current=$1
}
write_readme 'Version one'
# The stub agent records the env gsdv gives every agent terminal (hook endpoint, agent id) and prints
# what a test publishes as $scratch/report (printf escapes).
cat >"$fixture_home/bin/codex" <<STUB
#!/bin/sh
env | grep '^GSDV_' | sed "s/=\\(.*\\)/='\\1'/" >"$scratch/agent.env"
printf 'FIXTURE_AGENT_READY\n'
while :; do
  if [ -f "$scratch/report" ]; then
    printf "\$(cat "$scratch/report")"
    rm "$scratch/report"
  fi
  sleep 0.1
done
STUB
chmod +x "$fixture_home/bin/codex"
jq -n --arg path "$workspace" '{active:0, default_agent_kind:"codex",
  runtime_settings:{remote_server_enabled:false},
  workspaces:[{path:$path,agent_kind:"codex",agent_id:"checks-agent"}]}' >"$scratch/store.json"

tmux -L "$socket" -f /dev/null new-session -d -x 150 -y 50 -s filechecks \
  env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
  GSDV_STORE_PATH="$scratch/store.json" GSDV_PERF_LOG=1 PATH="$fixture_home/bin:$PATH" \
  "$binary" tui --fps 30
wait_label yes 'FIXTURE_AGENT_READY'
gsdv_pid=$(tmux -L "$socket" list-panes -t "$pane" -F '#{pane_pid}')
[[ -s "$scratch/agent.env" ]] || { echo 'FAIL: agent env not recorded' >&2; exit 1; }
# What the main area shows: agent, dir (Dir view, root expanded), readme (README preview), workflow.
view=agent

# Open the Dir view with the root expanded. Example: open_dir -> view=dir.
open_dir() {
  tui_quick_action "$socket" "$pane" Dir
  wait_label yes 'Root'
  expand_root
  wait_label yes 'gsdv-spec'
  view=dir
}

# Open README.md in the Dir view and wait for its current text. The preview may still show README
# from an earlier case: wait for the click's own check moment (opening a file stats it) so a later
# write is not picked up by that check. Example: open_readme -> view=readme, "Version two" shown.
open_readme() {
  tui_quick_action "$socket" "$pane" Dir
  wait_label yes 'Root'
  expand_root
  wait_label yes 'README.md'
  before_click=$(now_ms)
  click_label 'README.md'
  wait_check_since "$before_click"
  wait_label yes "$current"
  view=readme
}

# 1. External editor + focus: the preview keeps the old text until the terminal regains focus.
if e2e_case focus-reload; then
tui_quick_action "$socket" "$pane" Dir
wait_label yes 'Root'
expand_root
wait_label yes 'README.md'
click_label 'README.md'
wait_label yes 'Version one'
wait_label yes 'Spec Alpha'
write_readme 'Version two'
stays_absent 'Version two'
focus_in
wait_label yes 'Version two'
echo 'ok 1: external edit shows when the terminal regains focus'
view=readme
fi

# 2. Dir view: a Markdown file created on disk shows after switching views. The Folder column
#    beside the preview lists the root and must not pick the file up on its own.
if e2e_case dir-new-file; then
[[ "$view" == readme ]] || open_dir
printf '# Late\n' >"$workspace/late-note.md"
wait_label yes 'gsdv-spec'
stays_absent 'late-note.md'
tui_quick_action "$socket" "$pane" Workflow
wait_label yes 'first-project'
tui_quick_action "$socket" "$pane" Dir
wait_label yes 'Root'
expand_root
wait_label yes 'late-note.md'
echo 'ok 2: new Markdown file shows in the Dir view after switching views'
view=dir
fi

# 3. Workflow view: a project added on disk shows after the Refresh quick action.
if e2e_case workflow-refresh; then
tui_quick_action "$socket" "$pane" Workflow
wait_label yes 'first-project'
mkdir -p "$workspace/gsdv-spec/ps/b222.second-project"
printf '# Project\n' >"$workspace/gsdv-spec/ps/b222.second-project/root.md"
stays_absent 'second-project'
tui_quick_action "$socket" "$pane" Refresh
wait_label yes 'second-project'
echo 'ok 3: Refresh quick action re-reads the workflow tree'
view=workflow
fi

# 4. Claude Write hook: PostToolUse names the file and the open preview reloads.
if e2e_case claude-hook; then
open_readme
write_readme 'Version three'
stays_absent 'Version three'
agent_hook "{\"hook_event_name\":\"PostToolUse\",\"tool_name\":\"Write\",\"tool_input\":{\"file_path\":\"$workspace/README.md\"}}"
wait_label yes 'Version three'
echo 'ok 4: Claude PostToolUse hook reloads the written file'
fi

# 5. Codex has no per-file hook: the end of an agent's turn checks the visible files once.
if e2e_case turn-end; then
[[ "$view" == readme ]] || open_readme
agent_prints '\033]7501;state=wor'
agent_prints 'king:app=codex\033\\'
write_readme 'Version four'
stays_absent 'Version four'
agent_prints '\033]7501;state=done:app=codex\033\\'
wait_label yes 'Version four'
echo 'ok 5: agent turn end (OSC 7501) reloads the visible file'
fi

# 6. A chart's `file=` spec is checked at the same moments.
if e2e_case chart-file-focus; then
[[ "$view" == readme ]] || { open_readme; wait_label yes 'Spec Alpha'; }
sed -i '' 's/Spec Alpha/Spec Bravo/' "$workspace/charts/spec.json"
stays_absent 'Spec Bravo'
focus_in
wait_label yes 'Spec Bravo'
echo 'ok 6: file= chart spec reloads on focus'
fi

# 7. Idle: no stat pass at all while nothing happens; a focus-in logs one right away.
if e2e_case idle-silence; then
sleep 1
idle_from=$(now_ms)
sleep 6
if [[ -n "$(stat_notes "$idle_from")" ]]; then
  printf 'FAIL: stat passes while idle\n%s\n' "$(stat_notes "$idle_from")" >&2
  exit 1
fi
[[ -n "$(stat_notes 0)" ]] || { echo 'FAIL: stat passes are not logged at all' >&2; exit 1; }
focus_in
for _ in $(seq 1 100); do
  [[ -n "$(stat_notes "$idle_from")" ]] && break
  sleep 0.05
done
[[ -n "$(stat_notes "$idle_from")" ]] || { echo 'FAIL: focus-in logged no stat pass' >&2; exit 1; }
echo 'ok 7: no stat pass in 6 s of idle; focus-in runs one'
fi

# 8. Hook files of an older gsdv, next to entries of the user, in a private HOME without
#    GSDV_STORE_PATH (an isolated store installs nothing).
if e2e_case hook-files; then
user_home="$scratch/user"
hook="$user_home/.gsdv/hooks/agent-status-hook"
mkdir -p "$user_home/.codex" "$user_home/.claude"
jq -n --arg hook "$hook" '
  def ours: {hooks: [{type: "command", command: $hook, timeout: 5, statusMessage: "updating gsdv agent status"}]};
  def theirs: {hooks: [{type: "command", command: "/opt/my-agent-status-hook --log"}]};
  {hooks: {SessionStart: [ours], Stop: [ours, theirs], UserPromptSubmit: [ours],
           PreModelRequest: [ours], PostModelRequest: [theirs, ours]}}' >"$user_home/.codex/hooks.json"
printf '[hooks.state]\n"%s:stop:1:0" = { trusted_hash = "sha256:user" }\n' "$user_home/.codex/hooks.json" >"$user_home/.codex/config.toml"
jq -n --arg hook "$hook" '
  def ours: {hooks: [{type: "command", command: $hook, timeout: 5}]};
  def theirs: {hooks: [{type: "command", command: "say done"}]};
  {model: "opus", hooks: {SessionStart: [ours], UserPromptSubmit: [ours], Stop: [theirs, ours], SessionEnd: [ours],
    PreToolUse: [{matcher: "Bash", hooks: [{type: "command", command: "guard"}]}, (ours + {matcher: "Write|Edit|MultiEdit|NotebookEdit"})]}}' >"$user_home/.claude/settings.json"
# Start gsdv as that user until its startup installation is through, then end it.
# Example: start_user_gsdv -> ~/.claude/skills/gsdv-wf exists.
start_user_gsdv() {
  tmux -L "$socket" new-session -d -x 150 -y 50 -s hookfiles \
    env -u GSDV_HOOK_ENDPOINT -u GSDV_STORE_PATH -u CODEX_HOME -u CLAUDE_CONFIG_DIR HOME="$user_home" \
    XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" PATH="$fixture_home/bin:$PATH" "$binary" tui
  for _ in $(seq 1 100); do
    [[ -d "$user_home/.claude/skills/gsdv-wf" ]] && break # installed after the hooks
    sleep 0.1
  done
  sleep 1
  tmux -L "$socket" kill-session -t hookfiles
}
start_user_gsdv
jq -e --arg hook "$hook" '
  (.hooks | keys) == ["PostModelRequest", "SessionStart", "Stop"]
  and [.hooks.Stop[].hooks[].command] == ["/opt/my-agent-status-hook --log"] and .hooks.Stop[1].hooks != []
  and [.hooks.PostModelRequest[].hooks[].command] == ["/opt/my-agent-status-hook --log"]
  and [.hooks.SessionStart[].hooks[].command] == [$hook]' "$user_home/.codex/hooks.json" >/dev/null ||
  { echo 'FAIL: ~/.codex/hooks.json' >&2; cat "$user_home/.codex/hooks.json" >&2; exit 1; }
grep -qF ':stop:1:0" = { trusted_hash = "sha256:user" }' "$user_home/.codex/config.toml" &&
  [[ $(grep -c 'trusted_hash' "$user_home/.codex/config.toml") == 2 ]] && grep -q 'session_start:0:0' "$user_home/.codex/config.toml" ||
  { echo 'FAIL: ~/.codex/config.toml' >&2; cat "$user_home/.codex/config.toml" >&2; exit 1; }
jq -e --arg hook "$hook" '
  .model == "opus" and (.hooks | keys) == ["PostToolUse", "PreToolUse", "SessionStart", "Stop"]
  and [.hooks.Stop[].hooks[].command] == ["say done"] and [.hooks.PreToolUse[].hooks[].command] == ["guard"]
  and [.hooks.SessionStart[].hooks[].command, .hooks.PostToolUse[].hooks[].command] == [$hook, $hook]' "$user_home/.claude/settings.json" >/dev/null ||
  { echo 'FAIL: ~/.claude/settings.json' >&2; cat "$user_home/.claude/settings.json" >&2; exit 1; }
# A second start changes nothing; a file that is not JSON is left as it is.
before=$(cat "$user_home/.codex/hooks.json" "$user_home/.codex/config.toml")
printf '{"hooks": ' >"$user_home/.claude/settings.json"
rm -r "$user_home/.claude/skills"
start_user_gsdv
[[ $(cat "$user_home/.codex/hooks.json" "$user_home/.codex/config.toml") == "$before" ]] || { echo 'FAIL: a second start rewrote the Codex files' >&2; exit 1; }
[[ $(cat "$user_home/.claude/settings.json") == '{"hooks": ' ]] || { echo 'FAIL: a broken settings.json was overwritten' >&2; exit 1; }
echo "ok 8: retired hooks leave the user's hook files, the user's own entries and their trust stay"
fi
printf 'PASS: tui file checks run only at explicit moments\n'
