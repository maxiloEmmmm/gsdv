#!/bin/sh
# Drive the multi-repo NMK roles in a private tmux server: the workspace node row above the
# Repo level and its aggregate, coordination badges, the workspace N (notify refused as removed;
# its spec edit of a node with an intent hands that node to the intent's N: a takeover note,
# delivered once, then gone, no mark on the tree), report to a repository without an intent (it
# reaches the workspace N), and a single M (no scheduler menus left). O-56: a long task title
# next to its blocked mark keeps at least 10 cells in a narrow Task column.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; all share one TUI
# session): workspace-row, no-scheduler-menus, workspace-aggregate, workspace-n-takeover (the
# workspace N's edit and the intent N's takeover delivery are one sequence), long-title-blocked,
# report-to-repo.
# Example: tui_nmk_workspace.sh target/debug/gsdv [/tmp/screens]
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
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require 'digest'
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'workspace-row' => 'one workspace row right above the Repo level; the coordination task shows 协同 1/2',
  'no-scheduler-menus' => 'canvas and node menus offer no New / Assign / Delete scheduler entries (one M)',
  'workspace-aggregate' => 'opening the workspace node lists repo steps, open changes, blocks, default branches and the coordination node',
  'workspace-n-takeover' => 'workspace N: notify refused as removed; its spec edit of an intent task hands it to that N, takeover delivered once, no tree mark',
  'long-title-blocked' => 'O-56: a long task title keeps 10 cells next to its blocked mark in a narrow Task column',
  'report-to-repo' => "M's report to a repository without an intent reaches the workspace N, naming the node",
})

# Run only against the private tmux server. Example: capture the pane.
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Poll until the block returns a value. Example: wait for the workspace row.
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  abort "timed out: #{label}\n#{screen}"
end

# East Asian Wide/Fullwidth code points take two terminal cells.
WIDE = /[ᄀ-ᅟ⺀-〾ぁ-㏿㐀-䶿一-鿿ꀀ-꓏가-힣豈-﫿︐-︙︰-﹫！-｠￠-￦]/

# Terminal cells a string occupies. Example: cells('工作区') -> 6.
def cells(text)
  text.each_char.sum { |ch| ch.match?(/\p{Mn}/) ? 0 : ch.match?(WIDE) ? 2 : 1 }
end

# Cell of a visible label, 1-based, on the first (or last) line holding it.
# Example: at('◆ 工作区') -> [2, 1].
def at(label, dx = 1, last: false)
  frame = until_true("missing #{label}") { text = screen; text if text.include?(label) }
  lines = frame.lines
  row = last ? lines.rindex { |line| line.include?(label) } : lines.index { |line| line.include?(label) }
  [cells(lines[row].split(label, 2).first) + 1 + dx, row + 1]
end

# One SGR press and release at the same cell. Example: click(10, 3, 2) is a right click.
def click(x, y, button)
  tmux('send-keys', '-l', '-t', 'ws:0.0', "\e[<#{button};#{x};#{y}M\e[<#{button};#{x};#{y}m")
end

# Read the private ledger. Example: registry['managers'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Journal rows of the workspace. Example: rows of ev manager_deleted.
def journal
  Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'events.jsonl')).flat_map do |path|
    File.readlines(path).map { |line| JSON.parse(line) }
  end
end

# Run `gsdv nmk ARGS` as a running agent; returns [ok, parsed or stderr].
# Example: invoke('n-ws', 'show') -> [true, {...}].
def invoke(agent, *args)
  path = File.join(@providers, Digest::SHA256.hexdigest(agent) + '.json')
  scope = JSON.parse(until_true("#{agent} did not start") { File.size?(path) && File.read(path) })
  scope = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(scope, @binary, 'nmk', *NmkWhy.args(args))
  status.success? ? [true, JSON.parse(out)] : [false, err]
end

# Save the screen for review. Example: capture('tui-workspace-row').
def capture(name)
  return unless @images
  File.write(File.join(@images, "#{name}.txt"), screen)
end

# Commit everything in a fixture repository with a local identity. Example: commit('/w/svc-b').
def commit(dir)
  [%w[init -q -b main], %w[config user.name NMK-Fixture], %w[config user.email nmk@example.test],
   %w[add -A], %w[commit -qm base]].each do |args|
    _, err, ok = Open3.capture3('git', '-C', dir, *args)
    abort "fixture git #{args.first} in #{dir}: #{err}" unless ok.success?
  end
end

# Open the workspace node and wait until its aggregate lists every repository (the repository
# scan is done). Example: open_workspace('◆ 工作区 orbitws') -> the screen text with 协同项 / 无 spec.
def open_workspace(row)
  x, y = at(row)
  click(x, y, 0)
  until_true('workspace aggregate') do
    text = screen
    text if text.include?('协同项') && text.include?('无 spec') && text.include?('svc-b')
  end
end

@binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = ARGV[1]
FileUtils.mkdir_p(@images) if @images
fixture = File.realpath('tests/e2e/fixtures/nmk_provider.rb')
@socket = "gsdv-nmk-ws-#{Process.pid}"
@pane = 'ws:0.0'
dir = Dir.mktmpdir('nmk-ws', '/tmp')
begin
  tmp = File.realpath(dir)
  workspace = File.join(tmp, 'orbitws')
  @store = File.join(tmp, 'store', 'store.json')
  @providers = File.join(tmp, 'providers')
  bin = File.join(tmp, 'bin')
  FileUtils.mkdir_p([workspace, @providers, File.dirname(@store), tmp + '/home', bin])
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  # svc-b: a nested repository with two steps; svc-c: a repository without spec.
  svc_b = File.join(workspace, 'svc-b')
  FileUtils.mkdir_p(File.join(svc_b, 'gsdv-spec', 'ps', 'p002.api'))
  File.write(File.join(svc_b, 'gsdv-spec', 'r002.root.md'), "# Service B\n")
  File.write(File.join(svc_b, 'gsdv-spec', 'ps', 'p002.api', 'root.md'), "# API\n")
  File.write(File.join(svc_b, 'gsdv-spec', 'ps', 'p002.api', 't002.task-del.md'),
             "# Delete\n\n## [x]bbbbbb Delete API\nDone.\n\n## [ ]eeeeee Delete UI\nOpen.\n")
  commit(svc_b)
  svc_c = File.join(workspace, 'svc-c')
  FileUtils.mkdir_p(svc_c)
  File.write(File.join(svc_c, 'README.md'), "c\n")
  commit(svc_c)
  # The workspace's own repo: a coordination task listing a ticked step of svc-b and an open
  # step of its own second task (which waits for [1]).
  project = File.join(workspace, 'gsdv-spec', 'ps', 'p001.coord')
  FileUtils.mkdir_p(project)
  File.write(File.join(workspace, '.gitignore'), "svc-b/\nsvc-c/\n")
  File.write(File.join(workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n")
  File.write(File.join(project, 'root.md'), "# Coord\n")
  File.write(File.join(project, 't001.task-fav.md'), <<~MD)
    # Fav

    意图：fav-delete

    删除收藏横跨两个仓库 [1] [2]。

    ## [ ]aaaaaa Local part
    Root side.

    ## References
    [1] svc-b#bbbbbb — 后端删除
    [2] orbitws#dddddd — 前端（前置：[1]）
  MD
  # A long task title (O-56 tree width): its step's change is held, so its row carries 已阻塞.
  File.write(File.join(project, 't002.task-task-due-cards.md'), "# UI\n\n## [ ]dddddd Delete button\nOpen.\n")
  commit(workspace)
  graph, err, ok = Open3.capture3({'GSDV_WORKSPACE_DIR' => workspace, 'HOME' => tmp + '/home'},
                                  @binary, 'spec', 'graph', '--format', 'json')
  abort "spec graph: #{err}" unless ok.success?
  edges = JSON.parse(graph).fetch('edges').select { |edge| edge['kind'] == 'ref' }
  abort "fixture references did not resolve: #{graph}" unless edges.size == 2

  # The ledger: M1 owns a K and the open change of dddddd, which is held.
  dn = 'n-root-r001-p001-t002-dddddd'
  change = {source_n: dn, manager: 'm1', kind: 'development', text: 'Delete button',
            workers: [], results: {}, reviews: [],
            blocks: [{id: 7, action: {work: {agent: 'm1'}}, reason: 'Wait for svc-b', since: 0}]}
  nmk = {enabled: true, managers: {m1: 'M1'},
         workers: {k1: {manager: 'm1', label: 'Old K'}}, changes: {c1: change}}
  LeaseGate.local(workspace)
  File.write(@store, {active: 0, language: 'chinese', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  env = ['env', '-i', "HOME=#{tmp}/home", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{tmp}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@providers}", 'LANG=en_US.UTF-8',
         'TERM=xterm-256color']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '200', '-y', '48', '-c', workspace, '-s', 'ws', "exec #{command}")

  # 1. One workspace row above the Repo level (no extra column), and the coordination badge.
  row = '◆ 工作区 orbitws'
  frame = until_true('workspace row and coordination badge') do
    text = screen
    text if text.include?(row) && text.lines.any? { |l| l.include?('fav >_ 协同 1/2') } && text.include?('[ ▤ ]')
  end
  if E2eCases.run?('workspace-row')
    lines = frame.lines
    ws_y = lines.index { |line| line.include?(row) }
    repo_y = lines.index { |line| line.include?('[ ▤ ]') }
    abort "workspace row must sit right above the Repo level:\n#{frame}" unless repo_y == ws_y + 1
    capture('tui-workspace-row')
    puts 'PASS the workspace row sits above the Repo level and the coordination task shows 协同 1/2'
  end

  if E2eCases.run?('no-scheduler-menus')
    # 2. No scheduler menus: neither the canvas nor a node offers to create or assign one.
    x, y = at('[…]')
    click(x, y, 0)
    frame = until_true('canvas menu') { text = screen; text if text.include?('NMK 设置') }
    abort "canvas menu still offers a new scheduler:\n#{frame}" if frame.include?('新建调度')
    tmux('send-keys', '-t', 'ws:0.0', 'Escape')
    until_true('canvas menu closed') { !screen.include?('NMK 设置…') }
    x, y = at('fav >_')
    click(x, y, 2)
    frame = until_true('node actions') { text = screen; text if text.include?('开始调度所有未完成步骤') || text.include?('Quick actions') || text.include?('快捷操作') }
    abort "node menu still assigns schedulers:\n#{frame}" if frame.include?('指派调度') || frame.include?('删除调度')
    tmux('send-keys', '-t', 'ws:0.0', 'Escape')
    until_true('node menu closed') { !screen.include?('快捷操作') && !screen.include?('Quick actions') }
    puts 'PASS no New / Assign / Delete scheduler entries remain'
  end

  if E2eCases.run?('workspace-aggregate')
    # 3. Opening the workspace node shows the aggregate in the work pane.
    frame = open_workspace(row)
    summary = frame.lines
    b_line = summary.find { |line| line.include?('svc-b ') && line.include?('1/2') }
    # 默认分支一列：这些仓库没有 origin、也没写 `目标分支：`，显示「未定默认分支」并给出补法。
    root_line = summary.find { |line| line =~ /\borbitws\s/ && line.include?('未定默认分支') && line.include?('0/2') }
    hint = summary.find { |line| line.include?('未定默认分支：') }.to_s
    abort "repository lines wrong:\n#{frame}" unless b_line && root_line &&
                                                 summary.any? { |l| l =~ /\bsvc-c\s/ && l.include?('未定默认分支') && l.include?('无 spec') } &&
                                                 hint.include?('orbitws') && hint.include?('svc-b')
    abort "coordination line missing:\n#{frame}" unless summary.any? { |l| l.include?('协同 1/2 · 阻塞 1') && l.include?('fav') }
    capture('tui-workspace-summary')
    puts 'PASS the workspace aggregate lists repo steps / open changes / blocks and the coordination node'
  end

  if E2eCases.run?('workspace-n-takeover')
    # 4. The workspace N: its notify is refused as removed; its edit of the fav task (intent
    #    fav-delete) hands that task to n-i-fav-delete. Alone, it waits for the repository scan
    #    first (the N's prompt lists the repositories), as workspace-aggregate does.
    open_workspace(row) unless E2eCases.run?('workspace-aggregate')
    x, y = at(row, cells(row) + 1)
    click(x, y, 0)
    ok, reply = invoke('n-ws', 'notify', 'x')
    abort "workspace N notify was not refused: #{reply}" if ok || !reply.include?('removed')
    ok, shown = invoke('n-ws', 'show')
    abort "workspace show: #{shown}" unless ok && shown['scope'] == 'workspace' && shown.dig('workspace', 'repos').size == 3
    facts = JSON.parse(File.read(File.join(@providers, Digest::SHA256.hexdigest('n-ws') + '.json')))
    argv_text = facts['argv'].to_s
    # gsdv passes its launch text through a file the argument names: read the file.
    prompt_file = argv_text[/说明在 ([^，\s\\"]+)，先读完再做/, 1]
    prompt = prompt_file && File.exist?(prompt_file) ? File.read(prompt_file) : argv_text
    repos_named = %w[orbitws svc-b svc-c].all? { |repo| prompt.include?(repo) } && prompt.match?(/svc-c[^\\]*无 spec/)
    abort 'workspace N prompt lacks the repository list' unless repos_named && prompt.include?('Scope: workspace')
    # Every N gets the whole n.md, its workspace N section among them (a heading line; the same
    # words may appear inside prose). The recorded argv escapes newlines (once or more): turn every
    # `\\…n` back into a line break.
    headings = prompt.gsub(/\\+n/, "\n").lines.map(&:strip)
    abort 'workspace N prompt lacks its n.md section' unless headings.include?('## 工作区 N')
    intent_n = 'n-i-fav-delete'
    # orbitws has no origin: the user's default (spec) branch is set first.
    ok, reply = invoke('n-ws', 'branch', 'orbitws', 'main')
    abort "branch orbitws main: #{reply}" unless ok
    old_file = File.join(tmp, 'fav-old.md')
    new_file = File.join(tmp, 'fav-new.md')
    File.write(old_file, '删除收藏横跨两个仓库 [1] [2]。')
    File.write(new_file, '删除收藏横跨两个仓库 [1] [2]，先做后端。')
    ok, reply = invoke('n-ws', 'spec', 'edit', 'orbitws#p001/t001', '--old-file', old_file, '--new-file', new_file,
                       '--why', '先做后端，前端验收随后定')
    abort "workspace N spec edit failed: #{reply}" unless ok && reply['commit']
    until_true('no handoff journal row') { journal.any? { |r| r['ev'] == 'handoff' && r['to'] == intent_n } }
    puts 'PASS the workspace N is refused notify; its edit of the fav task hands it to N · fav-delete'
  end

  if E2eCases.run?('long-title-blocked')
    # O-56 (orbit round 7: the orbit-api task column read 「task-」「versi」 next to its marks): a
    # long title next to its blocked mark keeps at least 10 cells; the mark falls back to ×.
    long_row = until_true('the long task row with its blocked mark') do
      screen.lines.find { |l| l.include?('task-') && (l.include?('×') || l.include?('阻塞')) && !l.include?('fav >_') }
    end
    capture('tui-long-title-blocked')
    abort "the long title gave way to the mark: #{long_row.inspect}" unless long_row.include?('task-due-c')
    puts 'PASS O-56: a long task title keeps 10 cells next to its blocked mark in a narrow column'
  end

  if E2eCases.run?('workspace-n-takeover')
    # 5. The intent's N reads the takeover exactly once (gsdv starts it for its inbox, or the user
    #    opens it from the fav row); delivered, it leaves the ledger by itself. No mark on the tree.
    x, y = at('fav >_', cells('fav '))
    click(x, y, 0)
    messages = File.join(@providers, Digest::SHA256.hexdigest(intent_n) + '.messages')
    delivered = -> { File.exist?(messages) ? File.readlines(messages).count { |line| line.include?('[接手 from n-ws]') } : 0 }
    until_true('takeover delivered to the intent N') { delivered.call.positive? }
    until_true('the delivered takeover stayed in the ledger') { registry['handoffs'].nil? }
    sleep 1
    abort "the takeover was delivered #{delivered.call} times" unless delivered.call == 1
    abort 'a handoff mark on the tree' if screen.lines.any? { |l| l.include?('fav >_') && (l.include?('交接') || l.include?('接手')) }
    abort 'the takeover asks for done' if File.read(messages).include?('type done')
    abort 'c1 (dddddd, a part of fav) is not the intent N\'s' unless registry.dig('changes', 'c1', 'source_n') == intent_n
    puts 'PASS the intent N gets the takeover once; delivered, it leaves the ledger without any confirmation'
  end

  if E2eCases.run?('report-to-repo')
    # 6. The single M reports a companion change to a repository without an intent: the workspace
    #    N, its owner, gets it, led by the node it is about.
    ok, report = invoke('m1', 'report', 'c1', 'svc-b', '删除按钮需要 svc-b 返回删除结果码')
    abort "report to a repository failed: #{report}" unless ok
    decision = until_true('report decision saved') { registry.dig('decisions', report['decision_id']) }
    abort "report decision wrong: #{decision}" unless decision['kind'] == 'report' && decision['answerer'] == 'n-ws' &&
                                                      decision['question'].include?('关于 svc-b')
    puts 'PASS report to a repository reaches its owner N (the workspace N) naming the node'
  end
ensure
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(dir)
end
RUBY
