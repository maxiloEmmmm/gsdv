#!/bin/sh
# Prepare starts of N in the TUI on a private tmux server, with stub providers (nmk_provider.rb),
# an isolated HOME and GSDV_STORE_PATH. One task with eleven steps; the ledger holds one open
# change for each of nine step Ns and one for Alpha. Alpha is the only N the user opens at first.
#
# Proves (each prints PASS):
# cap     Three unattended Ns prepare at once; the others wait until a first digest turn ends
#         (replayed from the journal: never more than three preparing).
# note    Every digest to an N the user has not come to opens with [NMK prepare] and lists its item.
# bypass  The user opens a waiting N past the cap: it starts at once, no prepare note, its
#         immediate commands (spec edit) work.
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
#         note, and that turn still refuses spec edit.
# 8       An unattended N may draft (answer a decision, return / accept / amend, ask-n) but not
#         answer its own local question at once nor discard a draft.
# 1       A later item to an unattended N that already prepared: its digest has the note and its
#         turn refuses spec edit and request.
# 3       After the user opens that N: `prepare opened` (read), no prepare note, spec edit and
#         discard work.
# Example: sh tests/e2e/third_party/nmk_n_prestart.sh [gsdv binary]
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

# Poll until the block returns a value. Example: until_true('m1 started') { File.exist?(path) }.
def until_true(label, seconds = 40)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  screen = (Open3.capture2('tmux', '-L', @socket, 'capture-pane', '-p', '-t', 'np:0.0').first rescue '')
  abort "FAIL timed out: #{label}\njournal:\n#{journal.last(40).map(&:to_json).join("\n") rescue ''}\nscreen:\n#{screen}"
end

# Run against the private tmux server only. Example: tmux('send-keys', '-t', 'np:0.0', 'F8').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# The current screen. Example: screen.include?('Alpha').
def screen
  tmux('capture-pane', '-p', '-t', 'np:0.0')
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

# Run `gsdv nmk` as an agent. Example: cli(m1, 'escalate', 'c1', 'Which?').
def cli(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *args)
  abort "FAIL nmk #{args.join(' ')} as #{env['GSDV_AGENT_ID']}: #{err}" unless status.success?
  JSON.parse(out)
end

# Make an agent run `gsdv nmk ARGV` inside one turn of its own (Working ... Ready) and return
# what the command printed. Example: in_turn(n, ['answer', 'd1', 'x']) -> {"status"=>0, ...}.
def in_turn(id, args)
  ran = prefix(id) + '.ran'
  File.delete(ran) if File.exist?(ran)
  File.write(prefix(id) + '.run', args.to_json)
  until_true("#{id} did not run #{args.first}") { JSON.parse(File.read(ran)) if File.exist?(ran) }
end

# A command an unattended N ran was refused as acting for the absent user.
# Example: refused!(charlie, ['spec', 'edit', ...], 'spec edit').
def refused!(id, args, what)
  ran = in_turn(id, args)
  abort "FAIL #{what} by unattended #{id}: #{ran}" unless ran['status'] != 0 && ran['err'].include?('用户还没来到这个 N')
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
  tmux('send-keys', '-t', 'np:0.0', 'F8') unless screen.include?('Charlie')
  tmux('send-keys', '-t', 'np:0.0', 'Home')
  3.times do
    break if screen.include?('Kilo')
    tmux('send-keys', '-t', 'np:0.0', 'Right')
    sleep 0.3
  end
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
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n")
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
  nmk = {enabled: false, managers: {m1: 'M1'}, changes: changes}
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  # The stub providers only: directories holding a real codex or claude are left out, so a
  # stub removed from `bin` leaves that provider missing (no PTY opens for it).
  host_path = ENV.fetch('PATH').split(':').reject { |path| %w[codex claude].any? { |name| File.executable?(File.join(path, name)) } }
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{[bin, *host_path].join(':')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
         'GSDV_NMK_CONNECT_TIMEOUT_SECS=6', 'GSDV_NMK_PROVIDER_RETRY_SECS=1']
  launch(env)
  m1 = identity('m1')
  node_menu('Alpha', 'Start agent')
  a = identity(alpha)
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
  abort "FAIL task N rows #{prepares(0, task)}" unless prepares(0, task).map { |row| [row['state'], row['read']] } == [['opened', false]]
  digest = received(task, "request #{request}")
  abort "FAIL the task N opened by the user got the prepare note: #{digest}" if digest.include?('[NMK prepare]')
  File.write(File.join(root, 'task-old.md'), '流程任务。')
  File.write(File.join(root, 'task-new.md'), '流程任务（用户确认）。')
  ok!(task, ['spec', 'edit', task, '--old-file', File.join(root, 'task-old.md'), '--new-file', File.join(root, 'task-new.md')], 'spec edit')
  abort "FAIL bypass moved the cap: #{started(0)}" unless started(0) == first
  puts 'PASS bypass: the user opens a waiting N past the cap; no prepare note, its spec edit works'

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
  File.write(prefix(india) + '.fail-next', 'exceeded retry limit, last status: 429 Too Many Requests')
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

  # 2. India's prepare digest fails at the provider: re-delivered with the prepare note; its
  # turn still refuses spec edit.
  until_true('India did not fail its turn') { File.exist?(prefix(india) + '.failed') }
  retried = received(india, '上一轮被 provider 中断')
  abort "FAIL retried digest lacks the prepare note: #{retried}" unless retried.start_with?('[NMK prepare]') && retried.include?(decisions[india])
  File.write(File.join(root, 'india-old.md'), 'India 的行为。')
  File.write(File.join(root, 'india-new.md'), 'India 的行为（改）。')
  refused!(india, ['spec', 'edit', 'iiiiii', '--old-file', File.join(root, 'india-old.md'), '--new-file', File.join(root, 'india-new.md')], 'spec edit after a retry')
  puts 'PASS 2: a provider retry of a prepare digest keeps [NMK prepare] and the restriction'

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

  # 8. Unattended Foxtrot and Hotel may draft, not settle at once (at most three turns per
  # digest each: more turns without new input trip the repeat breaker).
  local = ok!(foxtrot, ['ask-n', 'c4', 'Foxtrot 自己要问用户的'], 'ask-n').fetch('decision_id')
  refused!(foxtrot, ['answer', local, '用户没说'], 'answer of its own local question')
  ok!(foxtrot, ['answer', decisions[foxtrot], '草稿：建议取 30 秒'], 'answer draft')
  received(hotel, 'delivery c6 round 1')
  ok!(hotel, ['return', 'c6', '1', '缺一张截图'], 'return draft')
  ok!(hotel, ['accept', 'c6', '1'], 'accept draft')
  refused!(hotel, ['discard', 'c6'], 'discard')
  drafts = registry['drafts']
  abort "FAIL drafts #{drafts}" unless drafts.dig(foxtrot).to_a.any? && drafts.dig(hotel).to_a.any?
  abort 'FAIL a local question was settled without the user' if registry.dig('decisions', local, 'answer')

  # 1. A later item to Foxtrot, which prepared but the user never came: still restricted.
  seen = digests(foxtrot).size
  second = cli(m1, 'escalate', 'c4', 'Foxtrot 第二个问题').fetch('decision_id')
  digest = received(foxtrot, second, seen)
  abort "FAIL second digest lacks the prepare note: #{digest}" unless digest.start_with?('[NMK prepare]')
  File.write(File.join(root, 'foxtrot-old.md'), 'Foxtrot 的行为。')
  File.write(File.join(root, 'foxtrot-new.md'), 'Foxtrot 的行为（用户确认）。')
  edit = ['spec', 'edit', 'ffffff', '--old-file', File.join(root, 'foxtrot-old.md'), '--new-file', File.join(root, 'foxtrot-new.md')]
  refused!(foxtrot, edit, 'spec edit on a later digest')
  refused!(foxtrot, ['request', task, 'Foxtrot 要改契约'], 'request on a later digest')
  ok!(foxtrot, ['amend', 'c4', 'Foxtrot 的补充'], 'amend draft')
  puts 'PASS 8: unattended Ns draft answers, return / accept / amend and ask-n; answering their own local question and discard are refused'
  puts 'PASS 1: a later item to an unattended N that already prepared still has the note and the restriction'

  # 3. The user opens Foxtrot: no note from now on, immediate commands work.
  open_node('Foxtrot')
  until_true('Foxtrot not opened') { prepares(rows, foxtrot).any? { |row| row['state'] == 'opened' && row['read'] } }
  seen = digests(foxtrot).size
  third = cli(m1, 'escalate', 'c4', 'Foxtrot 第三个问题').fetch('decision_id')
  digest = received(foxtrot, third, seen)
  abort "FAIL the opened N got the prepare note: #{digest}" if digest.include?('[NMK prepare]')
  ok!(foxtrot, edit, 'spec edit after the user came')
  ok!(foxtrot, ['discard', decisions[foxtrot]], 'discard after the user came')
  puts 'PASS 3: after the user opens the N, no prepare note; spec edit and discard work'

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

  abort "FAIL more than three preparing after the restart:#{journal.drop(rows).select { |r| r['ev'] == 'prepare' }}" unless most_preparing(rows) <= 3
  puts 'PASS cap: never more than three Ns preparing after the restart (journal replay)'
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  FileUtils.rm_rf(dir)
end
RUBY
