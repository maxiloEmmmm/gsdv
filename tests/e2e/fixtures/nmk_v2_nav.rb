# Pointer navigation of the TUI NMK view (docs/nmk-v2.md §7) for NMK v2 E2E fixtures: the NS
# list with its tabs N / M / Documents on the upper left, the global pending list below it, the
# center (terminal or document) and the detail panel. Mixed into NmkV2Tui (nmk_v2_tui.rb) and
# NmkScene (nmk_v2_scene.rb); the host gives `screen` (the finished frame), `ledger`,
# `wait_for(what, seconds) { … }`, `@socket` and `@pane`.
# Example:
#   t.show('n1')            # tab N of n1's NS, then its `>_`
#   t.click_text(/d1 m1/)   # a pending row
module NmkV2Nav
  # Display cells of a string (East Asian wide characters take two). Example: cells('中a') -> 3.
  def cells(text)
    text.each_char.sum do |char|
      code = char.ord
      code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
        code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
    end
  end

  # Left click at 1-based cell (x, y). Example: click(3, 2).
  def click(x, y)
    system('tmux', '-L', @socket, 'send-keys', '-t', @pane, '-l', "\e[<0;#{x};#{y}M\e[<0;#{x};#{y}m") ||
      raise('tmux click failed')
  end

  # Wheel over 1-based cell (x, y), down unless `up`. Example: wheel(5, 30).
  def wheel(x, y, up: false)
    code = up ? 64 : 65
    system('tmux', '-L', @socket, 'send-keys', '-t', @pane, '-l', "\e[<#{code};#{x};#{y}M") || raise('tmux wheel failed')
  end

  # Where `pattern` (String or Regexp) first shows: [1-based x, 1-based y, the line], waiting up
  # to `seconds`. Example: find_text(">_") -> [40, 3, "… n1 · ui   Parked >_"].
  def find_text(pattern, seconds = 30)
    wait_for("#{pattern.inspect} on screen", seconds) do
      lines = screen.lines.map(&:chomp)
      found = nil
      lines.each_with_index do |line, row|
        at = pattern.is_a?(Regexp) ? line.index(pattern) : line.index(pattern)
        next unless at
        found = [cells(line[0, at]) + 1, row + 1, line]
        break
      end
      found
    end
  end

  # Click where `pattern` shows (its first cell, plus `offset` cells). Example:
  # click_text('Documents') -> the 文档 tab.
  def click_text(pattern, offset: 0, seconds: 30)
    x, y, = find_text(pattern, seconds)
    click(x + offset, y)
  end

  # The NS label of an NS ID from the ledger, e.g. ns_label('main') -> "Main".
  def ns_label(ns)
    (ledger rescue {}).dig('ns', ns, 'label') || (ns == 'main' ? 'Main' : ns)
  end

  # Click NS `ns`'s row: its tabs show and its main dialogue opens. Example: open_ns('main').
  def open_ns(ns)
    click_text(/[◐●○?!] #{Regexp.escape(ns_label(ns))} +\?\d/)
  end

  # Show the tabs of NS `ns` and pick tab `tab` ('N', 'M' or 'Documents'); the NS row is clicked
  # (opening its main dialogue) only when another NS shows. Example: tab('main', 'M').
  def tab(ns, tab)
    open_ns(ns) unless screen.match?(%r{#{Regexp.escape(ns_label(ns))} / (N|M|Documents)\b})
    tab == 'Documents' ? click_text('│ Documents', offset: 2) : click_text("│ #{tab} ", offset: 2)
    wait_for("tab #{tab}") { screen.include?("#{ns_label(ns)} / #{tab}") }
  end

  # Click document `title` in tab N of NS `ns`: its N opens, created when it has none. Example:
  # open_doc_n('main', '导出') -> the row "  导出 … >_".
  def open_doc_n(ns, title)
    keys('F7')
    sleep 0.2
    tab(ns, 'N')
    x, y, line = find_text(/[ ○●◐?!] #{Regexp.escape(title)} .*>_/)
    open = line.rindex('>_')
    click(cells(line[0, open]) + 1, y)
  end

  # Make agent `id` the one in the center: an NS's main dialogue by its NS row, an N or M by its
  # tab row's `>_`, a document's N by its document's row. Example: show('m1') -> tab M, then `>_` of
  # m1.
  def show(id)
    keys('F7')
    sleep 0.2
    agent = (ledger rescue {}).dig('agents', id) || {}
    ns = agent['ns'] || id.delete_prefix('c-')
    if id.start_with?('c-')
      open_ns(ns)
      return
    end
    return open_doc_n(ns, agent['label']) if agent['node']
    tab(ns, agent['role'] == 'n' ? 'N' : 'M')
    x, y, line = find_text(/ #{Regexp.escape(id)} · /)
    open = line.index('>_') or raise("no >_ on #{line}")
    click(cells(line[0, open]) + 1, y)
  end
end
