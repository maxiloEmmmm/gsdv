#!/bin/sh
# NMK v2 roles through the real TUI, socket and ledger with the fake provider v2: a K inside its
# M is `--as kNN` and the journal names it m1:k13; an undeclared K, a K naming another K's
# change, a change of another M, a K command it does not own, a K holding two changes without
# `--change`, and a nested script in a K's sub-thread without `--as` are all refused (scenarios
# 7, 8); a caller is known by its ancestors: m1's whole environment outside m1, or a process of
# m1 whose starting command exited, is refused with the way out, and a wrong GSDV_AGENT_ID
# changes nothing; a classic hook report from inside m1 is dropped by its process, whatever
# agent it names; `gsdv lease --as k13` holds as <workspace>/<M>/<K>, without `--as` as <workspace>/<M>.
# Example: sh tests/e2e/third_party/nmk_roles.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

scene = NmkScene.new('roles', ms: %w[m1 m2], steps: {'sa0001' => 'Alpha', 'sb0002' => 'Beta', 'sc0003' => 'Gamma'})
check = scene.method(:check)
begin
  machines = File.join(scene.workspace, '.gsdv', 'machines.json')
  FileUtils.mkdir_p(File.dirname(machines))
  File.write(machines, JSON.generate(lab1: {address: '10.0.0.5'}))
  File.open(File.join(scene.workspace, '.git', 'info', 'exclude'), 'a') { |file| file.puts '/.gsdv/' }
  scene.start
  scene.open('m1')
  scene.open('m2')

  # Changes: m1 c1 (Alpha) and c2 (Beta), m2 c3 (Gamma); a second start reports c1.
  c1 = scene.json('m1', ['start', scene.node('sa0001')])
  c2 = scene.json('m1', ['start', scene.node('sb0002')])
  c3 = scene.json('m2', ['start', scene.node('sc0003')])
  check.([c1['change'], c2['change'], c3['change']] == %w[c1 c2 c3], 'changes opened', [c1, c2, c3])
  again = scene.json('m1', ['start', scene.node('sa0001')])
  check.(again['existing'] && again['change'] == 'c1', 'a second start reports the open change', again)
  other = scene.json('m1', ['start', scene.node('sc0003')])
  check.(other['existing'] && other['change'] == 'c3' && other['m'] == 'm2', 'm1 start on m2\'s step reports c3 of m2', other)
  puts 'ok start: opened per step, an open change reported, not opened twice'

  # Declarations: k13 is m1's on c1 and m2's on c3 (the same name in two Ms is two Ks).
  declared = scene.json('m1', %w[declare k13 c1])
  check.(declared['worktrees'].first['path'].to_s.end_with?('/worktrees/c1'), 'declare returns c1\'s worktree', declared)
  scene.json('m2', %w[declare k13 c3])
  scene.json('m1', %w[declare k14 c2])

  # Attribution: m1's `--as k13` is m1:k13, the journal says so.
  who = scene.json('m1', ['whoami'], as: 'k13')
  check.(who['name'] == 'm1:k13' && who['role'] == 'k', '--as k13 is m1:k13', who)
  inbox = scene.json('m1', ['inbox'], as: 'k13')
  check.(inbox['changes'].any? { |line| line.start_with?('c1') } && inbox['unread'].zero?, 'k13 inbox lists c1', inbox)
  check.(scene.journal.any? { |row| row['ev'] == 'cmd' && row['agent'] == 'm1:k13' && row['op'] == 'inbox' && row['ok'] },
         'journal names m1:k13')
  check.(scene.journal.any? { |row| row['ev'] == 'cmd' && row['agent'] == 'm2:k13' && row['op'] == 'declare' } == false &&
         scene.journal.any? { |row| row['ev'] == 'cmd' && row['agent'] == 'm2' && row['op'] == 'declare' }, 'm2 declared itself')
  puts 'ok attribution: --as k13 inside m1 is m1:k13 in replies and the journal'

  # Refusals naming the right holder.
  row = scene.run('m1', {argv: ['inbox'], as: 'k99'})
  check.(row['status'] == 1 && row['err'].include?('k99 is not declared in m1') && row['err'].include?('未读'),
         'an undeclared K is refused (with its unread line)', row)
  row = scene.run('m1', {argv: %w[worktree c1], as: 'k14'})
  check.(row['status'] == 1 && row['err'].include?('c1 is declared to m1:k13, not to k14'), 'another K\'s change names its holder', row)
  row = scene.run('m1', {argv: %w[worktree c3], as: 'k13'})
  check.(row['status'] == 1 && row['err'].include?('c3 belongs to m2'), 'another M\'s change names its M', row)
  row = scene.run('m1', {argv: %w[declare k15 c2], as: 'k13'})
  check.(row['status'] == 1 && row['err'].include?('is not a command of m1:k13 (K)'), 'declare is not a K command', row)
  scene.json('m1', %w[declare k13 c1 c2])
  row = scene.run('m1', {argv: %w[worktree], as: 'k13'})
  check.(row['status'] == 1 && row['err'].include?('hold c1, c2: name one with --change C'), 'two changes need --change', row)
  row = scene.run('m1', {argv: %w[worktree --change c2], as: 'k13'})
  check.(row['status'].zero? && row['out'].include?('/worktrees/c2'), '--change c2 picks c2', row)
  puts 'ok refusals: undeclared K, another K\'s change, another M\'s change, M-only command, two changes without --change'

  # Scenario 7: a script (or a nested CLI) in a K's sub-thread without `--as` is not the M.
  %w[inbox whoami].each do |verb|
    row = scene.run('m1', {argv: [verb], sub: 'k13'})
    check.(row['status'] == 1 && row['err'].include?("not in m1's own thread") && row['err'].include?('--as kNN'),
           "#{verb} from a K's thread without --as", row)
  end
  row = scene.run('m1', {argv: ['whoami'], sub: 'nested-codex-exec'})
  check.(row['status'] == 1 && row['err'].include?("not in m1's own thread"), 'a nested CLI thread without --as', row)
  puts 'ok scenario 7: commands from a K thread or a nested CLI without --as are refused'

  # Identity is the process: neither the environment nor its absence changes it.
  full = JSON.parse(File.read(scene.peer('m1', '.json'))).slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_PROC')
  _, err, status = Open3.capture3(full, scene.binary, 'nmk', 'whoami')
  check.(status.exitstatus == 1 && err.include?('父进程链') && err.include?('spec add-step'), "m1's environment outside m1", err)
  row = scene.run('m1', {argv: ['whoami'], detached: true})
  check.(row['status'] == 1 && row['err'].include?('父进程链') && row['err'].include?('setsid'), 'a detached process of m1', row)
  row = scene.run('m1', {argv: ['--json', 'whoami'], env: {GSDV_AGENT_ID: 'm2', GSDV_WORKSPACE_DIR: '/nowhere'}})
  check.(row['status'].zero? && JSON.parse(row['out'])['name'] == 'm1', 'm1 with a wrong GSDV_AGENT_ID is still m1', row)
  puts 'ok identity: by ancestor process; the environment alone names nobody, a detached process is refused'

  # The global hook inside m1 naming the plain main Agent: dropped by process. The same report
  # from outside m1 is taken as that Agent's (control): gsdv warns about its direct spec edit.
  plain = JSON.parse(File.read(scene.store))['workspaces'].first.fetch('agent_id')
  report = {payload: {hook_event_name: 'PostToolUse', tool_name: 'Write', tool_input: {file_path: '/x/gsdv-spec/a.md'}},
            env: {'GSDV_AGENT_ID' => plain, 'CODEX_THREAD_ID' => ''}}
  warned = -> { scene.screen.include?('An agent edited') }
  publish_trigger(scene.peer('m1', '.classic'), report.to_json)
  done = scene.wait_for('classic hook in m1') { File.size?(scene.peer('m1', '.classic-done')) && JSON.parse(File.read(scene.peer('m1', '.classic-done'))) }
  check.(done['status'].zero?, 'classic hook in m1', done)
  20.times do
    check.(!warned.(), 'a report from inside m1 must not count as the plain Agent')
    sleep 0.1
  end
  _, err, status = Open3.capture3(full.merge(report[:env]), scene.binary, 'agent-status-hook', stdin_data: report[:payload].to_json)
  check.(status.success?, 'classic hook outside m1', err)
  scene.wait_for('the warning for the plain Agent') { warned.() }
  puts 'ok hooks: a classic report from inside m1 is dropped by its process; from outside it is the plain Agent\'s'

  # Lease holders: <workspace>/<M>/<K> with --as, <workspace>/<M> without.
  env = JSON.parse(File.read(scene.peer('m1', '.json'))).slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID')
  lease = lambda do |*args|
    out, err, status = Open3.capture3(env, scene.binary, 'lease', *args)
    check.(status.success?, "gsdv lease #{args.join(' ')}", err)
    out
  end
  lease.('--as', 'k13', 'acquire', 'lab1', '--resources', 'svc-a:shared')
  lease.('acquire', 'lab1', '--resources', 'svc-a:shared')
  listed = lease.('list')
  check.(listed.include?('"workspace/m1/k13"') && listed.include?('"workspace/m1"'), 'lease holders', listed)
  lease.('--as', 'k13', 'release', 'lab1')
  listed = lease.('list')
  check.(!listed.include?('workspace/m1/k13') && listed.include?('"workspace/m1"'), 'k13 released its own lease', listed)
  _, err, status = Open3.capture3(env, scene.binary, 'lease', '--as', 'worker', 'list')
  check.(status.exitstatus == 2 && err.include?('--as takes a K name'), 'a bad --as name', err)
  puts 'ok lease: --as k13 holds as workspace/m1/k13, without --as as workspace/m1'
  puts 'PASS nmk_roles'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end
RUBY
