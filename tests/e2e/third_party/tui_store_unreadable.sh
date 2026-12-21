#!/usr/bin/env bash
# A store this version cannot read (a workspace NMK mode it does not know, as a newer gsdv could
# write) opens the TUI with a warning banner and leaves the file byte-for-byte as it was,
# through startup saves and quitting; an NMK ledger.json this version cannot read is named in the
# NMK view (not a never-ending "Starting Agent terminal...") and also kept byte-for-byte.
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
  workspaces:[{path:$path, agent_kind:"codex", nmk_settings:{mode:"nmk-v9"}}]}' >"$store"
cp "$store" "$scratch/original.json"

tmux -L "$socket" -f /dev/null new-session -d -x 120 -y 40 -s badstore \
  env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
  GSDV_STORE_PATH="$store" PATH="$fixture_home/bin:$PATH" \
  "$binary" tui --fps 30 --agent=codex
wait_label 'Store unreadable (file kept, nothing will be saved): '

# Quitting later in the session writes nothing either.
sleep 2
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
printf 'PASS: an unreadable store shows a session banner and is kept byte-for-byte\n'

# A readable store whose NMK ledger.json this version cannot read (a change without its
# branch): the NMK view says so instead of waiting, and the ledger stays byte-for-byte.
git -C "$workspace" init -q -b main
ledger_dir="$scratch/nmk/$(ruby -r "$repo_root/tests/e2e/fixtures/xxh3.rb" -e 'puts Xxh3.hex(ARGV[0])' "$workspace")"
mkdir -p "$ledger_dir"
printf '{"changes":{"c1":{"ns":"main","m":"m1","source":"m1","node":"x","kind":"research","text":"t","at":1}}}\n' \
  >"$ledger_dir/ledger.json"
cp "$ledger_dir/ledger.json" "$scratch/original-ledger.json"
jq -n --arg path "$workspace" '{active:0, language:"english",
  runtime_settings:{remote_server_enabled:false, pomodoro_enabled:false},
  workspaces:[{path:$path, agent_kind:"codex", nmk_settings:{mode:"nmk"}}]}' >"$store"
tmux -L "$socket" -f /dev/null new-session -d -x 160 -y 40 -s badstore \
  env -u GSDV_HOOK_ENDPOINT HOME="$fixture_home" XDG_RUNTIME_DIR="$scratch/runtime" TMPDIR="$scratch/runtime" \
  GSDV_STORE_PATH="$store" PATH="$fixture_home/bin:$PATH" \
  "$binary" tui --fps 30 --agent=codex
wait_label 'NMK ledger unreadable (file kept, NMK stays off): '
sleep 2
tmux -L "$socket" send-keys -t "$pane" C-q
for _ in $(seq 1 100); do
  tmux -L "$socket" has-session -t badstore 2>/dev/null || break
  sleep 0.05
done
cmp -s "$ledger_dir/ledger.json" "$scratch/original-ledger.json" || {
  printf 'the unreadable ledger was rewritten\n' >&2
  exit 1
}
printf 'PASS: an unreadable NMK ledger is named in the NMK view and kept byte-for-byte\n'
