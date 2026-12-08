# Select a rendered English quick-action tile in an isolated PTY, e.g. tui_quick_action socket pane Dir.
tui_quick_action() {
  local socket=$1 pane=$2 label=$3 position column row
  tmux -L "$socket" send-keys -t "$pane" -l $'\033[57443;3:1u\033[57443;1:3u'
  for _ in {1..100}; do
    position=$(tmux -L "$socket" capture-pane -p -t "$pane" | ruby -EUTF-8 -e '
      lines = STDIN.readlines
      top = lines.index { |line| line.include?("┌ Quick actions") }
      exit unless top
      left = lines[top].index("┌ Quick actions")
      right = lines[top].index("┐", left)
      lines.each_with_index.drop(top+1).each do |line, y|
        break if line[left] == "└"
        next unless right && (x = line.index(ARGV[0], left+1)) && x < right
        puts "#{x+1} #{y+1}"
        break
      end' "$label")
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
