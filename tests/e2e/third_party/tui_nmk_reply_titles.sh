#!/bin/sh
# NMK reply clicks in the TUI, one N per intent: two clones (repos/webapp, repos/webapp-fork) with
# the same project and task names; their steps carry intents, and the workspace directory is named
# like the repo "webapp-fork", whose root (no intent) is the workspace N's. The ledger, written with
# one N per node, has a question for the user from each node's old N. Private tmux server, stub
# providers (nmk_provider.rb), isolated HOME / GSDV_STORE_PATH.
#
# Proves (PASS): the divider row between the reply list and the M tab row ("[○ M1 ›]") opens
# nothing; the last reply's detail row opens that N and its questions in the right panel; the M1
# tab's "›]" opens M1.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them): reply-clicks.
# Example: sh tests/e2e/third_party/tui_nmk_reply_titles.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require 'shellwords'
require 'timeout'
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'reply-clicks' => 'the divider above the M tabs takes no click, the last reply detail row opens its N and question panel, the M1 tab opens M1',
})
require File.expand_path('tests/e2e/fixtures/xxh3.rb')

# Print the screen and stop. Example: fail('x').
def fail(message)
  abort "FAIL: #{message}\nscreen:\n#{(screen rescue '')}"
end

# Poll until the block returns a value. Example: until_true('x') { File.exist?(path) }.
def until_true(label, seconds = 40)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  fail("timed out: #{label}")
end

# Run against the private tmux server only. Example: tmux('send-keys', '-t', 'rt:0.0', 'F8').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Commit a directory with the test HOME's identity. Example: git(dir, 'init', '-q', '-b', 'main').
def git(dir, *args)
  _, err, status = Open3.capture3({'HOME' => @home, 'GIT_CONFIG_NOSYSTEM' => '1'}, 'git', '-C', dir, *args)
  fail("git #{args.join(' ')} in #{dir}: #{err}") unless status.success?
end

# The reply area's tab header: full names, or the compact ones in a narrow list.
# Example: "Awaiting reply 8 │ Progress │ Document changes 2", "Replies 8│Prog│Docs 2".
HEADER = /\A(Awaiting reply|Replies \d)/

# Reply rows below the reply tab header: [row index, title] with the count and the
# column divider cut off. Example: [[30, "webapp / … / 读取设置"], …].
def reply_rows(frame)
  lines = frame.lines
  head = lines.index { |line| line.match?(HEADER) }
  return [] unless head
  lines.each_index.select { |i| i > head }.filter_map do |i|
    left = lines[i].split('│', 2).first.to_s
    title = left.sub(/\s+\d+\s*\z/, '')
    [i, title.strip] if title != left
  end
end

# One SGR left press and release. Example: click(3, 30).
def click(x, y)
  tmux('send-keys', '-l', '-t', 'rt:0.0', "\e[<0;#{x};#{y}M\e[<0;#{x};#{y}m")
end

# Left-column cells of a screen row (before the column divider). Example: left("ab  │x") -> "ab  ".
def left(line)
  line.to_s.chomp.split('│', 2).first.to_s
end

# Index of the M tab row ("[○ M1 ›]" in the left column). Example: m_tab_row(frame) -> 52.
def m_tab_row(frame)
  frame.lines.index { |line| left(line).match?(/\A\[\S M1 ›\]/) }
end

binary = File.expand_path(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
@tmp = Dir.mktmpdir('grt', '/tmp')
@socket = "gsdv-reply-titles-#{Process.pid}"
@pane = 'rt:0.0'
begin
  root = File.join(@tmp, 'r')
  # Named like the repo repos/webapp-fork: the workspace N and that repo N must read apart.
  workspace = File.join(root, 'webapp-fork')
  log = File.join(root, 'providers')
  store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  bin = File.join(root, 'bin')
  FileUtils.mkdir_p([workspace, log, File.dirname(store), @home, bin], mode: 0o700)
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(File.join(@home, '.gitconfig'), "[user]\n\tname = RT Fixture\n\temail = rt@example.test\n")
  long = '重新校验全部设置并生成新索引文件'
  slashed = '输入 / 输出格式'
  # An intent name (M2's tab, a Progress heading) longer than a narrow column.
  intent = 'dark-mode-settings-page-redesign'
  # One repository with project a1b2.重构 and the given task files, committed on main.
  # Example: spec_repo.('repos/webapp', 'wa01', {'c3d4.task-接口.md' => text}).
  spec_repo = lambda do |rel, root_id, tasks|
    dir = File.join(workspace, rel)
    project = File.join(dir, 'gsdv-spec', 'ps', 'a1b2.重构')
    FileUtils.mkdir_p(project)
    File.write(File.join(dir, 'gsdv-spec', "#{root_id}.root.md"), "# #{File.basename(rel)}\n\n目标分支：main\n")
    File.write(File.join(project, 'root.md'), "# 重构\n")
    tasks.each { |file, text| File.write(File.join(project, file), text) }
    git(dir, 'init', '-q', '-b', 'main')
    git(dir, 'add', '-A')
    git(dir, 'commit', '-q', '-m', 'fixture')
  end
  # Each step's own intent (one N per intent); the long one is cut in a narrow list.
  long_intent = 'rebuild-settings-index-files'
  step = ->(id, title, owner) { "## [ ]#{id} #{title}\n意图：#{owner}\n\n说明。\n" }
  spec_repo.('repos/webapp', 'wa01',
             'c3d4.task-接口.md' => step.('aaaa01', '读取设置', intent) + "\n" + step.('aaaa02', '验收用例', 'acceptance'),
             'e5f6.task-应用.md' => step.('aaaa03', '验收用例', 'acceptance') + "\n" + step.('aaaa04', slashed, 'io-format'))
  spec_repo.('repos/webapp-fork', 'wf01',
             'c3d4.task-接口.md' => step.('bbbb01', '读取设置', 'read-settings') + "\n" + step.('bbbb02', long, long_intent))
  n = ->(rel, repo, task, step) { "n-#{Xxh3.hex(rel)}-#{repo}-a1b2-#{task}-#{step}" }
  sources = {
    'c1' => n.('repos/webapp', 'wa01', 'c3d4', 'aaaa01'),
    'c2' => n.('repos/webapp-fork', 'wf01', 'c3d4', 'bbbb01'),
    'c3' => n.('repos/webapp', 'wa01', 'c3d4', 'aaaa02'),
    'c4' => n.('repos/webapp', 'wa01', 'e5f6', 'aaaa03'),
    'c5' => n.('repos/webapp-fork', 'wf01', 'c3d4', 'bbbb02'),
    'c6' => 'n-ws',
    'c7' => n.('repos/webapp', 'wa01', 'e5f6', 'aaaa04'),
    'c8' => "n-#{Xxh3.hex('repos/webapp-fork')}-wf01"
  }
  changes = sources.to_h do |id, source|
    [id, {source_n: source, manager: 'm1', kind: 'development', text: "work #{id}", workers: [], results: {}, reviews: []}]
  end
  # c1 is on the intent line of M2, whose name is longer than a narrow column, and waits for d1:
  # d1's row reads "Question [detail] Question 1?" with "d1 → blocks c1" on the right.
  changes['c1'].merge!(manager: 'm2', intent: intent,
                       blocks: [{id: 7, action: {work: {agent: 'm2'}}, reason: '', since: 0,
                                 waits_for: [{decision: 'd1'}]}])
  decisions = sources.each_with_index.to_h do |(id, source), index|
    # A question for the user (`ask-user`): the only kind of item in the reply list.
    ["d#{index + 1}", {source_n: source, manager: '', change_id: '', kind: 'user', question: "Question #{index + 1}?", answer: nil}]
  end
  decisions['d1'][:detail] = 'The plan in full.'
  nmk = {enabled: true, managers: {m1: 'M1', m2: intent}, intents: {intent => 'm2'}, changes: changes,
         decisions: decisions}
  LeaseGate.local(workspace)
  File.write(store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                     nmk_defaults: {agent: 'codex'}, workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{store}", "NMK_FIXTURE_DIR=#{log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color']
  command = Shellwords.join([*env, binary, 'tui', '--fps', '30'])
  # 80 rows: the lower half fits all eight replies (rule, title, 16 rows, divider) unscrolled.
  tmux('new-session', '-d', '-x', '200', '-y', '80', '-c', workspace, '-s', 'rt', "exec #{command}")
  until_true('NMK view did not open') do
    text = screen
    tmux('send-keys', '-t', 'rt:0.0', 'F8') if text.include?('[Ctrl+Q]') && !text.include?('Awaiting reply')
    sleep 0.5 unless text.include?('Awaiting reply')
    text.include?('Awaiting reply')
  end

  # Every case below starts once the six reply titles (one per N) are drawn.
  until_true('reply titles') { reply_rows(screen).size == 6 }

  if E2eCases.run?('reply-clicks')
    # The divider between the reply list and the M tabs takes no click; the reply and M1 tab open their panes.
    frame = screen
    lines = frame.lines
    last = reply_rows(frame).map(&:first).max
    tab = m_tab_row(frame) or fail('no M1 tab row')
    divider = tab - 1
    detail = left(lines[last + 1]).strip
    fail("the last reply's detail row is empty: #{lines[last + 1].inspect}") if detail.empty?
    # The divider row is no click target.
    click(3, divider + 1)
    sleep 1
    fail('clicking the divider opened a pane') if screen.match?(/·\s+codex/)
    click(3, last + 2)
    until_true('clicking the last reply detail row did not open its N') do
      text = screen
      text.match?(/·\s+codex/) && text.scan(detail).size >= 2
    end
    tmux('send-keys', '-t', 'rt:0.0', 'F7')
    until_true('F7 did not close the reply pane') { !screen.match?(/·\s+codex/) }
    # The reply row also opened its N's questions in the right panel; it stays open from here on.
    until_true('the reply row did not open its question panel') { screen.lines.index { |l| l.include?('● Question') } }
    frame = screen
    tab = m_tab_row(frame) or fail('no M1 tab row after closing the reply')
    click(left(frame.lines[tab]).index('›]') + 1, tab + 1)
    until_true('clicking the M1 tab did not open M1') { screen.match?(/M1\s+·\s+codex/) }
    puts 'PASS clicks: the divider takes no click, the reply row and the M1 tab open their panes'
    tmux('send-keys', '-t', 'rt:0.0', 'F7')
    until_true('F7 did not close the M1 pane') { !screen.match?(/M1\s+·\s+codex/) }
  end
ensure
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(@tmp)
end
RUBY
