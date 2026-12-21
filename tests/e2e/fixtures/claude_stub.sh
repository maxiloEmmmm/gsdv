#!/bin/sh
# Stub `claude` for the self-test of tests/e2e/live/claude_session.sh: it never talks to a model,
# it only leaves the session files the real CLI would leave, so the harness's one-session
# assertions can be exercised without starting Claude Code.
#   <CLAUDE_CONFIG_DIR>/projects/<cwd, non-alphanumerics as ->/<session>.jsonl  one line per launch
#   <same>/<session>/subagents/agent-a1.jsonl  a sub-agent transcript (the harness must ignore it)
# Sessions: `--session-id X` starts X; `--resume X` / `-r X` / `--resume=X` appends to X (exit 1 when missing);
# `--fork-session`, `-p` / `--print` and a bare launch start a new random session; `-c` /
# `--continue` appends to the newest one. `--version` prints "0.0.0 (claude stub)".
# Every call is appended to $CLAUDE_STUB_LOG (when set).
# Example: claude_stub.sh --session-id 1f… -> projects/-tmp-ws/1f….jsonl
set -eu
[ -n "${CLAUDE_STUB_LOG:-}" ] && printf '%s\n' "$*" >>"$CLAUDE_STUB_LOG"
case "${1:-}" in --version | -v)
  echo '0.0.0 (claude stub)'
  exit 0
  ;;
esac
project=${CLAUDE_CONFIG_DIR:?stub needs CLAUDE_CONFIG_DIR}/projects/$(pwd -P | LC_ALL=C sed 's/[^A-Za-z0-9]/-/g')
mkdir -p "$project"
session=
resume=
fork=
want=
for arg in "$@"; do
  if [ -n "$want" ]; then
    eval "$want=\$arg"
    want=
    continue
  fi
  case $arg in
    --session-id) want=session ;;
    --resume | -r) want=resume ;;
    --resume=*) resume=${arg#--resume=} ;;
    --fork-session | -p | --print) fork=1 ;;
    --continue | -c) resume=$(ls -t "$project" | sed -n 's/\.jsonl$//p' | head -n 1) ;;
  esac
done
if [ -n "$resume" ] && [ -z "$fork" ]; then
  [ -f "$project/$resume.jsonl" ] || {
    echo "No conversation found with session ID: $resume" >&2
    exit 1
  }
  session=$resume
elif [ -z "$session" ] || [ -n "$fork" ]; then
  session=$(uuidgen | tr 'A-Z' 'a-z')
fi
printf '{"type":"user","sessionId":"%s","argv":"%s"}\n' "$session" "$#" >>"$project/$session.jsonl"
mkdir -p "$project/$session/subagents"
printf '{"agentId":"a1"}\n' >>"$project/$session/subagents/agent-a1.jsonl"
echo "claude stub session $session"
