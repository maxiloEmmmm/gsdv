#!/usr/bin/env bash
# Verify in the terminal frontend that the Escape which closes a dialog belongs to the dialog
# only: the Agent terminal underneath must not receive the ESC byte (`^[` under `cat -v`).
# A stub `codex` records every byte its PTY receives; the script types `a`, opens and closes
# Quick actions with Escape (three rounds), types `b`, and expects the recorded input to be `ab`.
# Example: bash tests/e2e/third_party/tui_escape_dialog_terminal.sh target/debug/gsdv
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
# Keep the isolated Unix socket path within the native sockaddr limit on macOS.
scratch=$(mktemp -d "/tmp/gsdv-tui-esc.XXXXXXXX")
fixture_home="$scratch/home"
workspace="$scratch/workspace"
keylog="$scratch/agent-keys.bin"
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
  tmux -L "$socket" capture-pane -p -t "$pane"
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

# Bytes the stub agent received so far, `cat -v` style, e.g. "a^[b".
received() {
  if [[ -f "$keylog" ]]; then LC_ALL=C cat -v "$keylog"; fi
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
  while (sysread(STDIN, my \$b, 1)) { syswrite(\$f, \$b); }' '$keylog'
STUB
chmod +x "$fixture_home/bin/codex"
jq -n --arg path "$workspace" '{active:0, default_agent_kind:"codex",
  runtime_settings:{remote_server_enabled:false, pomodoro_enabled:false},
  workspaces:[{path:$path,agent_kind:"codex"}]}' > "$scratch/store.json"

tmux -L "$socket" -f /dev/null new-session -d -x 120 -y 40 -s esc \
  env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
  GSDV_STORE_PATH="$scratch/store.json" PATH="$fixture_home/bin:$PATH" \
  "$binary" tui --fps 60
wait_label yes 'KEYLOG READY'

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
