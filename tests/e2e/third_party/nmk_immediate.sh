#!/bin/sh
# "The user is present" for an N means the user has typed into that N's process (sent a line);
# opening it is not consent. TUI on a private tmux server, stub providers (nmk_provider.rb), an
# isolated HOME and GSDV_STORE_PATH. One task with ten steps; the ledger holds one open change
# per step N (c1 for Alpha … c10 for Juliet), managed by m1.
#
# Rows (each prints PASS or FAIL with what it saw; the script exits 1 if any row failed, so a run
# against an older binary shows that binary's behavior row by row):
# 1 open     The user clicks Alpha's `>_`, says nothing; its digest has the prepare note, and the
#            `spec edit` its digest turn runs is a draft: main unchanged, no `spec` row, the label
#            is in the pending area.
# 2 silent   In that opened, silent Alpha, request / amend / depend --decision are drafts too.
# 3 menu     Menu Start, menu Restart, Set model and Set model provider (each a new process) do
#            not make an N present: a following spec edit is a draft.
# 4 typed    Keys without Enter do not count (spec edit drafted); after the user sends "看看"
#            (`prepare attended`) the next spec edit commits at once.
# 5 done     The user types `done` in silent Alpha: its drafts run in order (spec commit before
#            the amend mail, then request and depend), and Alpha is present afterwards (a later
#            spec edit commits at once).
# 6 bypass   Opening an N that waits behind three preparing Ns starts it at once (`prepare
#            opened`, no extra prepare start); it is still silent (prepare note).
# 7 restart  After a gsdv restart presence is gone: opening Alpha without typing -> drafts.
# Example: sh tests/e2e/third_party/nmk_n_attend.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/nmk_for_user.rb')
require 'shellwords'
require 'timeout'
require 'digest'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')

# Poll until the block returns a value. Example: until_true('m1 started') { File.exist?(path) }.
def until_true(label, seconds = 40)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  frame = (screen rescue '')
  abort "FAIL timed out: #{label}\njournal:\n#{journal.last(30).map(&:to_json).join("\n") rescue ''}\nscreen:\n#{frame}"
end

# Run against the private tmux server only. Example: tmux('send-keys', '-t', @pane, 'F8').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Record one row's verdict with its evidence. Example: judge('1 open', ok, ['reply: …']).
def judge(row, ok, evidence)
  @failed << row unless ok
  puts "#{ok ? 'PASS' : 'FAIL'} #{row}"
  evidence.each { |line| puts "  #{line}" }
end

# The private ledger. Example: registry['changes']['c1'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Fixture file prefix of an agent. Example: prefix('m1') + '.run'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# Fixture-recorded scope of a running agent; `not_token` waits for a newer process.
# Example: identity('m1') -> its env.
def identity(id, not_token = nil)
  path = prefix(id) + '.json'
  until_true("provider #{id} did not start") do
    scope = JSON.parse(File.read(path)) if File.size?(path)
    scope if scope && scope['GSDV_NMK_TOKEN'] != not_token
  end
end

# Journal rows of this workspace. Example: journal.select { |row| row['ev'] == 'prepare' }.
def journal
  path = Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).first
  path ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# `prepare` rows of one N since journal row `from`. Example: prepares(0, alpha).map { |r| r['state'] }.
def prepares(from, id)
  journal.drop(from).select { |row| row['ev'] == 'prepare' && row['agent'] == id }
end

# Ns gsdv started to prepare since journal row `from`, in order.
def started(from)
  journal.drop(from).select { |row| row['ev'] == 'prepare' && row['state'] == 'started' }.map { |row| row['agent'] }
end

# Digests an agent received, one per provider handoff.
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Wait for a digest containing text, after `skip` earlier digests. Example: received('m1', 'x').
def received(id, text, skip = 0)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).inspect}") do
    digests(id).drop(skip).find { |digest| digest.include?(text) }
  end
end

# Run `gsdv nmk` as an agent and return [ok, reply]. Example: nmk(m1, 'escalate', 'c1', 'Which?').
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkForUser.args(args))
  [status.success?, status.success? ? JSON.parse(out) : err.strip]
end

# `nmk` that must succeed. Example: cli(m1, 'escalate', 'c1', 'Which?')['decision_id'].
def cli(scope, *args)
  ok, reply = nmk(scope, *args)
  abort "FAIL nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']}: #{reply}" unless ok
  reply
end

# Make an agent run `gsdv nmk ARGV` inside one turn of its own (Working ... Ready) and return its
# JSON reply. Example: in_turn(alpha, ['spec', 'edit', …]) -> {"pending"=>true, …}.
def in_turn(id, args)
  ran = prefix(id) + '.ran'
  File.delete(ran) if File.exist?(ran)
  publish_trigger(prefix(id) + '.run', args.to_json)
  result = until_true("#{id} did not run #{args.first}") { JSON.parse(File.read(ran)) if File.exist?(ran) }
  abort "FAIL #{args.join(' ')} by #{id}: #{result}" unless result['status'].zero?
  JSON.parse(result['out'])
end

# A spec edit of step `node` replacing `old` with `new`, as `gsdv nmk` arguments.
# Example: edit_args('aaaaaa', 'A。', 'B。') -> ['spec', 'edit', 'aaaaaa', '--old-file', …].
def edit_args(node, old, new)
  @edits += 1
  old_file = File.join(@root, "edit-#{@edits}-old.md")
  new_file = File.join(@root, "edit-#{@edits}-new.md")
  File.write(old_file, old)
  File.write(new_file, new)
  ['spec', 'edit', node, '--old-file', old_file, '--new-file', new_file]
end

# The task document on the spec branch (main). Example: on_main.include?('Alpha 的行为。').
def on_main
  git(@workspace, 'show', "main:#{@task_doc.delete_prefix(@workspace + '/')}")
end

# Spec commits an N made since journal row `from`. Example: spec_rows(0, alpha).size -> 1.
def spec_rows(from, id)
  journal.drop(from).select { |row| row['ev'] == 'spec' && row['agent'] == id }
end

# Whether a spec edit reply is a draft (nothing committed) or a commit. Example: kind_of(reply) -> "draft".
def kind_of(reply)
  return 'draft' if reply['pending'] == true
  reply['commit'] ? 'commit' : reply.to_json[0, 120]
end

# Click the first visible occurrence of `text`. Example: click('Resume session').
def click(text)
  frame = until_true("missing #{text}") { now = screen; now if now.include?(text) }
  row = frame.lines.index { |line| line.include?(text) }
  x = frame.lines[row].index(text) + text.length / 2 + 1
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# Leave an open terminal for the tree. Example: back -> the tree shows Alpha … Juliet.
def back
  tmux('send-keys', '-t', @pane, screen.include?('Typing is paused') ? 'Escape' : 'F7') if screen.include?('[F7 Back]')
  until_true('the terminal did not close') { !screen.include?('[F7 Back]') }
end

# Right-click a tree label and pick a menu item. Example: node_menu('Bravo', 'Start agent').
def node_menu(label, item)
  back
  frame = until_true("missing #{label}") { text = screen; text if text.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  row = frame.lines.index { |line| line.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  x = frame.lines[row].index(label) + 2
  tmux('send-keys', '-l', '-t', @pane, "\e[<2;#{x};#{row + 1}M\e[<2;#{x};#{row + 1}m")
  entry = /(?<!→ )#{Regexp.escape(item)}/
  menu = until_true("menu lacks #{item}") { text = screen; text if text.match?(entry) }
  row = menu.lines.index { |line| line.match?(entry) }
  x = menu.lines[row].index(entry) + item.length / 2 + 1
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# Open a node's Agent like the user: click the `>_` after its name; wait for its terminal.
# Example: open_node('Alpha').
def open_node(label)
  back
  frame = until_true("no >_ for #{label}") { text = screen; text if text.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  row = frame.lines.index { |line| line.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  line = frame.lines[row]
  x = line.index('>_', line.index(label))
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x + 1};#{row + 1}M\e[<0;#{x + 1};#{row + 1}m")
  until_true("#{label}'s terminal did not open") { screen.include?('[F7 Back]') }
end

# Type into the open terminal like the user; `enter` sends the line.
# Example: type('看看', enter: true).
def type(text, enter:)
  tmux('send-keys', '-l', '-t', @pane, text)
  tmux('send-keys', '-t', @pane, 'Enter') if enter
end

# Run git in a directory as the user would. Example: git(@workspace, 'status').
def git(dir, *args)
  out, err, status = Open3.capture3({ 'HOME' => @home }, 'git', *args, chdir: dir)
  abort "FAIL git #{args.join(' ')}: #{err}" unless status.success?
  out
end

# Start gsdv in the private tmux server and show the expanded workflow tree.
def launch(env)
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '180', '-y', '60', '-c', @workspace, '-s', 'na', "exec #{command}")
  until_true('gsdv did not draw') { screen.include?('[Ctrl+Q]') }
  sleep 1
  tmux('send-keys', '-t', @pane, 'F8') unless screen.include?('Charlie')
  tmux('send-keys', '-t', @pane, 'Home')
  3.times do
    break if screen.include?('Juliet')
    tmux('send-keys', '-t', @pane, 'Right')
    sleep 0.3
  end
  until_true('the tree does not list Juliet') { screen.include?('Juliet') }
end

# Quit gsdv like the user (Ctrl+Q) and wait for its process to end.
def quit
  back
  pid = tmux('display-message', '-p', '-t', @pane, '#{pane_pid}').to_i
  tmux('send-keys', '-t', @pane, 'C-q')
  until_true('gsdv did not quit', 30) do
    Process.kill(0, pid)
    false
  rescue Errno::ESRCH
    true
  end
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@socket = "gsdv-nmk-attend-#{Process.pid}"
@pane = 'na:0.0'
@failed = []
@edits = 0
dir = Dir.mktmpdir('nmk-attend', '/tmp')
begin
  @root = File.realpath(dir)
  @workspace = File.join(@root, 'workspace')
  @log = File.join(@root, 'providers')
  @store = File.join(@root, 'store', 'store.json')
  @home = File.join(@root, 'home')
  @binary = File.join(@root, 'gsdv')
  bin = File.join(@root, 'bin')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  @task_doc = project + '/t001.task-flow.md'
  FileUtils.mkdir_p([project, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n")
  File.write(project + '/root.md', "# Desktop\n")
  names = %w[Alpha Bravo Charlie Delta Echo Foxtrot Golf Hotel India Juliet]
  steps = names.to_h { |name| [name.downcase[0] * 6, name] }
  section = lambda do |id, name|
    "## [ ]#{id} #{name}\n\n#{name} 的行为。\n\n#{name} 的边界。\n\n#{name} 的出错提示。\n\n### 需要验证如下\n#### #{name} flow case {#c#{id[0]}01}\n"
  end
  File.write(@task_doc, "# Flow\n\n流程任务。\n\n#{steps.map { |id, name| section.(id, name) }.join("\n")}")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  n = steps.keys.zip(names).to_h { |id, name| [name, "n-root-r001-p001-t001-#{id}"] }
  task = 'n-root-r001-p001-t001'
  alpha, bravo, charlie, delta, echo, foxtrot, golf, hotel, india, juliet = names.map { |name| n.fetch(name) }
  owners = names.each_with_index.to_h { |name, i| ["c#{i + 1}", n.fetch(name)] }
  changes = owners.to_h do |id, source|
    [id, {source_n: source, manager: 'm1', kind: 'development', text: "#{id} work", workers: [], results: {}}]
  end
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: false, managers: {m1: 'M1'}, changes: changes}}]}.to_json)
  host_path = ENV.fetch('PATH').split(':').reject { |path| %w[codex claude].any? { |name| File.executable?(File.join(path, name)) } }
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{[bin, *host_path].join(':')}", "TMPDIR=#{@root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
         'GSDV_NMK_CONNECT_TIMEOUT_SECS=6', 'GSDV_NMK_PROVIDER_RETRY_SECS=1']
  launch(env)
  m1 = identity('m1')

  # 1 open: the user clicks Alpha's >_ and only looks. m1's question reaches it; the digest
  # turn runs spec edit.
  from = journal.size
  open_node('Alpha')
  a = identity(alpha)
  question = cli(m1, 'escalate', 'c1', 'Alpha 的超时取多少？').fetch('decision_id')
  digest = received(alpha, question)
  reply = in_turn(alpha, edit_args('aaaaaa', 'Alpha 的行为。', 'Alpha 的行为（用户没说话）。'))
  # The pending area of Alpha's row in the reply list: title, the oldest item's age, then the count.
  alpha_row = /^Alpha(\s+(waited|已等)\s.+?)?\s+\d+\s*│/
  frame = until_true('Alpha is not in the reply list') { now = screen; now if now.lines.any? { |line| line.match?(alpha_row) } }
  y = frame.lines.index { |line| line.match?(alpha_row) }
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;3;#{y + 1}M\e[<0;3;#{y + 1}m")
  panel = (Timeout.timeout(10) { loop { row = screen.lines.grep(/\d\. 改规格 Alpha/).first; break row.strip if row; sleep 0.2 } } rescue nil)
  puts "  screen without the pending row:\n#{screen}" unless panel
  judge('1 open: a clicked-open, silent N drafts the spec edit of its digest turn',
        kind_of(reply) == 'draft' && on_main.include?('Alpha 的行为。') && spec_rows(from, alpha).empty? &&
          digest.start_with?('[NMK prepare]') && !panel.nil?,
        ["journal prepare rows: #{prepares(from, alpha).map { |r| r.slice('state', 'read') }}",
         "digest head: #{digest.lines.first.to_s.strip[0, 90]}",
         "spec edit reply: #{kind_of(reply)} #{reply.slice('draft', 'commit').to_json}",
         "main still has the old text: #{on_main.include?('Alpha 的行为。')}; spec rows: #{spec_rows(from, alpha).size}",
         "pending area: #{panel.inspect}"])

  # 2 silent: request, amend and depend --decision in the same opened, silent Alpha.
  request = cli(a, 'request', task, 'Flow 的契约加一行超时说明')
  amend = cli(a, 'amend', 'c1', 'Alpha 的补充')
  depend = cli(a, 'depend', 'c2', '--decision', question)
  sleep 1
  sent = registry['decisions'].select { |_, d| d['kind'] == 'request' && d['manager'] == alpha }
  waits = registry.dig('decisions', question, 'waits_for')
  amended = registry.dig('changes', 'c1', 'amendments').to_a
  judge('2 silent: request / amend / depend --decision of a silent N are drafts',
        [request, amend, depend].all? { |r| r['pending'] == true } && sent.empty? && waits.nil? && amended.empty?,
        ["request: #{request.slice('pending', 'draft', 'decision_id').to_json}",
         "amend: #{amend.slice('pending', 'draft').to_json}",
         "depend --decision: #{depend.slice('pending', 'draft', 'waiting').to_json}",
         "ledger: requests sent #{sent.keys}, #{question} waits_for #{waits.inspect}, c1 amendments #{amended}"])

  # 3 menu: Start, Restart, Set model and Set model provider each start a new process; none is
  # presence.
  menu = {}
  node_menu('Bravo', 'Start agent')
  b = identity(bravo)
  menu['Start agent'] = kind_of(cli(b, *edit_args('bbbbbb', 'Bravo 的行为。', 'Bravo 的行为（Start）。')))
  node_menu('Bravo', 'Restart agent')
  click('Resume session')
  until_true('restart confirmation') { screen.include?('resume its session') }
  tmux('send-keys', '-t', @pane, 'Enter')
  b = identity(bravo, b.fetch('GSDV_NMK_TOKEN'))
  menu['Restart agent'] = kind_of(cli(b, *edit_args('bbbbbb', 'Bravo 的边界。', 'Bravo 的边界（Restart）。')))
  node_menu('Charlie', 'Start agent')
  c = identity(charlie)
  node_menu('Charlie', 'Set model...')
  until_true('the model form did not open') { screen.include?('Value') }
  type('gpt-attend', enter: true)
  c = identity(charlie, c.fetch('GSDV_NMK_TOKEN'))
  menu['Set model'] = kind_of(cli(c, *edit_args('cccccc', 'Charlie 的行为。', 'Charlie 的行为（model）。')))
  node_menu('Delta', 'Start agent')
  d = identity(delta)
  node_menu('Delta', 'Set model provider')
  click('Other...')
  until_true('provider form') { screen.include?('Value') }
  type('next', enter: true)
  d = identity(delta, d.fetch('GSDV_NMK_TOKEN'))
  menu['Set model provider'] = kind_of(cli(d, *edit_args('dddddd', 'Delta 的行为。', 'Delta 的行为（provider）。')))
  judge('3 menu: Start / Restart / Set model / Set model provider do not make an N present',
        menu.values.all?('draft') && !on_main.include?('（Start）') && !on_main.include?('（provider）'),
        menu.map { |action, kind| "#{action} -> spec edit #{kind}" } +
          ["Charlie relaunched with gpt-attend: #{c.fetch('argv').include?('gpt-attend')}; Delta on next: #{JSON.parse(d.fetch('argv')).include?('model_provider="next"')}"])

  # 4 typed: keys without Enter are not a message; a line sent is.
  open_node('Echo')
  e = identity(echo)
  type('看看', enter: false)
  sleep 1
  unsent = kind_of(cli(e, *edit_args('eeeeee', 'Echo 的行为。', 'Echo 的行为（没按回车）。')))
  from = journal.size
  tmux('send-keys', '-t', @pane, 'Enter')
  until_true('Echo did not get the line') { File.binread(prefix(echo) + '.stdin').force_encoding('UTF-8').include?("看看\r") }
  sleep 1
  sent_line = kind_of(cli(e, *edit_args('eeeeee', 'Echo 的边界。', 'Echo 的边界（用户说过话）。')))
  attended = prepares(from, echo).map { |r| r['state'] }
  judge('4 typed: typing without Enter is not presence; after "看看" + Enter the spec edit commits at once',
        unsent == 'draft' && sent_line == 'commit' && on_main.include?('Echo 的边界（用户说过话）。') && attended == ['attended'],
        ["before Enter: spec edit #{unsent}", "after Enter: spec edit #{sent_line}; prepare rows #{attended}",
         "main has the edit: #{on_main.include?('Echo 的边界（用户说过话）。')}"])

  # 5 done: Alpha, still silent, holds its drafts; the user types done there.
  open_node('Alpha')
  from = journal.size
  type('done', enter: true)
  row = until_true('Alpha did not run done') { journal.drop(from).find { |r| r['ev'] == 'done' && r['agent'] == alpha } }
  ran = journal.drop(from)
  spec_at = ran.index { |r| r['ev'] == 'spec' && r['agent'] == alpha }
  amend_at = ran.index { |r| r['ev'] == 'mail' && r['agent'] == 'm1' && r['head'].to_s.start_with?('amend c1') }
  done_at = ran.index(row)
  sleep 1
  states = prepares(from, alpha).map { |r| r['state'] }
  later = kind_of(cli(a, *edit_args('aaaaaa', 'Alpha 的出错提示。', 'Alpha 的出错提示（done 之后）。')))
  expected = ['改规格 Alpha：', '修订 c1 → m1：', '请求修改 → flow：', "挂等待 #{question}："]
  judge('5 done: one done runs the drafts in order and makes the N present',
        row['items'].size == 4 && row['items'].zip(expected).all? { |item, head| item.start_with?("已发出 #{head}") } &&
          spec_at && amend_at && spec_at < amend_at && amend_at < done_at && on_main.include?('Alpha 的行为（用户没说话）。') &&
          states.include?('attended') && later == 'commit',
        ["done items: #{row['items']}", "kept: #{row['kept']}",
         "journal order: spec #{spec_at.inspect} < amend c1 mail #{amend_at.inspect} < done #{done_at}",
         "ledger after done: request sent #{registry['decisions'].any? { |_, dd| dd['kind'] == 'request' && dd['manager'] == alpha }}, " \
         "#{question} waits_for #{registry.dig('decisions', question, 'waits_for').inspect}, c1 amendments #{registry.dig('changes', 'c1', 'amendments')}",
         "prepare rows since done: #{states}", "spec edit after done: #{later}"])

  # 6 bypass: four Ns get items; with the task N already preparing for Alpha's request, two more
  # prepare and two wait; the user opens a waiting one.
  back
  from = journal.size
  # Started for the request and still at its first digest (the stub never ends that turn).
  ahead = started(0).include?(task) ? 1 : 0
  [foxtrot, golf, hotel, india].each_with_index do |id, i|
    cli(m1, 'escalate', "c#{6 + i}", "#{id} 的问题")
  end
  until_true("Ns preparing: #{started(from)}") { started(from).size + ahead >= 3 }
  sleep 2
  preparing = started(from)
  waiting = names[5, 4].find { |name| !preparing.include?(n.fetch(name)) }
  if waiting
    open_node(waiting)
    id = n.fetch(waiting)
    identity(id)
    opened = prepares(from, id).map { |r| r['state'] }
    note = received(id, '的问题')
  end
  judge('6 bypass: opening an N waiting behind three preparing Ns starts it at once, still silent',
        preparing.size + ahead == 3 && waiting && opened == ['opened'] && started(from) == preparing && note.start_with?('[NMK prepare]'),
        ["task N preparing ahead: #{ahead}; prepare started: #{preparing}", "opened #{waiting}: prepare rows #{opened.inspect}",
         "its digest head: #{note.to_s.lines.first.to_s.strip[0, 90]}"])

  # 7 restart: a new gsdv process; Alpha is opened again and the user says nothing.
  quit
  launch(env)
  m1 = identity('m1', m1.fetch('GSDV_NMK_TOKEN'))
  from = journal.size
  open_node('Alpha')
  a = identity(alpha, a.fetch('GSDV_NMK_TOKEN'))
  sleep 1
  after = kind_of(cli(a, *edit_args('aaaaaa', 'Alpha 的边界。', 'Alpha 的边界（重启之后）。')))
  judge('7 restart: after a gsdv restart opening Alpha without typing drafts again',
        after == 'draft' && !on_main.include?('（重启之后）') && !prepares(from, alpha).any? { |r| r['state'] == 'attended' },
        ["prepare rows since restart: #{prepares(from, alpha).map { |r| r['state'] }}", "spec edit: #{after}"])

  abort "FAIL rows: #{@failed.join('; ')}" unless @failed.empty?
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  FileUtils.rm_rf(dir)
end
RUBY
