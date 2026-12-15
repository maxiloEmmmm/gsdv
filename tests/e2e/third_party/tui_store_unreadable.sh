#!/usr/bin/env bash
# A store this version cannot read (an old NMK ledger: a `"merged"` merge status and a string
# `waits_for`) opens the TUI with a gold banner at the top that names the file, line and column,
# keeps it for the whole session, and leaves the file byte-for-byte as it was, through startup
# saves and quitting.
# Example: bash tests/e2e/third_party/tui_store_unreadable.sh target/release-fast/gsdv
set -euo pipefail

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
source "$repo_root/tests/e2e/fixtures/tmux_capture.sh"
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
# Keep the isolated Unix socket path within the native sockaddr limit on macOS.
scratch=$(mktemp -d "/tmp/gsdv-tui-badstore.XXXXXXXX")
fixture_home="$scratch/home"
workspace="$scratch/workspace"
store="$scratch/store.json"
socket="gsdv-tui-badstore-$$"
pane=badstore:0.0

# Stop only the test's isolated terminal and remove its temporary workspace.
cleanup() {
  tmux -L "$socket" kill-server 2>/dev/null || true
  rm -rf "${scratch:?}"
}
trap cleanup EXIT

# Read the current rendered cells, e.g. the banner on the top rows.
screen() {
  tmux_capture "$socket" "$pane"
}

# Await a rendered label, e.g. wait_label 'Store unreadable'.
wait_label() {
  local label=$1 cells
  for _ in $(seq 1 250); do
    cells=$(screen) || break
    [[ "$cells" == *"$label"* ]] && return 0
    sleep 0.04
  done
  printf 'Expected %s\n%s\n' "$label" "${cells:-TUI closed}" >&2
  return 1
}

mkdir -p "$fixture_home/bin" "$workspace" "$scratch/runtime"
printf '# Bad store\n' >"$workspace/README.md"
cat >"$fixture_home/bin/codex" <<'STUB'
#!/bin/sh
exec cat
STUB
chmod +x "$fixture_home/bin/codex"
jq -n --arg path "$workspace" '{active:0, language:"english",
  runtime_settings:{remote_server_enabled:false, pomodoro_enabled:false},
  workspaces:[{path:$path, agent_kind:"codex", nmk:{enabled:true, changes:{c1:{
    source_n:"n-ws", manager:"m1", kind:"development", text:"old", workers:["k1"],
    results:{k1:"done"}, merges:{k1:{merged:{files:["a.rs"]}}},
    blocks:[{id:1, action:"land", reason:"wait", since:0, waits_for:"c7"}]}}}}]}' >"$store"
cp "$store" "$scratch/original.json"

tmux -L "$socket" -f /dev/null new-session -d -x 120 -y 40 -s badstore \
  env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
  GSDV_STORE_PATH="$store" PATH="$fixture_home/bin:$PATH" \
  "$binary" tui --fps 30 --agent=codex
wait_label 'Store unreadable (file kept, nothing will be saved): '

# The banner sits on the top rows and carries the path and the parser's line and column.
top=$(screen | head -n 3 | tr -d '\n')
[[ "$top" == "Store unreadable (file kept, nothing will be saved): "* ]] || {
  printf 'banner is not at the top:\n%s\n' "$(screen)" >&2
  exit 1
}
[[ "$top" == *"store.json"* && "$top" == *"line "* && "$top" == *"column "* ]] || {
  printf 'banner lacks the file, line or column:\n%s\n' "$top" >&2
  exit 1
}

# Still there later in the session; quitting writes nothing either.
sleep 2
wait_label 'Store unreadable (file kept, nothing will be saved): '
tmux -L "$socket" send-keys -t "$pane" C-q
for _ in $(seq 1 100); do
  tmux -L "$socket" has-session -t badstore 2>/dev/null || break
  sleep 0.05
done
cmp -s "$store" "$scratch/original.json" || {
  printf 'the unreadable store was rewritten\n' >&2
  exit 1
}
[[ -z "$(find "$scratch" -maxdepth 1 -name 'store.json.corrupt-*')" ]] || {
  printf 'a copy of the store was written beside it\n' >&2
  exit 1
}
printf 'PASS: an unreadable store shows a session banner with its position and is kept byte-for-byte\n'
