# Keyboard mode of a figure (```chart / ```mermaid / ```g6) in the TUI preview or a Live Panel, shared
# by the TUI E2E scripts (pure bash; needs tui_quick_action.sh for tui_capture / tui_find_cell).
# Clicking a figure never takes the keyboard; only its ` keys ` badge (top right, shown while the
# pointer is on it) enters keyboard mode, which then shows ` keys · Esc `. tmux capture trims
# trailing blanks, so the needles drop the badge's last space.

# Screen row (1-based, TUI_ROW) and cell (1-based, TUI_COL) of the first ` keys ` badge in TUI_ROWS,
# skipping the browse hint under a large graph (`· drag · keys ↗`). Example: tui_keys_badge || echo none.
tui_keys_badge() {
  local y line
  for ((y = 0; y < ${#TUI_ROWS[@]}; y++)); do
    line=${TUI_ROWS[y]}
    # Capture trims trailing blanks: the badge at the end of a row reads ` keys`.
    if [[ "$line" == *" keys"* && "$line" != *"keys ↗"* && "$line" != *" keys · Esc"* ]]; then
      tui_find_cell "$line" " keys"
      TUI_COL=$((REPLY + 3))
      TUI_ROW=$((y + 1))
      return 0
    fi
  done
  return 1
}

# Hover cell (col, row) inside a graph, click its ` keys ` badge once and wait for ` keys · Esc `.
# Example: tui_graph_keys socket pane 40 12.
tui_graph_keys() {
  local socket=$1 pane=$2 col=$3 row=$4 found=
  tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<35;%d;%dM' "$col" "$row")"
  for _ in {1..200}; do
    tui_capture "$socket" "$pane"
    if tui_keys_badge; then
      found=1
      break
    fi
    sleep 0.02
  done
  if [[ -z "$found" ]]; then
    printf 'FAIL: no keys badge while hovering %s,%s\n' "$col" "$row" >&2
    tmux -L "$socket" capture-pane -p -t "$pane" >&2
    return 1
  fi
  tmux -L "$socket" send-keys -t "$pane" -l \
    "$(printf '\033[<0;%d;%dM\033[<0;%d;%dm' "$TUI_COL" "$TUI_ROW" "$TUI_COL" "$TUI_ROW")"
  for _ in {1..200}; do
    tmux -L "$socket" capture-pane -p -t "$pane" | grep -F ' keys · Esc' >/dev/null && return 0
    sleep 0.02
  done
  printf 'FAIL: the keys badge did not enter keyboard mode\n' >&2
  tmux -L "$socket" capture-pane -p -t "$pane" >&2
  return 1
}
