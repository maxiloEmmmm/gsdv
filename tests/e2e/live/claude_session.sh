#!/bin/sh
# The one-Claude-session harness for live NMK checks (docs/nmk-v2.md §9, docs/nmk-v2-plan.md §9):
# every live check that touches Claude runs inside `run`, so the whole test history uses a single
# Claude Code session, always resumed, never cleared or forked.
#
# Persistent state in $NMK_LIVE_DIR (default ~/.cache/gsdv-work/nmk-live):
#   session-id  the one Claude session (written by the guard at the first launch)
#   ws/         the fixed workspace, a git repository (created once)
#   store.json  the persistent gsdv store, exported as GSDV_STORE_PATH (the NMK ledger follows it)
#   live.lock   one live run at a time (flock on Linux, lockf on macOS)
#   bin/claude  the guard shim (tests/e2e/fixtures/claude_guard.sh), first on PATH
#   guard.log   every claude call the guard saw
#
# Commands:
#   run [--] CMD…  under live.lock: prepare the state, run CMD with PATH, GSDV_STORE_PATH,
#                  NMK_LIVE_DIR, NMK_LIVE_WS, NMK_LIVE_SESSION, CLAUDE_GUARD_* exported, then
#                  `check` the calls of this run. Exit: CMD's status, else 1 when the check fails.
#   check          the Claude project folder of ws/ (and of every cwd the guard saw) holds exactly
#                  one top-level transcript, <session-id>.jsonl (none before the first launch;
#                  sub-agent transcripts in <id>/subagents/ do not count), and guard.log has no
#                  rejected call.
#   status         the state, the session and the transcript count.
#   selftest       exercises run / check / the guard / claude_keys.sh against
#                  tests/e2e/fixtures/claude_stub.sh in a temporary state; never starts Claude.
# Keys for a live Claude pane go through tests/e2e/live/claude_keys.sh (refuses /clear).
# The real claude is `command -v claude` before the guard joins PATH, or $CLAUDE_GUARD_REAL.
# Example: sh tests/e2e/live/claude_session.sh run -- sh tests/e2e/live/l3_m.sh -> one session.
set -u
here=$(cd "$(dirname "$0")" && pwd -P)
repo=$(cd "$here/../../.." && pwd -P)
state=${NMK_LIVE_DIR:-$HOME/.cache/gsdv-work/nmk-live}
config=${CLAUDE_CONFIG_DIR:-$HOME/.claude}

# The Claude project folder of a directory (same rule as claude_guard.sh).
# Example: /Users/a/.cache/ws -> <config>/projects/-Users-a--cache-ws.
project_dir() {
  printf '%s/projects/%s' "$config" "$(printf '%s' "$1" | LC_ALL=C sed 's/[^A-Za-z0-9]/-/g')"
}

# Lines in guard.log. Example: a log with 3 calls -> 3.
log_lines() {
  if [ -f "$state/guard.log" ]; then wc -l <"$state/guard.log" | tr -d ' '; else echo 0; fi
}

# The one-session check; $1 = guard.log lines to skip (calls before this run).
# Example: check_calls 0 with one stored transcript and no rejects -> 0; a second .jsonl -> 1.
check_calls() {
  ok=0
  rejects=$(tail -n +"$(($1 + 1))" "$state/guard.log" 2>/dev/null | grep ' reject ')
  if [ -n "$rejects" ]; then
    echo "FAIL claude_guard rejected calls:" >&2
    printf '%s\n' "$rejects" >&2
    ok=1
  fi
  id=
  [ -s "$state/session-id" ] && id=$(cat "$state/session-id")
  dirs=$( (
    project_dir "$(cd "$state/ws" && pwd -P)"
    echo
    sed -n 's/.* cwd=\(.*\) argv=.*/\1/p' "$state/guard.log" 2>/dev/null | while IFS= read -r cwd; do
      project_dir "$cwd"
      echo
    done
  ) | sort -u)
  transcripts=$(printf '%s\n' "$dirs" | while IFS= read -r dir; do
    for file in "$dir"/*.jsonl; do [ -f "$file" ] && echo "$file"; done
  done)
  count=$(printf '%s' "$transcripts" | grep -c .)
  if [ -z "$id" ]; then
    if [ "$count" -ne 0 ]; then
      echo "FAIL no stored session but transcripts exist:" >&2
      printf '%s\n' "$transcripts" >&2
      ok=1
    fi
  elif [ "$count" -ne 1 ] || [ "$(basename "$transcripts")" != "$id.jsonl" ]; then
    echo "FAIL expected only $id.jsonl, found $count transcript(s):" >&2
    printf '%s\n' "$transcripts" >&2
    ok=1
  fi
  return $ok
}

# Create what is missing in the state: ws/ repository, guard shim. Example: first run -> ws/.git.
prepare() {
  mkdir -p "$state/bin" "$state/ws"
  if [ ! -d "$state/ws/.git" ]; then
    git -C "$state/ws" init -q -b main
    printf '# NMK live workspace\n' >"$state/ws/README.md"
    git -C "$state/ws" -c core.autocrlf=false add README.md
    git -C "$state/ws" -c core.autocrlf=false -c user.name=gsdv-live -c user.email=live@localhost \
      commit -qm 'live workspace'
  fi
  cp "$repo/tests/e2e/fixtures/claude_guard.sh" "$state/bin/claude.new"
  chmod 755 "$state/bin/claude.new"
  mv "$state/bin/claude.new" "$state/bin/claude"
}

# Run "$@" holding live.lock (exit 75 when another run holds it).
# Example: with_lock sh run.sh … -> run.sh under the lock.
with_lock() {
  mkdir -p "$state"
  if command -v flock >/dev/null 2>&1; then
    flock -n -E 75 "$state/live.lock" "$@"
  else
    /usr/bin/lockf -k -t 0 "$state/live.lock" "$@"
  fi
  rc=$?
  [ "$rc" -eq 75 ] && echo "live.lock is held by another live run ($state)" >&2
  return "$rc"
}

# `run`: see the header. Example: cmd_run claude --resume <id> -> exit 0, one transcript.
cmd_run() {
  [ "${1:-}" = -- ] && shift
  [ "$#" -gt 0 ] || { echo 'usage: claude_session.sh run [--] CMD…' >&2; return 2; }
  if [ "${NMK_LIVE_LOCKED:-}" != "$state" ]; then
    NMK_LIVE_LOCKED=$state with_lock sh "$here/claude_session.sh" run -- "$@"
    return $?
  fi
  real=${CLAUDE_GUARD_REAL:-$(command -v claude || true)}
  [ -n "$real" ] || { echo 'claude is not on PATH (set CLAUDE_GUARD_REAL)' >&2; return 2; }
  prepare
  if cmp -s "$real" "$state/bin/claude"; then
    echo "the claude on PATH is the guard itself; set CLAUDE_GUARD_REAL" >&2
    return 2
  fi
  offset=$(log_lines)
  session=
  [ -s "$state/session-id" ] && session=$(cat "$state/session-id")
  PATH="$state/bin:$PATH" CLAUDE_GUARD_STATE=$state CLAUDE_GUARD_REAL=$real \
    GSDV_STORE_PATH=$state/store.json NMK_LIVE_DIR=$state NMK_LIVE_WS=$state/ws \
    NMK_LIVE_SESSION=$session "$@"
  rc=$?
  check_calls "$offset" || { [ "$rc" -ne 0 ] || rc=1; }
  return "$rc"
}

# `status`: one line per fact. Example: session=1f… transcripts=1 rejects=0.
cmd_status() {
  echo "state=$state"
  echo "ws=$state/ws"
  echo "session=$(cat "$state/session-id" 2>/dev/null)"
  echo "project=$(project_dir "$(cd "$state/ws" 2>/dev/null && pwd -P || echo "$state/ws")")"
  echo "rejects=$(grep -c ' reject ' "$state/guard.log" 2>/dev/null || echo 0)"
}

# `selftest`: the harness against the stub in a throwaway state. Example: -> "ok: claude_session selftest".
cmd_selftest() {
  tmp=$(mktemp -d "${TMPDIR:-/tmp}/claude-live-selftest.XXXXXX")
  st=$tmp/state
  stub=$repo/tests/e2e/fixtures/claude_stub.sh
  mkdir -p "$tmp/stubbin" "$tmp/config"
  ln -s "$stub" "$tmp/stubbin/claude"
  fails=0
  # Run claude_session.sh in the throwaway state, the stub as the real claude.
  # Example: harness run -- claude -> the guard, then the stub.
  harness() {
    env -u NMK_LIVE_LOCKED NMK_LIVE_DIR="$st" CLAUDE_CONFIG_DIR="$tmp/config" CLAUDE_GUARD_REAL="$stub" \
      CLAUDE_STUB_LOG="$tmp/stub.log" PATH="$tmp/stubbin:$PATH" sh "$here/claude_session.sh" "$@"
  }
  # Expect exit status $1 from the rest. Example: expect 97 harness run -- claude -c.
  expect() {
    want=$1
    shift
    "$@" >"$tmp/out" 2>&1
    got=$?
    if [ "$got" -ne "$want" ]; then
      echo "FAIL ($got, want $want): $*" >&2
      sed 's/^/  | /' "$tmp/out" >&2
      fails=$((fails + 1))
    fi
  }
  stub_calls() { if [ -f "$tmp/stub.log" ]; then wc -l <"$tmp/stub.log" | tr -d ' '; else echo 0; fi; }

  # `claude ARGS…` started in ws/, as gsdv starts M there. Example: sh -c "$in_ws" ws --resume X.
  in_ws='cd "$NMK_LIVE_WS" && exec claude "$@"'
  expect 0 harness check
  expect 0 harness run -- sh -c "$in_ws" ws --dangerously-skip-permissions --settings '{"hooks":{}}'
  id=$(cat "$st/session-id" 2>/dev/null)
  [ -n "$id" ] || { echo 'FAIL the first launch stored no session id' >&2; fails=$((fails + 1)); }
  [ -d "$st/ws/.git" ] || { echo 'FAIL ws/ is not a git repository' >&2; fails=$((fails + 1)); }
  grep -q 'settings <hidden>' "$st/guard.log" || { echo 'FAIL --settings value logged' >&2; fails=$((fails + 1)); }
  expect 0 harness run -- sh -c "$in_ws" ws --dangerously-skip-permissions --resume "$id" '看看 inbox'
  expect 0 harness run -- sh -c 'cd "$NMK_LIVE_WS" && claude -r "$1" && claude --resume="$1" && claude --version' ws "$id"
  expect 0 harness run -- sh -c 'cd "$NMK_LIVE_WS" && claude --resume "$NMK_LIVE_SESSION"'
  expect 0 harness check
  calls=$(stub_calls)
  other=$(uuidgen | tr 'A-Z' 'a-z')
  for bad in "--session-id $other" "--continue" "-c" "--resume $id --fork-session" "-p hi" \
    "--print hi" "--resume $other" "--dangerously-skip-permissions" "--resume" "-pc hi" \
    "--version --continue"; do
    # shellcheck disable=SC2086 # split the case into its arguments
    expect 97 harness run -- sh -c "$in_ws" ws $bad
    # shellcheck disable=SC2086
    expect 97 env CLAUDE_GUARD_STATE="$st" CLAUDE_GUARD_REAL="$stub" CLAUDE_CONFIG_DIR="$tmp/config" "$st/bin/claude" $bad
  done
  [ "$(stub_calls)" = "$calls" ] || { echo 'FAIL a refused call reached claude' >&2; fails=$((fails + 1)); }
  [ "$(grep -c ' reject ' "$st/guard.log")" -eq 22 ] || { echo 'FAIL not every refusal logged' >&2; fails=$((fails + 1)); }
  # Earlier rejections fail `check`; a clean `run` only looks at its own calls.
  expect 1 harness check
  expect 0 harness run -- sh -c "$in_ws" ws --resume "$id"
  # A second transcript (a /clear, a fork) fails the run.
  project=$(config=$tmp/config && project_dir "$(cd "$st/ws" && pwd -P)")
  expect 1 harness run -- sh -c "echo '{}' >'$project/$other.jsonl'"
  rm "$project/$other.jsonl"
  expect 0 harness run -- true
  # A lost session id: no new session over an existing transcript.
  mv "$st/session-id" "$tmp/session-id"
  expect 97 harness run -- sh -c "$in_ws" ws
  mv "$tmp/session-id" "$st/session-id"
  # One live run at a time.
  harness run -- sleep 2 >/dev/null 2>&1 &
  sleep 0.5
  expect 75 harness run -- true
  wait
  # Keys: /clear and its kin are refused before tmux; other text reaches the pane.
  for bad in '/clear' '  /reset now' '/new' 'x
/clear' '/resume' '/fork'; do
    expect 2 sh "$here/claude_keys.sh" -L "claude-live-selftest-$$" none:0 "$bad"
  done
  sock=claude-live-selftest-$$
  tmux -L "$sock" new-session -d -s keys "cat >'$tmp/typed'"
  expect 0 sh "$here/claude_keys.sh" -L "$sock" keys:0 'gsdv nmk inbox /clear-not-a-command'
  sleep 0.3
  tmux -L "$sock" kill-server
  grep -q 'gsdv nmk inbox /clear-not-a-command' "$tmp/typed" 2>/dev/null ||
    { echo 'FAIL claude_keys.sh text did not reach the pane' >&2; fails=$((fails + 1)); }
  case $tmp in "${TMPDIR:-/tmp}"/claude-live-selftest.*) rm -rf "$tmp" ;; esac
  if [ "$fails" -ne 0 ]; then
    echo "FAIL claude_session selftest: $fails failure(s)" >&2
    return 1
  fi
  echo 'ok: claude_session selftest'
}

case ${1:-} in
  run) shift; cmd_run "$@" ;;
  check) check_calls 0 ;;
  status) cmd_status ;;
  selftest) cmd_selftest ;;
  *)
    echo 'usage: claude_session.sh run [--] CMD… | check | status | selftest' >&2
    exit 2
    ;;
esac
