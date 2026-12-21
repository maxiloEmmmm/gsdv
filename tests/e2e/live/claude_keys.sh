#!/bin/sh
# Type text into a live Claude Code pane through tmux, refusing anything that would leave the one
# live session (docs/nmk-v2.md §9): a line starting with /clear (and its aliases /reset, /new),
# /resume (/continue) or /branch (/fork). Live scripts send every key to Claude through this.
# Usage: claude_keys.sh [-L SOCKET] [--no-enter] TARGET TEXT
#   -L SOCKET   tmux server socket name (tmux -L)
#   --no-enter  type TEXT without pressing Enter
# Exit 2 on a refused text (nothing is sent), else tmux's status.
# Example: claude_keys.sh -L live nmk:0.0 'gsdv nmk inbox' -> typed, then Enter;
#          claude_keys.sh nmk:0.0 '/clear' -> "refused: /clear …", exit 2.
set -eu
socket=
enter=1
while [ "$#" -gt 2 ]; do
  case $1 in
    -L) socket=$2; shift 2 ;;
    --no-enter) enter=; shift ;;
    *) break ;;
  esac
done
[ "$#" -eq 2 ] || { echo 'usage: claude_keys.sh [-L SOCKET] [--no-enter] TARGET TEXT' >&2; exit 2; }
target=$1
text=$2
if printf '%s\n' "$text" | grep -Eq '^[[:space:]]*/(clear|reset|new|resume|continue|branch|fork)([[:space:]]|$)'; then
  echo "claude_keys: refused: '$text' would leave the one live Claude session" >&2
  exit 2
fi
# tmux with the chosen server. Example: tmx send-keys … -> tmux -L live send-keys ….
tmx() {
  if [ -n "$socket" ]; then tmux -L "$socket" "$@"; else tmux "$@"; fi
}
tmx send-keys -t "$target" -l -- "$text"
if [ -n "$enter" ]; then
  # Claude reads a burst of keys as a paste; Enter after a pause submits it.
  sleep 0.3
  tmx send-keys -t "$target" Enter
fi
