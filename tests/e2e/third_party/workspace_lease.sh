#!/bin/sh
# The workspace's test-machine lease gate and gsdv's lease set, on the real TUI (private tmux
# server, stub providers from nmk_provider.rb, isolated HOME and GSDV_STORE_PATH, Chinese UI).
# Each scene: a git workspace whose ledger holds open work for m1 (c1 assigned to k1), so m1
# starts as soon as the gate passes.
#
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one scene each):
# own-makefile  A Makefile with all four lease targets of its own: m1 starts, n-ws gets no
#               [测试机租约] note, the Makefile is untouched, no .gsdv/lease.mk, AGENTS.md records
#               「工作区 Makefile（自带）」.
# discuss-once  Nothing provides leases: n-ws starts with the [测试机租约] note, m1 and k1 do not
#               start, nothing is written; after an n-ws turn ends there is still one note.
# setup-gsdv    A Makefile with other rules and no AGENTS.md: n-ws runs `gsdv lease setup gsdv`,
#               which appends only `include .gsdv/lease.mk`, writes lease.mk, creates AGENTS.md
#               with `## gsdv` and the record, prints the line, and m1 starts.
# setup-local   n-ws runs `gsdv lease setup local`: AGENTS.md records local-only, no Makefile,
#               m1 starts.
# own-later     AGENTS.md has older gsdv's 「自行提供，进行中」: read as no choice (note, m1 waits);
#               once the Makefile has the four targets and an n-ws turn ends, AGENTS.md records
#               「（自带）」 and m1 starts.
# leases        gsdv's set recorded, machines lab1 (with usage) and lab2: make lease-list shows
#               usage only where set; bad RESOURCES syntax is refused; shared+shared coexist; an
#               exclusive request names every conflicting holder and its INFO and changes nothing
#               (all or nothing); omitted RESOURCES is `*` and conflicts with any resource, another
#               holder's `*` with everything; acquiring again is `already`, shared -> exclusive
#               upgrades only without other sharers; partial release; release only by the holder;
#               leases survive a restart and an older gsdv's leases.json reads as `*` exclusive;
#               take of one share moves it (taken_from) and leaves the other sharer; take of a
#               resource FROM does not hold is refused; the holders release.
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
  'own-makefile' => 'own Makefile with the four lease targets: no note, nothing written but the AGENTS.md record, M starts',
  'discuss-once' => 'no lease set: n-ws gets the [测试机租约] note once, M and K not started, nothing written',
  'setup-gsdv' => '`gsdv lease setup gsdv` writes lease.mk, appends the include, creates AGENTS.md `## gsdv`; M starts',
  'setup-local' => '`gsdv lease setup local` records local-only; M starts',
  'own-later' => 'legacy 「自行提供，进行中」 is no choice; four own targets + an n-ws turn -> gate passes, M starts',
  'leases' => 'make lease-* with RESOURCES: shared/exclusive/`*` conflicts, all or nothing, upgrade, partial release, take of one share, restart, old leases.json',
})

NOTE = '[测试机租约]'
LEGACY_LINE = '测试机租约：工作区 Makefile（自行提供，进行中）'
GSDV_LINE = '测试机租约：gsdv（机器登记在 .gsdv/machines.json，在工作区根目录用 make lease-* 申请和释放）'
OWN_LINE = '测试机租约：工作区 Makefile（自带）'
LOCAL_LINE = '测试机租约：只在本机测试'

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

# How many messages n-ws read that carry the lease note. Example: notes -> 1.
def notes
  (File.readlines(prefix('n-ws') + '.messages') rescue []).count { |line| JSON.parse(line).include?(NOTE) }
end

# Wait until n-ws started and read the note; require m1 and k1 still down and nothing written.
# Example: discussing('AGENTS.md' => '', 'Makefile' => "all:\n").
def discussing(files = {'AGENTS.md' => '', 'Makefile' => ''})
  identity('n-ws')
  until_true('n-ws got the lease note') { notes.positive? }
  sleep 3
  abort 'FAIL m1 started before the choice' if started?('m1')
  abort 'FAIL k1 started before the choice' if started?('k1')
  files.each { |name, text| abort "FAIL gsdv wrote #{name} before the choice: #{file(name).inspect}" unless file(name) == text }
end

# One n-ws turn (Working ... Ready), like the N ending its turn with the user.
def n_turn
  done = prefix('n-ws') + '.busy-done'
  File.delete(done) rescue nil
  File.write(prefix('n-ws') + '.busy', '0.5')
  until_true('the n-ws turn ended') { File.exist?(done) }
end

# Run `gsdv lease setup CHOICE` as n-ws would; require it to print the recorded line.
# Example: setup('local', LOCAL_LINE).
def setup(choice, line)
  n = identity('n-ws')
  env = n.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID')
  out, err, status = Open3.capture3(env, @binary, 'lease', 'setup', choice, chdir: @workspace)
  abort "FAIL gsdv lease setup #{choice}: #{err}" unless status.success? && out == "AGENTS.md: #{line}\n"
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

# Require a failed make run whose error says `reasons` (one string or several).
# Example: refused(k8, ['held by workspace/m1', 'nothing changed'], 'lease-acquire', 'MACHINE=lab1').
def refused(scope, reasons, *args)
  _, err, status = make(scope, *args)
  missing = Array(reasons).reject { |reason| err.include?(reason) }
  abort "FAIL make #{args.join(' ')} was not refused with #{missing.inspect}: #{err}" if status.success? || missing.any?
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
    abort 'FAIL n-ws got the lease note with an own Makefile' if notes.positive?
  end
end

if E2eCases.run?('discuss-once')
  scene('discuss-once') do
    discussing
    n_turn
    sleep 2
    abort "FAIL n-ws got the note #{notes} times" unless notes == 1
    abort 'FAIL m1 started after an n-ws turn without a choice' if started?('m1')
  end
end

if E2eCases.run?('setup-gsdv')
  rules = "all:\n\t@echo all\n"
  scene('setup-gsdv', 'Makefile' => rules) do
    discussing('AGENTS.md' => '', 'Makefile' => rules)
    setup('gsdv', GSDV_LINE)
    identity('m1')
    abort "FAIL AGENTS.md: #{file('AGENTS.md').inspect}" unless file('AGENTS.md') == "## gsdv\n\n#{GSDV_LINE}\n"
    abort "FAIL Makefile: #{file('Makefile').inspect}" unless file('Makefile') == "#{rules}include .gsdv/lease.mk\n"
    abort 'FAIL lease.mk missing' unless file('.gsdv/lease.mk').include?('lease-acquire:')
  end
end

if E2eCases.run?('setup-local')
  scene('setup-local') do
    discussing
    setup('local', LOCAL_LINE)
    identity('m1')
    abort "FAIL AGENTS.md: #{file('AGENTS.md').inspect}" unless file('AGENTS.md') == "## gsdv\n\n#{LOCAL_LINE}\n"
    abort 'FAIL gsdv wrote a Makefile or lease.mk for local' if File.exist?(File.join(@workspace, 'Makefile')) ||
      File.exist?(File.join(@workspace, '.gsdv', 'lease.mk'))
  end
end

if E2eCases.run?('own-later')
  legacy = "## gsdv\n\n#{LEGACY_LINE}\n"
  scene('own-later', 'AGENTS.md' => legacy) do
    discussing('AGENTS.md' => legacy, 'Makefile' => '')
    File.write(File.join(@workspace, 'Makefile'), "lease-acquire lease-release lease-take lease-list:\n\t@echo mine\n")
    n_turn
    identity('m1')
    until_true('AGENTS.md records the own Makefile') { file('AGENTS.md') == "## gsdv\n\n#{OWN_LINE}\n" }
  end
end

if E2eCases.run?('leases')
  machines = {lab1: {address: '10.0.0.1', usage: 'svc-a 联调'}, lab2: {address: '10.0.0.2'}}
  files = {'AGENTS.md' => "# Rules\n\n## gsdv\n\n#{GSDV_LINE}\n", '.gsdv/machines.json' => machines.to_json}
  scene('leases', files) do
    m1 = identity('m1')
    until_true('lease.mk installed') { file('Makefile').include?('include .gsdv/lease.mk') && File.exist?(File.join(@workspace, '.gsdv', 'lease.mk')) }
    k9 = m1.merge('GSDV_AGENT_ID' => 'k9')
    k8 = m1.merge('GSDV_AGENT_ID' => 'k8')
    k7 = m1.merge('GSDV_AGENT_ID' => 'k7')
    # The listed row of a machine, and its leases as {holder => claims}.
    row = ->(name) { made(m1, 'lease-list').fetch('machines').find { |entry| entry['machine'] == name } }
    holders = ->(name) { row.(name).fetch('leases').to_h { |lease| [lease.dig('info', 'holder'), lease['claims']] } }

    listed = made(m1, 'lease-list').fetch('machines')
    abort "FAIL list: #{listed}" unless listed.map { |entry| entry['machine'] } == %w[lab1 lab2] &&
      listed[0]['usage'] == 'svc-a 联调' && !listed[1].key?('usage') && listed.all? { |entry| entry['leases'] == [] }
    refused(m1, 'registered: lab1, lab2', 'lease-acquire', 'MACHINE=lab9')
    refused(m1, 'empty item', 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-a,')
    refused(m1, 'unknown mode `rw`', 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-a:rw')
    refused(m1, 'always exclusive', 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=*:shared')

    # shared + shared coexist on one resource.
    a = made(m1, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-a:shared', 'INFO={"purpose":"e2e run","contact":"m1 tell"}')
    abort "FAIL acquire: #{a}" unless a.dig('lease', 'info', 'holder') == 'workspace/m1' && a.dig('lease', 'claims') == {'svc-a' => 'shared'}
    made(k9, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-a:shared', 'INFO={"purpose":"call svc-a"}')
    sharing = {'workspace/m1' => {'svc-a' => 'shared'}, 'workspace/k9' => {'svc-a' => 'shared'}}
    abort "FAIL shared+shared: #{holders.('lab1')}" unless holders.('lab1') == sharing

    # An exclusive request names every conflicting holder and changes nothing (svc-b stays free).
    refused(k8, ['svc-a (exclusive): svc-a shared held by workspace/m1', '"purpose":"e2e run"', 'held by workspace/k9',
                 '"purpose":"call svc-a"', 'nothing changed'], 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-b,svc-a')
    abort "FAIL all or nothing: #{holders.('lab1')}" unless holders.('lab1') == sharing
    # Omitted RESOURCES is `*`: it conflicts with any resource another holder has.
    refused(k8, '* (exclusive): svc-a shared held by workspace/m1', 'lease-acquire', 'MACHINE=lab1')
    b = made(k8, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-b', 'INFO={"purpose":"deploy svc-b"}')
    abort "FAIL other resource: #{b}" unless b.dig('lease', 'claims') == {'svc-b' => 'exclusive'}
    again = made(k8, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-b:shared')
    abort "FAIL exclusive + shared again: #{again}" unless again['already'] == true && again.dig('lease', 'claims') == {'svc-b' => 'exclusive'}

    # shared -> exclusive upgrades only without other sharers.
    refused(m1, 'svc-a (exclusive): svc-a shared held by workspace/k9', 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-a')
    made(m1, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-c:shared')
    up = made(m1, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-c')
    abort "FAIL upgrade: #{up}" unless up.dig('lease', 'claims') == {'svc-a' => 'shared', 'svc-c' => 'exclusive'} && !up.key?('already')

    # Another holder's `*` conflicts with everything.
    whole = made(m1, 'lease-acquire', 'MACHINE=lab2', 'INFO={"purpose":"baseline"}')
    abort "FAIL whole machine: #{whole}" unless whole.dig('lease', 'claims') == {'*' => 'exclusive'}
    refused(k9, 'svc-d (shared): * exclusive held by workspace/m1', 'lease-acquire', 'MACHINE=lab2', 'RESOURCES=svc-d:shared')

    # Partial release; a resource not held and a non-holder are refused.
    part = made(m1, 'lease-release', 'MACHINE=lab1', 'RESOURCES=svc-c')
    abort "FAIL partial release: #{part}" unless part.dig('lease', 'claims') == {'svc-a' => 'shared'}
    refused(m1, 'workspace/m1 does not hold svc-z on lab1', 'lease-release', 'MACHINE=lab1', 'RESOURCES=svc-z')
    refused(k7, 'only its holder releases it', 'lease-release', 'MACHINE=lab1')
    refused(k9, '--from must name a current holder', 'lease-take', 'MACHINE=lab1', 'FROM=workspace/k3')
    quit

    # An older gsdv's leases.json entry: one lease of the machine, no claims.
    path = File.join(@workspace, '.gsdv', 'leases.json')
    saved = JSON.parse(File.read(path))
    abort "FAIL saved format: #{saved}" unless saved['lab1'].is_a?(Array)
    saved['lab2'] = {info: {holder: 'workspace/k7', purpose: 'old'}, since: '2026-01-01T00:00:00+08:00'}
    File.write(path, JSON.pretty_generate(saved))
    launch
    m1 = identity('m1')
    k9 = m1.merge('GSDV_AGENT_ID' => 'k9')
    k8 = m1.merge('GSDV_AGENT_ID' => 'k8')
    kept = {'workspace/m1' => {'svc-a' => 'shared'}, 'workspace/k9' => {'svc-a' => 'shared'}, 'workspace/k8' => {'svc-b' => 'exclusive'}}
    abort "FAIL leases lost over the restart: #{holders.('lab1')}" unless holders.('lab1') == kept
    abort "FAIL old leases.json: #{row.('lab2')}" unless holders.('lab2') == {'workspace/k7' => {'*' => 'exclusive'}}

    # Take one share: it moves to k8 with its mode, k9 keeps its share.
    over = made(k8, 'lease-take', 'MACHINE=lab1', 'FROM=workspace/m1', 'RESOURCES=svc-a', 'INFO={"purpose":"take over"}')
    abort "FAIL take: #{over}" unless over.dig('lease', 'claims') == {'svc-a' => 'shared', 'svc-b' => 'exclusive'} &&
      over.dig('lease', 'taken_from') == 'workspace/m1' && over.dig('lease', 'info', 'holder') == 'workspace/k8'
    after = {'workspace/k9' => {'svc-a' => 'shared'}, 'workspace/k8' => {'svc-a' => 'shared', 'svc-b' => 'exclusive'}}
    abort "FAIL after take: #{holders.('lab1')}" unless holders.('lab1') == after
    refused(k8, 'workspace/k9 does not hold svc-b on lab1', 'lease-take', 'MACHINE=lab1', 'FROM=workspace/k9', 'RESOURCES=svc-b')
    refused(m1, 'only its holder releases it', 'lease-release', 'MACHINE=lab1')
    old = made(m1, 'lease-take', 'MACHINE=lab2', 'FROM=workspace/k7', 'INFO={"purpose":"take the old lease"}')
    abort "FAIL take of the old lease: #{old}" unless old.dig('lease', 'claims') == {'*' => 'exclusive'} &&
      old.dig('lease', 'taken_from') == 'workspace/k7'

    made(k8, 'lease-release', 'MACHINE=lab1')
    made(k9, 'lease-release', 'MACHINE=lab1')
    made(m1, 'lease-release', 'MACHINE=lab2')
    free = made(m1, 'lease-list').fetch('machines')
    abort "FAIL not all free: #{free}" unless free.all? { |entry| entry['leases'] == [] }
  end
end
RUBY
