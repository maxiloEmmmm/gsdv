#!/bin/sh
# Drive NMK context menus in the terminal UI on a private tmux server: every K row answers
# left and right clicks, a click beside an open menu closes it without running the item on that
# row, text typed on the Workflow writes nothing to the ledger, an unused extra scheduler can be
# deleted from its menu, and a reply pane that closes under the user holds keys with a notice.
# Example: tui_nmk_menu.sh target/debug/gsdv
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

# Run only against the private tmux server. Example: capture the pane.
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Visible terminal cells. Example: screen.include?('K9').
def screen
  tmux('capture-pane', '-p', '-t', 'menu:0.0')
end

# Poll until the block returns a value. Example: wait for the menu.
def until_true(label, seconds = 20)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  abort "timed out: #{label}\n#{screen}"
end

# Cell of a visible label, 1-based. Example: at('Worker9') -> [87, 9].
def at(label, dx = 1)
  frame = until_true("missing #{label}") { text = screen; text if text.include?(label) }
  row = frame.lines.index { |line| line.include?(label) }
  [frame.lines[row].index(label) + 1 + dx, row + 1]
end

# One SGR press and release at the same cell. Example: click(10, 3, 2) is a right click.
def click(x, y, button)
  tmux('send-keys', '-l', '-t', 'menu:0.0', "\e[<#{button};#{x};#{y}M\e[<#{button};#{x};#{y}m")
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

ROOT_N = 'n-root-r001'
KEYBOARD_N = 'n-root-r001-p001-t001-aaaaaa'
binary = File.realpath(ARGV.fetch(0))
fixture = File.realpath('tests/e2e/fixtures/nmk_provider.rb')
@socket = "gsdv-nmk-menu-#{Process.pid}"
dir = Dir.mktmpdir('nmk-menu', '/tmp')
begin
  tmp = File.realpath(dir)
  workspace = File.join(tmp, 'workspace')
  project = File.join(workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  @store = File.join(tmp, 'store', 'store.json')
  bin = File.join(tmp, 'bin')
  FileUtils.mkdir_p([project, File.join(tmp, 'providers'), File.dirname(@store), tmp + '/home', bin])
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(workspace + '/gsdv-spec/r001.root.md', "# Requirements\n")
  File.write(project + '/root.md', "# Desktop\n")
  File.write(project + '/t001.task-navigation.md', "# Navigation\n\n## [ ]aaaaaa Keyboard\n")
  # Fourteen Ks wrap into three rows at 240 columns; M2 was created by mistake and owns nothing.
  # The workspace is paused, so no click may start an agent unless it means to.
  workers = (1..14).to_h { |i| ["k#{i}", {manager: 'm1', label: "Worker#{i}"}] }
  # The repo N is assigned to M2, so a stray assignment back to M1 shows in the ledger.
  nmk = {enabled: true, managers: {m1: 'M1', m2: 'M2'}, workers: workers, changes: {},
         assignments: {ROOT_N => 'm2'},
         environment_pause: {manager: 'm1', reported_by: 'user', reason: 'Paused by the user'}}
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  env = ['env', '-i', "HOME=#{tmp}/home", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{tmp}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{tmp}/providers", 'LANG=en_US.UTF-8',
         'TERM=xterm-256color', 'GSDV_NMK_WORKTREES=0']
  command = Shellwords.join([*env, binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '240', '-y', '48', '-c', workspace, '-s', 'menu', "exec #{command}")
  until_true('NMK view') { screen.include?('Worker14') }

  # 1. A K on the second and third row answers a right click with its own menu.
  %w[Worker9 Worker8].each do |worker|
    x, y = at(worker)
    abort "#{worker} is not below the first K row" unless y > at('Worker1')[1]
    click(x, y, 2)
    until_true("#{worker} menu did not open") { screen.include?('Rename agent...') }
    tmux('send-keys', '-t', 'menu:0.0', 'Escape')
    until_true('menu did not close') { !screen.include?('Rename agent...') }
  end
  puts 'PASS right click on every K row opens its menu'

  # 2. A left click on a lower K opens its pane.
  x, y = at('Worker9')
  click(x, y, 0)
  until_true('Worker9 pane did not open') { screen.match?(/Worker9\s+·\s+codex/) }
  tmux('send-keys', '-t', 'menu:0.0', 'F7')
  until_true('pane did not close') { !screen.match?(/Worker9\s+·\s+codex/) }
  puts 'PASS left click on a lower K row opens it'

  # 3. Right-click M1: press and release open the menu and run nothing. A click beside the menu,
  # on the row of its first item (Start agent), closes it and runs nothing either.
  x, y = at('M1!')
  click(x, y, 2)
  frame = until_true('M1 menu did not open') { text = screen; text if text.include?('Start agent') }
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

  # 4. The same on the canvas menu: a click beside "New scheduler" creates no scheduler.
  x, y = at('Worker8')
  click(x, y + 6, 2)
  frame = until_true('canvas menu did not open') { text = screen; text if text.include?('New scheduler') }
  row = frame.lines.index { |line| line.include?('New scheduler') }
  right = frame.lines[row].index('│', frame.lines[row].index('New scheduler')) + 1
  click(right + 20, row + 1, 0)
  until_true('canvas menu stayed open') { !screen.include?('New scheduler') }
  sleep 1
  abort "a click beside the menu created a scheduler: #{registry['managers']}" unless registry['managers'].keys.sort == %w[m1 m2]
  puts 'PASS clicking beside the canvas menu creates nothing'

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
  abort "typed text changed an assignment: #{ledger['assignments']}" unless ledger['assignments'] == {ROOT_N => 'm2'}
  abort 'typed text confirmed recovery' unless ledger['environment_pause']
  # Enter opened the selected N, which is navigation; close it again.
  tmux('send-keys', '-t', 'menu:0.0', 'F7')
  until_true('opened N did not close') { screen.include?('M2') && !screen.include?('ignores typed text') }
  puts 'PASS typed text on the Workflow creates no scheduler, keeps assignments and the pause'

  # 6. The unused M2 can be deleted from its own menu.
  x, y = at('M2')
  click(x, y, 2)
  frame = until_true('M2 menu lacks Delete scheduler') { text = screen; text if text.include?('Delete scheduler') }
  row = frame.lines.index { |line| line.include?('Delete scheduler') }
  click(frame.lines[row].index('Delete scheduler') + 3, row + 1, 0)
  until_true('M2 was not deleted') { registry['managers'].keys == ['m1'] }
  until_true('M2 tab still painted') { !screen.include?('M2') }
  puts 'PASS an unused scheduler is deleted from its menu'
  tmux('kill-session', '-t', 'menu')

  # 7. The reply pane closes under the user (its N answered the last item) while the repo N's
  # terminal is open above: keys are held with a visible notice, reach neither that terminal
  # nor the Workflow, and Esc hands them back.
  reply_store = File.join(tmp, 'reply-store', 'store.json')
  FileUtils.mkdir_p([File.dirname(reply_store), File.join(tmp, 'reply-providers')])
  change = {source_n: KEYBOARD_N, manager: 'm1', kind: 'development', text: 'Keyboard', workers: [], results: {}, reviews: []}
  nmk = {enabled: true, managers: {m1: 'M1', m2: 'M2'}, assignments: {ROOT_N => 'm2'},
         changes: {c1: change},
         decisions: {d1: {source_n: KEYBOARD_N, manager: 'm1', change_id: 'c1', question: 'Which key opens search?', answer: nil}}}
  File.write(reply_store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                           workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  @store = reply_store
  providers = File.join(tmp, 'reply-providers')
  env = ['env', '-i', "HOME=#{tmp}/home", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{tmp}",
         "GSDV_STORE_PATH=#{reply_store}", "NMK_FIXTURE_DIR=#{providers}", 'LANG=en_US.UTF-8',
         'TERM=xterm-256color', 'GSDV_NMK_WORKTREES=0']
  command = Shellwords.join([*env, binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '200', '-y', '48', '-c', workspace, '-s', 'menu', "exec #{command}")
  frame = until_true('repo row missing') { text = screen; text if text.include?('↵') }
  row = frame.lines.index { |line| line.include?('Root') && line.include?('↵') }
  click(frame.lines[row].index('↵') + 1, row + 1, 0)
  until_true('repo N did not start above') { screen.include?("codex native session #{ROOT_N}") }
  frame = until_true('reply tab missing') { text = screen; text if text.include?('Which key opens search?') || text.include?('Keyboard') }
  row = frame.lines.rindex { |line| line.include?('Keyboard') }
  click(frame.lines[row].index('Keyboard') + 2, row + 1, 0)
  until_true('reply pane did not open') { screen.include?('d1  Which key opens search?') }
  n_env = File.join(providers, Digest::SHA256.hexdigest(KEYBOARD_N) + '.json')
  scope = JSON.parse(until_true('keyboard N did not start') { File.size?(n_env) && File.read(n_env) })
  scope = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  _, err, status = Open3.capture3(scope, binary, 'nmk', 'answer', 'd1', 'Ctrl+K')
  abort "answer failed: #{err}" unless status.success?
  until_true('no notice after the reply pane closed') { screen.include?('Reply pane closed') }
  tmux('send-keys', '-l', '-t', 'menu:0.0', 'marjie macOS')
  tmux('send-keys', '-t', 'menu:0.0', 'Enter')
  sleep 1
  typed = File.join(providers, Digest::SHA256.hexdigest(ROOT_N) + '.stdin')
  abort "held keys reached the upper terminal: #{File.read(typed)}" if File.exist?(typed)
  abort 'the notice went away while keys were held' unless screen.include?('Reply pane closed')
  ledger = registry
  abort "held keys created a scheduler: #{ledger['managers']}" unless ledger['managers'].keys.sort == %w[m1 m2]
  abort "held keys changed an assignment: #{ledger['assignments']}" unless ledger['assignments'] == {ROOT_N => 'm2'}
  tmux('send-keys', '-t', 'menu:0.0', 'Escape')
  until_true('Esc did not clear the notice') { !screen.include?('Reply pane closed') }
  tmux('send-keys', '-l', '-t', 'menu:0.0', 'zq7')
  tmux('send-keys', '-t', 'menu:0.0', 'Enter')
  until_true('after Esc the upper terminal did not get input') { File.exist?(typed) && File.read(typed) == "zq7\r" }
  puts 'PASS a reply pane closing under the user holds keys with a notice until Esc'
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
