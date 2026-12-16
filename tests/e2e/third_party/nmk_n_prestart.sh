#!/bin/sh
# Prepare starts of N in the TUI on a private tmux server, with stub providers (nmk_provider.rb),
# an isolated HOME and GSDV_STORE_PATH. One task with eleven steps; the ledger holds one open
# change for each of nine step Ns and one for Alpha. Alpha is the only N the user opens at first.
#
# Proves (each prints PASS):
# cap     Three unattended Ns prepare at once; the others wait until a first digest turn ends
#         (replayed from the journal: never more than three preparing).
# note    Every digest to an N the user has not come to opens with [NMK prepare] and lists its item.
# bypass  The user opens a waiting N past the cap: it starts at once; opening is not presence, so
#         its digest still has the prepare note; once the user sends it a line its spec edit commits.
# 6       A gsdv restart with six unattended Ns holding unread items starts three; Ns that already
#         read their items are not started again; items waiting during a pause start after resume.
# 7       An N holding only a draft (Alpha) is not started.
# 4       A preparing N that never connects (fixture dialog) stops counting once it is not ready:
#         the next candidate starts.
# 5       A preparing N whose step is removed from the spec stops; the next candidate starts.
#         Saving the NMK settings stops preparing Ns too; the waiting N starts.
# fail    A prepare start that fails (the N quits before connecting; its provider binary is
#         missing so no PTY opens) is reported once, not retried by later recomputes, and the
#         user opening the N starts it; after that a later item prepares it again.
# 2       A provider failure of a prepare digest re-delivers it after a backoff with the prepare
#         note, and in that turn spec edit becomes a draft (checked, nothing committed). The
#         failed turn's verdict comes before the queue receipt: the batch is re-delivered once.
# reverse The queue request of a digest fails, then a turn of that N fails at the provider: the
#         item is handed over exactly once.
# 8       An unattended N changes nothing at once: besides answers, return / accept / amend and
#         ask-n, answering its own local question and discard become drafts too (no refusal).
# 1       A later item to an unattended N that already prepared: its digest has the note; spec
#         edit and request become drafts.
# done    The user opens that N from the reply list: `prepare opened` (read), its next digest still
#         has the prepare note (the user has not typed there yet); the pending area
#         lists all five drafts numbered in run order with gsdv's labels (spec edit, amend, the
#         two answers, the request); `show` lists them the same way in `awaiting_user`. One
#         `done` runs them in that order: the spec edit commits first (journal `spec` before
#         m1's amend mail), then c4's plan 1, the answers, the request. Dispatching plan 1
#         records a snapshot holding the new spec.
# 3       After the user's `done` in that N (input, so the user is present): its spec edit commits
#         at once.
# stale   India's drafted spec edit no longer applies (the user changed that text): its one
#         `done` stops at it with the reason; the answer drafted after it stays queued.
# load    A workflow load held (fixture seam) across done: after the spec commit nothing runs
#         while the loaded head is older (journal `done_load` older); the amend runs only after
#         a load has the commit (`has`).
# ws      The unattended workspace N drafts add-task, add-step into that new task, a handoff of
#         the new step and its answer; one done runs them in order under the drafted IDs and
#         the new step's N receives the handoff.
# grants  Results go back to whoever started the work: an unattended task N with a pending
#         question drafts start-steps; the done receipt says what it did with each step; a
#         step that submits tells the task N its change once ([已提交] … 已提交为 c…), online,
#         or (a gsdv restart before delivery) from the backlog of a prepare start the result
#         triggers because the task N has items awaiting the user.
# Example: sh tests/e2e/third_party/nmk_n_prestart.sh [gsdv binary]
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
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require 'digest'

# Poll until the block returns a value. Example: until_true('m1 started') { File.exist?(path) }.
def until_true(label, seconds = 40)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  screen = (TmuxCapture.capture(@socket, 'np:0.0') rescue '')
  abort "FAIL timed out: #{label}\njournal:\n#{journal.last(40).map(&:to_json).join("\n") rescue ''}\nscreen:\n#{screen}"
end

# Run against the private tmux server only. Example: tmux('send-keys', '-t', 'np:0.0', 'F8').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Wait for terminal text. Example: shown('Alpha').
def shown(text)
  until_true("missing #{text}") { screen.include?(text) }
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

# `prepare` rows since journal row `from`, of one N or of every N.
# Example: prepares(0, 'n-ws').map { |r| r['state'] }.
def prepares(from, id = nil)
  journal.drop(from).select { |row| row['ev'] == 'prepare' && (id.nil? || row['agent'] == id) }
end

# Ns gsdv started to prepare since journal row `from`, in order. Example: started(0) -> [c, d, e].
def started(from)
  prepares(from).select { |row| row['state'] == 'started' }.map { |row| row['agent'] }
end

# Digests an agent received, one per provider handoff.
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Wait for a digest containing text, after `skip` earlier digests. Example: received('m1', 'x').
def received(id, text, skip = 0, seconds = 40)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).inspect}", seconds) do
    digests(id).drop(skip).find { |digest| digest.include?(text) }
  end
end

# Like `received`, but nil when no such digest came within `seconds` (a check that records
# what is missing instead of stopping). Example: received_within(task, '[已提交] Lima（') -> nil.
def received_within(id, text, skip = 0, seconds = 20)
  Timeout.timeout(seconds) { loop { found = digests(id).drop(skip).find { |digest| digest.include?(text) }; return found if found; sleep 0.1 } }
rescue Timeout::Error
  nil
end

# How many digests of an agent contain text. Example: count_of(task, '[已提交] Mike（') -> 1.
def count_of(id, text)
  digests(id).count { |digest| digest.include?(text) }
end

# Run `gsdv nmk` as an agent. Example: cli(m1, 'escalate', 'c1', 'Which?').
def cli(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkForUser.args(args))
  abort "FAIL nmk #{args.join(' ')} as #{env['GSDV_AGENT_ID']}: #{err}" unless status.success?
  JSON.parse(out)
end

# Make an agent run `gsdv nmk ARGV` inside one turn of its own (Working ... Ready) and return
# what the command printed. Example: in_turn(n, ['answer', 'd1', 'x']) -> {"status"=>0, ...}.
def in_turn(id, args)
  ran = prefix(id) + '.ran'
  File.delete(ran) if File.exist?(ran)
  publish_trigger(prefix(id) + '.run', args.to_json)
  until_true("#{id} did not run #{args.first}") { JSON.parse(File.read(ran)) if File.exist?(ran) }
end

# A command an unattended N ran became a draft for the user's `done` instead of taking effect;
# returns its reply. Example: drafted!(india, ['spec', 'edit', ...], 'spec edit')['draft'].
def drafted!(id, args, what)
  ran = in_turn(id, args)
  reply = (JSON.parse(ran['out']) rescue {})
  abort "FAIL #{what} by unattended #{id} did not become a draft: #{ran}" unless ran['status'].zero? && reply['pending'] == true
  reply
end

# Whether a screen line is the reply-list row of `label` (its title cell, then its count).
# Example: reply_row?("Foxtrot          3│…", 'Foxtrot') -> true.
def reply_row?(line, label)
  line.split('│').any? { |cell| (title = cell.strip.sub(/\s+\d+\z/, '').sub(/\s+(?:waited|已等) .*\z/, '')) != cell.strip && title == label }
end

# Open an N's reply pane from the reply list and wait until the pane shows `text`.
# Example: open_reply('Foxtrot', 'Pending · type done to send').
def open_reply(label, text)
  # Start from the top of the list (an earlier open may have scrolled it).
  list = screen.lines.index { |line| line.include?('Awaiting reply') }
  10.times { tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<64;3;#{list + 3}M") } if list
  4.times do
    # The list shows one page of rows: wheel down over it until the row is on screen.
    frame = until_true("reply row #{label}") do
      now = screen
      next now if now.lines.any? { |line| reply_row?(line, label) }
      list = now.lines.index { |line| line.include?('Awaiting reply') }
      tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<65;3;#{list + 3}M") if list
      sleep 0.2
      nil
    end
    row = frame.lines.index { |line| reply_row?(line, label) }
    x = frame.lines[row].index(label) + 2
    tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
    return if (Timeout.timeout(5) { sleep 0.1 until screen.include?(text); true } rescue false)
    tmux('send-keys', '-t', 'np:0.0', 'Escape')
  end
  abort "FAIL reply pane of #{label} did not show #{text.inspect}:\n#{screen}"
end

# Type `done` once in the open reply pane of N `id` and return the `done` journal row it wrote.
# Example: type_done(foxtrot)['items'] -> ["已发出 改规格 …", …].
def type_done(id)
  from = journal.size
  tmux('send-keys', '-l', '-t', 'np:0.0', 'done')
  tmux('send-keys', '-t', 'np:0.0', 'Enter')
  until_true("#{id} did not run done") { journal.drop(from).find { |row| row['ev'] == 'done' && row['agent'] == id } }
end

# A command an N ran went through; returns its JSON reply. Example: ok!(echo, ['accept', 'c3', '1']).
def ok!(id, args, what)
  ran = in_turn(id, args)
  abort "FAIL #{what} by #{id}: #{ran}" unless ran['status'].zero?
  JSON.parse(ran['out'])
end

# Right-click a visible label and pick a menu item. Example: node_menu('Alpha', 'Start agent').
def node_menu(label, item)
  frame = until_true("missing #{label}") { text = screen; text if text.include?(label) }
  tree = /#{Regexp.escape(label)} >_/
  row = frame.lines.index { |line| line.match?(tree) } || frame.lines.index { |line| line.include?(label) }
  x = frame.lines[row].index(label) + 2
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<2;#{x};#{row + 1}M\e[<2;#{x};#{row + 1}m")
  entry = /(?<!→ )#{Regexp.escape(item)}/
  menu = until_true("menu lacks #{item}") { text = screen; text if text.match?(entry) }
  row = menu.lines.index { |line| line.match?(entry) }
  x = menu.lines[row].index(entry) + item.length / 2 + 1
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# Open a node's Agent like the user: click the `>_` after its name in the tree.
# Example: open_node('flow').
def open_node(label)
  frame = until_true("no >_ for #{label}") { text = screen; text if text.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  row = frame.lines.index { |line| line.match?(/#{Regexp.escape(label)}[^│]*>_/) }
  line = frame.lines[row]
  x = line.index('>_', line.index(label))
  # Columns count terminal cells; the tree's box characters are one cell each.
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<0;#{x + 1};#{row + 1}M\e[<0;#{x + 1};#{row + 1}m")
end

# Send a line to N `id` in its open terminal like the user, and wait until its provider has it.
# Example: say(alpha, '看看').
def say(id, text)
  until_true("no terminal open for #{id}") { screen.include?('[F7 Back]') }
  input = prefix(id) + '.stdin'
  before = File.size?(input).to_i
  tmux('send-keys', '-l', '-t', 'np:0.0', text)
  tmux('send-keys', '-t', 'np:0.0', 'Enter')
  until_true("#{id} did not get #{text}") { File.size?(input).to_i > before && File.binread(input).byteslice(before..).include?((text + "\r").b) }
end

# Run git in a directory as the user would. Example: git(@workspace, 'status').
def git(dir, *args)
  out, err, status = Open3.capture3({ 'HOME' => @home }, 'git', *args, chdir: dir)
  abort "FAIL git #{args.join(' ')}: #{err}" unless status.success?
  out
end

# Most Ns preparing at the same time since journal row `from`, replayed from the journal: an N
# prepares from `prepare started` until its first digest turn ends (an `idle` after a `digest`),
# the user opens it, it stops or it is not ready. Example: started a, b, c, a digest+idle,
# started d -> 3.
def most_preparing(from)
  running = {}
  peak = 0
  journal.drop(from).each do |row|
    id = row['agent']
    case row['ev']
    when 'prepare'
      row['state'] == 'started' ? running[id] = false : running.delete(id)
    when 'digest' then running[id] = true if running.key?(id)
    when 'idle' then running.delete(id) if running[id]
    when 'stop', 'not_ready' then running.delete(id)
    end
    peak = [peak, running.size].max
  end
  peak
end

# Save the NMK settings like the user: close an open terminal (so no N is reopened), open
# [NMK Settings] and pick the next K effort. Every running agent stops (reason settings).
def save_settings
  before = registry.dig('models', 'roles', 2, 'codex', 'effort')
  tmux('send-keys', '-t', 'np:0.0', 'F7') if screen.include?('[F7 Back]')
  until_true('the terminal did not close') { !screen.include?('[F7 Back]') }
  frame = until_true('no [NMK Settings]') { text = screen; text if text.include?('[NMK Settings]') }
  row = frame.lines.index { |line| line.include?('[NMK Settings]') }
  x = frame.lines[row].index('[NMK Settings]') + 2
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
  lines = until_true('NMK settings table did not open') { text = screen; text if text.include?('Shared Codex provider') }.lines
  header = lines.index { |line| line.match?(/Agent\s+Model\s+Effort\s+Provider/) }
  x = lines.fetch(header).index('Effort') + 1
  y = header + 2 + 2
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<0;#{x};#{y}M\e[<0;#{x};#{y}m")
  sleep 0.5
  tmux('send-keys', '-t', 'np:0.0', 'Down')
  tmux('send-keys', '-t', 'np:0.0', 'Enter')
  tmux('send-keys', '-t', 'np:0.0', 'Enter')
  until_true('the settings were not saved') { (now = registry.dig('models', 'roles', 2, 'codex', 'effort')) && now != before }
end

# Start gsdv in the private tmux server and show the expanded workflow tree.
# Example: launch(env) -> the tree lists Alpha … Kilo.
def launch(env)
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '180', '-y', '60', '-c', @workspace, '-s', 'np', "exec #{command}")
  shown('[Ctrl+Q]')
  sleep 1
  # F8 opens the NMK view unless it came back open (its tree may sit on another task).
  tmux('send-keys', '-t', 'np:0.0', 'F8') unless screen.include?('Charlie') || screen.include?('[NMK Settings]')
  tmux('send-keys', '-t', 'np:0.0', 'Home')
  3.times do
    break if screen.include?('Kilo')
    tmux('send-keys', '-t', 'np:0.0', 'Right')
    sleep 0.3
  end
  # The selection may come back on another task (row ws added one): select the flow task.
  y = screen.lines.index { |line| line.match?(/^flow >_/) }
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<0;2;#{y + 1}M\e[<0;2;#{y + 1}m") if y && !screen.include?('Kilo')
  shown('Kilo')
end

# Quit gsdv like the user (Ctrl+Q) and wait for its process to end.
def quit
  pid = tmux('display-message', '-p', '-t', 'np:0.0', '#{pane_pid}').to_i
  tmux('send-keys', '-t', 'np:0.0', 'C-q')
  until_true('gsdv did not quit', 30) do
    Process.kill(0, pid)
    false
  rescue Errno::ESRCH
    true
  end
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@socket = "gsdv-nmk-prestart-#{Process.pid}"
@pane = 'np:0.0'
dir = Dir.mktmpdir('nmk-prestart', '/tmp')
begin
  root = File.realpath(dir)
  @workspace = File.join(root, 'workspace')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  task_doc = project + '/t001.task-flow.md'
  FileUtils.mkdir_p([project, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n意图：e2e\n")
  File.write(project + '/root.md', "# Desktop\n")
  names = %w[Alpha Bravo Charlie Delta Echo Foxtrot Golf Hotel India Juliet Kilo]
  steps = names.to_h { |name| [name.downcase[0] * 6, name] }
  section = ->(id, name) { "## [ ]#{id} #{name}\n\n#{name} 的行为。\n\n### 需要验证如下\n#### #{name} flow case {#c#{id[0]}01}\n" }
  File.write(task_doc, "# Flow\n\n流程任务。\n\n#{steps.map { |id, name| section.(id, name) }.join("\n")}")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  n = steps.keys.zip(names).to_h { |id, name| [name, "n-root-r001-p001-t001-#{id}"] }
  task = 'n-root-r001-p001-t001'
  alpha, bravo, charlie, delta, echo, foxtrot, golf, hotel, india, juliet, kilo = names.map { |name| n.fetch(name) }
  # One open, undispatched change for each N that gets an item, and one for Alpha (its draft).
  owners = { 'c1' => charlie, 'c2' => delta, 'c3' => echo, 'c4' => foxtrot, 'c5' => golf, 'c6' => hotel,
             'c7' => india, 'c8' => juliet, 'c9' => kilo, 'c10' => alpha }
  changes = owners.to_h do |id, source|
    [id, {source_n: source, manager: 'm1', kind: 'development', text: "#{id} work", workers: [], results: {}}]
  end
  nmk = {enabled: false, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}, changes: changes}
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  # The stub providers only: directories holding a real codex or claude are left out, so a
  # stub removed from `bin` leaves that provider missing (no PTY opens for it).
  host_path = ENV.fetch('PATH').split(':').reject { |path| %w[codex claude].any? { |name| File.executable?(File.join(path, name)) } }
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{[bin, *host_path].join(':')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
         'GSDV_NMK_CONNECT_TIMEOUT_SECS=6', 'GSDV_NMK_PROVIDER_RETRY_SECS=1',
         # While this file exists a workflow load is held before it installs (row load).
         "GSDV_WORKFLOW_LOAD_HOLD_FILE=#{@load_hold = File.join(root, 'load-hold')}"]
  launch(env)
  m1 = identity('m1')
  node_menu('Alpha', 'Start agent')
  a = identity(alpha)
  # Alpha's request below must go out at once: the user talks to Alpha first (opening it is not
  # presence).
  open_node('Alpha')
  say(alpha, '看看')
  tmux('send-keys', '-t', 'np:0.0', 'F7')
  until_true('the terminal did not close') { !screen.include?('[F7 Back]') }
  sleep 1
  abort "FAIL an N was prepared before any item: #{prepares(0)}" unless started(0).empty?

  # cap + note: five items; the first three Ns start at once, two wait.
  question = cli(m1, 'escalate', 'c1', 'Charlie 的超时取多少？').fetch('decision_id')
  cli(m1, 'block', 'c2', '等部署环境就绪', '--user')
  cli(m1, 'review', 'c3', 'Echo 已完成，证据见集成目录', '--plan', '0')
  first = [charlie, delta, echo]
  until_true('three Ns prepared') { (first - started(0)).empty? }
  cli(m1, 'report', 'c1', 'bbbbbb', 'Bravo 的输入在空列表时报错')
  request = cli(a, 'request', task, 'Flow 的契约加一行超时说明').fetch('decision_id')
  { charlie => question, delta => 'c2 m1 需要你：等部署环境就绪', echo => 'delivery c3 round 1' }.each do |id, item|
    digest = received(id, item)
    abort "FAIL #{id} digest lacks the prepare note: #{digest}" unless digest.start_with?('[NMK prepare]')
  end
  sleep 1.5
  abort "FAIL started #{started(0)}" unless started(0) == first
  puts 'PASS cap: three Ns with an escalation, a block and a delivery prepare at once; Bravo and the task N wait'
  puts 'PASS note: each unattended N\'s digest opens with [NMK prepare] and lists its item'

  # bypass: the user opens the waiting task N.
  open_node('flow')
  until_true('the task N did not start') { journal.any? { |row| row['ev'] == 'start' && row['agent'] == task } }
  # The prepare row is journaled right after the start row.
  until_true('the task N has no prepare row') { prepares(0, task).any? }
  abort "FAIL task N rows #{prepares(0, task)}" unless prepares(0, task).map { |row| [row['state'], row['read']] } == [['opened', false]]
  digest = received(task, "request #{request}")
  abort "FAIL the task N opened but not talked to lacks the prepare note: #{digest}" unless digest.start_with?('[NMK prepare]')
  say(task, '看看')
  until_true('the task N is not attended') { prepares(0, task).any? { |row| row['state'] == 'attended' } }
  File.write(File.join(root, 'task-old.md'), '流程任务。')
  File.write(File.join(root, 'task-new.md'), '流程任务（用户确认）。')
  edited = ok!(task, ['spec', 'edit', task, '--old-file', File.join(root, 'task-old.md'), '--new-file', File.join(root, 'task-new.md')], 'spec edit')
  abort "FAIL the spec edit after the user spoke did not commit: #{edited}" unless edited['commit'] && !edited['pending']
  abort "FAIL bypass moved the cap: #{started(0)}" unless started(0) == first
  puts 'PASS bypass: the user opens a waiting N past the cap; it has the prepare note until the user speaks, then its spec edit commits'

  # Six more unread items while three Ns prepare: they all wait. Alpha drafts an amend.
  decisions = {}
  { 'c4' => foxtrot, 'c5' => golf, 'c7' => india, 'c8' => juliet, 'c9' => kilo }.each do |change, id|
    decisions[id] = cli(m1, 'escalate', change, "#{change} 要用户定的问题").fetch('decision_id')
  end
  cli(m1, 'review', 'c6', 'Hotel 已完成', '--plan', '0')
  ok!(alpha, ['amend', 'c10', 'Alpha 的补充说明'], 'amend')
  sleep 2
  abort "FAIL started while the cap is full: #{started(0)}" unless started(0) == first
  abort "FAIL more than three preparing: #{prepares(0)}" unless most_preparing(0) == 3
  until_true('Alpha draft not saved') { registry.dig('drafts', alpha).to_a.any? }

  # Restart gsdv. Golf will hang at a dialog; India's first digest will fail at the provider.
  quit
  # Delta runs Claude from now on, whose binary is not on PATH: its next start cannot open a PTY.
  data = JSON.parse(File.read(@store))
  (data['workspaces'][0]['nmk']['providers'] ||= {})[delta] = 'claude'
  File.write(@store, data.to_json)
  File.delete(File.join(bin, 'claude'))
  File.write(File.join(@log, 'hang-n-gggggg'), '')
  publish_trigger(prefix(india) + '.fail-next', 'exceeded retry limit, last status: 429 Too Many Requests')
  # The queue request answers only after that failed turn is over: the verdict comes first.
  publish_trigger(prefix(india) + '.receipt-delay', '3')
  rows = journal.size
  launch(env)
  m1 = identity('m1', m1.fetch('GSDV_NMK_TOKEN'))
  after_restart = [bravo, foxtrot, golf]
  until_true("three Ns after restart: #{started(rows)}") { started(rows).size >= 3 }
  sleep 1.5
  abort "FAIL after restart started #{started(rows)}" unless started(rows) == after_restart
  starts = journal.drop(rows).select { |row| row['ev'] == 'start' }.map { |row| row['agent'] }
  abort "FAIL restarted Ns that already read their items or hold only a draft: #{starts}" unless ([alpha, charlie, delta, echo, task] & starts).empty?
  puts 'PASS 6: after a restart three of six Ns with unread items start; Ns that read theirs are not started again'
  puts 'PASS 7: Alpha, holding only a draft, is not started'

  # 4. Golf never connects: once it is not ready, Hotel starts.
  until_true('Golf not ready') { journal.drop(rows).any? { |row| row['ev'] == 'not_ready' && row['agent'] == golf } }
  until_true('Hotel did not start after Golf stalled') { started(rows).include?(hotel) }
  abort "FAIL #{started(rows)}" unless started(rows) == [bravo, foxtrot, golf, hotel]
  puts 'PASS 4: a preparing N stuck before connecting stops counting once not ready; the next N starts'

  # 5. Bravo's step is removed from the spec while it prepares: India starts.
  received(bravo, 'Bravo 的输入在空列表时报错')
  text = File.read(task_doc)
  File.write(task_doc, text.sub(section.('bbbbbb', 'Bravo') + "\n", ''))
  git(@workspace, 'commit', '-q', '-am', 'remove Bravo')
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[I")
  until_true('India did not start after Bravo left the spec') { started(rows).include?(india) }
  until_true('Bravo still in the tree') { !screen.include?('Bravo') }
  puts 'PASS 5: removing a preparing N\'s step stops it; the next candidate starts'

  # 2. India's prepare digest fails at the provider: re-delivered with the prepare note; in that
  # turn its spec edit becomes a draft (checked against the spec branch, not committed), and it
  # drafts its answer after it.
  until_true('India did not fail its turn') { File.exist?(prefix(india) + '.failed') }
  retried = received(india, '上一轮被 provider 中断')
  abort "FAIL retried digest lacks the prepare note: #{retried}" unless retried.start_with?('[NMK prepare]') && retried.include?(decisions[india])
  events = journal.drop(rows).select { |row| row['agent'] == india }.map { |row| row['ev'] }
  verdict_at = events.index('provider_retry') or abort "FAIL no provider_retry for India: #{events}"
  abort "FAIL India's receipt did not come after its failed turn: #{events}" unless (events.index('delivered') || -1) > verdict_at
  sleep 2
  copies = digests(india).count { |digest| digest.include?(decisions[india]) }
  abort "FAIL India's item was handed over #{copies} times, expected the failed turn's and one re-delivery" unless copies == 2
  puts "PASS 2: the failed turn's verdict came before its queue receipt (#{events.join(' ')}); the batch was re-delivered exactly once"
  File.write(File.join(root, 'india-old.md'), 'India 的行为。')
  File.write(File.join(root, 'india-new.md'), 'India 的行为（改）。')
  spec_rows = journal.count { |row| row['ev'] == 'spec' }
  india_spec = drafted!(india, ['spec', 'edit', 'iiiiii', '--old-file', File.join(root, 'india-old.md'), '--new-file', File.join(root, 'india-new.md'), '--for-user', 'India 的行为加上「改」'], 'spec edit after a retry')
  # The one line is the action, its target and the N's words for the user.
  abort "FAIL India's spec draft label: #{india_spec}" unless india_spec['draft'] == '改规格 India：India 的行为加上「改」'
  abort 'FAIL an unattended spec edit was committed' unless journal.count { |row| row['ev'] == 'spec' } == spec_rows && git(@workspace, 'show', "main:#{task_doc.delete_prefix(@workspace + '/')}").include?('India 的行为。')
  ok!(india, ['answer', decisions[india], 'India 取 10 秒'], 'answer draft')
  puts 'PASS 2: a provider retry of a prepare digest keeps [NMK prepare]; its spec edit becomes a draft (改规格 India：…), nothing committed'

  # Pause: Foxtrot's prepare turn ends while paused, Kilo waits until the resume.
  until_true('Juliet did not start after India\'s turn') { started(rows).include?(juliet) }
  received(foxtrot, decisions[foxtrot])
  node_menu('Alpha', 'Pause workspace')
  until_true('pause not recorded') { registry['environment_pause'] }
  ok!(foxtrot, ['show'], 'show')
  sleep 3
  abort "FAIL started during the pause: #{started(rows)}" if started(rows).include?(kilo)
  node_menu('Alpha', 'Resume workspace')
  until_true('resume not recorded') { registry['environment_pause'].nil? }
  m1 = identity('m1', m1.fetch('GSDV_NMK_TOKEN'))
  until_true('Kilo did not start after the resume') { started(rows).include?(kilo) }
  puts 'PASS 6: an N waiting during a pause starts after the resume'

  # 8. Unattended Foxtrot and Hotel settle nothing at once: everything is a draft (at most three
  # turns per digest each: more turns without new input trip the repeat breaker).
  local = ok!(foxtrot, ['ask-n', 'c4', 'Foxtrot 自己要问用户的'], 'ask-n').fetch('decision_id')
  drafted!(foxtrot, ['answer', local, '用户没说'], 'answer of its own local question')
  ok!(foxtrot, ['answer', decisions[foxtrot], '草稿：建议取 30 秒'], 'answer draft')
  received(hotel, 'delivery c6 round 1')
  ok!(hotel, ['return', 'c6', '1', '缺一张截图'], 'return draft')
  ok!(hotel, ['accept', 'c6', '1'], 'accept draft')
  discard = drafted!(hotel, ['discard', 'c6'], 'discard')
  abort "FAIL discard label #{discard}" unless discard['draft'] == '放弃 c6 的待发出项：E2E discard c6'
  # The store writer flushes after a short delay.
  until_true("drafts of Foxtrot and Hotel: #{registry['drafts']}") do
    drafts = registry['drafts']
    drafts.dig(foxtrot).to_a.size == 2 && drafts.dig(hotel).to_a.map { |d| d['action'].keys.first } == %w[Review Discard]
  end
  abort 'FAIL a local question was settled without the user' if registry.dig('decisions', local, 'answer')

  # 1. A later item to Foxtrot, which prepared but the user never came: its spec edit and
  # request become drafts too.
  seen = digests(foxtrot).size
  second = cli(m1, 'escalate', 'c4', 'Foxtrot 第二个问题').fetch('decision_id')
  digest = received(foxtrot, second, seen)
  abort "FAIL second digest lacks the prepare note: #{digest}" unless digest.start_with?('[NMK prepare]')
  File.write(File.join(root, 'foxtrot-old.md'), 'Foxtrot 的行为。')
  File.write(File.join(root, 'foxtrot-new.md'), 'Foxtrot 的行为（用户确认）。')
  edit = ['spec', 'edit', 'ffffff', '--old-file', File.join(root, 'foxtrot-old.md'), '--new-file', File.join(root, 'foxtrot-new.md')]
  drafted!(foxtrot, edit, 'spec edit on a later digest')
  drafted!(foxtrot, ['request', task, 'Foxtrot 要改契约'], 'request on a later digest')
  ok!(foxtrot, ['amend', 'c4', 'Foxtrot 的补充'], 'amend draft')
  doc = task_doc.delete_prefix(@workspace + '/')
  abort 'FAIL an unattended spec edit was committed' if git(@workspace, 'show', "main:#{doc}").include?('Foxtrot 的行为（用户确认）。')
  requests = ->() { registry['decisions'].select { |_, d| d['kind'] == 'request' && d['manager'] == foxtrot } }
  abort "FAIL an unattended request was sent: #{requests.()}" unless requests.().empty?
  abort "FAIL c4 amended before done: #{registry.dig('changes', 'c4', 'amendments')}" unless registry.dig('changes', 'c4', 'amendments').to_a.empty?
  puts 'PASS 8: unattended Ns settle nothing at once: answers, return / accept / amend, their own local question and discard are all drafts'
  puts 'PASS 1: a later item to an unattended N that already prepared has the note; spec edit and request become drafts, nothing committed or sent'

  # done: the user opens Foxtrot from the reply list. The pending area lists its five drafts
  # numbered in run order with gsdv's labels; `show` says the same; one `done` runs them all.
  open_reply('Foxtrot', 'Pending · type done to send 5 items in this order')
  until_true('Foxtrot not opened') { prepares(rows, foxtrot).any? { |row| row['state'] == 'opened' && row['read'] } }
  labels = [
    '改规格 Foxtrot：E2E spec edit',
    '修订 c4 → m1：E2E amend c4',
    "回答 #{local}：E2E answer #{local}",
    "回答 #{decisions[foxtrot]} → m1：E2E answer #{decisions[foxtrot]}",
    "请求修改 → flow：E2E request #{task}"
  ]
  pane = screen
  # Each draft's first row is its number and title (action and receiver); 给你 is the next row.
  at = labels.each_with_index.map do |label, n|
    head = "#{n + 1}. #{label.split('：').first}"[0, 14]
    pane.lines.index { |line| line.include?(head) } or abort "FAIL pending row #{head.inspect} missing:\n#{pane}"
  end
  abort "FAIL pending rows out of run order #{at}:\n#{pane}" unless at == at.sort
  puts "PASS done (TUI): the pending area lists the drafts in run order:\n#{pane.lines.values_at(*at).map(&:rstrip).join("\n")}"
  seen = digests(foxtrot).size
  third = cli(m1, 'escalate', 'c4', 'Foxtrot 第三个问题').fetch('decision_id')
  digest = received(foxtrot, third, seen)
  abort "FAIL the opened, silent N lacks the prepare note: #{digest}" unless digest.start_with?('[NMK prepare]')
  view = ok!(foxtrot, ['show'], 'show')
  awaiting = view['awaiting_user'].select { |item| item['kind'] == 'draft' }.map { |item| item['description'] }
  abort "FAIL show drafts #{view['drafts']} / awaiting_user #{awaiting}, expected #{labels}" unless view['drafts'] == labels && awaiting == labels
  # load: a workflow load reads the spec branch and is held before it installs (fixture seam),
  # so the load that comes in after done's spec commit is older than it. The amend must wait
  # for a load that has the commit, however late: plan snapshots come from the loaded heads.
  File.write(@load_hold, '')
  # A user commit to the project page makes gsdv reload (on focus), and that load is held.
  File.write(project + '/root.md', "# Desktop\n\n桌面端。\n")
  git(@workspace, 'commit', '-q', '-am', 'describe the desktop project')
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[I")
  until_true('no workflow load held before done') { File.exist?(@load_hold + '.held') }
  from = journal.size
  tmux('send-keys', '-l', '-t', 'np:0.0', 'done')
  tmux('send-keys', '-t', 'np:0.0', 'Enter')
  until_true('the spec draft did not commit') { journal.drop(from).any? { |r| r['ev'] == 'spec' && r['agent'] == foxtrot } }
  sleep 3
  held = journal.drop(from)
  abort "FAIL drafts after the spec edit ran before a load had it: #{held}" if held.any? { |r| (r['ev'] == 'mail' && r['agent'] == 'm1') || (r['ev'] == 'done' && r['agent'] == foxtrot) }
  abort "FAIL no older-load verdict while held: #{held.select { |r| r['ev'] == 'done_load' }}" unless held.any? { |r| r['ev'] == 'done_load' && r['agent'] == foxtrot && r['verdict'] == 'older' }
  File.delete(@load_hold)
  row = until_true('Foxtrot did not run done') { journal.drop(from).find { |r| r['ev'] == 'done' && r['agent'] == foxtrot } }
  ran = journal.drop(from)
  spec_at = ran.index { |r| r['ev'] == 'spec' && r['agent'] == foxtrot } or abort "FAIL no spec commit by done: #{ran}"
  amend_at = ran.index { |r| r['ev'] == 'mail' && r['agent'] == 'm1' && r['head'].to_s.start_with?('amend c4 plan 1') } or abort "FAIL no amend mail: #{ran}"
  done_at = ran.index(row)
  verdicts = ran.each_index.select { |i| ran[i]['ev'] == 'done_load' && ran[i]['agent'] == foxtrot }
  has_at = verdicts.find { |i| ran[i]['verdict'] == 'has' } or abort "FAIL no load had the commit: #{verdicts.map { |i| ran[i] }}"
  abort "FAIL order spec #{spec_at} has #{has_at} amend #{amend_at} done #{done_at}" unless spec_at < has_at && has_at < amend_at && amend_at < done_at
  abort "FAIL the has verdict names another commit: #{ran[has_at]}" unless ran[has_at]['commit'] == ran[spec_at]['commit']
  puts "PASS load: with a load held, done stops after the spec commit (verdicts #{verdicts.map { |i| ran[i]['verdict'] }.join(' → ')}); the amend runs only after a load has #{ran[spec_at]['commit'][0, 8]}"
  commit = ran[spec_at]['commit']
  # Each item says what its command did: the spec commit, the request's decision.
  asked = ran.find { |r| r['ev'] == 'request' && r['agent'] == foxtrot } or abort "FAIL no request by done: #{ran}"
  expected = labels.map { |label| "已发出 #{label}" }
  expected[0] += " → #{commit[0, 8]}"
  expected[4] += " → #{asked['decision']}"
  abort "FAIL done items #{row['items']}, expected #{expected}" unless row['items'] == expected && row['kept'].empty?
  until_true("Foxtrot drafts left #{registry.dig('drafts', foxtrot)}") { registry.dig('drafts', foxtrot).to_a.empty? }
  until_true('answers not sent') { registry.dig('decisions', local, 'answer') == '用户没说' && registry.dig('decisions', decisions[foxtrot], 'answer') == '草稿：建议取 30 秒' }
  until_true("c4 amendments #{registry.dig('changes', 'c4', 'amendments')}") { registry.dig('changes', 'c4', 'amendments') == ['Foxtrot 的补充'] }
  until_true("the request was not sent: #{requests.()}") { requests.().values.map { |d| [d['source_n'], d['question']] } == [[task, 'Foxtrot 要改契约']] }
  abort 'FAIL the spec edit is not on main' unless git(@workspace, 'show', "main:#{doc}").include?('Foxtrot 的行为（用户确认）。')
  # The request is a new item of the task N, which gsdv starts to prepare; the user goes there
  # (it is attended from now on and leaves the prepare cap to the Ns below).
  until_true('the task N was not prepared for the request') { prepares(from, task).any? { |r| r['state'] == 'started' } }
  open_node('flow')
  until_true('the task N was not opened') { prepares(from, task).any? { |r| r['state'] == 'opened' } }
  received(foxtrot, '[NMK done] 已发出 改规格 Foxtrot', seen)
  puts "PASS done: one done ran #{row['items'].size} drafts in order; journal spec #{commit[0, 8]} (row #{spec_at}) < amend c4 plan 1 mail (row #{amend_at}) < done (row #{done_at})"
  # Plan 1 opened by the amend works from the spec that commit wrote.
  cli(m1, 'dispatch', 'c4', 'Foxtrot 的工作', '--plan', '1', '--new')
  snapshot = cli(m1, 'show', 'c4').fetch('spec')
  abort "FAIL plan 1 snapshot #{snapshot}" unless snapshot['plan'] == 1 && snapshot['commit'] == commit && git(@workspace, 'show', "#{snapshot['commit']}:#{doc}").include?('Foxtrot 的行为（用户确认）。')
  puts "PASS done: plan 1's spec snapshot is #{commit[0, 8]}, holding the new spec"

  # 3. The user's done was input: Foxtrot's spec edit commits at once (no draft), and discard works at once.
  File.write(File.join(root, 'foxtrot-old.md'), 'Foxtrot 的行为（用户确认）。')
  File.write(File.join(root, 'foxtrot-new.md'), 'Foxtrot 的行为（第二版）。')
  committed = ok!(foxtrot, edit, 'spec edit after the user came')
  abort "FAIL attended spec edit #{committed}" unless committed['commit'] && !committed['pending']
  ok!(foxtrot, ['answer', third, '第三个先这样'], 'answer draft')
  ok!(foxtrot, ['discard', third], 'discard after the user came')
  until_true("discard left #{registry.dig('drafts', foxtrot)}") { registry.dig('drafts', foxtrot).to_a.empty? }
  tmux('send-keys', '-t', 'np:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  abort "FAIL done did not make Foxtrot attended: #{prepares(from, foxtrot)}" unless prepares(from, foxtrot).any? { |r| r['state'] == 'attended' }
  puts "PASS 3: after the user's done in the N (prepare attended), its spec edit commits at once and discard works"

  # stale: the user rewrote India's text after India drafted its spec edit. India's one done
  # stops at that edit with the reason; the answer drafted after it stays queued.
  File.write(task_doc, File.read(task_doc).sub('India 的行为。', 'India 的行为（用户先改了）。'))
  git(@workspace, 'commit', '-q', '-am', 'rewrite India')
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[I")
  open_reply('India', 'Pending · type done to send 2 items in this order')
  identity(india)
  sleep 1
  seen = digests(india).size
  row = type_done(india)
  stopped = row['items'].first.to_s
  answer = "回答 #{decisions[india]} → m1：E2E answer #{decisions[india]}"
  abort "FAIL stale done items #{row}" unless row['items'].size == 2 && row['items'][1] == "仍待发出（处理好上面那一项后再输入 done）：#{answer}" && stopped.start_with?('未执行 改规格 India：India 的行为加上「改」（') && row['kept'] == [answer]
  abort "FAIL India drafts #{registry['drafts'][india]}" unless registry.dig('drafts', india).to_a.size == 2
  abort 'FAIL the queued answer was sent' if registry.dig('decisions', decisions[india], 'answer')
  receipt = received(india, '[NMK done] 未执行 改规格 India', seen)
  abort "FAIL receipt lacks what is still queued: #{receipt}" unless receipt.include?("仍待发出") && receipt.include?(answer)
  tmux('send-keys', '-t', 'np:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  puts "PASS stale: done stopped at the spec edit (#{stopped}); kept: #{row['kept'].join('；')}"

  # ws: Foxtrot proposes a new task to the workspace N, which gsdv starts to prepare. Unattended,
  # it drafts the whole flow: add-task, add-step into that new task, handoff of the new step,
  # and its answer; each later draft names the node an earlier one will create. One done runs
  # them in order and the handoff reaches the new step's N.
  ws = 'n-ws'
  fx = identity(foxtrot)
  proposal = cli(fx, 'request', ws, '新建 task：导出（带一个导出按钮的 step）').fetch('decision_id')
  received(ws, proposal)
  File.write(File.join(root, 'task-export.md'), "# export\n\n导出相关的工作。\n")
  File.write(File.join(root, 'step-export.md'), "点导出按钮的行为。\n\n### 需要验证如下\n#### 导出按钮 case\n点导出按钮，得到一份 CSV。\n")
  new_task = drafted!(ws, ['spec', 'add-task', 'n-root-r001-p001', '--name', 'export', '--file', File.join(root, 'task-export.md')], 'add-task')
  abort "FAIL add-task draft #{new_task}" unless new_task['created'] && new_task['node'] && new_task['draft'] == '改规格 desktop：E2E spec add-task'
  new_step = drafted!(ws, ['spec', 'add-step', new_task['node'], '--title', '导出按钮', '--file', File.join(root, 'step-export.md')], 'add-step into the drafted task')
  step_n = new_step['node'] or abort "FAIL add-step draft #{new_step}"
  abort "FAIL add-step draft #{new_step}" unless step_n.start_with?(new_task['node'] + '-') && new_step['draft'] == '改规格 export：E2E spec add-step'
  note = '背景：Foxtrot 要导出；下一步和用户定导出按钮的验收'
  handoff = drafted!(ws, ['handoff', step_n, note], 'handoff of the drafted step')
  abort "FAIL handoff draft #{handoff}" unless handoff['draft'] == "交接 → 导出按钮：E2E handoff #{step_n}"
  # A new item gives the workspace N another turn budget for its answer.
  seen = digests(ws).size
  second_proposal = cli(fx, 'request', ws, '顺便：导出的文件名带日期').fetch('decision_id')
  received(ws, second_proposal, seen)
  ok!(ws, ['answer', proposal, '已建 task export 和它的 step 导出按钮，并已交接'], 'answer draft')
  abort 'FAIL the workspace N wrote the spec before done' if git(@workspace, 'ls-tree', '-r', '--name-only', 'main').include?('task-export')
  open_reply('Workspace workspace', 'Pending · type done to send 4 items in this order')
  identity(ws)
  pane = screen
  ws_rows = ['1. 改规格 desktop', '2. 改规格 export', '3. 交接 → 导出按钮', "4. 回答 #{proposal} → Foxtrot"]
  at = ws_rows.map { |text| pane.lines.index { |line| line.include?(text) } or abort "FAIL pending row #{text.inspect} missing:\n#{pane}" }
  abort "FAIL pending rows out of order #{at}:\n#{pane}" unless at == at.sort
  from = journal.size
  row = type_done(ws)
  ran = journal.drop(from)
  abort "FAIL ws done #{row}" unless row['items'].size == 4 && row['items'].all? { |item| item.start_with?('已发出 ') } && row['kept'].empty?
  specs = ran.each_index.select { |i| ran[i]['ev'] == 'spec' && ran[i]['agent'] == ws }
  handoff_at = ran.index { |r| r['ev'] == 'handoff' && r['agent'] == ws && r['node'] == step_n } or abort "FAIL no handoff to #{step_n}: #{ran}"
  abort "FAIL order specs #{specs} handoff #{handoff_at}" unless specs.size == 2 && specs.last < handoff_at
  abort "FAIL task ID changed: #{ran[specs.first]}" unless ran[specs.first]['node'] == new_task['created']
  abort "FAIL step ID changed: #{ran[specs.last]}" unless ran[specs.last]['node'] == new_step['created']
  until_true("the answer to #{proposal} was not sent") { registry.dig('decisions', proposal, 'answer') == '已建 task export 和它的 step 导出按钮，并已交接' }
  until_true("no handoff waits for #{step_n}") { registry.dig('handoffs', step_n).to_a.any? { |h| h['text'] == note } }
  tmux('send-keys', '-t', 'np:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  # The user selects the new task in the tree and opens its new step's N.
  frame = until_true('the new task is not in the tree') { text = screen; text if text.lines.any? { |line| line.match?(/export >_/) } }
  y = frame.lines.index { |line| line.match?(/export >_/) }
  x = frame.lines[y].index('export') + 2
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<0;#{x};#{y + 1}M\e[<0;#{x};#{y + 1}m")
  # Click the `>_` after the step's title; a CJK character takes two terminal cells.
  frame = until_true('the new step is not in the tree') { text = screen; text if text.lines.any? { |line| line.match?(/导出按钮[^│]*>_/) } }
  y = frame.lines.index { |line| line.match?(/导出按钮[^│]*>_/) }
  line = frame.lines[y]
  at = line.index('>_', line.index('导出按钮'))
  wide = ->(char) { char.ord.between?(0x2E80, 0xA4CF) || char.ord.between?(0xAC00, 0xD7A3) || char.ord.between?(0xFF00, 0xFF60) }
  x = line[0...at].each_char.sum { |char| wide.(char) ? 2 : 1 } + 1
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<0;#{x};#{y + 1}M\e[<0;#{x};#{y + 1}m")
  digest = received(step_n, note)
  # Back to the flow task, whose steps the rows below use.
  tmux('send-keys', '-t', 'np:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  frame = until_true('the flow task is not in the tree') { text = screen; text if text.lines.any? { |line| line.match?(/^flow >_/) } }
  y = frame.lines.index { |line| line.match?(/^flow >_/) }
  tmux('send-keys', '-l', '-t', 'np:0.0', "\e[<0;2;#{y + 1}M\e[<0;2;#{y + 1}m")
  shown('Charlie')
  puts "PASS ws: the unattended workspace N drafted add-task #{new_task['created']}, add-step #{new_step['created']} into it, the handoff and its answer; one done ran them in order and the new step's N received: #{digest.lines.grep(/背景/).first.to_s.strip}"

  # 5. Saving the NMK settings stops every agent, three of them preparing: Echo, waiting behind
  # them, starts.
  cli(m1, 'escalate', 'c1', 'Charlie 第二个问题')
  until_true('Charlie did not start') { started(rows).include?(charlie) }
  cli(m1, 'escalate', 'c3', 'Echo 的新问题')
  sleep 2
  abort "FAIL Echo started past the cap: #{started(rows)}" if started(rows).include?(echo)
  saved = journal.size
  save_settings
  until_true('no settings stop for the preparing Ns') do
    stops = journal.drop(saved).select { |row| row['ev'] == 'stop' && row['reason'] == 'settings' }.map { |row| row['agent'] }
    ([juliet, kilo, charlie] - stops).empty?
  end
  until_true('Echo did not start after the settings save') { started(saved).include?(echo) }
  puts 'PASS 5: saving the NMK settings stops the preparing Ns; the waiting N starts'

  # A prepare start that fails (Charlie quits before connecting) is reported once and kept:
  # later recomputes do not start it again; the user opening it starts it.
  # The settings save restarted m1 too.
  m1 = identity('m1', m1.fetch('GSDV_NMK_TOKEN'))
  old_charlie = identity(charlie).fetch('GSDV_NMK_TOKEN')
  failing = File.join(@log, 'fail-start-cccccc')
  File.write(failing, 'account/read failed: fixture start failure')
  failed_from = journal.size
  cli(m1, 'escalate', 'c1', 'Charlie 第三个问题')
  until_true('Charlie start failure not reported') do
    journal.drop(failed_from).any? { |row| row['ev'] == 'not_ready' && row['agent'] == charlie && row['exited'] }
  end
  cli(m1, 'escalate', 'c8', 'Juliet 第二个问题')
  until_true('Juliet did not start') { started(failed_from).include?(juliet) }
  received(echo, 'Echo 的新问题')
  ok!(echo, ['show'], 'show')
  sleep 2
  charlie_starts = journal.drop(failed_from).count { |row| row['ev'] == 'start' && row['agent'] == charlie }
  charlie_notices = journal.drop(failed_from).count { |row| row['ev'] == 'not_ready' && row['agent'] == charlie }
  abort "FAIL a failed start was retried: #{charlie_starts} starts, #{charlie_notices} notices" unless charlie_starts == 1 && charlie_notices == 1
  File.delete(failing)
  open_node('Charlie')
  identity(charlie, old_charlie)
  abort 'FAIL the user open was not recorded' unless prepares(failed_from, charlie).any? { |row| row['state'] == 'opened' }
  puts 'PASS start failure: reported once, not started again by later recomputes; the user opening it starts it'

  # A prepare start whose PTY does not open (Delta's provider binary is missing): one notice,
  # journal `prepare failed`, no retry on later recomputes; the user opens it once the binary
  # is back, which clears the record: a later item prepares it again.
  old_delta = identity(delta).fetch('GSDV_NMK_TOKEN')
  pty_from = journal.size
  cli(m1, 'escalate', 'c2', 'Delta 要用户定的问题')
  failed = until_true('Delta start failure not journaled') do
    prepares(pty_from, delta).find { |row| row['state'] == 'failed' }
  end
  abort "FAIL failure row #{failed}" if failed['error'].to_s.empty?
  cli(m1, 'escalate', 'c2', 'Delta 第二个问题')
  ok!(juliet, ['show'], 'show')
  sleep 2
  delta_rows = prepares(pty_from, delta).map { |row| row['state'] }
  delta_starts = journal.drop(pty_from).count { |row| row['ev'] == 'start' && row['agent'] == delta }
  abort "FAIL a PTY failure was retried: #{delta_rows}, #{delta_starts} starts" unless delta_rows == %w[started failed] && delta_starts <= 1
  File.symlink(fixture, File.join(bin, 'claude'))
  open_node('Delta')
  identity(delta, old_delta)
  abort "FAIL the user open was not recorded: #{prepares(pty_from, delta)}" unless prepares(pty_from, delta).last['state'] == 'opened'
  received(delta, 'Delta 第二个问题')
  cleared_from = journal.size
  save_settings
  until_true('Delta not stopped by the settings save') do
    journal.drop(cleared_from).any? { |row| row['ev'] == 'stop' && row['agent'] == delta && row['reason'] == 'settings' }
  end
  m1 = identity('m1', m1.fetch('GSDV_NMK_TOKEN'))
  cli(m1, 'escalate', 'c2', 'Delta 第三个问题')
  until_true('Delta was not prepared again after the user cleared its failure') { started(cleared_from).include?(delta) }
  puts 'PASS PTY failure: journaled once, not retried; the user opening it clears the record and a later item prepares it again'

  # reverse: the queue request of Juliet's next digest fails (nothing reaches the provider),
  # then a turn of Juliet's own fails at the provider. The failed receipt puts the batch back;
  # the failed turn finds nothing left to re-send: the item is handed over exactly once.
  reverse_from = journal.size
  publish_trigger(prefix(juliet) + '.queue-error', 'fixture queue failure')
  fourth = cli(m1, 'escalate', 'c8', 'Juliet 第三个问题').fetch('decision_id')
  until_true('Juliet\'s queue request did not fail') { journal.drop(reverse_from).any? { |row| row['ev'] == 'delivery_failed' && row['agent'] == juliet } }
  publish_trigger(prefix(juliet) + '.fail-turn', 'exceeded retry limit, last status: 429 Too Many Requests')
  received(juliet, fourth)
  sleep 3
  events = journal.drop(reverse_from).select { |row| row['agent'] == juliet }.map { |row| row['ev'] }
  copies = digests(juliet).count { |digest| digest.include?(fourth) }
  failed_at = events.index('delivery_failed')
  verdict_at = events.index { |ev| %w[provider_failed provider_retry].include?(ev) } or abort "FAIL Juliet's turn did not fail: #{events}"
  abort "FAIL Juliet: #{copies} copies, events #{events}" unless copies == 1 && failed_at < verdict_at && events.count('delivered') == 1
  puts "PASS reverse: a failed queue receipt then a failed turn (#{events.join(' ')}) hand the item over exactly once"

  abort "FAIL more than three preparing after the restart:#{journal.drop(rows).select { |r| r['ev'] == 'prepare' }}" unless most_preparing(rows) <= 3
  puts 'PASS cap: never more than three Ns preparing after the restart (journal replay)'

  # grants: results go back to whoever started the work. Two new steps, Lima and Mike. After a
  # restart Alpha asks the task N a question it can only answer once they submitted; the
  # unattended task N prepares and drafts start-steps; the user's one done runs it and the
  # receipt says what start-steps did with each step. Lima submits while the task N runs: one
  # [已提交] at once. Mike submits while the task N is not running: the result wakes it (it has
  # items awaiting the user), its start fails; after another restart its prepare digest carries
  # Mike's result from the backlog, once.
  missed = []
  lima_n, mike_n = "#{task}-llllll", "#{task}-mmmmmm"
  File.write(task_doc, File.read(task_doc) + "\n" + section.('llllll', 'Lima') + "\n" + section.('mmmmmm', 'Mike'))
  git(@workspace, 'commit', '-q', '-am', 'add Lima and Mike')
  quit
  from = journal.size
  launch(env)
  shown('Mike')
  node_menu('Alpha', 'Start agent')
  a = identity(alpha, a.fetch('GSDV_NMK_TOKEN'))
  # The user talks to Alpha, so its request goes out at once.
  open_node('Alpha')
  say(alpha, '看看')
  tmux('send-keys', '-t', 'np:0.0', 'F7')
  until_true('the terminal did not close') { !screen.include?('[F7 Back]') }
  ask = cli(a, 'request', task, 'Lima 与 Mike 的变更号是多少？').fetch('decision_id')
  until_true('the task N was not prepared for the question') { started(from).include?(task) }
  digest = received(task, ask)
  abort "FAIL the task N's digest lacks the prepare note: #{digest}" unless digest.start_with?('[NMK prepare]')
  steps_draft = drafted!(task, ['start-steps'], 'start-steps')
  abort "FAIL start-steps draft #{steps_draft}" unless steps_draft['draft'] == '开始本 task 的全部未完成 step：E2E start-steps'
  open_reply('flow', 'Pending · type done to send')
  seen = digests(task).size
  row = type_done(task)
  item = row['items'].first.to_s
  # Every other step of the task already has its development change: Charlie c1, Alpha c10 ….
  outcome = '已发出 开始本 task 的全部未完成 step：E2E start-steps → 启动 12 个 step：已排队 Lima、Mike；已有变更 '
  missed << "done items #{row['items']}" unless row['items'].size == 1 && item.start_with?(outcome) && item.include?('Charlie（c1）') && item.include?('Alpha（c10）')
  receipt = received(task, '[NMK done]', seen)
  missed << "done receipt #{receipt}" unless receipt.include?(outcome)
  puts "PASS grants: the done receipt lists the start-steps outcome: #{item}" if missed.empty?
  tmux('send-keys', '-t', 'np:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  received(lima_n, '用户指令：提交开发')
  received(mike_n, '用户指令：提交开发')
  lima_change = cli(identity(lima_n), 'submit', 'development', 'Lima 的工作').fetch('change_id')
  lima_note = "[已提交] Lima（"
  got = received_within(task, lima_note)
  if got.nil?
    missed << "the running task N got no #{lima_note}… after #{lima_change}: #{digests(task).last}"
  elsif !got.include?("已提交为 #{lima_change}（来自你的 start-steps）")
    missed << "Lima's result names no #{lima_change}: #{got}"
  else
    puts "PASS grants: the running task N got #{got.lines.find { |line| line.include?(lima_note) }.strip}"
  end

  # Mike submits while the task N is not running and cannot start.
  old_mike = identity(mike_n).fetch('GSDV_NMK_TOKEN')
  failing = File.join(@log, 'fail-start-t001')
  publish_trigger(failing, 'account/read failed: fixture start failure')
  quit
  from = journal.size
  launch(env)
  open_node('Mike')
  mike = identity(mike_n, old_mike)
  sleep 1
  abort "FAIL the task N was prepared with nothing new: #{prepares(from, task)}" if started(from).include?(task)
  mike_change = cli(mike, 'submit', 'development', 'Mike 的工作').fetch('change_id')
  tmux('send-keys', '-t', 'np:0.0', screen.include?('Typing is paused') ? 'Escape' : 'F7')
  woken = (Timeout.timeout(20) { sleep 0.1 until started(from).include?(task); true } rescue false)
  missed << "Mike's result (#{mike_change}) did not wake the task N with items awaiting the user" unless woken
  until_true('the failed start was not reported') { journal.drop(from).any? { |r| r['ev'] == 'not_ready' && r['agent'] == task } } if woken
  abort "FAIL a failed start delivered Mike's result: #{digests(task).last}" if count_of(task, '[已提交] Mike（').positive?
  File.delete(failing)
  quit
  from = journal.size
  launch(env)
  mike_note = '[已提交] Mike（'
  got = received_within(task, mike_note)
  if got.nil?
    missed << "the task N got no #{mike_note}… after the restart: #{digests(task).last}"
  else
    missed << "the backlog digest #{got}" unless got.start_with?('[NMK prepare]') && got.include?("已提交为 #{mike_change}（来自你的 start-steps）")
    sleep 2
    counts = [count_of(task, lima_note), count_of(task, mike_note)]
    missed << "results delivered #{counts} times (Lima, Mike)" unless counts == [1, 1]
    puts "PASS grants: after a restart the task N prepared and its backlog carried #{got.lines.find { |line| line.include?(mike_note) }.strip}, once" if counts == [1, 1]
  end
  abort "FAIL grants:\n#{missed.join("\n")}" unless missed.empty?
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  FileUtils.rm_rf(dir)
end
RUBY
