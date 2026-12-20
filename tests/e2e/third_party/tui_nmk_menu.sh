#!/bin/sh
# Drive NMK context actions in a private tmux server: the canvas offers workspace actions,
# nodes and terminals offer their own actions, and each Escape dismisses one modal.
# Also check safe outside clicks, Workflow input, no scheduler entries (one M) and reply focus.
# Cases of the default run (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them):
# k-row-clicks (1-2), menu-runs-nothing (3), canvas-actions (4), workflow-typing (5),
# no-scheduler-delete (6), reply-pane-input (7, its own gsdv). The second argument picks a mode
# instead (attention, i18n, git-entry): it runs only that scene and ignores E2E_ONLY.
# Example: tui_nmk_menu.sh target/debug/gsdv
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
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'k-row-clicks' => '1-2: right click on every K row opens its menu; left click on a lower K row opens its pane',
  'menu-runs-nothing' => "3: opening M1's menu and clicking beside it run no item",
  'canvas-actions' => '4: canvas gaps / overflow show NMK actions above the footer; NMK Settings opens the model table; outside the canvas generic Quick actions',
  'workflow-typing' => '5: text typed on the Workflow only navigates (no scheduler, pause kept, notice)',
  'no-scheduler-delete' => "6: one M per workspace: M2's menu offers no scheduler deletion",
  'reply-pane-input' => '7 (O-41): the reply pane closing under the user holds keys with a notice, Esc hands them back; the answered N keeps its terminal; F7 returns input to the upper terminal',
})
require 'digest'
require 'socket'

# Run only against the private tmux server. Example: capture the pane.
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Poll until the block returns a value. Example: wait for the menu.
def until_true(label, seconds = 20)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  abort "timed out: #{label}\n#{screen}"
end

# East Asian Wide/Fullwidth code points (CJK, kana, Hangul, fullwidth forms) take two terminal cells.
WIDE = /[\u1100-\u115F\u2E80-\u303E\u3041-\u33FF\u3400-\u4DBF\u4E00-\u9FFF\uA000-\uA4CF\uAC00-\uD7A3\uF900-\uFAFF\uFE10-\uFE19\uFE30-\uFE6B\uFF01-\uFF60\uFFE0-\uFFE6]/

# Terminal cells a string occupies. Example: cells('モデル') -> 6.
def cells(text)
  text.each_char.sum { |ch| ch.match?(/\p{Mn}/) ? 0 : ch.match?(WIDE) ? 2 : 1 }
end

# Cell of a visible label, 1-based. Example: at('Worker9') -> [87, 9].
def at(label, dx = 1)
  frame = until_true("missing #{label}") { text = screen; text if text.include?(label) }
  row = frame.lines.index { |line| line.include?(label) }
  [cells(frame.lines[row].split(label, 2).first) + 1 + dx, row + 1]
end

# One SGR press and release at the same cell. Example: click(10, 3, 2) is a right click.
def click(x, y, button)
  tmux('send-keys', '-l', '-t', 'menu:0.0', "\e[<#{button};#{x};#{y}M\e[<#{button};#{x};#{y}m")
end

# Click a rendered modal caption using terminal columns, e.g. モデルを設定… after CJK text.
def click_caption(caption)
  frame = until_true("missing #{caption}") { text = screen; text if text.include?(caption) }
  row = frame.lines.index { |line| line.include?(caption) }
  prefix = frame.lines[row].split(caption, 2).first
  click(cells(prefix) + 1, row + 1, 0)
end

# Read the private ledger. Example: registry['managers'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Agents gsdv started so far, from the event journal. Example: [] while paused.
def starts
  Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'events.jsonl')).flat_map do |path|
    File.readlines(path).map { |line| JSON.parse(line) }.select { |row| row['ev'] == 'start' }
  end
end

# One N per intent: the repository root has no intent (its N is the workspace N); row 7 gives the
# Keyboard task `意图：keys`, so its question is n-i-keys's.
ROOT_N = 'n-ws'
KEYBOARD_N = 'n-i-keys'
binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.realpath('tests/e2e/fixtures/nmk_provider.rb')
@socket = "gsdv-nmk-menu-#{Process.pid}"
@pane = 'menu:0.0'
dir = Dir.mktmpdir('nmk-menu', '/tmp')
begin
  tmp = File.realpath(dir)
  workspace = File.join(tmp, 'workspace')
  project = File.join(workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  git_entry = ARGV[1] == 'git-entry'
  @store = File.join(tmp, 'store', 'store.json')
  bin = File.join(tmp, 'bin')
  FileUtils.mkdir_p([workspace, File.join(tmp, 'providers'), File.dirname(@store), tmp + '/home', bin])
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  unless git_entry
    FileUtils.mkdir_p(project)
    # The repository's default (spec) branch is declared in its root.md.
    File.write(workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n")
    File.write(project + '/root.md', "# Desktop\n")
    File.write(project + '/t001.task-navigation.md', "# Navigation\n\n## [ ]aaaaaa Keyboard\n")
  end
  # Fourteen Ks wrap into three rows at 240 columns; a second manager M2 (a ledger entry the
  # UI only shows) owns nothing.
  # The workspace is paused, so no click may start an agent unless it means to.
  workers = (1..14).to_h { |i| ["k#{i}", {manager: 'm1', label: "Worker#{i}"}] }
  nmk = {enabled: !git_entry, managers: {m1: 'M1', m2: 'M2'}, workers: workers, changes: {},
         environment_pause: {manager: 'm1', reported_by: 'user', reason: 'Paused by the user'}}
  if git_entry
    nmk.delete(:environment_pause)
    File.symlink(RbConfig.ruby, File.join(bin, 'ruby'))
    abort 'parent Git fixture' unless system('git', 'init', '-q', tmp)
  end
  attention = ARGV[1] == 'attention'
  if attention
    task = File.join(project,'t001.task-navigation.md')
    # One N per intent: every step of the task is n-i-keys's (KEYBOARD_N).
    File.write(task, File.read(task).sub("# Navigation\n", "# Navigation\n\n意图：keys\n"))
    File.open(task,'a') { |f| f.puts "\n## [ ]bbbbbb Alpha\n\n## [ ]cccccc Beta\n\n## [ ]dddddd Gamma" }
    lockfile = File.join(workspace,'Cargo.lock')
    git = lambda do |*args|
      output, status = Open3.capture2e('git','-C',workspace,*args)
      abort "fixture git #{args.first}: #{output}" unless status.success?
      output.strip
    end
    File.write(lockfile,"base\n")
    [%w[init -q -b main], %w[config core.autocrlf false], %w[config user.name Fixture], %w[config user.email fixture@example.test],
     %w[add -Af], %w[commit -qm base], %w[switch -qc nmk/c4]].each { |args| git.call(*args) }
    trunk = git.call('rev-parse','HEAD')
    File.write(lockfile,"delivery\n")
    git.call('commit','-qam','delivery')
    head = git.call('rev-parse','HEAD')
    # The delivery's --cmd case passed on this candidate (trunk plus the delivery): landing
    # does not run it again.
    tested = git.call('rev-parse',"#{head}^{tree}")
    git.call('switch','-q','main')
    File.write(lockfile,"user edit\n")
    nmk.delete(:environment_pause)
    base = {manager:'m1', kind:'development', text:'Work', workers:[], results:{}}
    nmk[:changes][:c4] = base.merge(source_n:KEYBOARD_N, node:'n-root-r001-p001-t001-aaaaaa', workers:['k1'], results:{k1:'Ready'},
      branches:{k1:'nmk/c4'}, base:{repo:'', branch:'main'}, merges:{k1:{integrated:{files:['Cargo.lock']}}},
      deliveries:{k1:{plan:0, branch:'nmk/c4', head:head, verified:{tree:tested, cases:{aaaaaa:{cmd:'true'}}}}},
      reviews:[{round:1,summary:'Ready',results:{k1:'Ready'},status:'pending'}])
    %w[bbbbbb cccccc dddddd].each_with_index do |step,i|
      nmk[:changes]["c#{i+1}"] = base.merge(source_n:"n-root-r001-p001-t001-#{step}")
    end
  end
  locale = ARGV[1] == 'i18n' ? ARGV.fetch(2) : 'english'
  if ARGV[1] == 'i18n'
    # NMK reads specs from repositories (a top-level spec of a plain directory stays outside):
    # the workspace is a repository with its spec committed on main.
    [%w[init -q -b main], %w[config user.name NMK-Fixture], %w[config user.email nmk@example.test],
     %w[add -A], %w[commit -qm base]].each do |args|
      abort "fixture git #{args.first} failed" unless system('git', '-C', workspace, *args, out: File::NULL)
    end
  end
  runtime = {remote_server_enabled: false}
  if ARGV[1] == 'i18n'
    port = TCPServer.open('127.0.0.1', 0) { |listener| listener.addr[1] }
    runtime = {remote_server_enabled: true, remote_server_host: '127.0.0.1', remote_server_port: port}
  end
  LeaseGate.local(workspace)
  File.write(@store, {active: 0, language: locale, runtime_settings: runtime,
                      workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  env = ['env', '-i', "HOME=#{tmp}/home", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{tmp}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{tmp}/providers", 'LANG=en_US.UTF-8',
         'TERM=xterm-256color']
  env[env.index { |item| item.start_with?('PATH=') }] = "PATH=#{bin}" if git_entry
  command = Shellwords.join([*env, binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '240', '-y', '48', '-c', workspace, '-s', 'menu', "exec #{command}")
  if attention
    # The column browser opens on the Task and Step columns (repo and project sit in its header).
    at('Gamma')
    invoke = lambda do |agent, *args|
      path = File.join(tmp,'providers',Digest::SHA256.hexdigest(agent)+'.json')
      scope = JSON.parse(until_true("scope for #{agent}") { File.read(path) if File.size?(path) })
      out, err, ok = Open3.capture3(scope, binary, 'nmk', *NmkWhy.args(args))
      abort "#{args.first} failed: #{err}" unless ok.success?
      JSON.parse(out)
    end
    # M holds three changes on what only the user can do (--user): each becomes a question to the
    # user through the steps' N (n-i-keys), and the hold waits for its answer; marks stay on the steps.
    asked = %w[c1 c2 c3].to_h do |c|
      held_reply = invoke.call('m1','block',c,'Plug the test device in','--user')
      [c, held_reply.fetch('waits_for').first.fetch('decision')]
    end
    # The row mark is 「Blocked c1」, or 「×c1」 when the title keeps its 10 cells (O-56).
    marked = ->(text, c) { text.match?(/(Blocked |×)#{c}\b/) }
    held = ->(text) { %w[c1 c2 c3].all? { |c| marked.(text, c) } }
    # The N's tab in the list with its question count. Example: tab_count.(frame) -> 3.
    tab_count = lambda do |text|
      line = text.lines.find { |l| !l.include?('◆') && l.split('│').first.to_s.include?('N · keys') }
      line && line.split('│').first.to_s[/\s(\d+)\s*\z/, 1].to_i
    end
    until_true('three blocked steps') { held.(screen) }
    # One tab for the N, counting its three questions, its oldest first.
    until_true('three relayed questions in the list') do
      text = screen
      text.include?('Question Plug the test device') && tab_count.(text) == 3
    end
    # The Keyboard N accepts c4 by itself: it takes effect at once; the landing is held by the
    # user's Cargo.lock edit (gsdv's hold: the N's inbox, not the user's list).
    invoke.call(KEYBOARD_N,'accept','c4','1')
    until_true('accepted but not landed') do
      text = screen
      registry.dig('changes','c4','blocks')&.any? { |b| b['action'] == 'land' && b['reason'].include?('Cargo.lock') } &&
        held.(text) && marked.(text, 'c4')
    end
    abort 'gsdv\'s hold reached the user\'s list' if screen.include?('[Continue]') || screen.include?('Cargo.lock')
    # Only the user can say whether to keep their edit: the N asks (`ask-user`), once.
    question = 'Keep the local Cargo.lock edits?'
    id = invoke.call(KEYBOARD_N,'ask-user',question,'--option','Keep','--option','Restore','--recommend','Restore').fetch('decision_id')
    duplicate = invoke.call(KEYBOARD_N,'ask-user',question,'--option','Keep','--option','Restore','--recommend','Restore')
    abort 'duplicated question to the user' unless duplicate['duplicate'] && duplicate['decision_id'] == id
    # The N's tab counts it (its oldest question, a relayed one, stays the row shown).
    until_true('the question in the list') { tab_count.(screen) == 4 }
    invoke.call(KEYBOARD_N,'answer',id,'Restore the fixture file.')
    until_true('only the question clears') { text=screen; tab_count.(text) == 3 && held.(text) && registry.dig('decisions',id,'answer') }
    messages = Dir.glob(File.join(File.dirname(@store),'nmk','*','events.jsonl')).flat_map { |path| File.readlines(path).map { |line| JSON.parse(line) } }
    abort 'the N\'s own question generated peer mail' if messages.any? { |ev| ev['ev']=='mail' && ev['head'].to_s.match?(/(?:decision|answer) #{id}\b/) }
    git.call('restore','Cargo.lock')
    # Nothing retries by itself: the N continues the landing once the cause is gone.
    sleep 1
    abort 'the landing retried by itself' if registry.dig('changes','c4','landed_at')
    invoke.call(KEYBOARD_N,'continue','c4')
    until_true('continued landing') { registry.dig('changes','c4','landed_at') && registry.dig('changes','c4','blocks').to_a.empty? }
    abort 'delivery missing from trunk' unless git.call('show','HEAD:Cargo.lock') == 'delivery'
    events = Dir.glob(File.join(File.dirname(@store),'nmk','*','events.jsonl')).flat_map { |path| File.readlines(path).map { |line| JSON.parse(line) } }
    abort 'the landing re-ran a --cmd case that passed on the same tree' if events.any? { |ev| ev['ev']=='verify' && ev['purpose']=='land' }
    # M's holds wait for their questions; landing c4 does not touch them.
    abort 'landing c4 released the holds' unless held.(screen)
    %w[c1 c2 c3].each_with_index do |c, i|
      step = KEYBOARD_N
      # The user opens the step's row (its `>_` brings the steps' N), as the user does to answer
      # it there.
      name = %w[Alpha Beta Gamma][i]
      x, y = at("#{name} >_", cells("#{name} "))
      click(x, y, 0)
      invoke.call(step,'answer',asked.fetch(c),'Plugged in.')
      until_true("hold on #{c} released by its answer") { registry.dig('changes',c,'blocks').to_a.empty? }
    end
    until_true('released steps clear') { text=screen; text.include?('Gamma') && %w[c1 c2 c3 c4].none? { |c| marked.(text, c) } && !text.include?('Plug the test device') }
    puts 'PASS --user holds asked through their Ns and released by the answers, the N\'s own question, its accept and continue in the TUI'
    exit
  end
  if ARGV[1] == 'i18n'
    until_true("global #{locale} in real workspace API") do
      body, status = Open3.capture2('curl', '-fs', '--max-time', '2', "http://127.0.0.1:#{port}/api/workspace")
      status.success? && JSON.parse(body)['language'] == locale
    end
    step, start, scheduler, model = {
      'chinese' => ['步骤','开始调度','指派调度','设置模型…'],
      'japanese' => ['ステップ','スケジューリングを開始','スケジューラを割り当て','モデルを設定…']
    }.fetch(locale)
    # One M per workspace: the Step menu offers no scheduler assignment.
    until_true('localized Step was loaded') do
      frame = screen
      frame.include?(step) && frame.include?('Keyboard')
    end
    click(*at('Keyboard'), 2)
    title = locale == 'chinese' ? '快捷操作' : 'クイック操作'
    until_true('localized Step Quick actions') do
      frame = screen
      ["┌ #{title}", start, model].all? { |item| frame.include?(item) } && !frame.include?(scheduler)
    end
    click_caption(model)
    submit = locale == 'chinese' ? '[提交]' : '[送信]'
    until_true('localized form controls') { screen.include?(submit) && screen.include?('[取消]') }
    tmux('send-keys', '-t', 'menu:0.0', 'Escape')
    until_true('localized parent restored') { screen.include?("┌ #{title}") && !screen.include?(submit) }
    tmux('send-keys', '-t', 'menu:0.0', 'Escape')
    until_true('localized palette closed') { !screen.include?("┌ #{title}") }
    puts "PASS #{locale} TUI Step and Agent actions"
    exit
  end
  if git_entry
    %w[missing old supported].each do |version|
      fake = File.join(bin, 'git')
      if version == 'supported'
        system_git = ENV.fetch('PATH').split(File::PATH_SEPARATOR)
          .map { |dir| File.join(dir, 'git') }
          .find { |path| File.file?(path) && File.executable?(path) }
        File.symlink(system_git || raise('supported-version case requires git'), fake)
      elsif version == 'old'
        File.write(fake, "#!/bin/sh\necho 'git version 2.39.5'\n")
        File.chmod(0755, fake)
      end
      until_true('ordinary workspace before entry') { screen.include?('[Ctrl+Q]') }
      tmux('send-keys', '-t', 'menu:0.0', 'F8')
      if version == 'supported'
        until_true('NMK graph after supported Git') { screen.include?('NMK Settings') && registry['enabled'] }
        # The git check covers only Git itself and the commit identity (design 2.4): a workspace
        # that is no repository (inside a parent repository here) pauses only for the missing
        # identity, never for a repository to initialize or a first commit.
        reason = until_true('identity pause') { registry.dig('environment_pause', 'reason') }
        frame = screen
        abort "unexpected pause #{reason}:\n#{frame}" unless reason.include?('user.name and user.email') &&
                                                            !frame.include?('Initialize a Git repository') && !frame.include?('Create the first Git commit')
      else
        detail = version == 'missing' ? 'Install Git' : '2.39.5'
        until_true("Git entry notice #{detail}") { screen.include?(detail) }
        abort 'entered NMK despite failed check' if registry['enabled'] || screen.include?('NMK Settings')
        tmux('send-keys', '-t', 'menu:0.0', 'Escape')
        until_true('notice dismissed') { !screen.include?(detail) }
        File.unlink(fake) if File.exist?(fake)
      end
    end
    # The workspace becomes a repository with an identity, one commit and no spec; the
    # repository stays out of the tree until it has a spec (G6).
    [%w[init -q -b main], %w[config user.name NMK-Fixture], %w[config user.email nmk@example.test],
     %w[commit --allow-empty -qm base]].each do |args|
      abort "fixture git #{args.first} failed" unless system('git', '-C', workspace, *args)
    end
    click(*at('Confirm recovery'), 0)
    until_true('recovered with an identity') { !registry['environment_pause'] }
    # The workspace N writes the repository's first root.md on its spec branch.
    label = 'Workspace workspace >_'
    click(*at(label, cells(label) - 2), 0)
    provider = File.join(tmp, 'providers', Digest::SHA256.hexdigest('n-ws'))
    scope = JSON.parse(until_true('workspace N did not start') { File.size?(provider + '.json') && File.read(provider + '.json') })
    scope = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
    body = File.join(tmp, 'body')
    File.write(body, "# First workflow\n")
    # The repository has no origin: the workspace N sets its default (spec) branch first. The
    # repository is newer than the last scan: the first tries rescan and ask to retry.
    until_true('default branch') do
      _, err, status = Open3.capture3(scope, binary, 'nmk', 'branch', 'workspace', 'main')
      abort "branch: #{err}" unless status.success? || err.include?('已重新扫描仓库') || err.include?('没有仓库')
      status.success?
    end
    out = until_true('first spec') do
      reply, err, status = Open3.capture3(scope, binary, 'nmk', 'spec', 'init', 'workspace', '--file', body,
                                          '--why', 'E2E 首份根文档')
      abort "first spec: #{err}" unless status.success? || err.include?('已重新扫描仓库')
      reply if status.success?
    end
    listed, = Open3.capture2('git', '-C', workspace, 'ls-tree', '--name-only', 'main', 'gsdv-spec/')
    path = listed.lines.map(&:strip).find { |line| line.end_with?('.root.md') }
    committed, git_status = Open3.capture2('git', '-C', workspace, 'show', "main:#{path}") if path
    abort "first workflow not on main: #{out} #{listed}" unless path && git_status.success? && committed == File.read(body)
    # The repository joins the tree; without an intent its row opens the workspace N, which edits
    # the document it owns.
    until_true('repository row after the first spec') { screen.include?('[ ▤ ]') }
    click(*at('[ ▤ ]'), 0)
    tmux('send-keys', '-t', 'menu:0.0', 'Enter')
    id = until_true('open the repo row with Enter') { screen[/native session (n-ws)\b/, 1] }
    repo_scope = JSON.parse(until_true('the workspace N did not start') do
      file = File.join(tmp, 'providers', Digest::SHA256.hexdigest(id) + '.json')
      File.size?(file) && File.read(file)
    end).slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
    old = File.join(tmp, 'old')
    File.write(old, File.read(body))
    File.write(body, "# Updated workflow\n")
    _, err, status = Open3.capture3(repo_scope, binary, 'nmk', 'spec', 'edit', 'workspace', '--old-file', old, '--new-file', body,
                                    '--why', 'E2E 更新根文档')
    committed, = Open3.capture2('git', '-C', workspace, 'show', "main:#{path}")
    abort "the workspace N could not update the repository's workflow: #{err}" unless status.success? && committed == File.read(body)
    puts 'PASS a new repository gets its first workflow from the workspace N, whose repository row opens it to edit it'
    puts 'PASS terminal NMK Git entry'
    exit
  end
  # Ks are listed in natural id order (K1, K2, …, K10), so the visible lower rows are K2–K4.
  until_true('NMK view') { screen.include?('Worker4') }

  if E2eCases.run?('k-row-clicks')
    # 1. A K on the second and third row answers a right click with its own menu.
    %w[Worker3 Worker2].each do |worker|
      x, y = at(worker)
      abort "#{worker} is not below the first K row" unless y > at('Worker1')[1]
      click(x, y, 2)
      until_true("#{worker} palette did not open") do
        frame = screen
        frame.include?('┌ Quick actions') && frame.include?('Rename agent...')
      end
      tmux('send-keys', '-t', 'menu:0.0', 'Escape')
      until_true('menu did not close') { !screen.include?('Rename agent...') }
    end
    puts 'PASS right click on every K row opens its menu'

    # 2. A left click on a lower K opens its pane.
    x, y = at('Worker3')
    click(x, y, 0)
    frame = until_true('Worker3 pane did not open') { text = screen; text if text.match?(/Worker3\s+·\s+codex/) }
    header = frame.lines.index { |line| line.match?(/Worker3\s+·\s+codex/) }
    click(cells(frame.lines[header].split('codex', 2).first) + 2, header + 2, 2)
    until_true('Worker3 terminal palette') do
      current = screen
      current.include?('┌ Quick actions') && current.include?('Restart agent')
    end
    tmux('send-keys', '-t', 'menu:0.0', 'Escape')
    until_true('Worker3 terminal restored') { !screen.include?('┌ Quick actions') }
    tmux('send-keys', '-t', 'menu:0.0', 'F7')
    until_true('pane did not close') { !screen.match?(/Worker3\s+·\s+codex/) }
    puts 'PASS left click on a lower K row opens it'
  end

  if E2eCases.run?('menu-runs-nothing')
    # 3. Right-click M1: press and release open the menu and run nothing. A click beside the menu,
    # on the row of its first item (Start agent), closes it and runs nothing either.
    x, y = at('M1!')
    click(x, y, 2)
    frame = until_true('M1 palette did not open') do
      current = screen
      current if current.include?('┌ Quick actions') && current.include?('Start agent')
    end
    click_caption('Restart agent')
    until_true('restart child over M1 palette') { screen.include?('┌ Restart agent') }
    click_caption('Resume session')
    until_true('confirm restart over its child') { screen.include?('Restart this Agent and resume its session?') }
    tmux('send-keys', '-t', 'menu:0.0', 'Escape')
    until_true('restart child restored') do
      current = screen
      current.include?('┌ Restart agent') && !current.include?('Restart this Agent and resume its session?')
    end
    tmux('send-keys', '-t', 'menu:0.0', 'Escape')
    frame = until_true('M1 palette restored') do
      current = screen
      current if current.include?('┌ Quick actions') && !current.include?('┌ Restart agent')
    end
    sleep 0.5
    abort "the opening click started an agent: #{starts}" unless starts.empty?
    abort 'M1 offers to delete the default scheduler' if frame.include?('Delete scheduler')
    row = frame.lines.index { |line| line.include?('Start agent') }
    right = frame.lines[row].index('│', frame.lines[row].index('Start agent')) + 1
    click(right + 20, row + 1, 0)
    until_true('menu stayed open after a click beside it') { !screen.include?('Start agent') }
    sleep 0.5
    abort "a click beside the menu ran Start agent: #{starts}" unless starts.empty?
    puts 'PASS opening a menu or clicking beside it runs no item'
  end

  if E2eCases.run?('canvas-actions')
    # 4. Canvas gaps and the overflow control show NMK actions above the standard footer.
    x, y = at('Worker2')
    [[x, y + 2], at('[…]')].each do |column, row|
      click(column, row, 2)
      frame = until_true('canvas Quick actions did not open') do
        text = screen
        text if text.include?('┌ Quick actions') && text.include?('NMK Settings')
      end
      abort 'canvas still offers New scheduler' if frame.include?('New scheduler')
      lines = frame.lines
      heading = lines.index { |line| line.include?('┌ Quick actions') }
      left = lines[heading].index('┌ Quick actions')
      divider = lines.each_index.find { |i| i > heading && lines[i][left, 2] == '├─' }
      abort 'missing Quick actions footer divider' unless divider
      context = lines[(heading + 1)...divider].join
      %w[NMK\ Settings Resume\ workspace].each do |label|
        abort "missing canvas action above the divider: #{label}" unless context.include?(label)
      end
      abort 'missing Terminal action below the divider' unless lines.drop(divider + 1).join.include?('Terminal')
      tmux('send-keys', '-t', 'menu:0.0', 'Escape')
      until_true('canvas palette stayed open') { !screen.include?('┌ Quick actions') }
    end
    # NMK Settings… opens the workspace's model settings table (Models presentation).
    click(*at('[…]'), 2)
    until_true('canvas Quick actions for NMK Settings') { screen.include?('┌ Quick actions') }
    click(*at('NMK Settings'), 0)
    until_true('NMK settings table did not open') { screen.include?('Shared Codex provider') }
    tmux('send-keys', '-t', 'menu:0.0', 'Escape')
    until_true('NMK settings table stayed open') { !screen.include?('Shared Codex provider') }
    puts 'PASS NMK Settings opens the model settings table'

    # Blank chrome outside the canvas still uses generic Quick actions.
    height = tmux('display-message', '-p', '-t', 'menu:0.0', '#{pane_height}').to_i
    click(2, height, 2)
    frame = until_true('blank footer did not open Quick actions') { text = screen; text if text.include?('┌ Quick actions') }
    abort 'blank footer offered scheduler actions' if frame.include?('New scheduler')
    click(2, 1, 0)
    until_true('generic palette stayed open after an outside click') { !screen.include?('┌ Quick actions') }
    abort 'merely opening the actions created a scheduler' unless registry['managers'].keys.sort == %w[m1 m2]
    puts 'PASS canvas actions above the footer and generic actions outside the canvas'
  end

  if E2eCases.run?('workflow-typing')
    # 5. Text typed while the Workflow has focus only navigates. With the cursor on the repo N,
    # "Remember marjie and macOS" + Enter once meant: R confirm recovery, m new scheduler,
    # a assignment picker, Enter assign to M1. Now a notice says the text is ignored.
    tmux('send-keys', '-t', 'menu:0.0', 'Tab')
    tmux('send-keys', '-l', '-t', 'menu:0.0', 'Remember marjie and macOS')
    until_true('no notice for text typed on the Workflow') { screen.include?('ignores typed text') }
    tmux('send-keys', '-t', 'menu:0.0', 'Enter')
    sleep 1
    ledger = registry
    abort "typed text created a scheduler: #{ledger['managers']}" unless ledger['managers'].keys.sort == %w[m1 m2]
    abort 'typed text confirmed recovery' unless ledger['environment_pause']
    # Enter opened the selected N, which is navigation; close it again.
    tmux('send-keys', '-t', 'menu:0.0', 'F7')
    until_true('opened N did not close') { screen.include?('M2') && !screen.include?('ignores typed text') }
    puts 'PASS typed text on the Workflow creates no scheduler and keeps the pause'
  end

  if E2eCases.run?('no-scheduler-delete')
    # 6. One M per workspace: M2's menu offers no scheduler deletion either.
    x, y = at('M2')
    click(x, y, 2)
    frame = until_true('M2 menu did not open') { text = screen; text if text.include?('┌ Quick actions') }
    abort 'M2 menu still offers Delete scheduler' if frame.include?('Delete scheduler')
    tmux('send-keys', '-t', 'menu:0.0', 'Escape')
    until_true('M2 palette stayed open') { !screen.include?('┌ Quick actions') }
    puts 'PASS no scheduler deletion is offered'
  end
  tmux('kill-session', '-t', 'menu')

  if E2eCases.run?('reply-pane-input')
    # 7. The reply pane closes under the user (its N answered the last question) while the repository
    # row's N (the workspace N) has its terminal open above: keys are held with a visible notice,
    # reach neither that terminal nor the Workflow, and Esc hands them back. The Keyboard task gets
    # `意图：keys`: its question belongs to n-i-keys, a second N.
    File.write(project + '/t001.task-navigation.md', "# Navigation\n\n意图：keys\n\n## [ ]aaaaaa Keyboard\n")
    # A runnable NMK workspace needs a committed branch and a local commit identity.
    [%w[init -q -b main], %w[config user.name NMK-Fixture], %w[config user.email nmk@example.test],
     %w[add -A], %w[commit -qm base]].each do |args|
      abort "fixture git #{args.first} failed" unless system('git', '-C', workspace, *args)
    end
    reply_store = File.join(tmp, 'reply-store', 'store.json')
    FileUtils.mkdir_p([File.dirname(reply_store), File.join(tmp, 'reply-providers')])
    change = {source_n: KEYBOARD_N, node: 'n-root-r001-p001-t001-aaaaaa', manager: 'm1', intent: 'keys', kind: 'development',
              text: 'Keyboard', workers: [], results: {}, reviews: []}
    nmk = {enabled: true, managers: {m1: 'keys'}, intents: {keys: 'm1'},
           changes: {c1: change},
           decisions: {d1: {source_n: KEYBOARD_N, manager: '', change_id: '', kind: 'user', question: 'Which key opens search?', answer: nil}}}
    LeaseGate.local(workspace)
    File.write(reply_store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                             workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
    @store = reply_store
    providers = File.join(tmp, 'reply-providers')
    env = ['env', '-i', "HOME=#{tmp}/home", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{tmp}",
           "GSDV_STORE_PATH=#{reply_store}", "NMK_FIXTURE_DIR=#{providers}", 'LANG=en_US.UTF-8',
           'TERM=xterm-256color']
    command = Shellwords.join([*env, binary, 'tui', '--fps', '30', '--agent=codex'])
    tmux('new-session', '-d', '-x', '200', '-y', '48', '-c', workspace, '-s', 'menu', "exec #{command}")
    repo_control = '[ ▤ ] >_'
    click(*at(repo_control, cells(repo_control.split('>_', 2).first)), 0)
    until_true('repo N did not start above') { screen.include?("codex native session #{ROOT_N}") }
    frame = until_true('reply tab missing') { text = screen; text if text.include?('Which key opens search?') && text.include?('N · keys') }
    row = frame.lines.rindex { |line| line.include?('N · keys') && !line.include?('◆') }
    click(frame.lines[row].index('N · keys') + 2, row + 1, 0)
    until_true('reply pane did not open') { screen.include?("codex native session #{KEYBOARD_N}") && screen.include?('Question Which key opens search?') }
    n_env = File.join(providers, Digest::SHA256.hexdigest(KEYBOARD_N) + '.json')
    scope = JSON.parse(until_true('keyboard N did not start') { File.size?(n_env) && File.read(n_env) })
    scope = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
    _, err, status = Open3.capture3(scope, binary, 'nmk', 'answer', 'd1', 'Ctrl+K')
    abort "answer failed: #{err}" unless status.success?
    until_true('the answer did not take effect') { registry.dig('decisions', 'd1', 'answer') }
    # O-41: the answered N keeps its terminal (its row leaves the reply list); typing goes on to it.
    until_true('the answered N lost its terminal') { screen.include?("codex native session #{KEYBOARD_N}") }
    abort 'typing paused after the last item was answered' if screen.include?('Typing is paused')
    keyboard_typed = File.join(providers, Digest::SHA256.hexdigest(KEYBOARD_N) + '.stdin')
    prior = File.size?(keyboard_typed).to_i
    tmux('send-keys', '-l', '-t', 'menu:0.0', 'marjie macOS')
    tmux('send-keys', '-t', 'menu:0.0', 'Enter')
    until_true('typing after the answer did not reach the answered N') do
      File.size?(keyboard_typed).to_i > prior && File.binread(keyboard_typed).byteslice(prior..).include?("marjie macOS\r")
    end
    typed = File.join(providers, Digest::SHA256.hexdigest(ROOT_N) + '.stdin')
    abort "typing after the answer reached the upper terminal: #{File.read(typed)}" if File.exist?(typed)
    ledger = registry
    # Typing created no scheduler.
    abort "typing created a scheduler: #{ledger['managers']}" unless ledger['managers'].keys == %w[m1]
    # F7 closes the reply pane; the upper terminal takes the input again.
    tmux('send-keys', '-t', 'menu:0.0', 'F7')
    until_true('F7 did not close the reply pane') { !screen.include?("codex native session #{KEYBOARD_N}") }
    tmux('send-keys', '-l', '-t', 'menu:0.0', 'zq7')
    tmux('send-keys', '-t', 'menu:0.0', 'Enter')
    until_true('after F7 the upper terminal did not get input') { File.exist?(typed) && File.read(typed) == "zq7\r" }
    puts 'PASS O-41: after the answer the reply pane keeps the answered N and typing goes on to it; F7 hands input back to the upper terminal'
  end
ensure
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(dir)
end
RUBY
