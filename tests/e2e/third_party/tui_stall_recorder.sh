#!/usr/bin/env bash
# The UI thread never waits for the outer terminal, and a stall leaves a record (stall.rs).
# A stub agent prints without end into `gsdv tui` on a private tmux server. Checks:
# 1. no stall, no file: 7 s of flood leave no stalls/ folder;
# 2. the tmux server stopped (SIGSTOP), so nobody reads the TUI's output: a `gsdv panel` command,
#    which the loop has to answer, still returns at once; after 5 s one record "write to the
#    terminal"; the server continued -> the newest screen shows and "stall over" is logged;
# 3. the loop held in one event (GSDV_STALL_HOLD_FILE, reached by a focus report): one record
#    "CheckFiles" with the stacks of all threads, not a second one while the same stall lasts,
#    then "stall over" with its length;
# 4. no text of the agent's terminal in any record, and only the newest 10 files are kept.
# Private tmux server, HOME and GSDV_STORE_PATH.
# Example: bash tests/e2e/third_party/tui_stall_recorder.sh [gsdv binary]
set -euo pipefail

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
source "$repo_root/tests/e2e/fixtures/tmux_capture.sh"
binary=$(realpath "${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}")
# Short path: unix socket paths are limited to ~104 bytes.
scratch=$(mktemp -d /tmp/gsdv-stall.XXXXXX)
home="$scratch/home"
workspace="$scratch/ws"
stalls="$scratch/stalls"
hold="$scratch/hold"
socket="gsdv-tui-stall-$$"
pane=stall:0.0
server=

# Let the tmux server run again, stop it with everything in it, remove the scratch directory.
cleanup() {
  rm -f "$hold"
  if [[ -n "$server" ]]; then kill -CONT "$server" 2>/dev/null || true; fi
  tmux -L "$socket" kill-server 2>/dev/null || true
  find "$scratch" -depth -delete 2>/dev/null || true
}
trap cleanup EXIT

# Print the failure with gsdv.log and stop. Example: fail 'no record'.
fail() {
  printf 'FAIL: %s\n' "$1" >&2
  cat "$scratch/gsdv.log" >&2 || true
  exit 1
}

# Wait up to $1 seconds for a line of gsdv.log. Example: wait_log 10 'stall: CheckFiles'.
wait_log() {
  for _ in $(seq 1 $(($1 * 10))); do
    grep -qF -- "$2" "$scratch/gsdv.log" 2>/dev/null && return 0
    sleep 0.1
  done
  fail "no \"$2\" in gsdv.log after $1 s"
}

# Whether the TUI shows a text now. Example: shows ANSWERED.
shows() { [[ "$(tmux_capture "$socket" "$pane")" == *"$1"* ]]; }

# The records whose head names this work. Example: records CheckFiles -> …/stalls/2026-….txt.
records() { grep -lE "^$1 has been running for [5-9]\.[0-9] s$" "$stalls"/*.txt 2>/dev/null || true; }

mkdir -p "$home/bin" "$workspace" "$scratch/t"
cat >"$home/bin/codex" <<'SH'
#!/bin/sh
i=0
while :; do
  i=$((i + 1))
  printf 'PRIVATE_AGENT_TEXT %s abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz\n' "$i"
done
SH
chmod +x "$home/bin/codex"
jq -n --arg path "$workspace" '{active:0, default_agent_kind:"codex", language:"english",
  runtime_settings:{remote_server_enabled:false}, workspaces:[{path:$path,agent_kind:"codex",agent_id:"stall-agent"}]}' \
  >"$scratch/store.json"
tmux -L "$socket" -f /dev/null new-session -d -x 140 -y 40 -s stall \
  env -u GSDV_HOOK_ENDPOINT -u XDG_RUNTIME_DIR HOME="$home" TMPDIR="$scratch/t" GSDV_STORE_PATH="$scratch/store.json" \
  GSDV_STALL_HOLD_FILE="$hold" PATH="$home/bin:$PATH" "$binary" tui --fps 60
server=$(tmux -L "$socket" display-message -p '#{pid}')
gsdv_pid=$(tmux -L "$socket" display-message -p -t "$pane" '#{pane_pid}')
endpoint="$scratch/t/gsdv-$(id -u)/$gsdv_pid.sock"
for _ in $(seq 1 100); do [[ -S "$endpoint" ]] && break; sleep 0.1; done
[[ -S "$endpoint" ]] || fail "hook socket $endpoint missing"

# 1. Nothing stands still.
sleep 7
shows PRIVATE_AGENT_TEXT || fail 'the agent does not show'
[[ ! -e "$stalls" ]] || fail "a record without a stall: $(head -3 "$stalls"/*.txt)"

# 2. The outer terminal reads nothing.
kill -STOP "$server"
sleep 1
asked=$(perl -MTime::HiRes=time -e 'print time')
perl -e 'alarm 15; exec @ARGV' env HOME="$home" GSDV_STORE_PATH="$scratch/store.json" GSDV_HOOK_ENDPOINT="$endpoint" \
  "$binary" panel open --id answered --title ANSWERED --layout right --md 'body' >"$scratch/panel.out" 2>&1 ||
  fail "the loop answers no command while the terminal reads nothing: $(cat "$scratch/panel.out")"
answered=$(perl -MTime::HiRes=time -e 'printf "%.0f", 1000 * (time - $ARGV[0])' "$asked")
# A loop that hangs in the write leaves the command to its own limit of seconds.
((answered < 1000)) || fail "the loop answered after ${answered} ms while the terminal read nothing"
wait_log 12 'stall: write to the terminal takes over 5 s, see '
[[ $(records 'write to the terminal' | wc -l) -eq 1 && $(ls "$stalls" | wc -l) -eq 1 ]] ||
  fail "records after a blocked write: $(head -3 "$stalls"/*.txt)"
kill -CONT "$server"
wait_log 5 'stall over: write to the terminal took about'
for _ in $(seq 1 50); do shows ANSWERED && break; sleep 0.1; done
shows ANSWERED || fail 'the panel opened meanwhile does not show'

# 3. One event holds the loop.
: >"$hold"
tmux -L "$socket" send-keys -t "$pane" -l $'\033[I'
wait_log 12 'stall: CheckFiles takes over 5 s, see '
sleep 7
rm -f "$hold"
wait_log 5 'stall over: CheckFiles took about'
[[ $(records CheckFiles | wc -l) -eq 1 && $(ls "$stalls" | wc -l) -eq 2 ]] ||
  fail "records after a held event: $(head -3 "$stalls"/*.txt)"
record=$(records CheckFiles)
grep -qF "$record" "$scratch/gsdv.log" || fail "gsdv.log does not name $record"
took=$(sed -nE 's/.*stall over: CheckFiles took about ([0-9]+) s.*/\1/p' "$scratch/gsdv.log")
((took >= 11 && took <= 25)) || fail "CheckFiles took $took s"
if [[ $(uname) == Darwin ]]; then
  grep -q 'Call graph' "$record" && grep -q 'stall.*hold' "$record" && grep -q 'PTY reader' "$record" ||
    fail "no stacks in $record: $(head -30 "$record")"
else
  grep -q '^wchan:' "$record" && grep -q '^comm: PTY reader' "$record" || fail "no threads in $record: $(head -30 "$record")"
fi

# 4. Nothing of the agent's text; the newest 10 stay.
! grep -rlE 'PRIVATE_AGENT_TEXT|abcdefghijklmnop' "$stalls" || fail 'agent text in a record'
for day in 01 02 03 04 05 06 07 08 09; do echo old >"$stalls/2020-01-${day}T00-00-00.000-1.txt"; done
: >"$hold"
tmux -L "$socket" send-keys -t "$pane" -l $'\033[I'
for _ in $(seq 1 120); do [[ $(records CheckFiles | wc -l) -eq 2 ]] && break; sleep 0.1; done
rm -f "$hold"
for _ in $(seq 1 50); do [[ $(ls "$stalls" | wc -l) -eq 10 ]] && break; sleep 0.1; done
[[ $(ls "$stalls" | wc -l) -eq 10 && ! -e "$stalls/2020-01-02T00-00-00.000-1.txt" && -e "$record" ]] ||
  fail "files kept: $(ls "$stalls")"
echo "PASS: flood without a record; a command answered in ${answered} ms while the terminal read nothing;" \
  "one record per stall (blocked write, held event of ${took} s) with stacks and without terminal text; 10 files kept"
