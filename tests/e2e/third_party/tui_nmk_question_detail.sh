#!/bin/sh
# A question with a detail (`ask-user --detail-file`) end to end in the TUI: an architecture-level
# choice reaches the user as one list line, its pseudocode reads in the right panel, and the
# answer releases the K that `depend`s on it. Private tmux server, stub providers
# (nmk_provider.rb), isolated HOME / GSDV_STORE_PATH.
#
# Fixture: repository demo-store (main, `意图：e2e`), task 「tasks」 with one step 「Storage」. Its
# intent's N (n-i-e2e, opened from the step's row) submits c1, m1 dispatches it to a new K; the N
# asks 「Store tasks in a JSON file or SQLite?」 with options, a
# pick and a Markdown detail holding a ```rust block; the K `depend`s on that question.
#
# Rows (each prints OBSERVED evidence, then PASS):
# stored       the ledger keeps the detail as written (`detail`), journal `ask_user` says detail
#              true; a missing file and a file over 32 KiB are refused and store nothing.
# depend       the K's hold waits for the question.
# panel        at 139x69 and 100x30, clicking the question row opens the right panel with the
#              detail (its code line `db.exec(…)`).
# answer       the N answers: the K's hold is released (journal `auto_continue`), the K's note
#              carries the answer, the question leaves the list.
#
# Cases (E2E_ONLY=<case>; both use the scene above, each sets up its own questions):
# detail       the rows above (stored, depend, line, panel, answer).
# relayed      only the N talks with the user: the K (`--change` refused) and m1 (one intent line,
#              no --change) run `ask-user`; reply 「已交给 n-i-e2e 去问用户…」, ledger `answerer` is
#              the N with `worker` / `manager` the asker, journal `ask_user` names the answerer; the N
#              reads 「[待你问用户] dX 来自 k1（c1）：…」 with 选项 / 推荐; the K's question sits under
#              the N's row and opens the N's terminal and panel 「● 问题 · N · e2e」 with both; the K
#              may not answer; the N answers -> the K reads 「dX 用户答复：…」; m1 `block … --wait` on
#              its question reads the answer in its release note only (no second note); the N
#              withdraws a K question -> the K reads the withdrawal; an answered decision stored
#              under the old key `source_n` loads and is written back as `answerer`.
# Example: sh tests/e2e/third_party/tui_nmk_question_detail.sh [gsdv binary]
#          E2E_ONLY=relayed sh tests/e2e/third_party/tui_nmk_question_detail.sh
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require 'shellwords'
require 'timeout'
require 'digest'
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')
E2eCases.declare({
  'detail' => 'a question with a detail: ledger keeps it (missing / oversize refused), the K depends on it, one list row at 139x69 and 100x30, the right panel renders options, pick and code, the answer releases the hold and the panel follows',
  'relayed' => "a K's and an M's ask-user go to the intent's N: it reads [待你问用户], both sit under its row, which opens the N; the N answers -> the K reads 用户答复, the M's hold carries its answer once; the N's withdrawal reaches the K; an old `source_n` decision loads as `answerer`",
})

QUESTION = 'Store tasks in a JSON file or SQLite?'
# The reply list and the panel name the N by its intent.
TITLE = 'N · e2e'
# The panel's bar names the intent's N, 「● 问题 · N · e2e」 (cut at the narrow size).
PANEL = 'N · '
CODE = 'db.exec("INSERT OR REPLACE INTO tasks(id, title) VALUES (?, ?)", [7, "weekly report"]);'
DETAIL = <<~MD
  K's plan for the task store (SQLite):

  ```rust
  // -> task-store
  fn save_tasks(tasks = [Task { id: 7, title: "weekly report" }]) {
      // check that ids are unique
      let db = sqlite::open("$DATA_DIR/tasks.db"); // new: replaces json::write("tasks.json", tasks)
      #{CODE}
      // emit tasks_changed
  }
  ```
MD
ANSWER = 'SQLite: tasks persist in tasks.db'
# relayed: the K's and the M's questions, their answers, the seeded old-format decision.
K_QUESTION = 'Which port should the demo server listen on?'
M_QUESTION = 'Ship the demo with sample data?'
K_ANSWER = 'port 8080'
M_ANSWER = 'no sample data'
OLD_DECISION = 'd1'

# Print the screen and stop (NMK_QD_KEEP=1 keeps tmux and the directory).
# Example: fail('x').
def fail(message)
  text = (screen rescue '')
  @keep = ENV['NMK_QD_KEEP'] == '1'
  warn "kept: socket #{@socket}, dir #{@tmp}" if @keep
  abort "FAIL: #{message}\nscreen:\n#{text}"
end

# Poll until the block returns a value. Example: until_true('x') { File.exist?(path) }.
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# Run against the private tmux server only. Example: tmux('send-keys', '-t', 'qd:0.0', 'F7').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Character column of the tree divider on the 任务 / 步骤 header row, nil while that row is not
# drawn. Example: tree_divider(frame) -> 68.
def tree_divider(frame)
  line = frame.lines.find { |l| l.include?('任务') && l.include?('步骤') } or return nil
  line.index('│', line.index('步骤'))
end

# Resize the window and wait until gsdv drew the new size: tmux crops the old frame at once, so
# when the width changes wait for the tree divider to leave its old column. Returns that frame.
# Example: resize('fd', 100, 30) -> the frame gsdv drew at 100x30.
def resize(session, width, height)
  old_width = tmux('display-message', '-p', '-t', session, '#{window_width}').to_i
  before = tree_divider(screen)
  tmux('resize-window', '-t', session, '-x', width.to_s, '-y', height.to_s)
  until_true("resize to #{width}x#{height}") do
    frame = screen
    moved = width == old_width || ((now = tree_divider(frame)) && now != before)
    frame if frame.lines.size == height && moved
  end
end

# Terminal columns before `text` in `line` (wide characters take two). Example: column('中a', 'a') -> 2.
def column(line, text)
  line[0, line.index(text)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# Left click at 0-based screen row `row`, 1-based column `x`. Example: click_at(3, 10).
def click_at(row, x)
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# Right-click a tree row by its label and pick a menu item. Example: row_menu('Storage', '开启 Agent').
def row_menu(label, item)
  frame = until_true("#{label} not in the tree") { text = screen; text if text.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  row = frame.lines.index { |line| line.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  x = column(frame.lines[row], label)
  tmux('send-keys', '-l', '-t', @pane, "\e[<2;#{x + 2};#{row + 1}M\e[<2;#{x + 2};#{row + 1}m")
  entry = ->(line) { line.include?(item) && !line.include?("→ #{item}") }
  menu = until_true("menu lacks #{item}") { text = screen; text if text.lines.any?(&entry) }
  at = menu.lines.index(&entry)
  click_at(at, column(menu.lines[at], item) + item.length / 2 + 1)
end

# The private ledger. Example: registry['decisions']['d1'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# The fixture's file prefix of an agent. Example: prefix('m1') + '.messages'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# The environment the fixture recorded for an agent. Example: identity('m1') -> {GSDV_NMK_TOKEN: …}.
def identity(id)
  until_true("provider #{id} did not start") { JSON.parse(File.read(prefix(id) + '.json')) if File.size?(prefix(id) + '.json') }
end

# The environment of the agent whose ID ends with -<suffix>. Example: agent_ending('stor01').
def agent_ending(suffix)
  until_true("agent -#{suffix} did not start") do
    Dir.glob(File.join(@log, '*.json')).filter_map { |f| JSON.parse(File.read(f)) rescue nil }
       .find { |env| env['GSDV_AGENT_ID'].to_s.end_with?("-#{suffix}") }
  end
end

# The workspace journal. Example: journal.select { |row| row['ev'] == 'ask_user' }.
def journal
  path = File.join(@nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Digests an agent received. Example: digests('k1').last.
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Wait for a digest holding `text`. Example: received('k1', 'assignment c1').
def received(id, text, seconds = 30)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).last(3).inspect}", seconds) do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# Run `gsdv nmk` as an agent: [ok?, parsed stdout or stderr]. Example: nmk(m1, 'show').
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  status.success? ? [true, JSON.parse(out)] : [false, err]
end

# `nmk` that must succeed. Example: cli(m1, 'show').
def cli(scope, *args)
  ok, out = nmk(scope, *args)
  fail("nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']}: #{out}") unless ok
  out
end

# Git without the user's global config. Example: git(dir, 'rev-parse', 'HEAD').
def git(dir, *args)
  env = {'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}
  out, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
  out
end

# The K's work hold on a change. Example: work_block('c1', 'k1') -> {"waits_for" => […]}.
def work_block(change, agent)
  registry.dig('changes', change, 'blocks').to_a.find { |block| block['action'] == {'work' => {'agent' => agent}} }
end

# Foreground and background (SGR 38 / 48) of the first cell of `text` on a `capture-pane -e`
# row, nil for the default. Example: ink(row, 'db.exec') -> [[125, 211, 252], [11, 16, 22]].
def ink(row, text)
  fg = nil
  bg = nil
  cells = []
  row.to_s.scan(/\e\[([0-9;:]*)m|\e[^\[]|([^\e])/m) do
    match = Regexp.last_match
    if match[1]
      params = match[1].split(/[;:]/).map(&:to_i)
      params = [0] if params.empty?
      index = 0
      while index < params.size
        case params[index]
        when 0 then fg = bg = nil
        when 39 then fg = nil
        when 49 then bg = nil
        when 30..37, 90..97 then fg = [:basic, params[index]]
        when 40..47, 100..107 then bg = [:basic, params[index]]
        when 38, 48
          color = params[index + 1] == 2 ? params[index + 2, 3] : [:index, params[index + 2]]
          params[index] == 38 ? fg = color : bg = color
          index += params[index + 1] == 2 ? 4 : 2
        end
        index += 1
      end
    elsif match[2] && match[2] != "\n"
      cells << [match[2], [fg, bg]]
    end
  end
  at = cells.map(&:first).join.index(text) or return :missing
  cells[at][1]
end

# relayed: only the N talks with the user. The K's and m1's `ask-user` (m1 owns one intent line,
# no --change) are the N's to ask: it reads 「[待你问用户]」, both sit under its row, the row opens
# the N; the N answers -> the K reads 「dX 用户答复：…」; m1, holding its work on its question,
# reads the answer in its release note only; the N withdraws a third -> the K hears it; the seeded
# `source_n` decision reads as `answerer`.
# Example: relayed(n, m1, 'k1', kscope, 'c1').
def relayed(n, m1, k, kscope, change)
  nid = n.fetch('GSDV_AGENT_ID')
  # Back to the full size, no reply pane open (a detail run leaves 100x30 with the N's pane, whose
  # frame has no tree header for `resize` to watch).
  tmux('resize-window', '-t', 'qd', '-x', '139', '-y', '69')
  until_true('resize to 139x69') { screen.lines.size == 69 }
  tmux('send-keys', '-t', @pane, 'F7') if screen.include?('[F7 Close]')
  until_true('the reply pane did not close') { !screen.include?('[F7 Close]') }
  rows = journal.size
  wrong = nmk(kscope, 'ask-user', K_QUESTION, '--change', change)
  fail("a K's --change was accepted: #{wrong}") if wrong[0] || !wrong[1].include?('--change is for an M')
  asked = cli(kscope, 'ask-user', K_QUESTION, '--option', '8080', '--option', '9090', '--recommend', '8080')
  dk = asked.fetch('decision_id')
  masked = cli(m1, 'ask-user', M_QUESTION)
  dm = masked.fetch('decision_id')
  ledger = until_true('the questions are not saved') do
    decisions = registry['decisions']
    decisions if decisions[dk] && decisions[dm]
  end
  asks = until_true('no ask_user rows') do
    found = journal.drop(rows).select { |r| r['ev'] == 'ask_user' }
    found if found.size == 2
  end
  keys = %w[answerer worker manager change_id kind]
  puts "OBSERVED asked: K reply #{asked.to_json}; m1 reply #{masked.to_json}"
  puts "  ledger #{dk} #{ledger[dk].slice(*keys).to_json}, #{dm} #{ledger[dm].slice(*keys).to_json}; journal #{asks.to_json}"
  fail("the K's reply does not hand it to the N: #{asked}") unless asked['next'].to_s.include?("已交给 #{nid} 去问用户") && asked['next'].include?("depend #{dk}")
  fail("#{dk} is not the N's for the K: #{ledger[dk]}") unless ledger[dk]['answerer'] == nid && ledger[dk]['worker'] == k && ledger[dk]['change_id'] == change && ledger[dk]['kind'] == 'user'
  fail("#{dm} is not the N's for m1: #{ledger[dm]}") unless ledger[dm]['answerer'] == nid && ledger[dm]['manager'] == 'm1' && masked['next'].to_s.include?("已交给 #{nid}")
  fail("journal ask_user lacks the answerer: #{asks}") unless asks.all? { |r| r['answerer'] == nid }
  puts "PASS asked: the K's and m1's questions are #{nid}'s to answer (worker / manager kept), journal names the answerer"

  note_k = received(nid, "[待你问用户] #{dk} 来自 #{k}（#{change}）：#{K_QUESTION}")
  note_m = received(nid, "[待你问用户] #{dm} 来自 m1：#{M_QUESTION}")
  puts "OBSERVED notes: #{note_k.gsub("\n", ' ⏎ ')[0, 400]}"
  puts "  #{note_m.gsub("\n", ' ⏎ ')[0, 300]}"
  fail("the K's note lacks choices or how to settle it: #{note_k}") unless note_k.include?('选项：8080 / 9090') && note_k.include?('推荐：8080') &&
                                                                       note_k.include?("answer #{dk} 结论，结论会转给 #{k}") && note_k.include?("withdraw #{dk} 原因")
  puts "PASS notes: #{nid} reads 「[待你问用户]」 for both, with choices, pick and how to settle"

  left = ->(l) { l.split('│').first.to_s.rstrip }
  frame = until_true("the K's question is not listed") do
    text = screen
    text if text.lines.any? { |l| left.(l).include?(K_QUESTION[0, 10]) }
  end
  lines = frame.lines
  k_row = lines.index { |l| left.(l).include?(K_QUESTION[0, 10]) }
  puts "OBSERVED list:\n#{lines.map(&:rstrip).join("\n")}"
  fail("the K's question is not under the N's row: #{lines[k_row - 1]}") unless left.(lines[k_row - 1]).include?(TITLE)
  click_at(k_row, column(lines[k_row], K_QUESTION[0, 10]) + 3)
  opened = until_true("the row did not open the N's panel") do
    text = screen
    text if text.include?("native session #{nid}") && text.include?("● 问题 · #{TITLE}") &&
            text.include?('Which port') && text.include?('Ship the demo')
  end
  puts "OBSERVED open:\n#{opened.lines.map(&:rstrip).join("\n")}"
  puts "PASS list: both under 「#{TITLE}」; the row opens the N's terminal and its panel with both questions"

  refused = nmk(kscope, 'answer', dk, 'from the K')
  fail("the K answered its relayed question: #{refused}") if refused[0] || !refused[1].include?("Only #{nid} can answer #{dk}")
  cli(n, 'answer', dk, K_ANSWER)
  told = received(k, "#{dk} 用户答复：#{K_ANSWER}")
  # m1 waits for its question: the release note carries the answer, nothing else does (a detail
  # run left an older release note in m1's digests).
  seen = digests('m1').size
  cli(m1, 'block', change, '等用户定示例数据', '--wait', dm)
  until_true('m1 hold missing') { work_block(change, 'm1') }
  cli(n, 'answer', dm, M_ANSWER)
  until_true('m1 hold was not released') { work_block(change, 'm1').nil? }
  released = until_true('m1 got no release note') do
    digests('m1').drop(seen).find { |digest| digest.include?("gsdv released the hold on #{change}") }
  end
  sleep 2
  twice = digests('m1').select { |d| d.include?("#{dm} 用户答复") }
  puts "OBSERVED answer: refused K #{refused[1].strip}; K note: #{told.gsub("\n", ' ⏎ ')[0, 200]}"
  puts "  m1 release: #{released.gsub("\n", ' ⏎ ')[0, 300]}; m1 「#{dm} 用户答复」 notes: #{twice.size}"
  fail("m1's release lacks the answer: #{released}") unless released.include?("#{dm} 已答复（#{nid}）：#{M_ANSWER}")
  fail("m1 read the answer twice: #{twice}") unless twice.empty?
  puts "PASS answer: only #{nid} answers; the K reads 「#{dk} 用户答复：…」; m1's hold carries its answer once"

  dw = cli(kscope, 'ask-user', 'Log requests to a file?').fetch('decision_id')
  received(nid, "[待你问用户] #{dw} 来自 #{k}")
  cli(n, 'withdraw', dw, 'the spec already says no')
  gone = received(k, "decision #{dw} withdrawn by #{nid}: the spec already says no")
  after = until_true('the questions did not leave the list') do
    text = screen
    text unless text.lines.any? { |l| left.(l).include?(K_QUESTION[0, 10]) || left.(l).include?('Log requests') }
  end
  puts "OBSERVED withdraw: K note #{gone.gsub("\n", ' ⏎ ')[0, 200]}"
  puts "OBSERVED after:\n#{after.lines.map(&:rstrip).join("\n")}"
  puts "PASS withdraw: #{nid} withdraws the K's question and the K hears it; the list is empty"

  old = until_true('the old decision was not written back') do
    decision = registry.dig('decisions', OLD_DECISION)
    decision if decision && decision.key?('answerer')
  end
  puts "OBSERVED old store: #{OLD_DECISION} #{old.to_json}"
  fail("#{OLD_DECISION} lost its answerer or kept source_n: #{old}") unless old['answerer'] == 'n-i-e2e' && !old.key?('source_n') && old['answer'] == 'old answer'
  puts "PASS old store: #{OLD_DECISION} stored as source_n loads and is written back as answerer"
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
# Short paths: agent Unix socket paths have a length limit (SUN_LEN).
@tmp = Dir.mktmpdir('gqd', '/tmp')
@socket = "gsdv-qdetail-#{Process.pid}"
@pane = 'qd:0.0'
begin
  root = File.join(@tmp, 'r')
  @workspace = File.join(root, 'ws')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  FileUtils.mkdir_p([@workspace, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = QD Fixture\n\temail = qd@example.test\n")

  repo = File.join(@workspace, 'demo-store')
  folder = File.join(repo, 'gsdv-spec', 'ps', 'p001.app')
  FileUtils.mkdir_p(folder)
  File.write(File.join(repo, 'gsdv-spec', 'r001.root.md'), "# demo-store\n\n目标分支：main\n意图：e2e\n")
  File.write(File.join(folder, 'root.md'), "# app\n\nTask app.\n")
  File.write(File.join(folder, 't001.task-tasks.md'),
             "# tasks\n\nThe task list.\n\n## [ ]stor01 Storage\nTasks survive a restart.\n\n### 需要验证如下\n#### Storage case {#c001}\n\n")
  git(repo, 'init', '-q', '-b', 'main')
  git(repo, 'add', '-A')
  git(repo, 'commit', '-q', '-m', 'fixture')
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'chinese', runtime_settings: {remote_server_enabled: false},
                      nmk_defaults: {agent: 'codex'},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'},
                                          # An answered question under the old key `source_n` (relayed reads it back).
                                          decisions: {OLD_DECISION => {source_n: 'n-i-e2e', manager: '', change_id: '',
                                                                       kind: 'user', question: 'Old store question?',
                                                                       answer: 'old answer'}}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '139', '-y', '69', '-c', @workspace, '-s', 'qd', "exec #{command}")
  @nmk_dir = until_true('NMK folder missing') do
    Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'spec')).map { |f| File.dirname(f) }.first
  end
  until_true('NMK canvas not shown') { screen.include?('[ ▤ ]') }
  until_true('git check still running') { !screen.include?('Checking git') }

  # The intent's N, started from the step's row, submits c1; m1 gives it to a new K.
  row_menu('Storage', '开启 Agent')
  n = agent_ending('e2e')
  change = cli(n, 'submit', 'development', 'stor01', 'Persist the task list').fetch('change_id')
  m1 = identity('m1')
  k = cli(m1, 'dispatch', change, "implement #{change}", '--plan', '0').fetch('worker_id')
  received(k, "assignment #{change} plan 0")
  kscope = identity(k)

  if E2eCases.run?('detail')
    # stored
    detail_file = File.join(@tmp, 'detail.md')
    File.write(detail_file, DETAIL)
    missing = nmk(n, 'ask-user', 'Missing detail?', '--detail-file', File.join(@tmp, 'none.md'))
    big = File.join(@tmp, 'big.md')
    File.write(big, 'x' * (32 * 1024 + 1))
    oversize = nmk(n, 'ask-user', 'Oversize detail?', '--detail-file', big)
    fail("a missing detail file was accepted: #{missing}") if missing[0] || !missing[1].include?('--detail-file')
    fail("an oversize detail file was accepted: #{oversize}") if oversize[0] || !oversize[1].include?('exceeds 32 KiB')
    asked = cli(n, 'ask-user', QUESTION, '--option', 'JSON ~/.todo.json', '--option', 'SQLite ~/.todo.db', '--recommend', 'SQLite ~/.todo.db',
                '--detail-file', detail_file)
    d = asked.fetch('decision_id')
    saved = until_true('the question is not saved') { registry.dig('decisions', d) }
    row = until_true('no ask_user row') { journal.find { |r| r['ev'] == 'ask_user' && r['decision'] == d } }
    questions = registry['decisions'].values.map { |x| x['question'] }
    puts "OBSERVED stored: reply #{asked.to_json}; ledger #{saved.slice('kind', 'options', 'recommend').to_json} detail #{saved['detail'].to_s.bytesize} bytes; journal #{row.to_json}"
    puts "  refused: #{missing[1].strip} | #{oversize[1].strip}"
    fail('the ledger detail differs from the file') unless saved['detail'] == DETAIL
    fail("journal ask_user lacks detail true: #{row}") unless row && row['detail'] == true
    fail("a refused question was stored: #{questions}") if questions.any? { |q| q.include?('detail?') }
    puts 'PASS stored'

    # depend
    cli(kscope, 'depend', d)
    hold = until_true('the K hold is missing') { work_block(change, k) }
    puts "OBSERVED depend: #{hold.to_json}"
    fail("the hold does not wait for #{d}: #{hold}") unless hold['waits_for'] == [{'decision' => d}]
    puts 'PASS depend'

    line_text = '问题 [详情]'
    [[139, 69], [100, 30]].each do |width, height|
      size = "#{width}x#{height}"
      resize('qd', width, height)
      # line (the N's conversation from the last click closed with F7, as the user leaves it)
      tmux('send-keys', '-t', @pane, 'F7') if screen.include?('[F7 Close]')
      left = ->(l) { l.split('│').first.to_s.rstrip }
      frame = until_true("#{size}: the question row") do
        text = screen
        text if !text.include?('[F7 Close]') && text.lines.any? { |l| left.(l).include?(line_text) }
      end
      lines = frame.lines
      at = lines.index { |l| left.(l).include?(line_text) }
      puts "OBSERVED #{size} line:\n#{lines.map(&:rstrip).join("\n")}"

      # panel
      click_at(at, column(lines[at], line_text) + 3)
      panel = until_true("#{size}: the question panel did not open") do
        text = screen
        text if text.include?("● 问题 · #{PANEL}") && text.include?('db.exec(')
      end
      puts "OBSERVED #{size} panel:\n#{panel.lines.map(&:rstrip).join("\n")}"
      puts "PASS #{size} panel: clicking the question row opens 「● 问题 · #{PANEL}」 with its detail"
      next if width == 100
      # Close it ([×] on its bar) for the next size.
      bar = screen.lines.index { |l| l.include?("● 问题 · #{PANEL}") }
      line = screen.lines[bar]
      click_at(bar, column(line, '[×]') + 2) if line.include?('[×]')
      until_true("#{size}: the panel did not close") { !screen.include?("● 问题 · #{PANEL}") }
    end

    # answer (the panel of the last size is still open)
    rows = journal.size
    cli(n, 'answer', d, ANSWER)
    until_true('the K hold was not released') { work_block(change, k).nil? }
    released = until_true('no auto_continue') { journal.drop(rows).find { |r| r['ev'] == 'auto_continue' } }
    note = received(k, ANSWER)
    after = until_true('the question did not leave the list') do
      text = screen
      text unless text.include?(line_text)
    end
    puts "OBSERVED answer: journal #{released.to_json}; K note: #{note.gsub("\n", ' ⏎ ')[0, 300]}"
    puts "OBSERVED after:\n#{after.lines.map(&:rstrip).join("\n")}"
    puts "PASS answer: hold released, the K got 「#{ANSWER}」, the question left the list"
  end

  if E2eCases.run?('relayed')
    relayed(n, m1, k, kscope, change)
  end
ensure
  if @keep
    warn "kept #{@tmp}"
  else
    E2eCleanup.stop_tmux(@socket)
    E2eCleanup.remove_dir(@tmp)
  end
end
RUBY
