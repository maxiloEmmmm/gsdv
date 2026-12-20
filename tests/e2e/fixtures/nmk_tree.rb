# Navigation of the TUI NMK view's cross-repository tree, shared by the NMK E2E scripts.
# The tree (upper left, under the `◆ Workspace` row) holds every repository; projects and tasks
# with nothing in flight start folded, so a row is found by unfolding (▸) until it shows. A row
# reads `▾ t001 title >_`: a click on `>_` opens the node's owner N, a right click its menu.
# Narrow, long titles are cut with "…"; a click on ▸ widens the tree (it takes the keyboard),
# Esc narrows it again.
# Example:
#   require File.expand_path('tests/e2e/fixtures/nmk_tree.rb')
#   tree = NmkTree.new(@socket, 'nmk:0.0', ->(message) { fail(message) })
#   tree.repo('beta'); tree.menu('beta-one', 'Start agent'); tree.open_n('Keyboard')
require 'timeout'
require File.expand_path('tmux_capture.rb', __dir__)

class NmkTree
  # socket: the private tmux server; pane: the TUI pane; failure: called with a message (and
  # must not return) when a wait times out.
  # Example: NmkTree.new('gsdv-x', 'nmk:0.0', ->(m) { abort m }).
  def initialize(socket, pane, failure)
    # Private tmux server, e.g. "gsdv-nmk-123".
    @socket = socket
    # TUI pane, e.g. "nmk:0.0".
    @pane = pane
    # Called with a message on a timeout, e.g. the script's fail.
    @failure = failure
  end

  # The row of `label` (a title, ID or repository name ending the text before `>_`, or a
  # Regexp on the row), unfolding rows until it shows and narrowing the tree after: [0-based
  # screen row, 0-based cell where the label starts, the screen line].
  # Example: row('alpha-one') -> [4, 9, "    ▸ t001 alpha-one >_ …"].
  def row(label, seconds = 30)
    deadline = Time.now + seconds
    unfolded = false
    loop do
      frame = screen
      lines = frame.lines.map(&:chomp)
      found = find(lines, label)
      if found && unfolded && wide?(lines)
        narrow
        unfolded = false
        next
      end
      return found if found
      fail_with("#{label} not in the tree", frame) if Time.now > deadline
      # Inside the shown repositories first: a repository folded by repo() opens last.
      folded = tree_rows(lines).select { |at| lines[at].match?(/\A\s*▸ /) }
                               .min_by { |at| [lines[at].start_with?('▸') ? 1 : 0, at] }
      if folded
        x = cells(lines[folded][0, lines[folded].index('▸')]) + 1
        click(x, folded + 1)
        wait("#{lines[folded]} did not unfold") { screen.lines[folded].to_s.include?('▾') }
        unfolded = true
      elsif !scroll_down(lines)
        # At the bottom: back to the top and look again (the row may still be loading).
        rows = tree_rows(lines)
        8.times { tmux('send-keys', '-l', '-t', @pane, "\e[<64;2;#{rows.first + 1}M") } unless rows.empty?
        sleep 0.2
      end
    end
  end

  # Click the `>_` of a row: opens its owner N in the center. Example: open_n('Keyboard').
  def open_n(label)
    at, x, line = row(label)
    open = line.index(' >_', index_of_cell(line, x)) or fail_with("no >_ on #{line}", screen)
    click(cells(line[0, open]) + 2, at + 1)
  end

  # Right-click a row and click a menu item. `running` says what a 「Start agent」 does whose
  # menu offers 「Stop agent」 (the N already runs): :skip closes the menu, :open also opens the
  # N like the user (its `>_`) and comes back (F7); nil waits for 「Start agent」.
  # Example: menu('beta-one', 'Start agent', running: :open); menu('Keyboard', 'Pause workspace').
  def menu(label, item, running: nil)
    at, x, = row(label)
    right_click(x + 2, at + 1)
    entry = ->(line) { line.include?(item) && !line.include?("→ #{item}") }
    started = lambda do |text|
      running && item == 'Start agent' && text.include?('Quick actions') && text.include?('Stop agent')
    end
    frame = wait("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) || started.(text) }
    unless frame.lines.any?(&entry)
      key('Escape')
      wait('quick actions did not close') { !screen.include?('Quick actions') }
      return if running == :skip
      open_n(label)
      wait("#{label} terminal did not open") { screen.include?('[F7 Back]') }
      key('F7')
      wait("#{label} terminal did not close") { !screen.include?('[F7 Back]') }
      return
    end
    y = frame.lines.index(&entry)
    line = frame.lines[y]
    click(cells(line[0, line.index(item)]) + item.length / 2 + 1, y + 1)
  end

  # Show one repository the way the old picker did: its row unfolded, every other repository
  # folded. Example: repo('orbit-api').
  def repo(name)
    head = "[ ▤ ] #{name}"
    loop do
      lines = screen.lines.map(&:chomp)
      repos = tree_rows(lines).select { |at| lines[at].match?(/\A[▾▸] \[ ▤ \] /) }
      mine = repos.find { |at| lines[at].include?("#{head} >_") }
      toggle = repos.find do |at|
        at == mine ? lines[at].start_with?('▸') : lines[at].start_with?('▾')
      end
      if toggle.nil?
        break if mine
        row(head)
        next
      end
      click(1, toggle + 1)
      wait("repository row #{lines[toggle]} did not toggle") { screen.lines[toggle].to_s.chomp != lines[toggle] }
    end
    ensure_narrow
  end

  # Narrow the tree if it is widened (it has the keyboard). Example: after a fold click.
  def ensure_narrow
    narrow if wide?(screen.lines.map(&:chomp))
  end

  private

  # The row and label cell of `label` among the shown rows, nil when it is not shown.
  def find(lines, label)
    candidates = [0, *tree_rows(lines)]
    candidates.each do |at|
      line = lines[at]
      if label.is_a?(Regexp)
        match = line.match(label) or next
        return [at, cells(line[0, match.begin(0)]), line]
      end
      open = line.index(' >_') or next
      head = line[0, open]
      start = label_start(head, label) or next
      return [at, cells(line[0, start]), line]
    end
    nil
  end

  # Where `label` starts in a row's text before `>_`: after a space (or at the start) the text
  # ends with the label and maybe more of its last word, or is cut ("…") after 2+ of its
  # characters. Example: label_start('  ▸ t001 Delete AP…', 'Delete API') -> 11;
  # label_start('  a1 status 显示版本', 'status 显示') -> 5.
  def label_start(head, label)
    label.length.downto([2, label.length].min) do |n|
      next if n < label.length && !head.end_with?('…')
      match = head.match(/(?:\A|\s)(#{Regexp.escape(label[0, n])})\S*\z/) or next
      return match.begin(1)
    end
    nil
  end

  # Screen rows of the tree: below the workspace row up to the rule over the reply area.
  def tree_rows(lines)
    stop = lines.index { |line| line.match?(/\A─{10,}/) } || lines.size
    (1...stop).to_a
  end

  # The tree is widened over the center: its first row has no divider.
  def wide?(lines)
    !lines[1].to_s.include?('│')
  end

  # Esc gives the keyboard back; wait for the divider.
  def narrow
    key('Escape')
    wait('the tree did not narrow') { !wide?(screen.lines.map(&:chomp)) }
  end

  # Wheel down over the tree; false when the shown rows did not move (at the bottom).
  def scroll_down(lines)
    rows = tree_rows(lines)
    return false if rows.empty? || lines[rows.last].split('│', 2).first.to_s.strip.empty?
    before = rows.map { |at| lines[at] }
    tmux('send-keys', '-l', '-t', @pane, "\e[<65;2;#{rows.first + 1}M")
    sleep 0.2
    after = screen.lines.map(&:chomp)
    rows.map { |at| after[at] } != before
  end

  # Poll the block until it returns a truthy value. Example: wait('x') { screen.include?('y') }.
  def wait(label, seconds = 30)
    Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
  rescue Timeout::Error
    fail_with("timed out: #{label}", screen)
  end

  # Report a failure with the screen. The failure callback ends the script.
  def fail_with(message, frame)
    @failure.call("#{message}\nnmk tree screen:\n#{frame}")
    raise message
  end

  # Character index in `line` of display cell `cell`. Example: index_of_cell('中a', 2) -> 1.
  def index_of_cell(line, cell)
    width = 0
    line.each_char.with_index do |char, i|
      return i if width >= cell
      width += cells(char)
    end
    line.length
  end

  # Display cells of a string (East Asian wide characters take two). Example: cells('中a') -> 3.
  def cells(text)
    text.each_char.sum do |char|
      code = char.ord
      code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
        code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
    end
  end

  # The pane's finished frame.
  def screen
    TmuxCapture.capture(@socket, @pane)
  end

  # Left click at 1-based cell (x, y).
  def click(x, y)
    tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x};#{y}M\e[<0;#{x};#{y}m")
  end

  # Right click at 1-based cell (x, y).
  def right_click(x, y)
    tmux('send-keys', '-l', '-t', @pane, "\e[<2;#{x};#{y}M\e[<2;#{x};#{y}m")
  end

  # Send a named key, e.g. key('Escape').
  def key(name)
    tmux('send-keys', '-t', @pane, name)
  end

  # Run tmux on the private server.
  def tmux(*args)
    out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
    raise "tmux #{args.first}: #{err}" unless status.success?
    out
  end
end
