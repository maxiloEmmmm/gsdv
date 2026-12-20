#!/bin/sh
# One N per intent, and every N command takes effect at once (autonomy by default, review by
# diff): no drafts, no `done`, no N↔N messages. TUI on a private tmux server, stub providers
# (nmk_provider.rb), an isolated HOME and GSDV_STORE_PATH. One task (`意图：flow`) with four
# steps; the ledger is one an older gsdv wrote with one N per step: c1 (Alpha's N), c2 (Bravo's
# N), two smoke deliveries of Bravo awaiting its verdict (c3, c4), Charlie's N's open question to
# the user (d1), Delta's N's pending `request` to Charlie's N (d2), and drafts of Charlie's and
# Delta's Ns from before N commands took effect at once.
#
# Rows (each prints PASS or FAIL with what it saw; the script exits 1 if any row failed, so a run
# against an older binary shows that binary's behavior row by row):
# 0 upgrade  The per-step Ns' work moved to the intent's N on load: c1..c4 have source_n
#            n-i-flow and their step as node, d1 is n-i-flow's question to the user, d2 (an N↔N
#            request) is withdrawn, one `n_rehome` row per move (`by` upgrade); the user's list
#            shows d1 under 「N · flow」, and the workspace row lists the tab 「N · flow」.
# 1 started  m1 escalates c1: the question goes to n-i-flow, which gsdv started to work its inbox
#            (d1 and the notes it took over; never opened).
#            Its digest starts with `[NMK prepare]`; in its turn `spec edit --why` commits at
#            once (journal `spec` row with the why, a `doc_changes` row naming n-i-flow), `amend`
#            adds the amendment and `answer` answers the question (m1 reads it).
# 2 opened   The user opens Bravo's `>_`: n-i-flow comes to the center (no process for a step N);
#            the silent N commits, accepts c3 and returns c4 at once.
# 3 decision The user tells n-i-flow one decision touching the task and two steps: that one N
#            writes all three documents (three commits, three feed rows by n-i-flow) and no
#            other N is mailed, no handoff / request / notify is run (journal).
# 4 why      A spec write without --why is refused naming --why; one over 120 characters is
#            refused; neither commits; `request` / `notify` / `handoff` / `start-steps` are
#            refused as removed.
# 5 migrate  The old drafts are not run: the saved store has no `drafts`, the journal has one
#            `drafts_dropped` per old N, and n-i-flow's first digest carries both 「升级说明」.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; each row is one case on
# the shared scene, which every run sets up once): upgrade-rehome (0), prepare-acts (1),
# step-opens-intent-n (2), one-n-decision (3), why-required (4), drafts-dropped (5).
# Example: sh tests/e2e/third_party/nmk_immediate.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require 'shellwords'
require 'timeout'
require 'digest'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'upgrade-rehome' => '0: per-step Ns\' changes, question and notes move to the intent\'s N on load; N↔N request withdrawn',
  'prepare-acts' => '1: the intent\'s N gsdv started (never opened) gets m1\'s escalation; spec edit --why, amend, answer act at once',
  'step-opens-intent-n' => '2: a step\'s >_ opens the intent\'s N; silent, it commits, accepts c3 and returns c4 at once',
  'one-n-decision' => '3: one user decision -> the intent\'s N writes task + two steps (three commits), no N↔N mail/handoff',
  'why-required' => '4: spec write without --why or over 120 chars refused; request/notify/handoff/start-steps removed',
  'drafts-dropped' => '5: old drafts are not run (drafts_dropped); the intent\'s N reads one upgrade note per old N',
})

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

# What the store writer saved once the block holds for the ledger (it saves a moment after a
# command took effect), nil if it does not within `seconds`; for judge, so a row fails with
# evidence instead of aborting. Example: saved { |ledger| ledger.dig('decisions', 'd3', 'answer') } -> "30 秒".
def saved(seconds = 20)
  Timeout.timeout(seconds) { loop { found = yield(registry); return found if found; sleep 0.2 } }
rescue Timeout::Error
  nil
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
  File.write(@task_doc, "# Flow\n\n意图：flow\n\n流程任务。\n\n#{steps.map { |id, name| section.(id, name) }.join("\n")}")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  n = steps.keys.zip(names).to_h { |id, name| [name, "n-root-r001-p001-t001-#{id}"] }
  alpha, bravo, charlie, delta = names.map { |name| n.fetch(name) }
  flow = 'n-i-flow' 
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
  # The old per-step Ns' open questions: Charlie's to the user, Delta's request to Charlie's N.
  decisions = {d1: {source_n: charlie, manager: '', change_id: '', kind: 'user', question: 'Charlie 要不要分页？',
                    options: %w[要 不要], at: 1},
               d2: {source_n: charlie, manager: delta, change_id: '', kind: 'request', question: '契约加一行超时说明', at: 2}}
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: false, managers: {m1: 'M1'}, changes: changes,
                                          decisions: decisions, drafts: drafts}}]}.to_json)
  host_path = ENV.fetch('PATH').split(':').reject { |path| %w[codex claude].any? { |name| File.executable?(File.join(path, name)) } }
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{[bin, *host_path].join(':')}", "TMPDIR=#{@root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
         'GSDV_NMK_CONNECT_TIMEOUT_SECS=6', 'GSDV_NMK_PROVIDER_RETRY_SECS=1']
  launch(env)
  m1 = identity('m1')

  # 0 upgrade: the per-step Ns' work is n-i-flow's now.
  if E2eCases.run?('upgrade-rehome')
    rehomed = until_true('the ledger was not rehomed') do
      nmk = registry
      nmk if %w[c1 c2 c3 c4].all? { |id| nmk.dig('changes', id, 'source_n') == flow } &&
             nmk.dig('decisions', 'd2', 'withdrawal_reason')
    end
    moves = journal.select { |row| row['ev'] == 'n_rehome' }
    nodes = %w[c1 c2 c3 c4].to_h { |id| [id, rehomed.dig('changes', id, 'node')] }
    list = until_true('the user list does not show d1 under N · flow') do
      text = screen
      text if text.include?('N · flow') && text.include?('Charlie 要不要分页？')
    end
    judge('0 upgrade: per-step Ns\' changes, question and notes move to the intent\'s N',
          nodes == {'c1' => alpha, 'c2' => bravo, 'c3' => bravo, 'c4' => bravo} &&
            rehomed.dig('decisions', 'd1', 'answerer') == flow &&
            rehomed.dig('decisions', 'd1', 'withdrawal_reason').nil? &&
            moves.count { |row| row['what'] == 'change' && row['by'] == 'upgrade' && row['to'] == flow } == 4 &&
            moves.any? { |row| row['what'] == 'decision' && row['id'] == 'd1' && row['from'] == charlie && row['to'] == flow } &&
            moves.any? { |row| row['what'] == 'request' && row['id'] == 'd2' && row['withdrawn'] } &&
            list.lines.any? { |line| line.include?('◆') && line.include?('N · flow') },
          ["nodes: #{nodes}", "d1: #{rehomed.dig('decisions', 'd1').slice('answerer', 'withdrawal_reason').to_json}",
           "d2 withdrawn: #{rehomed.dig('decisions', 'd2', 'withdrawal_reason').inspect}",
           "n_rehome rows: #{moves.map { |row| row.slice('what', 'id', 'from', 'to', 'by', 'withdrawn') }.to_json[0, 600]}",
           "workspace row: #{list.lines.find { |line| line.include?('◆') }.to_s.strip}"])
  end

  # 1 started: gsdv started n-i-flow for what it took over (nobody opens it); m1's question reaches it.
  if E2eCases.run?('prepare-acts')
    from = journal.size
    question = cli(m1, 'escalate', 'c1', 'Alpha 的超时取多少？').fetch('decision_id')
    digest = received(flow, question)
    why = 'Alpha 超时定 30 秒，和导出一致'
    reply = in_turn(flow, [*edit_args('aaaaaa', 'Alpha 的行为。', 'Alpha 的行为：超时 30 秒。'), '--why', why])
    spec = spec_rows(from, flow).last
    # The feed row of this commit (the store is saved a moment after the reply).
    feed = saved { |ledger| ledger['doc_changes'].to_a.find { |r| r['commit'] == reply['commit'] } }
    amended = in_turn(flow, ['amend', 'c1', '--invalidates', 'Alpha flow case', 'Alpha 超时定 30 秒'])
    answered = in_turn(flow, ['answer', question, '30 秒'])
    told = received('m1', "answer #{question}")
    # The amendment and the answer as saved.
    recorded = saved do |ledger|
      ledger.dig('changes', 'c1', 'amendments').to_a.any? { |a| a.include?('Alpha 超时定 30 秒') } &&
        ledger.dig('decisions', question, 'answer') == '30 秒'
    end
    judge('1 started: the intent\'s N gsdv started (never opened) acts at once',
          registry.dig('decisions', question, 'answerer') == flow &&
            started(0).include?(flow) && !prepares(0, flow).any? { |r| r['state'] == 'opened' } &&
            digest.start_with?('[NMK prepare]') && !digest.match?(/待发出|输入 done|type done|`done`/) &&
            kind_of(reply) == 'commit' && on_main.include?('Alpha 的行为：超时 30 秒。') &&
            spec && spec['why'] == why && feed && feed['n'] == flow && feed['why'] == why && feed['label'] == 'Alpha' &&
            !feed['read'] && recorded && told,
          ["question to: #{registry.dig('decisions', question, 'answerer')}",
           "prepare rows: #{prepares(0, flow).map { |r| r['state'] }}",
           "digest head: #{digest.lines.first.to_s.strip[0, 110]}",
           "spec edit: #{kind_of(reply)} #{reply.slice('commit', 'node').to_json}; journal spec why: #{spec&.dig('why').inspect}",
           "doc_changes row: #{feed&.slice('id', 'n', 'label', 'why', 'read').to_json}",
           "amend: #{amended.to_json[0, 100]}; c1 amendments #{registry.dig('changes', 'c1', 'amendments')}",
           "answer: #{answered.to_json[0, 100]}; m1 read: #{told.to_s.lines.first.to_s.strip[0, 80]}"])
  end

  # 2 opened: the user opens Bravo's `>_` (the intent's N comes) and says nothing.
  if E2eCases.run?('step-opens-intent-n')
    from = journal.size
    open_node('Bravo')
    f = identity(flow)
    opened = until_true('the user did not open n-i-flow') { prepares(from, flow).find { |r| r['state'] == 'opened' } }
    step_ns = Dir.glob(File.join(@log, '*.json')).map { |path| JSON.parse(File.read(path))['GSDV_AGENT_ID'] rescue nil }
    edited = cli(f, *edit_args('bbbbbb', 'Bravo 的行为。', 'Bravo 的行为（没人说话）。'))
    accepted = cli(f, 'accept', 'c3', '1')
    returned = cli(f, 'return', 'c4', '1', '冒烟二少了表头')
    status = ->(id) { registry.dig('changes', id, 'reviews', 0, 'status') }
    # The store is saved a moment after the drain applied the commands.
    (Timeout.timeout(20) { sleep 0.2 until status.('c3') == 'accepted' && status.('c4').is_a?(Hash) } rescue nil)
    judge('2 opened: a step\'s >_ opens the intent\'s N; silent, it commits, accepts and returns at once',
          opened && (step_ns & n.values).empty? && screen.include?('[F7 Back]') &&
            kind_of(edited) == 'commit' && on_main.include?('Bravo 的行为（没人说话）。') &&
            status.('c3') == 'accepted' && status.('c4').is_a?(Hash) && status.('c4')['returned'] &&
            !accepted.key?('pending'),
          ["opened: #{opened.to_json}", "agents that ever ran: #{step_ns.compact.sort}",
           "spec edit: #{kind_of(edited)}",
           "accept c3: #{accepted.to_json[0, 100]} -> #{status.('c3').inspect}",
           "return c4: #{returned.to_json[0, 100]} -> #{status.('c4').inspect}"])
  end

  # 3 decision: one user decision, three documents, one N, no N↔N message.
  if E2eCases.run?('one-n-decision')
    from = journal.size
    feed_before = registry['doc_changes'].to_a.size
    decided = [
      in_turn(flow, [*edit_args('n-root-r001-p001-t001', '流程任务。', '流程任务：所有导出只给 CSV。'), '--why', '用户：导出只给 CSV']),
      in_turn(flow, [*edit_args('cccccc', 'Charlie 的行为。', 'Charlie 的行为：导出 CSV。'), '--why', '用户：导出只给 CSV']),
      in_turn(flow, [*edit_args('dddddd', 'Delta 的行为。', 'Delta 的行为：导出 CSV。'), '--why', '用户：导出只给 CSV'])
    ]
    # Each commit's feed row (the store is saved a moment after the drain recorded it).
    commits = decided.map { |reply| reply['commit'] }
    rows = until_true('a feed row per commit') do
      found = registry['doc_changes'].to_a.drop(feed_before).select { |row| commits.include?(row['commit']) }
      found if found.map { |row| row['commit'] }.uniq.size == commits.compact.uniq.size && commits.all?
    end
    later = journal.drop(from)
    ops = later.select { |row| row['ev'] == 'cmd' }.map { |row| row.dig('command', 'op') }
    n_mail = later.select { |row| row['ev'] == 'mail' && row['agent'].to_s.start_with?('n-') && row['agent'] != flow }
    judge('3 decision: the intent\'s N writes every affected document itself, no N↔N message',
          decided.all? { |reply| kind_of(reply) == 'commit' } && commits.uniq.size == 3 && rows.all? { |row| row['n'] == flow } &&
            on_main.include?('流程任务：所有导出只给 CSV。') && on_main.include?('Charlie 的行为：导出 CSV。') &&
            on_main.include?('Delta 的行为：导出 CSV。') && (ops & %w[handoff handoff_withdraw request notify start_steps]).empty? &&
            n_mail.empty?,
          ["commits: #{decided.map { |reply| kind_of(reply) }}", "feed rows: #{rows.map { |row| row.slice('n', 'label') }.to_json}",
           "journal cmd ops: #{ops.tally}", "mail to other Ns: #{n_mail.map { |row| row['agent'] }}"])
  end

  # 4 why: a spec write needs one line of at most 120 characters for the feed; N↔N commands are gone.
  if E2eCases.run?('why-required')
    f ||= identity(flow) # set by step-opens-intent-n; alone, the N gsdv started on load
    ok_none, none = nmk(f, *edit_args('bbbbbb', 'Bravo 的边界。', 'Bravo 的边界（没有 why）。'), '--no-why')
    ok_long, long = nmk(f, *edit_args('bbbbbb', 'Bravo 的边界。', 'Bravo 的边界（太长）。'), '--why', '长' * 121)
    removed = [%w[request aaaaaa x], %w[notify x], %w[handoff aaaaaa x], %w[start-steps]].map { |args| nmk(f, *args) }
    judge('4 why: --why is required and short; request / notify / handoff / start-steps are removed',
          !ok_none && none.include?('--why') && !ok_long && long.include?('120') &&
            !on_main.include?('没有 why') && !on_main.include?('太长') &&
            removed.all? { |ok, text| !ok && text.include?('removed') },
          ["without: #{none.to_s[0, 120]}", "121 chars: #{long.to_s[0, 120]}",
           "removed: #{removed.map { |_, text| text.to_s[0, 60] }}"])
  end

  # 5 migrate: the old drafts became upgrade notes, now n-i-flow's.
  if E2eCases.run?('drafts-dropped')
    saved = until_true('the saved store still holds drafts') do
      nmk = JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
      nmk unless nmk.key?('drafts')
    end
    dropped = journal.select { |row| row['ev'] == 'drafts_dropped' }.to_h { |row| [row['agent'], row['drafts']] }
    notes = digests(flow).join("\n")
    judge('5 migrate: old drafts are not run; the intent\'s N reads one upgrade note per old N',
          !saved.key?('drafts') && dropped == {charlie => 1, delta => 1} &&
            notes.include?('- Charlie 想把超时改成 60 秒') && notes.include?('- 回答 d9：只导出 CSV') &&
            !registry.dig('changes', 'c2', 'amendments').to_a.include?('超时改 60 秒'),
          ["drafts_dropped: #{dropped}", "notes: #{notes.scan(/升级说明[^\n]*\n[^\n]*/).map { |s| s[0, 80] }}",
           "c2 amendments (the draft did not run): #{registry.dig('changes', 'c2', 'amendments').inspect}"])
  end

  abort "FAIL rows: #{@failed.join('; ')}" unless @failed.empty?
ensure
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(dir)
end
RUBY
