# Terminal-cell helpers and quick-action clicks shared by the TUI E2E scripts (pure bash).

# Finished-frame pane captures (tmux_capture).
source "$(dirname "${BASH_SOURCE[0]}")/tmux_capture.sh"

# Code points terminals draw two cells wide (East Asian Wide/Fullwidth: Hangul, CJK, kana, fullwidth forms).
TUI_WIDE_CHARS='ᄀ-ᅟ⺀-〾ぁ-㏿㐀-䶿一-鿿ꀀ-꓏가-힣豈-﫿︐-︙︰-﹫！-｠￠-￦'

# Cells a string occupies, in REPLY, e.g. tui_cells 'a中' -> 3.
tui_cells() {
  local LC_ALL=en_US.UTF-8
  local wide=${1//[^$TUI_WIDE_CHARS]/}
  REPLY=$((${#1} + ${#wide}))
}

# 0-based cell of the first `needle` starting at or after cell `from`, in REPLY (-1 when absent).
# Example: tui_find_cell '中 Dir Dir' Dir 4 -> 7.
tui_find_cell() {
  local LC_ALL=en_US.UTF-8
  local rest=$1 needle=$2 from=${3:-0} skipped=0 prefix head
  head=${needle:0:1}
  while [[ "$rest" == *"$needle"* ]]; do
    prefix=${rest%%"$needle"*}
    tui_cells "$prefix"
    if ((skipped + REPLY >= from)); then
      REPLY=$((skipped + REPLY))
      return
    fi
    # Step over the first character of this match and keep looking.
    skipped=$((skipped + REPLY))
    tui_cells "$head"
    skipped=$((skipped + REPLY))
    rest=${rest#"$prefix"}
    rest=${rest#"$head"}
  done
  REPLY=-1
}

# Load the pane's visible rows into TUI_ROWS, e.g. tui_capture socket pane.
tui_capture() {
  local line
  TUI_ROWS=()
  while IFS= read -r line; do
    TUI_ROWS+=("$line")
  done < <(tmux_capture "$1" "$2")
}

# First row showing `label` in TUI_ROWS: sets TUI_COL (1-based cell) and TUI_ROW (1-based); fails when absent.
# Example: a row "│ 中文 Dir" with label Dir -> TUI_COL=8.
tui_locate() {
  local label=$1 y
  for ((y = 0; y < ${#TUI_ROWS[@]}; y++)); do
    tui_find_cell "${TUI_ROWS[y]}" "$label"
    if ((REPLY >= 0)); then
      TUI_COL=$((REPLY + 1))
      TUI_ROW=$((y + 1))
      return 0
    fi
  done
  return 1
}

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

# Cell of `label` inside the box titled `title` in TUI_ROWS: sets TUI_COL/TUI_ROW (1-based).
# Example: a "┌ Layout─┐" box holding "Move" -> the cell of M.
tui_palette_tile() {
  local title=$1 label=$2 y r left right width
  tui_cells "$label"
  width=$REPLY
  for ((y = 0; y < ${#TUI_ROWS[@]}; y++)); do
    tui_find_cell "${TUI_ROWS[y]}" "┌ ${title}─"
    ((REPLY < 0)) && continue
    left=$REPLY
    tui_find_cell "${TUI_ROWS[y]}" "┐" "$left"
    right=$REPLY
    for ((r = y + 1; r < ${#TUI_ROWS[@]}; r++)); do
      tui_find_cell "${TUI_ROWS[r]}" "└" "$left"
      ((REPLY == left)) && break
      tui_find_cell "${TUI_ROWS[r]}" "$label" $((left + 1))
      if ((REPLY >= 0 && REPLY + width <= right)); then
        TUI_COL=$((REPLY + 1))
        TUI_ROW=$((r + 1))
        return 0
      fi
    done
  done
  return 1
}

# Click a tile inside a specific palette, e.g. tui_click_palette_tile socket pane Layout Move.
tui_click_palette_tile() {
  local socket=$1 pane=$2 title=$3 label=$4
  for _ in {1..100}; do
    tui_capture "$socket" "$pane"
    if tui_palette_tile "$title" "$label"; then
      tmux -L "$socket" send-keys -t "$pane" -l "$(printf '\033[<0;%d;%dM\033[<0;%d;%dm' "$TUI_COL" "$TUI_ROW" "$TUI_COL" "$TUI_ROW")"
      return
    fi
    sleep 0.04
  done
  printf 'Missing quick action %s\n' "$label" >&2
  tmux_capture "$socket" "$pane" >&2
  return 1
}
