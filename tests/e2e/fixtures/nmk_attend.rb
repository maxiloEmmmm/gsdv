# The user talks to an NMK N in its terminal, the way attendance counts it (docs/nmk-workflow.md
# 准备启动): an N acts on the user's behalf at once only after the user sent a line into it in its
# current process; opening, looking and Start / Restart do not count, so its immediate commands
# are drafts until then. Script shorthands on top of tmux_capture.rb's `screen` (@socket, @pane).
# The stub provider (nmk_provider.rb) appends what its terminal received to
# `<NMK_FIXTURE_DIR>/<sha256(N id)>.stdin`; a line counts once it is there with its Enter.
# Example: require File.expand_path('tests/e2e/fixtures/nmk_attend.rb'); talk_to_n('flow', @log, task)
require 'digest'
require 'open3'
require 'timeout'

module NmkAttend
  module_function

  # East Asian Wide/Fullwidth code points take two terminal cells.
  WIDE = /[ᄀ-ᅟ⺀-〾ぁ-㏿㐀-䶿一-鿿ꀀ-꓏가-힣豈-﫿︐-︙︰-﹫！-｠￠-￦]/

  # Terminal cells a string occupies. Example: cells('工作区 a') -> 8.
  def cells(text)
    text.each_char.sum { |char| char.match?(/\p{Mn}/) ? 0 : char.match?(WIDE) ? 2 : 1 }
  end

  # Poll until the block returns a value; after 30 s raise with the pane's screen.
  # Example: wait('terminal open', 'gsdv-x', 'nmk:0.0') { screen.include?('[F7 Back]') }.
  def wait(label, socket, pane)
    Timeout.timeout(30) { loop { result = yield; return result if result; sleep 0.1 } }
  rescue Timeout::Error
    raise "FAIL timed out: #{label}\nscreen:\n#{(TmuxCapture.capture(socket, pane) rescue '')}"
  end

  # Send keys to a pane of the script's tmux server (socket nil: the default server).
  # Example: keys('gsdv-x', 'nmk:0.0', '-l', '看看').
  def keys(socket, pane, *args)
    server = socket ? ['-L', socket] : []
    _, err, status = Open3.capture3('tmux', *server, 'send-keys', '-t', pane, *args)
    raise "tmux send-keys: #{err}" unless status.success?
  end
end

# Open the terminal of the N on the first screen row showing `label` followed by `>_`: click
# that `>_`. Example: open_n_terminal('flow') -> flow's terminal shows "[F7 Back]".
def open_n_terminal(label)
  pattern = /#{Regexp.escape(label)}[^│]*>_/
  frame = NmkAttend.wait("no >_ after #{label}", @socket, @pane) { text = screen; text if text.match?(pattern) }
  row = frame.lines.index { |line| line.match?(pattern) }
  line = frame.lines[row]
  x = NmkAttend.cells(line[0...line.index('>_', line.index(label))]) + 1
  NmkAttend.keys(@socket, @pane, '-l', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
  NmkAttend.wait("#{label} terminal did not open", @socket, @pane) { screen.include?('[F7 Back]') }
end

# Type `text` + Enter into the N terminal open in @pane and wait until the stub provider of N
# `id` (fixture directory `log`) has the line: from then on that N's commands act at once.
# Example: say_to_n(@log, 'n-root-r001-p001-t001') -> journal `prepare` `attended`.
def say_to_n(log, id, text = '看看')
  NmkAttend.wait("no N terminal open for #{id}", @socket, @pane) { screen.include?('[F7 Back]') }
  input = File.join(log, Digest::SHA256.hexdigest(id) + '.stdin')
  before = File.size?(input).to_i
  NmkAttend.keys(@socket, @pane, '-l', text)
  NmkAttend.keys(@socket, @pane, 'Enter')
  NmkAttend.wait("#{id} did not get #{text.inspect}", @socket, @pane) do
    File.size?(input).to_i > before && File.binread(input).byteslice(before..).include?((text + "\r").b)
  end
end

# Leave the open N terminal for the tree (Esc instead when typing is paused).
# Example: leave_n_terminal -> "[F7 Back]" is gone.
def leave_n_terminal
  NmkAttend.keys(@socket, @pane, screen.include?('Typing is paused') ? 'Escape' : 'F7')
  NmkAttend.wait('the N terminal did not close', @socket, @pane) { !screen.include?('[F7 Back]') }
end

# The user opens the N on the tree row `label`, says one line to it and goes back to the tree.
# Example: talk_to_n('flow', @log, 'n-root-r001-p001-t001') -> flow's spec edits commit at once.
def talk_to_n(label, log, id, text = '看看')
  open_n_terminal(label)
  say_to_n(log, id, text)
  leave_n_terminal
end
