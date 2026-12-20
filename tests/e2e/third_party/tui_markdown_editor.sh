#!/usr/bin/env bash
# The TUI Markdown editor (Dir view workbench) in a real terminal:
#   arrow-keys    UTF-8 cursor movement with all four arrow keys, observed in the saved file;
#   saved-leave   after [Save] every way out is free: switching file, the Agent view, the
#                 workspace terminal, another workspace and Ctrl+Q never ask "Save changes?";
#   edit-again    after a save a new edit asks again on each way out (Cancel stays), and the
#                 prompt's Save writes the file and then goes where the click asked;
#   keys-follow   after leaving the editor, typed keys reach the Agent and the workspace terminal,
#                 never the hidden editor (the file and its draft stay as saved).
# Each case starts its own TUI on fresh files (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list
# lists them). Stub `codex` agents and the `$SHELL` stub log every byte their PTY receives.
# Example: bash tests/e2e/third_party/tui_markdown_editor.sh target/release-fast/gsdv
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"
source "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  arrow-keys 'UTF-8 Markdown editor cursor movement with all four arrow keys' \
  saved-leave 'after Save: switch file, Agent view, Terminal, other workspace, Ctrl+Q ask nothing' \
  edit-again 'after Save a new edit asks on each way out; the prompt Save writes, then navigates' \
  keys-follow 'after leaving the editor typed keys reach the Agent / workspace terminal, not the editor'

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
# Keep the isolated Unix socket path within the native sockaddr limit on macOS.
scratch=$(mktemp -d "/tmp/gsdv-tui-md-editor.XXXXXXXX")
socket="gsdv-tui-md-editor-$$"
pane=mdedit:0.0

# Stop only the test's isolated terminal and remove its temporary files.
cleanup() {
  tmux -L "$socket" kill-server 2>/dev/null || true
  rm -rf "${scratch:?}"
}
trap cleanup EXIT

# Read the current rendered cells.
screen() {
  tmux_capture "$socket" "$pane"
}

# Await presence or disappearance of a rendered label, e.g. wait_label yes '[Edit]'.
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
  printf 'FAIL: expected %s = %s\n%s\n' "$label" "$expected" "${cells:-TUI closed}" >&2
  return 1
}

# Assert the unsaved prompt stays away for 1.2 s after a navigation, e.g. no_prompt 'switch file'.
no_prompt() {
  for _ in $(seq 1 30); do
    if screen | grep -qF 'Unsaved Markdown'; then
      printf 'FAIL: %s asked "Save changes?" after a save\n%s\n' "$1" "$(screen)" >&2
      return 1
    fi
    sleep 0.04
  done
}

# Assert the unsaved prompt shows, e.g. expect_prompt 'Back to Agent'.
expect_prompt() {
  for _ in $(seq 1 250); do
    screen | grep -qF 'Unsaved Markdown' && return 0
    sleep 0.04
  done
  printf 'FAIL: %s with an unsaved edit did not ask "Save changes?"\n%s\n' "$1" "$(screen)" >&2
  return 1
}

# Click the cell `dx` cells right of the first rendered `label`, e.g. click_label '[Save]' 1.
click_label() {
  local label=$1 dx=${2:-1} col
  for _ in $(seq 1 250); do
    tui_capture "$socket" "$pane"
    if tui_locate "$label"; then
      col=$((TUI_COL + dx))
      tmux -L "$socket" send-keys -t "$pane" -l \
        "$(printf '\033[<0;%d;%dM\033[<0;%d;%dm' "$col" "$TUI_ROW" "$col" "$TUI_ROW")"
      return 0
    fi
    sleep 0.04
  done
  printf 'FAIL: no %s to click\n%s\n' "$label" "$(screen)" >&2
  return 1
}

# Bytes a stub received so far, `cat -v` style, e.g. "a^Mb".
received() {
  if [[ -f "$1" ]]; then LC_ALL=C cat -v "$1"; fi
}

# Type `text` and expect exactly it appended to the stub log `log`, e.g. type_into "$agent_log" zq.
type_into() {
  local log=$1 text=$2 before got
  before=$(received "$log")
  tmux -L "$socket" send-keys -t "$pane" -l "$text"
  for _ in $(seq 1 150); do
    got=$(received "$log")
    [[ "$got" == "$before$text" ]] && return 0
    sleep 0.04
  done
  printf 'FAIL: typed %s went elsewhere; %s got %q\n%s\n' "$text" "${log##*/}" "${got#"$before"}" "$(screen)" >&2
  return 1
}

# Await `needle` in file `path`, e.g. wait_file "$alpha/README.md" 'S1'.
wait_file() {
  for _ in $(seq 1 250); do
    grep -qF -- "$2" "$1" && return 0
    sleep 0.04
  done
  printf 'FAIL: %s never contained %s\n%s\n' "$1" "$2" "$(cat "$1")" >&2
  return 1
}

# Write the two workspaces, stubs and store, then start the TUI on alpha's Agent view.
# Example: start_tui -> alpha's agent shows 'AGENT alpha READY'.
start_tui() {
  tmux -L "$socket" kill-server 2>/dev/null || true
  rm -rf "${scratch:?}"/*
  home="$scratch/home"
  alpha="$scratch/w/alpha-ws"
  beta="$scratch/w/beta-ws"
  agent_log="$scratch/agent-alpha.bin"
  beta_log="$scratch/agent-beta.bin"
  term_log="$scratch/terminal.bin"
  mkdir -p "$home/bin" "$alpha" "$beta" "$scratch/runtime"
  printf '# Alpha readme\n\nbody line\n' >"$alpha/README.md"
  printf '# Alpha notes\n\nnotes body\n' >"$alpha/notes.md"
  printf '# Beta readme\n' >"$beta/README.md"
  # Stub agent: raw PTY, every received byte appended to its workspace's key log at once.
  cat >"$home/bin/codex" <<STUB
#!/bin/sh
name=\$(basename "\$PWD" -ws)
stty raw -echo
printf 'AGENT %s READY\\r\\n' "\$name"
exec perl -e 'open(my \$f, ">>", \$ARGV[0]) or die; binmode \$f;
  while (sysread(STDIN, my \$b, 1)) { syswrite(\$f, \$b); }' "$scratch/agent-\$name.bin"
STUB
  # Stub workspace terminal shell: the same logger.
  cat >"$home/bin/stub-shell" <<STUB
#!/bin/sh
stty raw -echo
printf 'SHELL READY\\r\\n'
exec perl -e 'open(my \$f, ">>", \$ARGV[0]) or die; binmode \$f;
  while (sysread(STDIN, my \$b, 1)) { syswrite(\$f, \$b); }' '$term_log'
STUB
  chmod +x "$home/bin/codex" "$home/bin/stub-shell"
  jq -n --arg a "$alpha" --arg b "$beta" '{active:0, default_agent_kind:"codex",
    runtime_settings:{remote_server_enabled:false, pomodoro_enabled:false},
    workspaces:[{path:$a,agent_kind:"codex",agent_id:"alpha-agent"},
                {path:$b,agent_kind:"codex",agent_id:"beta-agent"}]}' >"$scratch/store.json"
  tmux -L "$socket" -f /dev/null new-session -d -x 120 -y 40 -s mdedit -c "$alpha" \
    env -u GSDV_HOOK_ENDPOINT HOME="$home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
    GSDV_STORE_PATH="$scratch/store.json" PATH="$home/bin:$PATH" SHELL="$home/bin/stub-shell" \
    "$binary" tui --fps 60
  wait_label yes 'AGENT alpha READY'
}

# Open `file` of the active workspace in the Dir view, in Edit mode. Example: open_editor README.md.
open_editor() {
  # The Dir view's first row starts with its Root column.
  [[ "$(screen | head -n 1)" == Root* ]] || tui_quick_action "$socket" "$pane" Dir
  wait_label yes 'Root'
  tmux -L "$socket" send-keys -t "$pane" -l $'\033[<0;1;2M\033[<0;1;2m'
  click_label "$1"
  wait_label yes '[Edit]'
  click_label '[Edit]'
  wait_label yes '[Edit]'
  sleep 0.3
}

# Type `text` into the open editor and save it with [Save]; waits for the file and a clean mark.
# Example: edit_and_save "$alpha/README.md" S1.
edit_and_save() {
  tmux -L "$socket" send-keys -t "$pane" -l "$2"
  wait_label yes "$2"
  click_label '[Save]'
  wait_file "$1" "$2"
  for _ in $(seq 1 250); do
    screen | grep -q '\*$' || return 0
    sleep 0.04
  done
  printf 'FAIL: the draft still shows * after its save\n%s\n' "$(screen)" >&2
  return 1
}

if e2e_case arrow-keys; then
  start_tui
  printf '%s\n%s\n%s' \
    '0123456789012345678901234567890123456789012345678901234567890123456789012345678901234567890123456789' \
    '短' \
    'ABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUV' \
    >"$alpha/README.md"
  open_editor README.md
  wait_label yes '0123456789'
  # Cursor starts at EOF. Up preserves column across a short UTF-8 line; Left/Right
  # move by characters. Insertions make every movement observable in the saved file.
  tmux -L "$socket" send-keys -t "$pane" Up Up Left Left Right
  tmux -L "$socket" send-keys -t "$pane" -l 'X'
  tmux -L "$socket" send-keys -t "$pane" Down
  tmux -L "$socket" send-keys -t "$pane" -l 'Y'
  tmux -L "$socket" send-keys -t "$pane" Down
  tmux -L "$socket" send-keys -t "$pane" -l 'Z'
  click_label '[Save]'
  wait_file "$alpha/README.md" '短Y'
  lines=()
  while IFS= read -r line || [[ -n "$line" ]]; do lines+=("$line"); done <"$alpha/README.md"
  [[ "${lines[0]}" == '012345678901234567890123456789012345678901234567890123456789012345678901234567890123456789012345678X9' ]] || {
    printf 'FAIL: Up/Left/Right produced the wrong first line\n%s\n' "${lines[0]}" >&2
    exit 1
  }
  [[ "${lines[1]}" == '短Y' ]] || {
    printf 'FAIL: Down did not land at the UTF-8 short-line end\n%s\n' "${lines[1]}" >&2
    exit 1
  }
  [[ "${lines[2]}" == 'ABCZDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUVWXYZABCDEFGHIJKLMNOPQRSTUV' ]] || {
    printf 'FAIL: the second Down did not preserve the new display column\n%s\n' "${lines[2]}" >&2
    exit 1
  }
  printf 'PASS arrow-keys: Up/Down/Left/Right across UTF-8 and long lines\n'
fi

if e2e_case saved-leave; then
  start_tui
  # Switch file.
  open_editor README.md
  edit_and_save "$alpha/README.md" 'S1'
  click_label 'notes.md'
  no_prompt 'switching to notes.md'
  wait_label yes 'notes body'
  # Back to the Agent view, then type there and switch workspace (the rail).
  open_editor README.md
  edit_and_save "$alpha/README.md" 'S2'
  tui_quick_action "$socket" "$pane" Back
  no_prompt 'Back to the Agent view'
  wait_label yes 'AGENT alpha READY'
  type_into "$agent_log" 'hi'
  click_label 'beta-ws' 0
  no_prompt 'switching workspace'
  wait_label yes 'AGENT beta READY'
  click_label 'alpha-ws' 0
  no_prompt 'switching back to alpha'
  wait_label yes 'AGENT alpha READY'
  # The workspace terminal.
  open_editor README.md
  edit_and_save "$alpha/README.md" 'S3'
  tui_quick_action "$socket" "$pane" Terminal
  no_prompt 'opening the workspace terminal'
  wait_label yes 'SHELL READY'
  type_into "$term_log" 'ls'
  tui_quick_action "$socket" "$pane" Back
  no_prompt 'Back from the terminal'
  wait_label yes 'AGENT alpha READY'
  # Quit.
  open_editor README.md
  edit_and_save "$alpha/README.md" 'S4'
  tmux -L "$socket" send-keys -t "$pane" C-q
  for _ in $(seq 1 250); do
    cells=$(screen 2>/dev/null) || break
    [[ "$cells" == *'Unsaved Markdown'* ]] && { printf 'FAIL: Ctrl+Q asked "Save changes?"\n' >&2; exit 1; }
    sleep 0.04
  done
  if tmux -L "$socket" has-session -t mdedit 2>/dev/null; then
    printf 'FAIL: Ctrl+Q did not quit after a save\n%s\n' "$(screen)" >&2
    exit 1
  fi
  grep -qF 'S1S2S3S4' "$alpha/README.md" || {
    printf 'FAIL: README lost a save\n%s\n' "$(cat "$alpha/README.md")" >&2
    exit 1
  }
  printf 'PASS saved-leave: no prompt after Save on any way out\n'
fi

if e2e_case edit-again; then
  start_tui
  open_editor README.md
  edit_and_save "$alpha/README.md" 'S1'
  tmux -L "$socket" send-keys -t "$pane" -l 'E2'
  wait_label yes 'S1E2'
  # Each way out asks; Cancel (Esc) stays on the draft.
  click_label 'notes.md'
  expect_prompt 'switching file'
  tmux -L "$socket" send-keys -t "$pane" Escape
  wait_label no 'Unsaved Markdown'
  tui_quick_action "$socket" "$pane" Back
  expect_prompt 'Back to the Agent view'
  tmux -L "$socket" send-keys -t "$pane" Escape
  wait_label no 'Unsaved Markdown'
  tui_quick_action "$socket" "$pane" Terminal
  expect_prompt 'opening the workspace terminal'
  # The prompt's Save writes the draft, then opens the terminal it was asked for.
  tmux -L "$socket" send-keys -t "$pane" -l 's'
  wait_file "$alpha/README.md" 'S1E2'
  wait_label yes 'SHELL READY'
  tui_quick_action "$socket" "$pane" Back
  no_prompt 'Back after the prompt saved'
  wait_label yes 'AGENT alpha READY'
  printf 'PASS edit-again: a new edit asks; the prompt Save writes and navigates\n'
fi

if e2e_case keys-follow; then
  start_tui
  open_editor README.md
  edit_and_save "$alpha/README.md" 'S1'
  saved=$(cat "$alpha/README.md")
  tui_quick_action "$socket" "$pane" Back
  wait_label yes 'AGENT alpha READY'
  type_into "$agent_log" 'zq'
  tui_quick_action "$socket" "$pane" Terminal
  wait_label yes 'SHELL READY'
  type_into "$term_log" 'pwd'
  tui_quick_action "$socket" "$pane" Back
  wait_label yes 'AGENT alpha READY'
  # The editor got none of it: the Dir view shows the saved file without a draft mark.
  tui_quick_action "$socket" "$pane" Dir
  no_prompt 'opening Dir'
  wait_label yes 'Alpha readme'
  if screen | grep -q '\*$' || screen | grep -qF 'zq'; then
    printf 'FAIL: keys typed on other views reached the hidden editor\n%s\n' "$(screen)" >&2
    exit 1
  fi
  [[ "$(cat "$alpha/README.md")" == "$saved" ]] || {
    printf 'FAIL: README changed after leaving the editor\n%s\n' "$(cat "$alpha/README.md")" >&2
    exit 1
  }
  printf 'PASS keys-follow: typed keys follow the view, the editor keeps its save\n'
fi
