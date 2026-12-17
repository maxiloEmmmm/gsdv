#!/bin/sh
# Every N command takes effect at once (autonomy by default, review by diff): there are no
# drafts, no `done`, no "the user has not typed yet". TUI on a private tmux server, stub
# providers (nmk_provider.rb), an isolated HOME and GSDV_STORE_PATH. One task with four steps;
# the ledger holds c1 (Alpha), c2 (Bravo), and two smoke deliveries of Bravo awaiting its
# verdict (c3, c4); Charlie and Delta hold drafts from a ledger written before the redesign.
#
# Rows (each prints PASS or FAIL with what it saw; the script exits 1 if any row failed, so a run
# against an older binary shows that binary's behavior row by row):
# 1 started  m1 escalates to Alpha; gsdv starts Alpha to work its inbox (never opened). Its
#            digest starts with the new `[NMK prepare]` note (no 待发出 / done); in its turn
#            `spec edit --why` commits at once (main moves, journal `spec` row with the why, a
#            `doc_changes` row naming Alpha and the why), `amend` adds the amendment and
#            `answer` answers the question (m1 reads it).
# 2 opened   The user opens Bravo and says nothing: its spec edit commits at once, `request`
#            opens a request, `accept c3 1` accepts and `return c4 1` returns, all at once.
# 3 why      A spec write without --why is refused naming --why; one over 120 characters is
#            refused; neither commits.
# 4 migrate  The old drafts are not run: the saved store has no `drafts`, the journal has one
#            `drafts_dropped` per N, and opening Charlie and Delta hands each a first digest with
#            「升级说明」 listing its dropped action (the N's own words, or what the action was).
# Example: sh tests/e2e/third_party/nmk_immediate.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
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
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  [status.success?, status.success? ? JSON.parse(out) : err.strip]
end

# `nmk` that must succeed. Example: cli(m1, 'escalate', 'c1', 'Which?')['decision_id'].
def cli(scope, *args)
  ok, reply = nmk(scope, *args)
  abort "FAIL nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']}: #{reply}" unless ok
  reply
end

# Make an agent run `gsdv nmk ARGV` inside one turn of its own (Working ... Ready) and return its
# JSON reply. Example: in_turn(alpha, ['spec', 'edit', …]) -> {"commit"=>"3f2a…", …}.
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

# Whether a spec edit reply is a commit, else the reply itself. Example: kind_of(reply) -> "commit".
def kind_of(reply)
  reply['commit'] ? 'commit' : reply.to_json[0, 120]
end

# Leave an open terminal for the tree. Example: back -> the tree shows Alpha … Delta.
def back
  tmux('send-keys', '-t', @pane, screen.include?('Typing is paused') ? 'Escape' : 'F7') if screen.include?('[F7 Back]')
  until_true('the terminal did not close') { !screen.include?('[F7 Back]') }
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
    break if screen.include?('Delta')
    tmux('send-keys', '-t', @pane, 'Right')
    sleep 0.3
  end
  until_true('the tree does not list Delta') { screen.include?('Delta') }
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@socket = "gsdv-nmk-immediate-#{Process.pid}"
@pane = 'na:0.0'
@failed = []
@edits = 0
dir = Dir.mktmpdir('nmk-immediate', '/tmp')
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
  names = %w[Alpha Bravo Charlie Delta]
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
  alpha, bravo, charlie, delta = names.map { |name| n.fetch(name) }
  change = lambda do |source, kind, text|
    {source_n: source, manager: 'm1', kind: kind, text: text, workers: [], results: {}}
  end
  delivered = lambda do |source, text|
    change.(source, 'smoke', text).merge(reviews: [{round: 1, summary: "#{text} 已完成", results: {},
                                                     status: 'pending', at: 0}])
  end
  changes = {c1: change.(alpha, 'development', 'c1 work'), c2: change.(bravo, 'development', 'c2 work'),
             c3: delivered.(bravo, '冒烟一'), c4: delivered.(bravo, '冒烟二')}
  # Drafts of a ledger from before the redesign: Charlie's with its words for the user, Delta's
  # without (an even older ledger).
  drafts = {charlie => [{id: 1, action: {Amend: {change: 'c2', plan: 0, text: '超时改 60 秒'}},
                         for_user: 'Charlie 想把超时改成 60 秒'}],
            delta => [{id: 2, action: {Answer: {decision: 'd9', text: '只导出 CSV'}}}]}
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: false, managers: {m1: 'M1'}, changes: changes,
                                          drafts: drafts}}]}.to_json)
  host_path = ENV.fetch('PATH').split(':').reject { |path| %w[codex claude].any? { |name| File.executable?(File.join(path, name)) } }
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{[bin, *host_path].join(':')}", "TMPDIR=#{@root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
         'GSDV_NMK_CONNECT_TIMEOUT_SECS=6', 'GSDV_NMK_PROVIDER_RETRY_SECS=1']
  launch(env)
  m1 = identity('m1')

  # 1 started: m1's question makes gsdv start Alpha; nobody opens it.
  from = journal.size
  question = cli(m1, 'escalate', 'c1', 'Alpha 的超时取多少？').fetch('decision_id')
  digest = received(alpha, question)
  why = 'Alpha 超时定 30 秒，和导出一致'
  reply = in_turn(alpha, [*edit_args('aaaaaa', 'Alpha 的行为。', 'Alpha 的行为：超时 30 秒。'), '--why', why])
  spec = spec_rows(from, alpha).last
  feed = registry['doc_changes'].to_a.last
  amended = in_turn(alpha, ['amend', 'c1', '--invalidates', 'Alpha flow case', 'Alpha 超时定 30 秒'])
  answered = in_turn(alpha, ['answer', question, '30 秒'])
  told = received('m1', "answer #{question}")
  judge('1 started: an N gsdv started (never opened) acts at once',
        started(from).include?(alpha) && !prepares(from, alpha).any? { |r| r['state'] == 'opened' } &&
          digest.start_with?('[NMK prepare]') && !digest.match?(/待发出|输入 done|type done|`done`/) &&
          kind_of(reply) == 'commit' && on_main.include?('Alpha 的行为：超时 30 秒。') &&
          spec && spec['why'] == why && feed && feed['n'] == alpha && feed['why'] == why && feed['label'] == 'Alpha' &&
          !feed['read'] && registry.dig('changes', 'c1', 'amendments').to_a.any? { |a| a.include?('Alpha 超时定 30 秒') } &&
          registry.dig('decisions', question, 'answer') == '30 秒' && told,
        ["prepare rows: #{prepares(from, alpha).map { |r| r['state'] }}",
         "digest head: #{digest.lines.first.to_s.strip[0, 110]}",
         "spec edit: #{kind_of(reply)} #{reply.slice('commit', 'node').to_json}; journal spec why: #{spec&.dig('why').inspect}",
         "doc_changes row: #{feed&.slice('id', 'n', 'label', 'why', 'read').to_json}",
         "amend: #{amended.to_json[0, 100]}; c1 amendments #{registry.dig('changes', 'c1', 'amendments')}",
         "answer: #{answered.to_json[0, 100]}; m1 read: #{told.to_s.lines.first.to_s.strip[0, 80]}"])

  # 2 opened: the user opens Bravo and says nothing.
  from = journal.size
  open_node('Bravo')
  b = identity(bravo)
  edited = cli(b, *edit_args('bbbbbb', 'Bravo 的行为。', 'Bravo 的行为（没人说话）。'))
  request = cli(b, 'request', task, 'Flow 的契约加一行超时说明')
  accepted = cli(b, 'accept', 'c3', '1')
  returned = cli(b, 'return', 'c4', '1', '冒烟二少了表头')
  status = ->(id) { registry.dig('changes', id, 'reviews', 0, 'status') }
  # The store is saved a moment after the drain applied the commands.
  (Timeout.timeout(20) { sleep 0.2 until status.('c3') == 'accepted' && status.('c4').is_a?(Hash) } rescue nil)
  sent = registry['decisions'].select { |_, d| d['kind'] == 'request' && d['manager'] == bravo }
  judge('2 opened: an opened, silent N commits, requests, accepts and returns at once',
        kind_of(edited) == 'commit' && on_main.include?('Bravo 的行为（没人说话）。') && sent.size == 1 &&
          status.('c3') == 'accepted' && status.('c4').is_a?(Hash) && status.('c4')['returned'] &&
          !request.key?('pending') && !accepted.key?('pending'),
        ["spec edit: #{kind_of(edited)}; request: #{request.slice('decision_id').to_json} (ledger requests #{sent.keys})",
         "accept c3: #{accepted.to_json[0, 100]} -> #{status.('c3').inspect}",
         "return c4: #{returned.to_json[0, 100]} -> #{status.('c4').inspect}"])

  # 3 why: a spec write needs one line of at most 120 characters for the feed.
  ok_none, none = nmk(b, *edit_args('bbbbbb', 'Bravo 的边界。', 'Bravo 的边界（没有 why）。'), '--no-why')
  ok_long, long = nmk(b, *edit_args('bbbbbb', 'Bravo 的边界。', 'Bravo 的边界（太长）。'), '--why', '长' * 121)
  judge('3 why: a spec write without --why or with one over 120 characters is refused',
        !ok_none && none.include?('--why') && !ok_long && long.include?('120') &&
          !on_main.include?('没有 why') && !on_main.include?('太长'),
        ["without: #{none.to_s[0, 120]}", "121 chars: #{long.to_s[0, 120]}"])

  # 4 migrate: the old drafts became one upgrade note per N.
  saved = until_true('the saved store still holds drafts') do
    nmk = JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
    nmk unless nmk.key?('drafts')
  end
  dropped = journal.select { |row| row['ev'] == 'drafts_dropped' }.to_h { |row| [row['agent'], row['drafts']] }
  open_node('Charlie')
  charlie_note = received(charlie, '升级说明')
  open_node('Delta')
  delta_note = received(delta, '升级说明')
  judge('4 migrate: old drafts are not run; each N gets one upgrade note listing them',
        !saved.key?('drafts') && dropped == {charlie => 1, delta => 1} &&
          charlie_note.include?('- Charlie 想把超时改成 60 秒') && delta_note.include?('- 回答 d9：只导出 CSV') &&
          !registry.dig('changes', 'c2', 'amendments').to_a.include?('超时改 60 秒'),
        ["drafts_dropped: #{dropped}", "Charlie's note: #{charlie_note.to_s[/升级说明[^\n]*\n[^\n]*/]}",
         "Delta's note: #{delta_note.to_s[/升级说明[^\n]*\n[^\n]*/]}",
         "c2 amendments (the draft did not run): #{registry.dig('changes', 'c2', 'amendments').inspect}"])

  abort "FAIL rows: #{@failed.join('; ')}" unless @failed.empty?
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  FileUtils.rm_rf(dir)
end
RUBY
