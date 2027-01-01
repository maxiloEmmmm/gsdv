#!/bin/sh
# Selecting text with the plain left button in the real TUI inside tmux, whose clipboard setting is
# the one it comes with: with the NMK list on the left and a document's panel on the right, a drag
# in the agent between them takes the agent's lines only and nothing of the list or the panel.
#   1. while the button is held the screen stands still, the selected cells are marked;
#   2. released, tmux has the text (wide characters whole, no blanks at line ends) and a notice says so;
#   3. the pointer may leave the pane: the selection ends at its edge; backwards it is the same text;
#   4. a drag in the panel takes the panel's text only;
#   5. a program with the mouse of its own gets the drag; a click is still a click.
# Example: tests/e2e/third_party/tui_pane_selection.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')
require File.expand_path('tests/e2e/fixtures/sgr_cells.rb')

TASK = "# work\n\n任务说明。\n\n## [ ]aaaaa1 第一步\n\n面板里的第一行。\n\n面板里的第二行。\n"

class NmkV2Tui
  # Mouse reports with the left button: [:down | :move | :up, x, y], 1-based cells.
  # Example: left([:down, 70, 5], [:move, 90, 6]).
  def left(*steps)
    bytes = steps.map { |kind, x, y| "\e[<#{kind == :move ? 32 : 0};#{x};#{y}#{kind == :up ? 'm' : 'M'}" }.join
    system('tmux', '-L', @socket, 'send-keys', '-t', @pane, '-l', bytes) || raise('tmux mouse failed')
  end

  # What was copied last, nil before. Example: copied -> "alpha one".
  def copied
    out, _, status = Open3.capture3('tmux', '-L', @socket, 'show-buffer')
    status.success? ? out : nil
  end

  # Drag from one cell to another and wait for the copy. Example: select([70, 5], [80, 5]) -> "alpha".
  def select(from, to)
    system('tmux', '-L', @socket, 'delete-buffer', err: File::NULL)
    left([:down, *from], [:move, *to], [:up, *to])
    wait_for('the copy') { copied }
  end
end

NmkV2Tui.run('tui-pane-selection', {doc_owner: {'workspace' => 'm1'}, agents: {'m1' => {ns: 'main', role: 'm', label: 'a'}},
                                     branches: {repos: {'' => 'main'}}, serials: {m: 1}}) do |t|
  t.add_files('gsdv-spec/ps/p002.app/root.md' => "# app\n\n项目。\n", 'gsdv-spec/ps/p002.app/t001.task-work.md' => TASK)
  t.start
  t.baseline
  t.open('c-main')
  t.trigger('c-main', '.print', "\r\nalpha one\r\n复制 beta two\r\ngamma three\r\n")
  t.find_text('gamma three')
  t.keys('F7')
  t.tab('main', 'Documents')
  8.times do
    break if t.screen.include?('第一步')
    x, y, = t.find_text(/▸ /)
    t.click(x, y)
    t.wait_for('a fold opened') { !t.screen.lines[y - 1].to_s.include?('▸') }
  end
  t.open_ns('main')
  t.find_text('gamma three')
  t.click_text('第一步')
  t.find_text('面板里的第一行。')
  a, b, c = ['alpha one', 'beta two', 'gamma three'].map { |text| t.find_text(text)[0, 2] }
  panel = t.find_text('面板里的第一行。')[0, 2]
  list = t.find_text(/第一步 {2,}│/)[0, 2]
  t.check(list[0] < a[0] && a[0] < panel[0] && t.screen.lines[a[1] - 1].count('│') >= 2, 'list, agent and panel side by side', t.screen)

  # 1. Held: marked, and the agent's next lines wait.
  end_of_c = [c[0] + 'gamma three'.size - 1, c[1]]
  t.left([:down, *a], [:move, *end_of_c])
  blue = [37, 99, 235]
  marked = ->(at, word) { SgrCells.background(t.screen_inks.lines[at[1] - 1], word) == blue }
  t.wait_for('the marks') { marked.(a, 'alpha one') && marked.(b, '复制') && marked.(c, 'gamma three') }
  t.check(!marked.(panel, '面板里的第一行') && !marked.(list, '第一步'), 'only the agent is marked', t.screen_inks)
  t.trigger('c-main', '.print', "later line\r\n")
  sleep 0.5
  t.check(!t.screen.include?('later line'), 'the picture stands still', t.screen)
  # 2. Released: copied, said, and the agent goes on.
  t.left([:up, *end_of_c])
  text = t.wait_for('the copy') { t.copied }
  t.check(text == "alpha one\n复制 beta two\ngamma three", 'the agent\'s three lines', text)
  t.find_text('Selection copied')
  t.find_text('later line')
  puts 'ok a drag marks and copies the agent\'s lines only'

  # 3. Out of the pane on both sides, and backwards.
  t.check(t.select(a, [panel[0] + 4, b[1]]) == "alpha one\n复制 beta two", 'ends at the right edge', t.copied)
  t.check(t.select(end_of_c, [2, a[1]]) == text, 'backwards to the left edge', t.copied)
  puts 'ok the selection stays in its pane'

  # 4. The panel.
  second = t.find_text('面板里的第二行。')[0, 2]
  t.check(t.select(panel, [second[0] + 15, second[1]]) == "面板里的第一行。\n面板里的第二行。", 'the panel\'s lines', t.copied)
  puts 'ok the panel\'s text by itself'

  # 5. A click copies nothing and does what it did; a program with the mouse keeps the drag.
  system('tmux', '-L', t.instance_variable_get(:@socket), 'delete-buffer', err: File::NULL)
  t.click(*a)
  t.keys('typed')
  t.keys('Enter')
  t.wait_for('the click gave the agent the keyboard') { t.rows('c-main', '.inputs').any? { |row| row['text'] == 'typed' } }
  t.check(t.copied.nil?, 'a click copies nothing', t.copied)
  t.trigger('c-main', '.print', "\e[?1002h\e[?1006hmouse is mine\r\n")
  x, y, = t.find_text('mouse is mine')
  t.left([:down, x, y], [:move, x + 5, y], [:up, x + 5, y])
  sleep 0.5
  t.check(t.copied.nil?, 'the program has the drag', t.copied)
  puts 'ok a click is a click, a program\'s mouse is its own'
  puts 'PASS tui_pane_selection'
end
RUBY
