#!/bin/sh
# Intent fidelity: gsdv, not the LLM, keeps the user's words from growing. TUI at 139x69 on a
# private tmux server, stub providers (nmk_provider.rb), isolated HOME and GSDV_STORE_PATH. The
# workspace repository holds task flow (意图：flow) with steps Alpha (cases 「实测 导出 case」 and
# 「Alpha flow case」) and Bravo; c1 (Alpha) and c2 (Bravo) are open in the ledger; repository
# libcore (nested, origin/HEAD set) has no spec yet. One N per intent: n-i-flow (opened from any
# step row) owns every document of flow and writes all of them; the ledger's per-step changes are
# rehomed to it on load.
#
# Rows (each prints PASS or FAIL with what it saw; the script exits 1 if any row failed, so a run
# against an older binary shows that binary's behavior row by row):
# 1 fact      m1 dispatches c1 to a new K. The user opens Alpha and tells flow's N 「测试机用 lab-a」; the
#             N runs `fact "测试机：lab-a" --scope <task>`: gsdv writes 「- 测试机：lab-a」 under a new 「## 测试环境」 in
#             the task's introduction on main, and k1 reads 「[约定更新] … 测试机：lab-a」 at once;
#             c1 stays on plan 0 (no amend). `fact "测试机：lab-b"` replaces that line (same key),
#             the reply names the old line and k1 reads 「（取代 测试机：lab-a）」; a fact without an
#             environment word lands under 「## 约定」. A `spec edit` that writes a
#             「## 测试环境」 itself is refused naming `nmk fact`.
# 2 edit-note flow's N edits Alpha's step while k1 develops c1: the reply's note says the edit does
#             not interrupt k1 and 「K 会在下次派工读到」, names `--invalidates`, and no longer
#             pushes 「要 K 按它做就发 amend」. m1's redispatch of plan 0 records the edit's commit
#             as the plan's spec.
# 3 amend     `amend c1 TEXT` without --invalidates is refused naming --invalidates; one naming a
#             case the step lacks is refused listing the step's cases; `--invalidates "实测 导出
#             case"` opens plan 1 and m1 reads 「作废：实测 导出 case」.
# 4 drop      flow's N `spec drop bbbbbb --why …` deletes the step on main in one commit and gsdv
#             cancels c2 through the cancel path (by that N, the user's words in the reason).
# 7 scope     (right after 1) `fact … --scope repo` and a fact without --scope are refused;
#             `fact "测试机：lab2" --scope aaaaaa` lands in Alpha's step (`### 测试环境` in the
#             step body, the task's lab-b stays) and k1 reads it; `fact "测试机：lab1" --scope
#             <project>` lands in the project root but is not sent to k1 (reply `overridden` names
#             c1 and the step's line), and k1's `show c1` lists 测试机：lab2 (not lab1, not the
#             task's lab-b) under `standing`.
# 5 scaffold  flow's N adds a step to libcore with `--coord <workspace>#p001/t001`: one commit on
#             libcore's main writes an empty root and project and a task holding only
#             「意图：flow」 and `## References` `[1] <workspace>/<coordination task file> — <title>`,
#             with the step before it; no 「见 …」 sentence. The same N then lists the new step in
#             the coordination task's References, and `gsdv spec graph` shows that edge, no node
#             referenced twice, no reference from libcore back, no lint and no unresolved entry.
# 6 feed      Every row of the document change feed carries the size against the user's words
#             (ledger `growth`): the first fact row said = the characters the user typed to
#             Alpha, added > 0, steps 0; the drop row steps -1, the scaffold row steps 1.
# 8 vanished  m1 dispatches c3 (Charlie) to a K of its own and asks flow's N a question on it; a
#             plain commit on main (not `spec drop`, no gsdv command) deletes Charlie from the task.
#             The next load (the user opens a node and goes back) cancels c3 by flow's N (reason
#             「step 已从规格中删除」): its K is told to stop and its tree goes, the question is
#             withdrawn (「c3 已取消」), and flow's N reads 「[NMK] c3 的 step 已从规格中删除」. c1, whose
#             step is still there, stays open on k1 and k1 hears of no cancel.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one scene per run):
# fact-scope (rows 1 + 7: 7 checks the task line 1 wrote), edit-note (2), amend-invalidates (3),
# drop-step (4), scaffold-repo (5), change-feed (6: runs fact-scope, drop-step, scaffold-repo first),
# vanished-step (8).
# Example: sh tests/e2e/third_party/nmk_fidelity.sh [gsdv binary]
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
  'fact-scope' => "rows 1+7: nmk fact writes / replaces the 测试环境 line on main, k1 reads it at once, no new plan; --scope names the node, a step's line overrides the project",
  'edit-note' => "row 2: a spec edit while k1 develops says the K reads it at the next dispatch (--invalidates), no amend push; the redispatch takes the edit's commit",
  'amend-invalidates' => 'row 3: amend without --invalidates or with an unknown case is refused; a named case opens plan 1',
  'drop-step' => 'row 4: spec drop deletes the step on main in one commit and cancels its change',
  'scaffold-repo' => 'row 5: add-step --coord into a repo without a spec scaffolds root, project and a task citing the coordination task; spec graph clean',
  'change-feed' => 'row 6 (runs fact-scope, drop-step, scaffold-repo first): feed rows carry growth (said, added, steps) in the ledger',
  'vanished-step' => 'row 8: a step deleted by a plain commit on main cancels its open change on the next load (K stopped, question withdrawn, N told); c1 untouched',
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

# Record one row's verdict with its evidence. Example: judge('1 fact', ok, ['reply: …']).
def judge(row, ok, evidence)
  @failed << row unless ok
  puts "#{ok ? 'PASS' : 'FAIL'} #{row}"
  evidence.each { |line| puts "  #{line}" }
end

# The private ledger. Example: registry['changes']['c1'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Fixture file prefix of an agent. Example: prefix('m1') + '.json'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# Fixture-recorded scope of a running agent. Example: identity('m1') -> its env.
def identity(id)
  path = prefix(id) + '.json'
  until_true("provider #{id} did not start") { JSON.parse(File.read(path)) if File.size?(path) }
end

# Journal rows of this workspace. Example: journal.select { |row| row['ev'] == 'spec' }.
def journal
  path = Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).first
  path ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Digests an agent received, one per provider handoff.
def digests(id)
  path = prefix(id) + '.messages'
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Wait for a digest containing every text. Example: received('k1', '[约定更新]', 'lab-a').
def received(id, *texts)
  until_true("#{id} never received #{texts.inspect}; got #{digests(id).map { |d| d[0, 160] }.inspect}") do
    digests(id).find { |digest| texts.all? { |text| digest.include?(text) } }
  end
end

# Run `gsdv nmk` as an agent and return [ok, reply]. Example: nmk(m1, 'show').
def nmk(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  [status.success?, status.success? ? JSON.parse(out) : err.strip]
end

# `nmk` that must succeed. Example: cli(m1, 'dispatch', 'c1', 'x', '--plan', '0', '--new').
def cli(scope, *args)
  ok, reply = nmk(scope, *args)
  abort "FAIL nmk #{args.join(' ')} as #{scope['GSDV_AGENT_ID']}: #{reply}" unless ok
  reply
end

# A temporary fragment file. Example: fragment('新正文') -> "/tmp/…/frag-3.md".
def fragment(text)
  @fragments += 1
  path = File.join(@root, "frag-#{@fragments}.md")
  File.write(path, text)
  path
end

# Run git in a directory as the user would. Example: git(@workspace, 'status').
def git(dir, *args)
  out, err, status = Open3.capture3({ 'HOME' => @home }, 'git', *args, chdir: dir)
  abort "FAIL git #{args.join(' ')}: #{err}" unless status.success?
  out
end

# Files one spec write's own commit changed, nil unless that commit is on main (gsdv may commit
# beside it, so this does not count main's commits). Example: own_commit(libcore, made['commit'])
# -> ["gsdv-spec/r001.root.md", …].
def own_commit(dir, commit)
  return nil if commit.to_s.empty?
  _, _, on = Open3.capture3({ 'HOME' => @home }, 'git', 'merge-base', '--is-ancestor', commit, 'main', chdir: dir)
  return nil unless on.success?
  git(dir, 'diff-tree', '--root', '--no-commit-id', '--name-only', '-r', commit).split
end

# The task document on the spec branch (main). Example: on_main.include?('测试机：lab-a').
def on_main
  git(@workspace, 'show', "main:#{@task_doc.delete_prefix(@workspace + '/')}")
end

# Commit `text` as the task document straight onto main the way the user's own git does, with no
# gsdv command; gsdv's spec commits move main without the workspace's working tree, so the commit
# is built from main itself (a private index), not from that tree.
# Example: plain_commit(text without Charlie, 'Charlie 不做了') -> "4f2a…" (main moved to it).
def plain_commit(text, message)
  env = { 'HOME' => @home, 'GIT_INDEX_FILE' => File.join(@root, 'plain.index') }
  run = lambda do |*args, input: ''|
    out, err, status = Open3.capture3(env, 'git', *args, chdir: @workspace, stdin_data: input)
    abort "FAIL git #{args.join(' ')}: #{err}" unless status.success?
    out.strip
  end
  old = run.('rev-parse', 'main')
  run.('read-tree', old)
  blob = run.('hash-object', '-w', '--stdin', input: text)
  run.('update-index', '--cacheinfo', "100644,#{blob},#{@task_doc.delete_prefix(@workspace + '/')}")
  commit = run.('commit-tree', run.('write-tree'), '-p', old, '-m', message)
  run.('update-ref', 'refs/heads/main', commit, old)
  commit
end

# Leave an open terminal for the tree. Example: back -> the tree shows Alpha and Bravo.
def back
  tmux('send-keys', '-t', @pane, screen.include?('Typing is paused') ? 'Escape' : 'F7') if screen.include?('[F7 Back]')
  until_true('the terminal did not close') { !screen.include?('[F7 Back]') }
end

# Open a node's Agent like the user: click the `>_` after its name; wait for its terminal.
# Example: open_node('Alpha').
def open_node(label)
  back
  pattern = /#{Regexp.escape(label)}[^│]*>_/
  frame = until_true("no >_ for #{label}") { text = screen; text if text.match?(pattern) }
  row = frame.lines.index { |line| line.match?(pattern) }
  line = frame.lines[row]
  x = column(line, '>_', line.index(label))
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x + 1};#{row + 1}M\e[<0;#{x + 1};#{row + 1}m")
  until_true("#{label}'s terminal did not open") { screen.include?('[F7 Back]') }
end

# Terminal columns before `text` in `line` (wide characters take two). Example: column('中a', 'a') -> 2.
def column(line, text, from = 0)
  line[0, line.index(text, from)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# Characters of `text` that are not whitespace, as gsdv counts the user's words.
def chars(text)
  text.gsub(/\s+/, '').length
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@socket = "gsdv-nmk-fidelity-#{Process.pid}"
@pane = 'fi:0.0'
@failed = []
@fragments = 0
dir = Dir.mktmpdir('nmk-fidelity', '/tmp')
begin
  @root = File.realpath(dir)
  @workspace = File.join(@root, 'shop')
  @log = File.join(@root, 'providers')
  @store = File.join(@root, 'store', 'store.json')
  @home = File.join(@root, 'home')
  @binary = File.join(@root, 'gsdv')
  bin = File.join(@root, 'bin')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  @task_doc = project + '/t001.task-flow.md'
  libcore = File.join(@workspace, 'libcore')
  FileUtils.mkdir_p([project, libcore, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = NMK Fixture\n\temail = nmk@example.test\n")
  File.write(@workspace + '/.gitignore', "libcore/\n")
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n")
  File.write(project + '/root.md', "# Desktop\n")
  File.write(@task_doc, <<~MD)
    # Flow

    意图：flow

    流程任务。

    ## [ ]aaaaaa Alpha

    Alpha 的行为。

    ### 需要验证如下
    #### 实测 导出 case {#ca01}
    导出一次，文件内容和列表一致。
    #### Alpha flow case {#ca02}
    走一遍 Alpha。

    ## [ ]bbbbbb Bravo

    Bravo 的行为。

    ### 需要验证如下
    #### Bravo flow case {#cb01}
    走一遍 Bravo。

    ## [ ]cccccc Charlie

    Charlie 的行为（手写的文档，case 还没有 ID）。

    ### 需要验证如下
    #### Charlie flow case
    走一遍 Charlie。
  MD
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  # libcore: no spec; its default branch comes from origin/HEAD (a local bare remote).
  File.write(File.join(libcore, 'README.md'), "core\n")
  git(libcore, 'init', '-q', '-b', 'main')
  git(libcore, 'add', '-A')
  git(libcore, 'commit', '-q', '-m', 'base')
  origin = File.join(@root, 'libcore-origin.git')
  git(@root, 'init', '-q', '--bare', origin)
  git(libcore, 'remote', 'add', 'origin', origin)
  git(libcore, 'push', '-q', 'origin', 'main')
  git(libcore, 'remote', 'set-head', 'origin', 'main')
  task = 'n-root-r001-p001-t001'
  # The ledger an older gsdv wrote: one N per step, rehomed to flow's N on load.
  alpha = "#{task}-aaaaaa"
  bravo = "#{task}-bbbbbb"
  charlie = "#{task}-cccccc"
  dev = ->(source, text) { {source_n: source, manager: 'm1', intent: 'flow', kind: 'development', text: text, workers: [], results: {}} }
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'chinese', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex',
                                    nmk: {enabled: true, managers: {m1: 'flow'}, intents: {flow: 'm1'},
                                          changes: {c1: dev.(alpha, 'Alpha 导出'), c2: dev.(bravo, 'Bravo 行为'), c3: dev.(charlie, 'Charlie 行为')}}}]}.to_json)
  host_path = ENV.fetch('PATH').split(':').reject { |path| %w[codex claude].any? { |name| File.executable?(File.join(path, name)) } }
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{[bin, *host_path].join(':')}", "TMPDIR=#{@root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
         'GSDV_NMK_CONNECT_TIMEOUT_SECS=6', 'GSDV_NMK_PROVIDER_RETRY_SECS=1']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '139', '-y', '69', '-c', @workspace, '-s', 'fi', "exec #{command}")
  until_true('gsdv did not draw') { screen.include?('[Ctrl+Q]') }
  # Under load the tree loads late: open the NMK view and expand until Bravo shows.
  until_true('the tree does not list Bravo', 120) do
    text = screen
    if !text.include?('◆ 工作区')
      tmux('send-keys', '-t', @pane, 'F8')
      sleep 1.5
    elsif !text.include?('Bravo')
      tmux('send-keys', '-t', @pane, 'Home')
      tmux('send-keys', '-t', @pane, 'Right')
      sleep 0.5
    end
    screen.include?('Bravo')
  end
  m1 = identity('m1')

  # change-feed reads the feed rows of fact-scope, drop-step and scaffold-repo: it runs them first.
  feed = E2eCases.run?('change-feed')
  # 1 fact: k1 works on c1; the user opens Alpha and says one line to flow's N, which records it as a fact.
  # (Every case works with this k1, flow's N `a` and the user's line `said`.)
  dispatched = cli(m1, 'dispatch', 'c1', '实现 Alpha 导出', '--plan', '0')
  k1 = dispatched.fetch('worker_id')
  received(k1, 'c1 plan 0')
  open_node('Alpha')
  flow = 'n-i-flow'
  a = identity(flow)
  said = '测试机用 lab-a 就行'
  tmux('send-keys', '-l', '-t', @pane, said)
  tmux('send-keys', '-t', @pane, 'Enter')
  sleep 1
  if E2eCases.run?('fact-scope') || feed
    first = cli(a, 'fact', '测试机：lab-a', '--scope', task)
    doc_a = until_true('the fact is not on main') { text = on_main; text if text.include?('测试机：lab-a') }
    intro_a = doc_a[0, doc_a.index('## [ ]aaaaaa')]
    got_a = received(k1, '[约定更新]', '测试机：lab-a')
    second = cli(a, 'fact', '测试机：lab-b', '--scope', task)
    doc_b = until_true('lab-b is not on main') { text = on_main; text if text.include?('测试机：lab-b') }
    got_b = received(k1, '测试机：lab-b（取代 测试机：lab-a）')
    # A line without the key supersedes nothing: the reply shows what stays and how to name it.
    loose = cli(a, 'fact', '测试机改用 lab-d', '--scope', task)
    rule = cli(a, 'fact', '删除前不用再问用户', '--scope', task)
    doc_c = until_true('the rule is not on main') { text = on_main; text if text.include?('删除前不用再问用户') }
    ok_own, own = nmk(a, 'spec', 'edit', 'aaaaaa', '--old-file', fragment('Alpha 的行为。'),
                      '--new-file', fragment("Alpha 的行为。\n\n## 测试环境\n- 测试机：lab-c"), '--why', '自己写测试机')
    c1 = registry.dig('changes', 'c1')
    judge('1 fact: gsdv writes and replaces the line, k1 reads it at once, no new plan',
          intro_a.include?("## 测试环境\n- 测试机：lab-a\n") && first['delivered_to'] == ["c1→#{k1}"] &&
            got_a && second['replaces'] == '测试机：lab-a' && doc_b.scan('测试机：').size == 1 && loose['replaces'].nil? && loose['kept'] == ['测试机：lab-b'] && loose['hint'].to_s.include?('冒号前') &&
            doc_b[0, doc_b.index('## [ ]aaaaaa')].include?('- 测试机：lab-b') && got_b &&
            doc_c.match?(/## 约定\n- 删除前不用再问用户\n/) && rule['replaces'].nil? &&
            c1['amendments'].to_a.empty? && !ok_own && own.include?('nmk fact') && !on_main.include?('lab-c'),
          ["intro after the first fact: #{intro_a.lines.drop(2).join.inspect}",
           "first reply: #{first.slice('node', 'commit', 'delivered_to', 'fidelity').to_json}",
           "k1 read: #{got_a.lines.grep(/约定更新/).first.to_s.strip}",
           "second reply replaces #{second['replaces'].inspect}; k1 read: #{got_b.lines.grep(/取代/).first.to_s.strip}",
           "rule section: #{doc_c[/## 约定\n[^\n]*/].inspect}; a line without the key: kept #{loose['kept'].inspect}, hint #{loose['hint'].to_s[0, 40]}",
           "c1 amendments #{c1['amendments'].inspect} (plan 0 kept)",
           "spec edit writing ## 测试环境: #{own.to_s[0, 110]}"])

    # 7 scope: the node the N names, never the repository root; a step's line wins.
    ok_repo, repo_err = nmk(a, 'fact', '测试机：lab9', '--scope', 'repo')
    ok_none, none_err = nmk(a, 'fact', '测试机：lab8')
    step_fact = cli(a, 'fact', '测试机：lab2', '--scope', 'aaaaaa')
    doc_s = until_true('the step fact is not on main') { text = on_main; text if text.include?('测试机：lab2') }
    alpha_body = doc_s[doc_s.index('## [ ]aaaaaa')...doc_s.index('## [ ]bbbbbb')]
    got_s = received(k1, '[约定更新]', '测试机：lab2')
    wide = cli(a, 'fact', '测试机：lab1', '--scope', "#{File.basename(@workspace)}#p001")
    project_doc = until_true('the project fact is not on main') do
      text = git(@workspace, 'show', 'main:gsdv-spec/ps/p001.desktop/root.md')
      text if text.include?('测试机：lab1')
    end
    # The step's 测试机 holds for c1: k1 is not told about lab1, and its show lists only lab2.
    # The fact replies wait for the load that has their commit, so one show reads both.
    ok_show, shown = nmk(identity(k1), 'show', 'c1')
    held = ok_show ? shown.dig('standing', '测试环境').to_a : ["show failed: #{shown}"]
    sleep 1
    judge('7 scope: a fact names its node (none and repo refused), the step overrides the project for k1',
          !ok_repo && repo_err.include?('--scope repo') && !on_main.include?('lab9') &&
            !ok_none && none_err.include?('--scope NODE') && !on_main.include?('lab8') &&
            alpha_body.include?("### 测试环境\n- 测试机：lab2\n") && doc_s[0, doc_s.index('## [ ]aaaaaa')].include?('测试机：lab-b') &&
            step_fact['delivered_to'] == ["c1→#{k1}"] && got_s &&
            project_doc.include?("## 测试环境\n- 测试机：lab1\n") && wide['delivered_to'] == [] &&
            wide['overridden'].to_a.any? { |line| line.start_with?('c1') && line.include?('测试机：lab2') } &&
            digests(k1).none? { |digest| digest.include?('测试机：lab1') } &&
            held.include?('- 测试机：lab2') && held.none? { |line| line.include?('lab1') || line.include?('lab-b') },
          ["--scope repo: #{repo_err.to_s[0, 90]}", "no --scope: #{none_err.to_s[0, 90]}",
           "Alpha body: #{alpha_body.inspect[0, 160]}",
           "step fact reply: #{step_fact.slice('node', 'delivered_to').to_json}; k1 read: #{got_s.lines.grep(/约定更新/).first.to_s.strip}",
           "project fact reply: #{wide.slice('node', 'delivered_to', 'overridden').to_json}",
           "k1 show standing 测试环境: #{held.inspect}"])
  end

  if E2eCases.run?('edit-note')
    # 2 edit-note: flow's N edits Alpha's step while k1 develops c1.
    edited = cli(a, 'spec', 'edit', 'aaaaaa', '--old-file', fragment('Alpha 的行为。'),
                 '--new-file', fragment('Alpha 的行为：导出带表头。'), '--why', '导出带表头')
    note = edited['note'].to_s
    cli(m1, 'dispatch', 'c1', '继续 Alpha 导出', '--plan', '0')
    snapshot = until_true('plan 0 did not take the edit') do
      commit = registry.dig('changes', 'c1', 'plan_specs', '0', 'commit')
      commit if commit == edited['commit']
    end
    judge('2 edit-note: the reply no longer pushes amend; the next dispatch reads the edit',
          note.include?('c1（') && note.include?('K 会在下次派工读到') && note.include?('--invalidates') &&
            !note.include?('要 K 按') && !note.include?("amend c1 TEXT`（开启新 plan") && snapshot == edited['commit'],
          ["note: #{note}", "plan 0 spec after the redispatch: #{snapshot} (edit #{edited['commit']})"])
  end

  if E2eCases.run?('amend-invalidates')
    # 3 amend: only with a case it voids.
    ok_bare, bare = nmk(a, 'amend', 'c1', '导出改成 CSV')
    ok_wrong, wrong = nmk(a, 'amend', 'c1', '--invalidates', '不存在 case', '导出改成 CSV')
    amended = cli(a, 'amend', 'c1', '--invalidates', '实测 导出 case', '导出改成 CSV')
    told = received('m1', 'amend c1 plan 1', '作废：实测 导出 case')
    # A heading written by hand without its ID is still a case an amend can name.
    hand = cli(a, 'amend', 'c3', '--invalidates', 'Charlie flow case', 'Charlie 改了')
    judge('3 amend: refused without --invalidates or with an unknown case; a named case opens plan 1',
          !ok_bare && bare.include?('--invalidates') && !ok_wrong && wrong.include?('没有 case「不存在 case」') &&
            wrong.include?('实测 导出 case') && amended['plan'] == 1 && amended['invalidates'] == ['实测 导出 case'] &&
            registry.dig('changes', 'c1', 'amendments').to_a.first.to_s.start_with?('作废：实测 导出 case') && told && hand['plan'] == 1 && hand['invalidates'] == ['Charlie flow case'],
          ["without: #{bare.to_s[0, 120]}", "unknown case: #{wrong.to_s[0, 120]}",
           "with: #{amended.to_json}", "case without an ID: #{hand.to_json}", "m1 read: #{told.lines.first(3).map(&:strip).join(' / ')}"])
  end

  if E2eCases.run?('drop-step') || feed
    # 4 drop: one action by flow's N removes Bravo and cancels c2.
    dropped = cli(a, 'spec', 'drop', 'bbbbbb', '--why', '用户：Bravo 不做了')
    c2 = until_true('c2 not cancelled') { change = registry.dig('changes', 'c2'); change if change['cancelled'] }
    judge('4 drop: flow\'s N drops a step; gsdv deletes it and cancels its change',
          !on_main.include?('## [ ]bbbbbb') && on_main.include?('## [ ]aaaaaa') &&
            own_commit(@workspace, dropped['commit']) == [@task_doc.delete_prefix(@workspace + '/')] &&
            c2['cancelled']['by'] == flow && c2['cancelled']['reason'].include?('用户：Bravo 不做了') &&
            dropped['cancelled'].to_a.any? { |c| c['change_id'] == 'c2' },
          ["N reply: #{dropped.slice('commit', 'cancelled').to_json[0, 200]}",
           "c2 cancelled: #{c2['cancelled'].to_json}"])
  end

  if E2eCases.run?('scaffold-repo') || feed
    # 5 scaffold: flow's N writes only the step; gsdv writes libcore's root, project and task.
    ws = a
    coord = "#{File.basename(@workspace)}#p001/t001"
    made = cli(ws, 'spec', 'add-step', 'libcore', '--coord', coord, '--title', '核心对账',
               '--file', fragment("对账模块原样搬到 core。\n\n### 需要验证如下\n#### 对账结果一致 case\n旧数据跑一遍对账，结果和搬之前一致。\n"),
               '--why', '对账搬进 libcore')
    files = git(libcore, 'ls-tree', '-r', '--name-only', 'main', 'gsdv-spec').split
    texts = files.to_h { |path| [path, git(libcore, 'show', "main:#{path}")] }
    task_file = files.find { |path| path.end_with?('.task-flow.md') }
    task_text = texts[task_file].to_s
    cite = "## References\n[1] #{File.basename(@workspace)}/#{@task_doc.delete_prefix(@workspace + '/')} — "
    # The coordination task lists the new step (its N's edit); the scaffold task only cites it.
    step = made['spec_id'].to_s.split('/').last
    listed = nmk(a, 'spec', 'edit', coord, '--old-file', fragment(''),
                 '--new-file', fragment("## References\n[1] libcore##{step} — 核心对账\n"), '--why', '协同 libcore 的对账')
    graph_out, graph_err, = Open3.capture3({ 'HOME' => @home, 'GSDV_WORKSPACE_DIR' => @workspace, 'GSDV_STORE_PATH' => @store },
                                           @binary, 'spec', 'graph')
    graph = (JSON.parse(graph_out) rescue { 'error' => graph_err })
    coord_edge = graph['edges'].to_a.any? { |e| e['kind'] == 'ref' && e['from'] == coord && e['to'].to_s.end_with?(step) }
    contended = graph['nodes'].to_a.select { |n| n['in_refs'].to_i > 1 }.map { |n| n['id'] }
    back_refs = graph['edges'].to_a.select { |e| e['kind'] == 'ref' && e['from'].to_s.start_with?('libcore#') }
    judge('5 scaffold: one commit writes an empty root and project and a task citing the coordination task in References, then the step; spec graph stays clean',
          own_commit(libcore, made['commit']).to_a.sort == files.sort && files.size == 3 &&
            (files - [task_file]).all? { |path| texts[path].strip.empty? } &&
            texts.values.none? { |text| text.include?('见 ') } &&
            task_text.start_with?("意图：flow\n") && task_text.include?(cite) && task_text.include?('核心对账') &&
            task_text.index('核心对账') < task_text.index('## References') &&
            made['created'].to_a.size == 4 && made['spec_id'].to_s.start_with?('libcore#') &&
            listed[0] && coord_edge && contended.empty? && back_refs.empty? &&
            graph['lints'].to_a.empty? && graph['problems'].to_a.empty?,
          ["files: #{files.inspect}", "task file: #{task_text.inspect[0, 260]}",
           "root/project: #{(files - [task_file]).map { |path| texts[path].inspect }.join(', ')}",
           "reply: #{made.slice('spec_id', 'created', 'fidelity').to_json}",
           "coordination task lists the step: #{listed[0]} #{listed[1].to_s[0, 80] unless listed[0]}; edge #{coord_edge}",
           "spec graph: in_refs > 1 #{contended.inspect}, refs from libcore #{back_refs.inspect}, lints #{graph['lints'].inspect}, problems #{graph['problems'].inspect}"])
  end

  if E2eCases.run?('change-feed')
    # 6 feed: the size against the user's words, in the ledger.
    feed = registry['doc_changes'].to_a
    first_row = feed.find { |row| row['why'] == '测试机：lab-a' }
    drop_row = feed.find { |row| row['why'] == '用户：Bravo 不做了' }
    scaffold_row = feed.find { |row| row['why'] == '对账搬进 libcore' }
    expected = chars(said)
    judge('6 feed: each row carries its growth against the user\'s words',
          first_row && first_row.dig('growth', 'said') == expected && first_row.dig('growth', 'added').to_i.positive? &&
            first_row.dig('growth', 'steps') == 0 && drop_row && drop_row.dig('growth', 'steps') == -1 &&
            scaffold_row && scaffold_row.dig('growth', 'steps') == 1,
          ["fact row growth: #{first_row&.dig('growth').to_json} (the user typed #{expected} characters)",
           "drop row growth: #{drop_row&.dig('growth').to_json}; scaffold row growth: #{scaffold_row&.dig('growth').to_json}"])
  end

  if E2eCases.run?('vanished-step')
    # 8 vanished: c3 (Charlie) has its own K and a question for flow's N, then a plain commit
    # deletes Charlie; c1 (Alpha) keeps going on k1.
    plan = registry.dig('changes', 'c3', 'amendments').to_a.size
    k3 = cli(m1, 'dispatch', 'c3', '实现 Charlie', '--plan', plan.to_s).fetch('worker_id')
    received(k3, "c3 plan #{plan}")
    until_true("#{k3} has no tree") { registry.dig('worktrees', k3, 'change') == 'c3' }
    asked = cli(m1, 'escalate', 'c3', 'Charlie 的列顺序？').fetch('decision_id')
    k1_seen = digests(k1).size
    doc = on_main
    plain_commit(doc[0, doc.index('## [ ]cccccc Charlie')].rstrip + "\n", 'Charlie 不做了')
    # gsdv stats the spec branch refs when the view changes: the user opens a node and goes back.
    open_node('Alpha')
    back
    c3 = until_true('c3 not cancelled after the plain commit') { change = registry.dig('changes', 'c3'); change if change['cancelled'] }
    note = received(flow, '[NMK] c3 的 step 已从规格中删除')
    until_true("#{k3} tree not released") { registry.dig('worktrees', k3).nil? }
    stop = journal.find { |row| row['ev'] == 'mail' && row['agent'] == k3 && row['head'].to_s.include?('c3 已取消：step 已从规格中删除') }
    sleep 1
    c1 = registry.dig('changes', 'c1')
    judge('8 vanished: a step deleted by a plain commit cancels its change like spec drop; c1 untouched',
          !on_main.include?('## [ ]cccccc') && c3.dig('cancelled', 'by') == flow &&
            c3.dig('cancelled', 'reason') == 'step 已从规格中删除' && !stop.nil? &&
            registry.dig('decisions', asked, 'withdrawal_reason') == 'c3 已取消' && !note.nil? &&
            c1['cancelled'].nil? && registry.dig('worktrees', k1, 'change') == 'c1' &&
            digests(k1).drop(k1_seen).none? { |digest| digest.include?('已取消') },
          ["c3 cancelled: #{c3['cancelled'].to_json}", "#{k3} mail: #{stop.to_json[0, 200]}",
           "#{asked}: withdrawal #{registry.dig('decisions', asked, 'withdrawal_reason').inspect}",
           "#{flow} read: #{note.to_s.lines.grep(/c3 的 step/).first.to_s.strip}",
           "c1 cancelled #{c1['cancelled'].inspect}, #{k1} tree on #{registry.dig('worktrees', k1, 'change').inspect}"])
  end

  abort "FAIL rows: #{@failed.join('; ')}" unless @failed.empty?
ensure
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(dir)
end
RUBY
