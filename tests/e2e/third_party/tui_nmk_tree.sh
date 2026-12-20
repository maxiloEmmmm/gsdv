#!/bin/sh
# The NMK view's cross-repository tree in the TUI, on a private tmux server: three repositories
# (orbitws with a coordination task whose References name a step in svc-b and one in svc-c), c1
# developing on svc-b's step (k1), c2 on svc-c's step waiting for the user's d5.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; all share one TUI session,
# each starts from the narrow tree): tree-status, fold, reference-jump, row-opens-doc,
# change-note, quit-unsaved (last: it quits the TUI).
# Example: tui_nmk_tree.sh target/release-fast/gsdv
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require 'digest'
require 'shellwords'
require 'timeout'
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')
require File.expand_path('tests/e2e/fixtures/xxh3.rb')

E2eCases.declare({
  'tree-status' => 'all repositories in one tree; F5 widens it: full titles and statuses (K1 开发中, 等 d5 · N 分钟); no 进度 tab',
  'fold' => 'the ▾ of a repository folds it: its rows go, the folded row shows (1) K1 开发中; ▸ brings them back',
  'reference-jump' => 'a ↗ svc-b#bbbbbb row under the coordination task jumps to bbbbbb in folded svc-b: unfolded, selected',
  'row-opens-doc' => 'a click on a tree row opens its Markdown in the center and narrows the tree',
  'change-note' => 'F5 then `e`, text, Enter on the fav task: its owner N reads 用户对 orbitws#p001/t001 fav 说：… and opens in the center',
  'quit-unsaved' => 'Ctrl+Q with an unsaved Markdown edit asks (退出前保存修改？); Cancel keeps the TUI, Discard quits it',
})

# Run only against the private tmux server. Example: tmux('send-keys', '-t', @pane, 'F5').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Poll until the block returns a value. Example: until_true('tree') { screen.include?('svc-b') }.
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  abort "FAIL timed out: #{label}\n#{screen rescue ''}"
end

# East Asian Wide/Fullwidth code points take two terminal cells.
WIDE = /[ᄀ-ᅟ⺀-〾ぁ-㏿㐀-䶿一-鿿ꀀ-꓏가-힣豈-﫿︐-︙︰-﹫！-｠￠-￦]/

# Terminal cells a string occupies. Example: cells('工作区') -> 6.
def cells(text)
  text.each_char.sum { |ch| ch.match?(/\p{Mn}/) ? 0 : ch.match?(WIDE) ? 2 : 1 }
end

# Screen line holding `label` and its 0-based row, waiting for it. Example: line_of('svc-b').
def line_of(label)
  frame = until_true("missing #{label}") { text = screen; text if text.include?(label) }
  row = frame.lines.index { |line| line.include?(label) }
  [frame.lines[row].chomp, row]
end

# 1-based cell `dx` cells right of where `label` starts. Example: at('t001 fav') -> [9, 6].
def at(label, dx = 0)
  line, row = line_of(label)
  [cells(line.split(label, 2).first) + 1 + dx, row + 1]
end

# One SGR left press and release. Example: click(10, 3).
def click(x, y)
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x};#{y}M\e[<0;#{x};#{y}m")
end

# Send named keys. Example: key('F5').
def key(*names)
  tmux('send-keys', '-t', @pane, *names)
end

# The tree's rows (upper left quarter) whose text matches. Example: rows(/bbbbbb Delete/).
def tree_lines(pattern)
  screen.lines.first(@height / 2).select { |line| line.match?(pattern) }
end

# Back to the narrow tree with nothing open in the center: close an N terminal, give the tree
# its keys back. Example: reset at the start of every case.
def reset
  key('Escape')
  sleep 0.3
  key('F7') if screen.include?('[F7 Back]')
  until_true('the center did not close') { !screen.include?('[F7 Back]') }
  key('Escape')
  sleep 0.3
end

# Commit everything in a fixture repository with a local identity. Example: commit('/w/svc-b').
def commit(dir)
  [%w[init -q -b main], %w[config user.name NMK-Fixture], %w[config user.email nmk@example.test],
   %w[add -A], %w[commit -qm base]].each do |args|
    _, err, ok = Open3.capture3('git', '-C', dir, *args)
    abort "fixture git #{args.first} in #{dir}: #{err}" unless ok.success?
  end
end

# One repository with a spec on main: root id, project dir, task file and its text. Example:
# spec_repo('/w/svc-b', 'r002', 'p002.api', 't002.task-del.md', "## [ ]bbbbbb …").
def spec_repo(dir, root, project, task, text)
  FileUtils.mkdir_p(File.join(dir, 'gsdv-spec', 'ps', project))
  File.write(File.join(dir, 'gsdv-spec', "#{root}.root.md"), "# #{File.basename(dir)}\n\n目标分支：main\n")
  File.write(File.join(dir, 'gsdv-spec', 'ps', project, 'root.md'), "# #{project.split('.').last}\n")
  File.write(File.join(dir, 'gsdv-spec', 'ps', project, task), text)
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.realpath('tests/e2e/fixtures/nmk_provider.rb')
@socket = "gsdv-nmk-tree-#{Process.pid}"
@pane = 'tree:0.0'
@height = 50
dir = Dir.mktmpdir('nmk-tree', '/tmp')
begin
  tmp = File.realpath(dir)
  workspace = File.join(tmp, 'orbitws')
  @store = File.join(tmp, 'store', 'store.json')
  @providers = File.join(tmp, 'providers')
  bin = File.join(tmp, 'bin')
  FileUtils.mkdir_p([workspace, @providers, File.dirname(@store), tmp + '/home', bin])
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  long = 'Delete API endpoint and its audit trail for removed favourites'
  spec_repo(File.join(workspace, 'svc-b'), 'r002', 'p002.api', 't002.task-del.md',
            "# Delete\n\n## [ ]bbbbbb #{long}\nOpen.\n\n## [ ]eeeeee Delete UI\nOpen.\n")
  commit(File.join(workspace, 'svc-b'))
  spec_repo(File.join(workspace, 'svc-c'), 'r003', 'p003.ops', 't003.task-clean.md',
            "# Clean\n\n## [ ]cccccc Clean cache\nOpen.\n")
  commit(File.join(workspace, 'svc-c'))
  File.write(File.join(workspace, '.gitignore'), "svc-b/\nsvc-c/\n")
  spec_repo(workspace, 'r001', 'p001.coord', 't001.task-fav.md', <<~MD)
    # Fav

    意图：fav-delete

    删除收藏横跨三个仓库 [1] [2]。

    ## [ ]aaaaaa Local part
    Root side.

    ## References
    [1] svc-b#bbbbbb — 后端删除
    [2] svc-c#cccccc — 清理缓存
  MD
  commit(workspace)
  fav_doc = File.join(workspace, 'gsdv-spec', 'ps', 'p001.coord', 't001.task-fav.md')

  # The ledger: c1 developing on svc-b's bbbbbb by k1; c2 on svc-c's cccccc held for the
  # user's d5 since 12 minutes.
  bstep = "n-#{Xxh3.hex('svc-b')}-r002-p002-t002-bbbbbb"
  cstep = "n-#{Xxh3.hex('svc-c')}-r003-p003-t003-cccccc"
  since = (Time.now.to_f * 1000).to_i - 12 * 60_000
  changes = {
    c1: {source_n: 'n-ws', node: bstep, manager: 'm1', kind: 'development', text: 'Delete API',
         workers: ['k1'], results: {}, reviews: []},
    c2: {source_n: 'n-ws', node: cstep, manager: 'm1', kind: 'development', text: 'Clean cache',
         workers: [], results: {}, reviews: [],
         blocks: [{id: 7, action: {work: {agent: 'm1'}}, reason: '', since: since, waits_for: [{decision: 'd5'}]}]},
  }
  decisions = {d5: {source_n: 'n-ws', manager: '', change_id: '', kind: 'user', question: 'Keep the cache?', answer: nil}}
  nmk = {enabled: true, managers: {m1: 'M1'}, workers: {k1: {manager: 'm1', label: 'K1'}},
         changes: changes, decisions: decisions}
  LeaseGate.local(workspace)
  File.write(@store, {active: 0, language: 'chinese', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  env = ['env', '-i', "HOME=#{tmp}/home", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{tmp}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@providers}", 'LANG=en_US.UTF-8',
         'TERM=xterm-256color']
  command = Shellwords.join([*env, binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '200', '-y', @height.to_s, '-c', workspace, '-s', 'tree', "exec #{command}")
  until_true('the tree with all three repositories') do
    text = screen
    %w[orbitws svc-b svc-c].all? { |repo| text.include?("[ ▤ ] #{repo}") }
  end

  if E2eCases.run?('tree-status')
    reset
    # Narrow: the long step title is cut with "…" after its ID.
    narrow = until_true('bbbbbb row') { tree_lines(/bbbbbb Delete/).first }
    abort "FAIL narrow row not cut: #{narrow}" if narrow.include?(long) || !narrow.include?('…')
    # F5 gives the tree the keyboard: widened, the full title with its K and stage on one row,
    # the waiting step with what it waits for and how long.
    key('F5')
    until_true('wide tree: full title and K1 开发中') do
      tree_lines(/bbbbbb #{Regexp.escape(long)} >_.*K1 开发中/).any?
    end
    waiting = until_true('wide tree: 等 d5 with its time') { tree_lines(/cccccc Clean cache >_.*等 d5 · \d+ 分钟/).first }
    minutes = waiting[/等 d5 · (\d+) 分钟/, 1].to_i
    abort "FAIL waiting time #{minutes} min, expected about 12" unless (11..14).cover?(minutes)
    # The reply area keeps 待确认 and 文档变更; 进度 is gone.
    header = until_true('reply header') { screen.lines.find { |line| line.include?('待确认') } }
    abort "FAIL the 进度 tab is still there: #{header}" if header.include?('进度')
    abort "FAIL 文档变更 tab missing: #{header}" unless header.include?('文档')
    key('Escape')
    until_true('Esc did not narrow the tree') { tree_lines(/bbbbbb #{Regexp.escape(long)}/).empty? }
    puts 'PASS tree-status: three repositories, cut titles narrow, full titles and statuses wide, no 进度 tab'
  end

  if E2eCases.run?('fold')
    reset
    until_true('svc-b open with its step') { tree_lines(/bbbbbb Delete/).any? }
    x, y = at('[ ▤ ] svc-b', -2)
    click(x, y)
    until_true('svc-b did not fold') { tree_lines(/bbbbbb Delete/).empty? }
    folded = until_true('folded svc-b row') { tree_lines(/▸ \[ ▤ \] svc-b/).first }
    abort "FAIL folded svc-b lacks (1) K1 开发中: #{folded}" unless folded.match?(/\(1\) K1 开发中/)
    click(x, y)
    until_true('svc-b did not unfold') { tree_lines(/▾ \[ ▤ \] svc-b/).any? && tree_lines(/bbbbbb Delete/).any? }
    puts 'PASS fold: ▾ folds svc-b (row shows (1) K1 开发中), ▸ unfolds it'
  end

  if E2eCases.run?('reference-jump')
    reset
    # svc-b folded by the user, then the coordination task opened down to its ↗ rows.
    x, y = at('[ ▤ ] svc-b', -2)
    click(x, y)
    until_true('svc-b did not fold') { tree_lines(/bbbbbb Delete/).empty? }
    unless tree_lines(/svc-b#bbbbbb/).any?
      click(*at('p001 coord', -2)) if tree_lines(/▸ p001 coord/).any?
      until_true('p001 did not open') { tree_lines(/t001 fav/).any? }
      click(*at('t001 fav', -2)) if tree_lines(/▸ t001 fav/).any?
    end
    until_true('↗ rows under fav') { tree_lines(/↗ svc-b#bbbbbb/).any? && tree_lines(/↗ svc-c#cccccc/).any? }
    click(*at('↗ svc-b#bbbbbb', 4))
    # The jump unfolds svc-b and selects bbbbbb: the selected row carries [改].
    selected = until_true('bbbbbb not selected after the jump') { tree_lines(/bbbbbb Delete.*\[改\]/).first }
    abort "FAIL svc-b not unfolded: #{screen}" unless tree_lines(/▾ \[ ▤ \] svc-b/).any?
    puts "PASS reference-jump: ↗ svc-b#bbbbbb unfolded svc-b and selected #{selected.strip[0, 40]}"
  end

  if E2eCases.run?('row-opens-doc')
    reset
    unless tree_lines(/t001 fav/).any?
      click(*at('p001 coord', -2))
      until_true('p001 did not open') { tree_lines(/t001 fav/).any? }
    end
    click(*at('t001 fav', 1))
    until_true('the fav document did not open in the center') { screen.include?('删除收藏横跨三个仓库') }
    abort 'FAIL the tree stayed wide after opening a document' if tree_lines(/cccccc Clean cache >_.*等 d5/).any? && screen.include?('─' * 150)
    puts 'PASS row-opens-doc: a click on t001 fav opens its Markdown in the center'
  end

  if E2eCases.run?('change-note')
    reset
    unless tree_lines(/t001 fav/).any?
      click(*at('p001 coord', -2))
      until_true('p001 did not open') { tree_lines(/t001 fav/).any? }
    end
    click(*at('t001 fav', 1))
    until_true('fav not selected') { tree_lines(/t001 fav.*\[改\]/).any? }
    # `e` is the tree's only while it has the keyboard (F5): stray typing writes nothing.
    key('F5')
    key('e')
    until_true('the 改 input did not open') { screen.include?('对 orbitws#t001 fav 说：') }
    tmux('send-keys', '-l', '-t', @pane, '先做后端')
    until_true('typed text not shown') { screen.include?('说：先做后端') }
    key('Enter')
    messages = File.join(@providers, Digest::SHA256.hexdigest('n-i-fav-delete') + '.messages')
    note = '用户对 orbitws#p001/t001 fav 说：先做后端'
    until_true('the owner N did not read the note', 60) { File.exist?(messages) && File.read(messages).include?(note) }
    until_true('the owner N did not open in the center') { screen.match?(/N · fav-delete\s+·\s+codex/) }
    puts "PASS change-note: n-i-fav-delete read 「#{note}」 and opened in the center"
  end

  if E2eCases.run?('quit-unsaved')
    reset
    unless tree_lines(/t001 fav/).any?
      click(*at('p001 coord', -2))
      until_true('p001 did not open') { tree_lines(/t001 fav/).any? }
    end
    click(*at('t001 fav', 1))
    until_true('the fav document did not open') { screen.include?('删除收藏横跨三个仓库') }
    click(*at('[编辑]', 1))
    until_true('edit mode') { screen.include?('删除收藏横跨三个仓库') }
    sleep 0.3
    tmux('send-keys', '-l', '-t', @pane, 'zz')
    sleep 0.5
    key('C-q')
    until_true('Ctrl+Q with an unsaved edit did not ask') { screen.include?('退出前保存修改？') }
    key('c')
    until_true('Cancel did not close the prompt') { !screen.include?('退出前保存修改？') }
    sleep 0.5
    abort 'FAIL the TUI quit after Cancel' unless system('tmux', '-L', @socket, 'has-session', '-t', 'tree', err: File::NULL)
    key('C-q')
    until_true('the second Ctrl+Q did not ask') { screen.include?('退出前保存修改？') }
    key('d')
    until_true('Discard did not quit') { !system('tmux', '-L', @socket, 'has-session', '-t', 'tree', err: File::NULL) }
    abort 'FAIL the discarded edit reached the file' if File.read(fav_doc).include?('zz')
    puts 'PASS quit-unsaved: Ctrl+Q asks 退出前保存修改？, Cancel keeps the TUI, Discard quits without writing'
  end
ensure
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(dir)
end
RUBY
