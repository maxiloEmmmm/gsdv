#!/bin/sh
# Drive the multi-repo NMK roles in a private tmux server: the workspace node row above the
# Repo level and its aggregate, coordination badges, the workspace N the user talked to (refused
# submit, handoff with its 「交接」 mark until the user types done in the target N), report to a repository, `show` parts, and the
# one-time merge into a single M (no scheduler menus left). O-56: a long task title next to the
# 交接 mark keeps at least 10 cells in a narrow Task column (the mark falls back to ⇢ first).
# Example: tui_nmk_workspace.sh target/debug/gsdv [/tmp/screens]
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
require File.expand_path('tests/e2e/fixtures/nmk_attend.rb')
require 'digest'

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
  out, err, status = Open3.capture3(scope, @binary, 'nmk', *NmkForUser.args(args))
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
  lines = frame.lines
  ws_y = lines.index { |line| line.include?(row) }
  repo_y = lines.index { |line| line.include?('[ ▤ ]') }
  abort "workspace row must sit right above the Repo level:\n#{frame}" unless repo_y == ws_y + 1
  abort 'the Task / Step columns moved' unless lines[repo_y + 1].include?('任务')
  capture('tui-workspace-row')
  puts 'PASS the workspace row sits above the Repo level and the coordination task shows 协同 1/2'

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
  sleep 0.5
  puts 'PASS no New / Assign / Delete scheduler entries remain'

  # 3. Opening the workspace node shows the aggregate in the work pane.
  x, y = at(row)
  click(x, y, 0)
  frame = until_true('workspace aggregate') do
    text = screen
    text if text.include?('协同项') && text.include?('无 spec') && text.include?('svc-b')
  end
  summary = frame.lines
  b_line = summary.find { |line| line.include?('svc-b ') && line.include?('1/2') }
  # 默认分支一列：这些仓库没有 origin、也没写 `目标分支：`，显示「未定默认分支」并给出补法。
  root_line = summary.find { |line| line =~ /orbitws\s+未定默认分支\s+0\/2\s+1\s+1/ }
  abort "repository lines wrong:\n#{frame}" unless b_line && root_line && summary.any? { |l| l =~ /svc-c\s+未定默认分支\s+无 spec/ } &&
                                               frame.include?('未定默认分支：orbitws, svc-b。')
  abort "coordination line missing:\n#{frame}" unless summary.any? { |l| l.include?('协同 1/2 · 阻塞 1') && l.include?('fav') }
  capture('tui-workspace-summary')
  puts 'PASS the workspace aggregate lists repo steps / open changes / blocks and the coordination node'

  # 4. The workspace N: no node of its own, hands the coordination task over.
  x, y = at(row, cells(row) + 1)
  click(x, y, 0)
  # The user says a line to it, so its handoffs act at once (an opened, silent N drafts them).
  say_to_n(@providers, 'n-ws')
  ok, reply = invoke('n-ws', 'submit', 'smoke', 'check')
  abort "workspace N submit was not refused: #{reply}" if ok || !reply.include?('工作区 N 没有节点')
  ok, reply = invoke('n-ws', 'notify', 'x')
  abort "workspace N notify was not refused: #{reply}" if ok || !reply.include?('工作区 N 没有节点')
  ok, shown = invoke('n-ws', 'show')
  abort "workspace show: #{shown}" unless ok && shown['scope'] == 'workspace' && shown.dig('workspace', 'repos').size == 3
  facts = JSON.parse(File.read(File.join(@providers, Digest::SHA256.hexdigest('n-ws') + '.json')))
  prompt = facts['argv'].to_s
  abort 'workspace N prompt lacks the repository list' unless prompt.include?('svc-c · svc-c · 无 spec') && prompt.include?('Scope: workspace')
  # The workspace N gets n.md's workspace section, not the step N's 验收 section (a heading line;
  # the same words may appear inside prose, e.g. an example heading like `## 验收范围`).
  # The recorded argv escapes newlines (once or more): turn every `\\…n` back into a line break.
  headings = facts['argv'].to_s.gsub(/\\+n/, "\n").lines.map(&:strip)
  abort 'workspace N prompt lacks its n.md section' unless headings.include?('## 工作区 N') && !headings.include?('## 验收')
  task_n = 'n-root-r001-p001-t001'
  ok, reply = invoke('n-ws', 'handoff', 'orbitws#p001/t001', '背景：后端已在 svc-b 完成；下一步和用户定前端验收')
  abort "handoff failed: #{reply}" unless ok && reply['node'] == task_n && reply['delivered'] != 'now'
  ok, again = invoke('n-ws', 'handoff', task_n, '背景：后端已在 svc-b 完成；下一步和用户定前端验收')
  abort "a repeated handoff was stored twice: #{again}" unless ok && again['duplicate']
  until_true('handoff mark on the task row') { screen.lines.any? { |l| l.include?('fav >_') && l.include?('交接') } }
  until_true('handoff not in the ledger') { registry.dig('handoffs', task_n)&.size == 1 }
  abort 'no handoff journal row' unless journal.any? { |r| r['ev'] == 'handoff' && r['node'] == task_n }
  capture('tui-handoff-mark')
  puts 'PASS the workspace N is refused submit / notify, hands the task over once, and the row shows 交接'

  # O-56 (orbit round 7: the orbit-api task column read 「task-」「versi」 next to Handoff / Blocked):
  # a long title next to 已阻塞 and 交接 keeps at least 10 cells; the marks fall back to × / ⇢.
  long_n = 'n-root-r001-p001-t002'
  ok, reply = invoke('n-ws', 'handoff', long_n, '背景：截止日期卡片')
  abort "handoff to the long task failed: #{reply}" unless ok
  long_row = until_true('the long task row with its handoff mark') do
    screen.lines.find { |l| l.include?('task-') && (l.include?('⇢') || l.include?('交接')) && !l.include?('fav >_') }
  end
  capture('tui-long-title-handoff')
  abort "the long title gave way to the marks: #{long_row.inspect}" unless long_row.include?('task-due-c')
  ok, reply = invoke('n-ws', 'handoff', '--withdraw', long_n)
  abort "withdrawing the long task handoff failed: #{reply}" unless ok
  until_true('the long task handoff stayed') { registry.dig('handoffs', long_n).nil? }
  puts 'PASS O-56: a long task title keeps 10 cells next to its handoff mark in a narrow column'

  # 5. Opening the task N delivers the handoff in its first digest. It still awaits the user
  #    (ledger, 交接 mark) until the user types done in that N.
  x, y = at('fav >_', cells('fav '))
  click(x, y, 0)
  messages = File.join(@providers, Digest::SHA256.hexdigest(task_n) + '.messages')
  delivered = -> { File.exist?(messages) ? File.readlines(messages).count { |line| line.include?('[交接 from n-ws]') } : 0 }
  until_true('handoff delivered to the task N') { delivered.call.positive? }
  sleep 1
  abort "the handoff was delivered #{delivered.call} times" unless delivered.call == 1
  abort 'the delivered handoff left the ledger before done' unless registry.dig('handoffs', task_n)&.size == 1
  abort 'the 交接 mark left before done' unless screen.lines.any? { |l| l.include?('fav >_') && l.include?('交接') }
  from = journal.size
  tmux('send-keys', '-l', '-t', 'ws:0.0', 'done')
  tmux('send-keys', '-t', 'ws:0.0', 'Enter')
  done = until_true('the task N did not run done') { journal.drop(from).find { |r| r['ev'] == 'done' && r['agent'] == task_n } }
  abort "done did not settle the handoff: #{done}" unless done['items'].to_a.any? { |item| item.start_with?('已确认 交接 fav：') }
  until_true('handoff left the ledger after done') { registry['handoffs'].nil? }
  until_true('handoff mark gone after done') { screen.lines.none? { |l| l.include?('fav >_') && l.include?('交接') } }
  puts 'PASS the task N gets the handoff once when opened; done there settles it and the 交接 mark disappears'

  # 6. The task N sees its direct parts; the single M reports a companion change to a repo.
  ok, view = invoke(task_n, 'show')
  parts = view['parts'] if ok
  abort "show has no parts: #{view}" unless parts&.size == 2
  first, second = parts
  abort "part 1 wrong: #{first}" unless first['target'] == 'svc-b#p002/t002/bbbbbb' && first['done'] && first['steps'] == [1, 1]
  abort "part 2 wrong: #{second}" unless second['target'] == 'orbitws#p001/t002/dddddd' && !second['done'] &&
                                         second['changes'] == [['c1', 'submitted']] && second['blocks'] == 1 && second['before'] == [1]
  ok, report = invoke('m1', 'report', 'c1', 'svc-b', '删除按钮需要 svc-b 返回删除结果码')
  abort "report to a repository failed: #{report}" unless ok
  decision = until_true('report decision saved') { registry.dig('decisions', report['decision_id']) }
  abort "report decision wrong: #{decision}" unless decision['kind'] == 'report' && decision['source_n'].start_with?('n-') &&
                                                    decision['source_n'].end_with?('-r002') && decision['question'].include?('step 只能建在 task 下')
  puts 'PASS show lists the direct parts with phase, blocks and before; report reaches a repository N'
ensure
  system('tmux', '-L', @socket, 'kill-server', out: File::NULL, err: File::NULL)
  Timeout.timeout(8) do
    begin
      FileUtils.remove_entry_secure(dir) if File.exist?(dir)
    rescue Errno::ENOTEMPTY
      sleep 0.1
      retry
    end
  end
end
RUBY
