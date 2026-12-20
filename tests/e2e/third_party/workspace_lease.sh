#!/bin/sh
# The workspace's test-machine lease gate and gsdv's lease set, on the real TUI (private tmux
# server, stub providers from nmk_provider.rb, isolated HOME and GSDV_STORE_PATH, Chinese UI).
# Each scene: a git workspace whose ledger holds open work for m1 (c1 assigned to k1), so m1
# starts as soon as the gate passes.
#
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one scene each):
# own-makefile  A Makefile with all four lease targets of its own: no question, m1 starts, the
#               Makefile is untouched, no .gsdv/lease.mk, AGENTS.md records 「工作区 Makefile（自带）」.
# ask-once      Nothing provides leases: 待确认 shows gsdv's question once with its three choices and
#               m1 does not start; after a restart it is still one question and m1 still waits.
# choose-gsdv   A Makefile with other rules and no AGENTS.md: clicking 「gsdv 开箱即用…」 appends only
#               `include .gsdv/lease.mk`, writes lease.mk, creates AGENTS.md with `## gsdv` and
#               the record, and m1 starts.
# choose-other  Clicking 「其他…」 records 「工作区 Makefile（自行提供，进行中）」, writes nothing else, the
#               gate stays closed (m1, k1 not started), n-ws starts with the [测试机租约] note; once
#               the Makefile has the four targets the next load records 「（自带）」 and m1 starts.
# leases        gsdv's set recorded, machines lab1 (with usage) and lab2: make lease-list shows
#               usage only where set; acquire; a second acquire names the holder and its INFO;
#               release only by the holder; take needs the current holder; the lease survives a
#               restart; take records taken_from; the new holder releases.
# Example: sh tests/e2e/third_party/workspace_lease.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'digest'
require 'fileutils'
require 'json'
require 'open3'
require 'shellwords'
require 'timeout'
require 'tmpdir'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'own-makefile' => 'own Makefile with the four lease targets: no question, nothing written but the AGENTS.md record, M starts',
  'ask-once' => 'no lease set: one gsdv question in 待确认, M not started, still one after a restart',
  'choose-gsdv' => 'clicking 「gsdv 开箱即用」 writes lease.mk, appends the include, creates AGENTS.md `## gsdv`; M starts',
  'choose-other' => 'clicking 「其他」: gate stays closed, n-ws started with the note; four own targets -> gate passes, M starts',
  'leases' => 'make lease-*: list usage, held error names holder and INFO, release only by holder, take needs holder, survives restart',
})

# The reply column cuts long rows: match their heads.
QUESTION = '问题 工作区没有测试机租约'
USE_GSDV = '[gsdv 开箱即用'
LOCAL = '[只在本机测试]'
OTHER = '[其他'
PROVIDING_LINE = '测试机租约：工作区 Makefile（自行提供，进行中）'
GSDV_LINE = '测试机租约：gsdv（机器登记在 .gsdv/machines.json，在工作区根目录用 make lease-* 申请和释放）'
OWN_LINE = '测试机租约：工作区 Makefile（自带）'

# Poll until the block returns a value. Example: until_true('m1 started') { File.exist?(path) }.
def until_true(label, seconds = 60)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  abort "FAIL timed out: #{label}\nscreen:\n#{(screen rescue '')}"
end

# Run against the private tmux server. Example: tmux('send-keys', '-t', @pane, 'F8').
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Fixture file prefix of an agent. Example: prefix('m1') + '.json'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# Whether an agent's process started since the scene began.
def started?(id)
  File.size?(prefix(id) + '.json')
end

# The recorded environment of a started agent.
def identity(id)
  until_true("#{id} did not start") { JSON.parse(File.read(prefix(id) + '.json')) if started?(id) }
end

# A workspace file's text, empty when missing. Example: file('AGENTS.md').
def file(name)
  File.read(File.join(@workspace, name)) rescue ''
end

# Start gsdv in the private tmux server and show the NMK view.
def launch
  command = Shellwords.join([*@env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '200', '-y', '60', '-c', @workspace, '-s', 'wl', "exec #{command}")
  until_true('gsdv did not start') { screen.include?('Ctrl+Q') }
  until_true('the NMK view did not open', 90) do
    tmux('send-keys', '-t', @pane, 'F8') unless screen.include?('◆ 工作区')
    sleep 1.5
    screen.include?('◆ 工作区')
  end
end

# Quit gsdv like the user (Ctrl+Q) and wait for it and its agents to end.
def quit
  pid = tmux('display-message', '-p', '-t', @pane, '#{pane_pid}').to_i
  procs = E2eCleanup.tree(pid)
  tmux('send-keys', '-t', @pane, 'C-q')
  until_true('gsdv did not quit', 30) do
    Process.kill(0, pid)
    false
  rescue Errno::ESRCH
    true
  end
  E2eCleanup.wait_exited(procs)
  E2eCleanup.stop_tmux(@socket)
end

# Click the painted text like the user (SGR press and release on its first cell + 1).
# Example: click('[只在本机测试]').
def click(text)
  frame = until_true("no #{text} on screen") { shown = screen; shown if shown.include?(text) }
  row = frame.lines.index { |line| line.include?(text) }
  line = frame.lines[row]
  x = line[0...line.index(text)].each_char.sum { |char| char.bytesize > 1 ? 2 : 1 } + 2
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# Run a make target of the workspace as an agent would. Example: make(m1, 'lease-list').
def make(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID').merge('GSDV_BIN' => @binary)
  Open3.capture3(env, 'make', '-s', *args, chdir: @workspace)
end

# Require a successful make run and decode its JSON reply.
def made(scope, *args)
  out, err, status = make(scope, *args)
  abort "FAIL make #{args.join(' ')}: #{err}" unless status.success?
  JSON.parse(out)
end

# Require a failed make run whose error says `reason`.
def refused(scope, reason, *args)
  _, err, status = make(scope, *args)
  abort "FAIL make #{args.join(' ')} was not refused with #{reason.inspect}: #{err}" if status.success? || !err.include?(reason)
end

# One scene: a committed workspace with `files`, a ledger with c1 for m1 and k1, gsdv running.
# Example: scene('own', 'Makefile' => "…") { … }.
def scene(name, files = {})
  @socket = "gsdv-wl-#{name}-#{Process.pid}"
  @pane = 'wl:0.0'
  dir = Dir.mktmpdir("wl-#{name}", '/tmp')
  root = File.realpath(dir)
  @workspace = File.join(root, 'workspace')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  FileUtils.mkdir_p([File.join(@workspace, 'gsdv-spec'), @log, File.dirname(@store), home, bin])
  abort 'could not clone binary' unless system('cp', '-c', @source, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |tool| File.symlink(fixture, File.join(bin, tool)) }
  File.write(File.join(@workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n\n目标分支：main\n")
  files.each do |path, text|
    FileUtils.mkdir_p(File.dirname(File.join(@workspace, path)))
    File.write(File.join(@workspace, path), text)
  end
  git = ['git', '-C', @workspace]
  abort 'cannot initialize fixture trunk' unless system(*git, 'init', '-q', '-b', 'main') &&
    system(*git, 'config', 'user.name', 'NMK Fixture') && system(*git, 'config', 'user.email', 'nmk@example.test') &&
    system(*git, 'add', '-A') && system(*git, 'commit', '-qm', 'base')
  nmk = {enabled: true, managers: {'m1' => 'Manager'}, workers: {'k1' => {manager: 'm1', label: 'Worker'}},
         changes: {'c1' => {source_n: 'n-root-r001', manager: 'm1', kind: 'research',
                            text: 'Check the lab', workers: ['k1'], results: {}}}}
  File.write(@store, {active: 0, language: 'chinese', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  host_path = ENV.fetch('PATH').split(':').reject { |path| %w[codex claude].any? { |tool| File.executable?(File.join(path, tool)) } }
  @env = ['env', '-i', "HOME=#{home}", "PATH=#{[bin, *host_path].join(':')}", "TMPDIR=#{root}",
          "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
          'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600',
          'GSDV_NMK_CONNECT_TIMEOUT_SECS=30']
  launch
  yield
  puts "PASS #{name}"
rescue SystemExit, StandardError
  puts(screen) rescue nil
  raise
ensure
  E2eCleanup.stop_tmux(@socket) rescue nil
  E2eCleanup.remove_dir(dir) if dir
end

@source = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })

if E2eCases.run?('own-makefile')
  own = "lease-acquire lease-release:\n\t@echo mine\nlease-take:\n\t@echo mine\nlease-list:\n\t@echo mine\n"
  scene('own-makefile', 'Makefile' => own) do
    identity('m1')
    until_true('AGENTS.md records the own Makefile') { file('AGENTS.md') == "## gsdv\n\n#{OWN_LINE}\n" }
    abort 'FAIL the own Makefile was touched' unless file('Makefile') == own
    abort 'FAIL lease.mk was written for an own Makefile' if File.exist?(File.join(@workspace, '.gsdv', 'lease.mk'))
    abort 'FAIL the question showed with an own Makefile' if screen.include?(QUESTION)
  end
end

if E2eCases.run?('ask-once')
  scene('ask-once') do
    2.times do |round|
      frame = until_true("question in 待确认 (round #{round})") { shown = screen; shown if shown.include?(QUESTION) }
      abort "FAIL question shown #{frame.scan(QUESTION).size} times" unless frame.scan(QUESTION).size == 1
      abort 'FAIL choices missing' unless frame.include?(USE_GSDV) && frame.include?(LOCAL) && frame.include?(OTHER)
      sleep 3
      abort 'FAIL m1 started before the answer' if started?('m1')
      abort 'FAIL k1 started before the answer' if started?('k1')
      abort 'FAIL gsdv wrote files before the answer' unless file('AGENTS.md').empty? && file('Makefile').empty?
      if round.zero?
        quit
        launch
      end
    end
  end
end

if E2eCases.run?('choose-gsdv')
  rules = "all:\n\t@echo all\n"
  scene('choose-gsdv', 'Makefile' => rules) do
    until_true('question in 待确认') { screen.include?(QUESTION) }
    abort 'FAIL m1 started before the answer' if started?('m1')
    click(USE_GSDV)
    identity('m1')
    until_true('AGENTS.md created with the record') { file('AGENTS.md') == "## gsdv\n\n#{GSDV_LINE}\n" }
    abort "FAIL Makefile: #{file('Makefile').inspect}" unless file('Makefile') == "#{rules}include .gsdv/lease.mk\n"
    abort 'FAIL lease.mk missing' unless file('.gsdv/lease.mk').include?('lease-acquire:')
    until_true('the question left 待确认') { !screen.include?(QUESTION) }
  end
end

if E2eCases.run?('choose-other')
  scene('choose-other') do
    until_true('question in 待确认') { screen.include?(QUESTION) }
    click(OTHER)
    until_true('AGENTS.md records the own Makefile in progress') { file('AGENTS.md') == "## gsdv\n\n#{PROVIDING_LINE}\n" }
    identity('n-ws')
    until_true('n-ws got the lease note') { (File.read(prefix('n-ws') + '.messages') rescue '').include?('[测试机租约]') }
    until_true('the question left 待确认') { !screen.include?(QUESTION) }
    sleep 3
    abort 'FAIL m1 started while the user provides the targets' if started?('m1')
    abort 'FAIL k1 started while the user provides the targets' if started?('k1')
    abort 'FAIL gsdv wrote a Makefile or lease.mk for 其他' if File.exist?(File.join(@workspace, 'Makefile')) ||
      File.exist?(File.join(@workspace, '.gsdv', 'lease.mk'))
    File.write(File.join(@workspace, 'Makefile'), "lease-acquire lease-release lease-take lease-list:\n\t@echo mine\n")
    quit
    launch
    identity('m1')
    until_true('AGENTS.md records the own Makefile') { file('AGENTS.md') == "## gsdv\n\n#{OWN_LINE}\n" }
  end
end

if E2eCases.run?('leases')
  machines = {lab1: {address: '192.168.32.69', usage: '额外支持云平台业务'}, lab2: {address: '192.168.32.70'}}
  files = {'AGENTS.md' => "# Rules\n\n## gsdv\n\n#{GSDV_LINE}\n", '.gsdv/machines.json' => machines.to_json}
  scene('leases', files) do
    m1 = identity('m1')
    until_true('lease.mk installed') { file('Makefile').include?('include .gsdv/lease.mk') && File.exist?(File.join(@workspace, '.gsdv', 'lease.mk')) }
    other = m1.merge('GSDV_AGENT_ID' => 'k9')
    listed = made(m1, 'lease-list').fetch('machines')
    abort "FAIL list: #{listed}" unless listed.map { |row| row['machine'] } == %w[lab1 lab2] &&
      listed[0]['usage'] == '额外支持云平台业务' && !listed[1].key?('usage') && listed.all? { |row| row['lease'].nil? }
    refused(m1, 'registered: lab1, lab2', 'lease-acquire', 'MACHINE=lab9')
    taken = made(m1, 'lease-acquire', 'MACHINE=lab1', 'INFO={"purpose":"e2e run","contact":"m1 tell"}')
    abort "FAIL acquire: #{taken}" unless taken.dig('lease', 'info', 'holder') == 'workspace/m1'
    refused(other, 'held by workspace/m1', 'lease-acquire', 'MACHINE=lab1')
    refused(other, '"purpose":"e2e run"', 'lease-acquire', 'MACHINE=lab1')
    refused(other, 'only its holder releases it', 'lease-release', 'MACHINE=lab1')
    refused(other, '--from must name the current holder', 'lease-take', 'MACHINE=lab1', 'FROM=workspace/k3')
    quit
    launch
    m1 = identity('m1')
    other = m1.merge('GSDV_AGENT_ID' => 'k9')
    kept = made(other, 'lease-list').fetch('machines').first
    abort "FAIL lease lost over the restart: #{kept}" unless kept.dig('lease', 'info', 'holder') == 'workspace/m1'
    over = made(other, 'lease-take', 'MACHINE=lab1', 'FROM=workspace/m1', 'INFO={"purpose":"take over"}')
    abort "FAIL take: #{over}" unless over.dig('lease', 'taken_from') == 'workspace/m1' &&
      over.dig('lease', 'info', 'holder') == 'workspace/k9'
    refused(m1, 'only its holder releases it', 'lease-release', 'MACHINE=lab1')
    made(other, 'lease-release', 'MACHINE=lab1')
    abort 'FAIL lab1 still held' unless made(m1, 'lease-list').fetch('machines').first['lease'].nil?
  end
end
RUBY
