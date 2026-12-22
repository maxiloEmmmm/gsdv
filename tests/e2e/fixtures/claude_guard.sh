#!/bin/sh
# Guard shim installed first on PATH as `claude` for live NMK checks (docs/nmk-v2.md §9: the whole
# test history uses one Claude session, resumed, never cleared). tests/e2e/live/claude_session.sh
# installs it as <state>/bin/claude and sets:
#   CLAUDE_GUARD_REAL   the real claude executable
#   CLAUDE_GUARD_STATE  the state directory: session-id (the one session), guard.log
# Rules, checked on every call:
#   - `--session-id`, `--continue` / `-c`, `--fork-session`, `-p` / `--print` and short-flag
#     clusters (`-pc`) are refused;
#   - `--version` / `-v` / `--help` / `-h` alone pass (no session);
#   - once a session id is stored, only `--resume <that id>` (or `-r`, `--resume=`) passes;
#   - with no id stored, a launch without `--resume` starts the one session: the shim picks its id,
#     stores it and runs `claude --session-id <id> ARGS…`; refused when the Claude project folder
#     of this cwd already holds a transcript (the stored id was lost).
# A refusal exits 97 with one stderr line and a `reject` line in guard.log; allowed calls log
# `allow` / `fresh` / `info`. The log names the cwd and the arguments (`--settings` values hidden).
# Example: claude --resume <stored id> -> real claude; claude -c -> exit 97, "reject -c" logged.
set -u

state=${CLAUDE_GUARD_STATE:?CLAUDE_GUARD_STATE is not set}
real=${CLAUDE_GUARD_REAL:?CLAUDE_GUARD_REAL is not set}
log=$state/guard.log
cwd=$(pwd -P)

# The arguments for the log, `--settings` values hidden (they may name hooks or credentials).
# Example: --settings '{"hooks":…}' --resume X -> "--settings <hidden> --resume X".
shown=
hide=
for arg in "$@"; do
  if [ -n "$hide" ]; then
    shown="$shown <hidden>"
    hide=
    continue
  fi
  case $arg in --settings) hide=1 ;; esac
  shown="$shown $arg"
done

# Append one log line. Example: note allow "--resume" -> "2026-…Z allow --resume cwd=/ws argv= …".
note() {
  printf '%s %s %s cwd=%s argv=%s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$1" "$2" "$cwd" "$shown" >>"$log"
}

# Refuse the call. Example: refuse "-c" -> exit 97.
refuse() {
  note reject "$1"
  echo "claude_guard: refused ($1); live runs only resume the stored session" >&2
  exit 97
}

# The Claude project folder of a directory: every character outside [A-Za-z0-9] becomes `-`.
# Example: /Users/a/.cache/ws -> <config>/projects/-Users-a--cache-ws.
project_dir() {
  printf '%s/projects/%s' "${CLAUDE_CONFIG_DIR:-$HOME/.claude}" "$(printf '%s' "$1" | LC_ALL=C sed 's/[^A-Za-z0-9]/-/g')"
}

# A real path that is this shim again would loop forever.
cmp -s "$real" "$0" && refuse "CLAUDE_GUARD_REAL is the guard itself"

resume=
resuming=
info=
want=
for arg in "$@"; do
  if [ -n "$want" ]; then
    resume=$arg
    want=
    continue
  fi
  case $arg in
    --resume | -r) resuming=1 want=1 ;;
    --resume=*) resuming=1 resume=${arg#--resume=} ;;
    --session-id | --session-id=*) refuse --session-id ;;
    --continue | -c) refuse "$arg" ;;
    --fork-session) refuse --fork-session ;;
    -p | --print) refuse "$arg" ;;
    --version | -v | --help | -h) info=1 ;;
    --*) ;;
    -?) ;;
    -??*) refuse "short flag cluster $arg" ;;
  esac
done

if [ -n "$info" ] && [ -z "$resuming" ] && [ "$#" -eq 1 ]; then
  note info "$1"
  exec "$real" "$@"
fi

stored=
[ -s "$state/session-id" ] && stored=$(cat "$state/session-id")
if [ -n "$stored" ]; then
  [ -n "$resuming" ] || refuse "launch without --resume $stored"
  [ "$resume" = "$stored" ] || refuse "--resume '$resume' is not the stored session $stored"
  note allow --resume
  exec "$real" "$@"
fi

[ -z "$resuming" ] || refuse "--resume before the session exists"
project=$(project_dir "$cwd")
for transcript in "$project"/*.jsonl; do
  [ -e "$transcript" ] && refuse "no stored id but $project already holds $(basename "$transcript")"
done
id=$(uuidgen | tr 'A-Z' 'a-z')
# noclobber: of two first launches racing, only one stores its id.
(set -C && printf '%s\n' "$id" >"$state/session-id") 2>/dev/null || refuse "another launch stored the session first"
note fresh "$id"
exec "$real" --session-id "$id" "$@"
