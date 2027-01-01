#!/bin/sh
# The tab 机器 of the NMK view (docs/nmk-v2.md §7) in the real TUI, with gsdv's own lease set and the
# fake provider v2.
#   1. lab1 and lab2 of .gsdv/machines.json show free; gsdv starts no `make` for its own set;
#   2. a lease m1 takes shows within seconds with what it is for; Enter on the machine opens it: its
#      address, what is held alone and what is shared; released, it is free again;
#   3. 「只在本机测试」 says so instead of machines.
# Example: tests/e2e/third_party/tui_nmk_machines.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

LEDGER = {agents: {'m1' => {ns: 'main', role: 'm', label: 'lab'}}, serials: {m: 1}}.freeze
RECORD = "## gsdv\n\n测试机租约：gsdv（机器登记在 .gsdv/machines.json，在工作区根目录用 make lease-* 申请和释放）\n#{LeaseGate::VERIFY_LINE}\n"

class NmkV2Tui
  # The gsdv binary copy of the run.
  attr_reader :binary
end

NmkV2Tui.run('tui-nmk-machines', LEDGER) do |t|
  FileUtils.mkdir_p(File.join(t.workspace, '.gsdv'))
  agents = File.join(t.workspace, 'AGENTS.md')
  File.write(agents, RECORD)
  labs = {lab1: {address: '10.0.0.5', usage: 'Linux box'}, lab2: {address: '10.0.0.6'}}
  File.write(File.join(t.workspace, '.gsdv', 'machines.json'), labs.to_json)
  t.start
  t.open('m1')
  env = t.wait_for('m1 runs', 60) { JSON.parse(File.read(t.peer('m1', '.json'))) rescue nil }
  env = env.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID')
  lease = lambda do |*args|
    out, err, status = Open3.capture3(env, t.binary, 'lease', *args, chdir: t.workspace)
    t.check(status.success?, "gsdv lease #{args.join(' ')}", [out, err])
  end
  t.keys('F7')
  t.tab('main', 'Machines')
  t.find_text(/▸ lab1 .*● Free/)
  t.find_text(/▸ lab2 .*● Free/)
  puts 'ok free: both machines'

  lease.call('acquire', 'lab1', '--resources', 'svc-a,svc-b:shared', '--info', '{"purpose":"try the upload"}')
  t.find_text(/▸ lab1 .*◐ Partly in use/, 5)
  t.find_text(/m1  try the upload .*just now/)
  t.click_text(/▸ lab1/, offset: 2)
  t.find_text(/10\.0\.0\.5 · Linux box/)
  t.find_text(/Exclusive: svc-a/)
  t.find_text(/Shared: svc-b/)
  puts t.screen if ENV['SHOW']
  lease.call('acquire', 'lab2', '--info', '{"purpose":"load test"}')
  t.find_text(/▸ lab2 .*■ Whole machine in use/, 5)
  lease.call('release', 'lab1')
  t.find_text(/▾ lab1 .*● Free/, 5)
  puts 'ok leases: who, what for, since when; an opened machine says what is held'

  File.write(agents, "## gsdv\n\n#{LeaseGate::LINE}\n")
  t.find_text('This workspace tests on', 5)
  puts 'ok local: no machines'
end
RUBY
