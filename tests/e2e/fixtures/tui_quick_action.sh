# Right-click the footer of the given PTY, e.g. tui_open_quick_actions socket pane.
tui_open_quick_actions() {
  local socket=$1 pane=$2 row
  row=$(tmux -L "$socket" display-message -p -t "$pane" '#{pane_height}')
  tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<2;2;%dM\033[<2;2;%dm' "$row" "$row")"
}

# Open the workspace palette and select a rendered tile, e.g. tui_quick_action socket pane Dir.
tui_quick_action() {
  tui_open_quick_actions "$1" "$2"
  tui_click_palette_tile "$1" "$2" 'Quick actions' "$3"
}

# Click a tile inside a specific palette, e.g. tui_click_palette_tile socket pane Layout Move.
tui_click_palette_tile() {
  local socket=$1 pane=$2 title=$3 label=$4 position column row
  for _ in {1..100}; do
    position=$(tmux -L "$socket" capture-pane -p -t "$pane" | python3 -c '
import sys
lines = sys.stdin.read().splitlines()
heading = f"┌ {sys.argv[1]}─"
for y, line in enumerate(lines):
    if heading not in line:
        continue
    left = line.index(heading)
    right = line.index("┐", left)
    for row, body in enumerate(lines[y + 1:], y + 2):
        if body[left:left + 1] == "└":
            break
        column = body.find(sys.argv[2], left + 1, right)
        if column >= 0:
            print(column + 1, row)
            sys.exit()
' "$title" "$label")
    if [[ -n "$position" ]]; then
      read -r column row <<<"$position"
      tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<0;%d;%dM\033[<0;%d;%dm' "$column" "$row" "$column" "$row")"
      return
    fi
    sleep 0.04
  done
  printf 'Missing quick action %s\n' "$label" >&2
  tmux -L "$socket" capture-pane -p -t "$pane" >&2
  return 1
}
