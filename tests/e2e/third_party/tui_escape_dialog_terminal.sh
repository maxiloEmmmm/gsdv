#!/usr/bin/env bash
# Verify in the terminal frontend that the Escape which closes a dialog belongs to the dialog
# only: the Agent terminal underneath must not receive the ESC byte (`^[` under `cat -v`).
# A stub `codex` records every byte its PTY receives; the script types `a`, opens and closes
# Quick actions with Escape (three rounds), types `b`, and expects the recorded input to be `ab`.
# Then the mouse: typing `m` makes the stub turn on mouse reporting (1000/1002/1006); wheel events
# over the Agent pane (vertical, horizontal 66/67, Shift+horizontal) must reach it as exact SGR
# reports at the pane-relative cell. A stub `hx` (Helix page) starts with the same modes and gets
# press / drag / release in SGR, then, after `n` turns SGR off, in normal encoding plus a
# horizontal wheel.
# Cases share one TUI session but not each other's state (E2E_ONLY=<case>[,…] runs only those,
# E2E_ONLY=list lists them): escape-dialog, agent-mouse, helix-mouse.
# Example: bash tests/e2e/third_party/tui_escape_dialog_terminal.sh target/debug/gsdv
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"
source "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  escape-dialog 'Escape closing Quick actions never reaches the Agent terminal (no ^[)' \
  agent-mouse 'vertical / horizontal / Shift wheel over the Agent pane reach it as exact SGR reports' \
  helix-mouse 'Helix page gets press / drag / release in SGR and normal encoding, horizontal wheel'

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
# Keep the isolated Unix socket path within the native sockaddr limit on macOS.
scratch=$(mktemp -d "/tmp/gsdv-tui-esc.XXXXXXXX")
fixture_home="$scratch/home"
workspace="$scratch/workspace"
keylog="$scratch/agent-keys.bin"
hxlog="$scratch/helix-keys.bin"
socket="gsdv-tui-esc-$$"
pane=esc:0.0

# Stop only the test's isolated terminal and remove its temporary workspace.
cleanup() {
  tmux -L "$socket" kill-server 2>/dev/null || true
  rm -rf "${scratch:?}"
}
trap cleanup EXIT

# Read the current rendered cells, e.g. "Quick actions" in the palette title.
screen() {
  tmux_capture "$socket" "$pane"
}

# Await presence or disappearance of a rendered label, e.g. wait_label yes 'Quick actions'.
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

# Bytes a stub received so far, `cat -v` style, e.g. "a^[b"; the log defaults to the agent's.
received() {
  local log=${1:-$keylog}
  if [[ -f "$log" ]]; then LC_ALL=C cat -v "$log"; fi
}

# Send raw bytes to the TUI (as the outer terminal would) and expect exactly `expected` (`cat -v`
# form) to be appended to `log`. Example: expect_child "$keylog" $'\e[<67;6;3M' '^[[<67;6;3M'.
expect_child() {
  local log=$1 input=$2 expected=$3 before got
  before=$(received "$log")
  tmux -L "$socket" send-keys -t "$pane" -l "$input"
  for _ in $(seq 1 250); do
    got=$(received "$log")
    [[ "$got" == "$before$expected" ]] && return 0
    sleep 0.04
  done
  printf 'FAIL expected the child to receive %s, got %q\n' "$expected" "${got#"$before"}" >&2
  return 1
}

# Await the key log ending with `suffix`, e.g. wait_received b.
wait_received() {
  for _ in $(seq 1 250); do
    [[ "$(received)" == *"$1" ]] && return 0
    sleep 0.04
  done
  printf 'Agent never received %s, got %q\n' "$1" "$(received)" >&2
  return 1
}

mkdir -p "$fixture_home/bin" "$workspace/gsdv-spec" "$scratch/runtime"
printf '# Escape\n' >"$workspace/gsdv-spec/r001.root.md"
# Stub agent: raw PTY, every received byte appended to the key log at once.
cat >"$fixture_home/bin/codex" <<STUB
#!/bin/sh
stty raw -echo
printf 'KEYLOG READY\\r\\n'
exec perl -e 'open(my \$f, ">>", \$ARGV[0]) or die; binmode \$f;
  while (sysread(STDIN, my \$b, 1)) { syswrite(\$f, \$b);
    syswrite(STDOUT, "\\e[?1000h\\e[?1002h\\e[?1006h") if \$b eq "m"; }' '$keylog'
STUB
# Stub Helix: same logger, mouse reporting on from the start; \`n\` turns SGR off.
cat >"$fixture_home/bin/hx" <<STUB
#!/bin/sh
if [ "\${1:-}" = "--version" ]; then printf 'helix fixture\\n'; exit 0; fi
stty raw -echo
printf 'HXLOG READY\\r\\n\\033[?1000h\\033[?1002h\\033[?1006h'
exec perl -e 'open(my \$f, ">>", \$ARGV[0]) or die; binmode \$f;
  while (sysread(STDIN, my \$b, 1)) { syswrite(\$f, \$b);
    syswrite(STDOUT, "\\e[?1006l") if \$b eq "n"; }' '$hxlog'
STUB
chmod +x "$fixture_home/bin/codex" "$fixture_home/bin/hx"
jq -n --arg path "$workspace" '{active:0, default_agent_kind:"codex",
  runtime_settings:{remote_server_enabled:false, pomodoro_enabled:false},
  workspaces:[{path:$path,agent_kind:"codex"}]}' > "$scratch/store.json"

tui_started=no
# Start the TUI with the stub Agent once; every case calls it, later calls return at once.
# Example: start_tui -> the pane shows 'KEYLOG READY'.
start_tui() {
  [[ "$tui_started" == yes ]] && return 0
  tmux -L "$socket" -f /dev/null new-session -d -x 120 -y 40 -s esc \
    env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
    GSDV_STORE_PATH="$scratch/store.json" PATH="$fixture_home/bin:$PATH" \
    "$binary" tui --fps 60
  wait_label yes 'KEYLOG READY'
  tui_started=yes
}

if e2e_case escape-dialog; then
  start_tui
  tmux -L "$socket" send-keys -t "$pane" -l 'a'
  wait_received a
  for _ in 1 2 3; do
    tui_open_quick_actions "$socket" "$pane"
    wait_label yes 'Quick actions'
    tmux -L "$socket" send-keys -t "$pane" Escape
    wait_label no 'Quick actions'
  done
  tmux -L "$socket" send-keys -t "$pane" -l 'b'
  wait_received b
  got=$(received)
  if [[ "$got" != ab ]]; then
    printf 'FAIL the Agent terminal received %q (expected ab): the dialog Escape leaked as ^[\n' "$got" >&2
    exit 1
  fi
  printf 'PASS 3 x (open Quick actions -> Escape): the Agent terminal received only %s, no ^[\n' "$got"
fi

# Mouse into the Agent pane: `m` turns on mouse reporting in the stub. The pane body starts where
# its first output row is painted; aim at body cell (5, 2), reported 1-based as 6;3.
if e2e_case agent-mouse; then
  start_tui
  tmux -L "$socket" send-keys -t "$pane" -l 'm'
  wait_received m
  sleep 0.3
  tui_capture "$socket" "$pane"
  tui_locate 'KEYLOG READY'
  x=$((TUI_COL + 5))
  y=$((TUI_ROW + 2))
  # A vertical wheel step scrolls three lines: three reports.
  expect_child "$keylog" $'\e[<65;'"$x;$y"'M' '^[[<65;6;3M^[[<65;6;3M^[[<65;6;3M'
  # Horizontal wheel right / left and Shift+horizontal (macOS Shift+wheel): one report each.
  expect_child "$keylog" $'\e[<67;'"$x;$y"'M' '^[[<67;6;3M'
  expect_child "$keylog" $'\e[<66;'"$x;$y"'M' '^[[<66;6;3M'
  expect_child "$keylog" $'\e[<71;'"$x;$y"'M' '^[[<71;6;3M'
  printf 'PASS Agent pane: vertical, horizontal and Shift+horizontal wheel reached the child at 6;3\n'
fi

# Helix page: left press at cell (2, 1), drag to (6, 1), release; SGR first.
if e2e_case helix-mouse; then
  start_tui
  tui_quick_action "$socket" "$pane" Helix
  wait_label yes 'HXLOG READY'
  sleep 0.3
  tui_capture "$socket" "$pane"
  tui_locate 'HXLOG READY'
  x0=$((TUI_COL + 2))
  x1=$((TUI_COL + 6))
  y=$((TUI_ROW + 1))
  expect_child "$hxlog" $'\e[<0;'"$x0;$y"'M' '^[[<0;3;2M'
  expect_child "$hxlog" $'\e[<32;'"$x1;$y"'M' '^[[<32;7;2M'
  expect_child "$hxlog" $'\e[<0;'"$x1;$y"'m' '^[[<0;7;2m'
  # `n` turns SGR off: normal encoding, 32 + code / column / row, release as button 3.
  tmux -L "$socket" send-keys -t "$pane" -l 'n'
  wait_received_in() { for _ in $(seq 1 250); do [[ "$(received "$hxlog")" == *"$1" ]] && return 0; sleep 0.04; done; return 1; }
  wait_received_in n || { printf 'FAIL Helix never received n\n' >&2; exit 1; }
  sleep 0.3
  expect_child "$hxlog" $'\e[<0;'"$x0;$y"'M' '^[[M #"'
  expect_child "$hxlog" $'\e[<32;'"$x1;$y"'M' "^[[M@'\""
  expect_child "$hxlog" $'\e[<0;'"$x1;$y"'m' "^[[M#'\""
  # Horizontal wheel right in normal encoding: 32 + 67 = `c`.
  expect_child "$hxlog" $'\e[<67;'"$x0;$y"'M' '^[[Mc#"'
  printf 'PASS Helix: press / drag / release in SGR and normal encoding, horizontal wheel 67\n'
fi
