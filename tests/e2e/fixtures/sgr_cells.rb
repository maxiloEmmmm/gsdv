# Foreground colors of the characters on one `tmux capture-pane -e` row, for E2E checks that a
# word is drawn in its own color. Handles the SGR forms tmux emits: reset, truecolor / 256 /
# basic foregrounds and backgrounds (backgrounds are skipped), attributes.
# Example: require File.expand_path('tests/e2e/fixtures/sgr_cells.rb')
#          SgrCells.word_inks(row, '阻塞') -> {word: [[251, 113, 133]], rest: [[151, 166, 184], …], raw: "…"}
module SgrCells
  # One character: its text, foreground ([r, g, b], [:index, n] or nil for the default) and its
  # byte offset in the raw row.
  Cell = Struct.new(:char, :fg, :at)

  module_function

  # The characters of a raw row with the foreground in force for each.
  # Example: cells("\e[38;2;1;2;3mab") -> [Cell('a', [1, 2, 3], 13), Cell('b', [1, 2, 3], 14)].
  def cells(row)
    fg = nil
    out = []
    row.scan(/\e\[([0-9;:]*)m|\e[^\[]|([^\e])/m) do
      match = Regexp.last_match
      if match[1]
        fg = apply(match[1].split(/[;:]/).map(&:to_i), fg)
      elsif match[2] && match[2] != "\n"
        out << Cell.new(match[2], fg, match.begin(0))
      end
    end
    out
  end

  # The background in force at the first `word` of a raw row, nil for the default or without the word.
  # Example: background("\e[48;2;30;58;138m ● Main", 'Main') -> [30, 58, 138].
  def background(row, word)
    all = cells(row)
    start = all.map(&:char).join.index(word) or return nil
    row[0...all[start].at].scan(/\e\[([0-9;:]*)m/).flatten.inject(nil) do |bg, codes|
      codes = codes.tr(':', ';')
      if (own = codes[/(?:^|;)48;2;(\d+;\d+;\d+)/, 1])
        own.split(';').map(&:to_i)
      else
        codes.empty? || codes.match?(/\A0(;|\z)|(^|;)49(;|\z)/) ? nil : bg
      end
    end
  end

  # The foreground after one SGR parameter list. Example: apply([38, 2, 1, 2, 3], nil) -> [1, 2, 3].
  def apply(params, fg)
    params = [0] if params.empty?
    index = 0
    while index < params.size
      code = params[index]
      case code
      when 0, 39 then fg = nil
      when 30..37, 90..97 then fg = [:basic, code]
      when 38
        if params[index + 1] == 2
          fg = params[index + 2, 3]
          index += 4
        else
          fg = [:index, params[index + 2]]
          index += 2
        end
      when 48
        index += params[index + 1] == 2 ? 4 : 2
      end
      index += 1
    end
    fg
  end

  # Inks of the first `word` on a row at or after character `from` and of the characters that
  # follow it up to the next "│" (spaces left out), plus the raw escape text around the word.
  # nil when the word is not there.
  # Example: word_inks(row, '待发出') -> {word: [[167, 139, 250]] * 3, rest: […], raw: "\e[…m待发出…"}.
  def word_inks(row, word, from = 0)
    all = cells(row)
    text = all.map(&:char).join
    start = text.index(word, from) or return nil
    finish = start + word.length
    stop = text.index('│', finish) || text.length
    rest = all[finish...stop].reject { |cell| cell.char == ' ' }
    first = start.zero? ? 0 : all[start - 1].at
    last = all[[finish + 6, all.size - 1].min].at
    {word: all[start...finish].map(&:fg), rest: rest.map(&:fg), raw: row[first..last]}
  end
end
