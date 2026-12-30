# Pointer navigation of the TUI NMK view (docs/nmk-v2.md §7) for NMK v2 E2E fixtures: the NS as
# tabs over the tab column N / M / Documents and its rows, the global pending list below, the
# center (terminal or document), the detail panel, and the menu of a right click. Mixed into NmkV2Tui (nmk_v2_tui.rb) and
# NmkScene (nmk_v2_scene.rb); the host gives `screen` (the finished frame), `ledger`,
# `wait_for(what, seconds) { … }`, `@socket` and `@pane`.
# Example:
#   t.show('n1')            # tab N of n1's NS, then its `>_`
#   t.click_text(/d1 m1/)   # a pending row
module NmkV2Nav
  # The line over an agent that does not run.
  STOPPED = /isn't running: Enter starts it|按 Enter 启动/

  # The ledger at `path` with finished work put back from the `done/` files beside it, as it was before
  # gsdv moved it out. Example: full_ledger(path).dig('changes', 'c1', 'reviews') of a landed c1.
  def full_ledger(path)
    full = JSON.parse(File.read(path))
    [full['changes'], full['questions']].compact.each do |records|
      records.each do |id, record|
        next unless record['in_done']
        file = File.join(File.dirname(path), 'done', "#{id}.json")
        records[id] = JSON.parse(File.read(file)) if File.file?(file)
      end
    end
    full
  end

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

  # Right click at 1-based cell (x, y). Example: right_click(100, 20) -> the menu there.
  def right_click(x, y)
    system('tmux', '-L', @socket, 'send-keys', '-t', @pane, '-l', "\e[<2;#{x};#{y}M\e[<2;#{x};#{y}m") ||
      raise('tmux right click failed')
  end

  # Wheel over 1-based cell (x, y), down unless `up`. Example: wheel(5, 30).
  def wheel(x, y, up: false)
    code = up ? 64 : 65
    system('tmux', '-L', @socket, 'send-keys', '-t', @pane, '-l', "\e[<#{code};#{x};#{y}M") || raise('tmux wheel failed')
  end

  # Where `pattern` (String or Regexp) first shows: [1-based x, 1-based y, the line], waiting up
  # to `seconds`. Example: find_text(">_") -> [40, 3, "… n1 · ui   >_"].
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

  # Whether the NMK view shows, by the line of its NS tabs. Example: after F8 -> false.
  def nmk_shown?
    screen.match?(/(^|│)NS:[ ›]/)
  end

  # Pick `entry` of the view's own menu: a right click beside the NS tabs, where no agent is.
  # Example: nmk_menu('Overview') -> the overview page opens.
  def nmk_menu(entry, offset: 1)
    x, y, = find_text('NS:')
    right_click(x, y)
    click_text(entry, offset: offset)
  end

  # Where NS `ns`'s tab shows: [1-based x of its state mark, 1-based y]. Example: ns_at('main') ->
  # [5, 1].
  def ns_at(ns)
    find_text(/[◐●○?!] #{Regexp.escape(ns_label(ns))}(?= )/)[0, 2]
  end

  # The counts and marks under the name of NS `ns`. Example: ns_counts('main') -> "?2 ↻1 !".
  def ns_counts(ns)
    x, y = ns_at(ns)
    # Characters by cell: a wide one fills its second cell with nothing.
    line = screen.lines[y].chomp.each_char.flat_map { |char| [char] + [''] * (cells(char) - 1) }
    line[(x + 1)..].join[/\A\?\d+ ↻\d+( [!~R]+)?/]
  end

  # The highlighted texts on screen: the shown NS and tab, the row under the cursor. Example:
  # highlighted -> [" ● Main ", "   ?0 ↻0 ", " N         "]; a glyph in its own color does not split
  # its text.
  def highlighted
    on = false
    found = []
    TmuxCapture.capture(@socket, @pane, '-e').each_line do |line|
      run = nil
      line.chomp.scan(/\e\[([0-9;:]*)m|([^\e]+)/) do |codes, text|
        if codes
          on = codes.tr(':', ';').include?('48;2;30;58;138') || (on && !codes.match?(/(^|;)(0|48|49)?(;|$)/))
          run = nil unless on
        elsif run
          run << text
        elsif on
          found << (run = text.dup)
        end
      end
      on = false
    end
    found
  end

  # The NS whose tabs show, by its label. Example: shown_ns -> "Main".
  def shown_ns
    highlighted.filter_map { |text| text[/\A[ ›][◐●○?!] (.+?) *\z/, 1] }.first
  end

  # Click NS `ns`'s tab: its tabs show, and in the center the agent it had there last; its main
  # dialogue when it is the shown NS already. Example: click_ns('main').
  def click_ns(ns)
    click(*ns_at(ns))
  end

  # Show the main dialogue of NS `ns`, running or not: its tab, once more when another agent of it was
  # open last. Example: open_ns('main') -> "(c-main)".
  def open_ns(ns)
    click_ns(ns) unless shown_ns == ns_label(ns)
    wait_for("NS #{ns} shows") { shown_ns == ns_label(ns) }
    sleep 0.3
    click_ns(ns)
  end

  # Show the tabs of NS `ns` and pick tab `tab` ('N', 'M' or 'Documents'); the NS is clicked only when
  # another one shows. Example: tab('main', 'M').
  def tab(ns, tab)
    click_ns(ns) unless shown_ns == ns_label(ns)
    click_text(/(?<=^|│)[ ›]#{tab} +│/, offset: 1)
    wait_for("tab #{tab} of #{ns}") { shown_ns == ns_label(ns) && highlighted.any? { |text| text.match?(/\A[ ›]#{tab} +\z/) } }
  end

  # Open the closed row `title` of the shown tab N by its arrow. Example: unfold('导出') -> its steps
  # stand under it.
  def unfold(title)
    x, y, = find_text(/▸ #{Regexp.escape(title)}(?= )/)
    click(x, y)
    find_text(/▾ #{Regexp.escape(title)}(?= )/)
  end

  # Click document `title` in tab N of NS `ns`, whose row shows: its N opens, created when it has none. Example:
  # open_doc_n('main', '导出') -> the row "  导出 … >_".
  def open_doc_n(ns, title)
    keys('F7')
    sleep 0.2
    tab(ns, 'N')
    x, y, line = find_text(/ #{Regexp.escape(title)} .*>_/)
    open = line.rindex('>_')
    click(cells(line[0, open]) + 1, y)
  end

  # Make agent `id` the one in the center: an NS's main dialogue by its NS tab, an N or M by its
  # tab row's `>_`, a document's N by its document's row. One that does not run is started. Example:
  # show('m1') -> tab M, then `>_` of m1; show('c-main') -> its NS tab, then Enter if it is stopped.
  def show(id)
    keys('F7')
    sleep 0.2
    agent = (ledger rescue {}).dig('agents', id) || {}
    ns = agent['ns'] || id.delete_prefix('c-')
    if id.start_with?('c-')
      open_ns(ns)
      wait_for("#{id} in the center", 10) { screen.include?("(#{id})") }
      keys('Enter') if screen.match?(STOPPED)
      return
    end
    return open_doc_n(ns, agent['label']) if agent['node']
    tab(ns, agent['role'] == 'n' ? 'N' : 'M')
    x, y, line = find_text(/ #{Regexp.escape(id)} · /)
    open = line.index('>_') or raise("no >_ on #{line}")
    click(cells(line[0, open]) + 1, y)
  end
end
