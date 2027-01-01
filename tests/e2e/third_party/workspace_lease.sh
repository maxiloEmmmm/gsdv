#!/bin/sh
# The workspace's gate (docs/nmk-v2.md §1 「默认 NS Main」, §10.10: how it uses test machines and
# who runs its tests) and gsdv's lease set, through the real TUI with the fake provider v2. Each scene: a git workspace
# whose ledger holds an open change c1 of m1, so m1 starts by itself as soon as the gate passes.
#
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one scene each):
# own-makefile  A Makefile with all its own targets, four lease-* and three verify-*: m1 starts, the
#               Makefile is untouched, no .gsdv/lease.mk, AGENTS.md records both as
#               「工作区 Makefile（自带）」.
# own-verify    The lease is recorded, a Makefile with verify-list and verify-run only: the item asks
#               who runs the tests; with verify-show too and a turn of the main dialogue it is
#               recorded as 「（自带）」 and m1 starts.
# verify        The lease is recorded, who runs the tests is not: m1 waits, the one item asks only
#               that; `gsdv verify setup gsdv` records it, the item goes and m1 starts.
# discuss       Nothing is settled: m1 does not start, n1 and NS Shop's main dialogue cannot be
#               opened, Main's main dialogue runs and gets nothing from gsdv, nothing is written.
#               NS Main has exactly one gate 待确认, also after a restart; a click pastes it with
#               how to settle it; `answer` and `withdraw` are refused.
# setup-gsdv    A Makefile with other rules and no AGENTS.md: the main dialogue runs
#               `gsdv lease setup gsdv`, which appends only `include .gsdv/lease.mk`, writes
#               lease.mk, creates AGENTS.md with `## gsdv` and the record, prints the line; the same
#               item then asks only who runs the tests; once that is settled m1 starts.
# setup-local   The main dialogue runs `gsdv lease setup local`: AGENTS.md records local-only, no
#               Makefile; m1 starts once who runs the tests is settled too.
# own-later     AGENTS.md has older gsdv's 「自行提供，进行中」: read as no choice (m1 waits); once
#               the Makefile has the four targets and the main dialogue's turn ends, AGENTS.md
#               records 「（自带）」 and m1 starts.
# early-click   Clicks before the check answered: only the last one, NS Shop, opens once the gate
#               passes; when it does not, the click on n1 is refused with the reason.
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
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'own-verify' => 'lease settled; the three verify-* targets in the own Makefile are recognised once complete, M starts',
  'verify' => 'lease settled, who runs the tests not: the item asks only that, `gsdv verify setup gsdv` settles it, M starts',
  'own-makefile' => 'own Makefile with the four lease and the three verify targets: nothing written but the AGENTS.md record, M starts',
  'discuss' => 'no lease set: M not started, N and another NS main dialogue refused, one gate 待确认 also after a restart, a click pastes how to settle it, answer / withdraw refused',
  'setup-gsdv' => '`gsdv lease setup gsdv` writes lease.mk, appends the include, creates AGENTS.md `## gsdv`; the item goes on with who runs the tests, then M starts',
  'setup-local' => '`gsdv lease setup local` records local-only; M starts once the tests are settled too',
  'own-later' => 'legacy 「自行提供，进行中」 is no choice; four own targets + a main-dialogue turn -> gate passes, M starts',
  'early-click' => 'clicks before the check answered: the last one opens when the gate passes, is refused when it does not',
  'leases' => 'make lease-* with RESOURCES: shared/exclusive/`*` conflicts, all or nothing, upgrade, partial release, take of one share, restart, old leases.json',
})

LEGACY_LINE = '测试机租约：工作区 Makefile（自行提供，进行中）'
GSDV_LINE = '测试机租约：gsdv（机器登记在 .gsdv/machines.json，在工作区根目录用 make lease-* 申请和释放）'
OWN_LINE = '测试机租约：工作区 Makefile（自带）'
LOCAL_LINE = '测试机租约：只在本机测试'
VERIFY_LINE = '反复验证：gsdv（项目 tests/e2e/ 里的脚本，或一条命令）'
VERIFY_OWN_LINE = '反复验证：工作区 Makefile（自带）'
LEDGER = {ns: {'shop' => {label: 'Shop'}},
          agents: {'c-shop' => {ns: 'shop', role: 'main', label: 'Shop'}, 'n1' => {ns: 'main', role: 'n', label: 'ui'}, 'm1' => {ns: 'main', role: 'm', label: 'lab'}},
          changes: {'c1' => {ns: 'main', m: 'm1', node: 'workspace#p001',
                             text: 'Check the lab', at: 1, branch: 'nmk/main/c1'}},
          serials: {change: 1, n: 1, m: 1}}

# One scene: workspace files (committed; AGENTS.md and .gsdv/* left uncommitted like gsdv's
# own), gsdv running with the gate unsettled unless the files settle it.
# Example: scene('own', 'Makefile' => "…") { |t, file| … }.
def scene(name, files = {})
  NmkV2Tui.run("wl-#{name}", LEDGER, 'GSDV_NMK_PARK_AFTER_SECS' => '600') do |t|
    File.delete(File.join(t.workspace, 'AGENTS.md')) if File.exist?(File.join(t.workspace, 'AGENTS.md'))
    own, tracked = files.partition { |path, _| path == 'AGENTS.md' || path.start_with?('.gsdv/') }
    t.add_files(tracked.to_h) unless tracked.empty?
    own.each do |path, text|
      FileUtils.mkdir_p(File.dirname(File.join(t.workspace, path)))
      File.write(File.join(t.workspace, path), text)
    end
    file = ->(path) { File.read(File.join(t.workspace, path)) rescue '' }
    t.start
    yield t, file
    puts "PASS #{name}"
  end
end

# The main dialogue started by a click on NS Main, and its environment for `gsdv lease`.
# Example: main_env(t) -> {"GSDV_HOOK_ENDPOINT" => …, "GSDV_AGENT_ID" => "c-main", …}.
def main_env(t)
  t.open('c-main') if t.pids('c-main').empty?
  JSON.parse(File.read(t.peer('c-main', '.json'))).slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID')
end

# The gate's pending items; requires exactly one, in NS Main, asked by gsdv, and returns its ID.
# Example: gate_item(t) -> "d1".
def gate_item(t)
  gates = ->(l) { l['questions'].to_h.select { |_, q| q.dig('kind', 'kind') == 'gate' } }
  ledger = t.saved('the gate item') { |l| gates.(l).any? { |_, q| q.dig('state', 'state') == 'pending' } }
  t.check(gates.(ledger).size == 1 && gates.(ledger).values.first['ns'] == 'main', 'exactly one gate item, in NS Main', gates.(ledger))
  gates.(ledger).keys.first
end

# Require: m1 did not start, n1 cannot be opened, the main dialogue runs and got nothing from
# gsdv, the files are as given. Example: waiting(t, file, 'AGENTS.md' => '').
def waiting(t, file, files)
  main_env(t)
  gate_item(t)
  t.show('c-shop')
  t.show('n1')
  sleep 3
  t.check(t.pids('c-shop').empty?, 'the main dialogue of NS Shop started before the choice', t.pids('c-shop'))
  t.check(t.pids('m1').empty?, 'm1 started before the choice', t.pids('m1'))
  t.check(t.pids('n1').empty?, 'n1 started before the choice', t.pids('n1'))
  t.check(t.rows('c-main', '.inputs').none? { |row| row['via'] != 'terminal' && !row['text'].include?('待确认里有 1 项') }, 'the main dialogue got more than its item', t.rows('c-main', '.inputs'))
  files.each { |name, text| t.check(file.(name) == text, "gsdv wrote #{name} before the choice", file.(name)) }
end

# Run `gsdv WHAT setup CHOICE` as the main dialogue; require it to print the recorded line.
# Example: setup(t, 'lease', 'local', LOCAL_LINE).
def setup(t, what, choice, line)
  out, err, status = Open3.capture3(main_env(t), t.binary, what, 'setup', choice, chdir: t.workspace)
  t.check(status.success? && out == "AGENTS.md: #{line}\n", "gsdv #{what} setup #{choice}", [out, err])
end

# Require the one gate item to ask for exactly these: 'lease', 'verify'. Returns its ID.
# Example: gate_asks(t, 'verify') -> "d1".
def gate_asks(t, *missing)
  words = {'lease' => ['测试机租约', '.gsdv/machines.json'], 'verify' => ['能反复跑的测试', 'gsdv verify setup gsdv']}
  id = gate_item(t)
  t.saved("the item asks for #{missing}") do |l|
    item = l['questions'][id]
    words.all? { |what, (text, detail)| [item['text'].include?(text), item['detail'].include?(detail)].uniq == [missing.include?(what)] }
  end
  id
end

# Who runs the tests is all that is left: the same item `id` says so, m1 still waits, then
# `gsdv verify setup gsdv` lets it start. Example: settle_verify(t, "d1").
def settle_verify(t, id)
  t.check(gate_asks(t, 'verify') == id, 'the same item says what is left')
  sleep 2
  t.check(t.pids('m1').empty?, 'm1 started before who runs the tests was settled', t.pids('m1'))
  setup(t, 'verify', 'gsdv', VERIFY_LINE)
  m1_started(t)
end

# Write the Makefile and end a turn of the main dialogue, after which gsdv looks at it again.
def makefile_turn(t, text)
  File.write(File.join(t.workspace, 'Makefile'), text)
  File.delete(t.peer('c-main', '.busy-done')) if File.exist?(t.peer('c-main', '.busy-done'))
  t.trigger('c-main', '.busy', '0.5')
  t.wait_for('the main dialogue turn ended') { File.exist?(t.peer('c-main', '.busy-done')) }
end

# Wait for m1's first launch. Example: m1_started(t).
def m1_started(t)
  t.wait_for('m1 started', 60) { t.pids('m1').any? }
  t.saved('no gate item left') { |l| l['questions'].to_h.values.none? { |q| q.dig('kind', 'kind') == 'gate' && q.dig('state', 'state') == 'pending' } }
end

class NmkV2Tui
  # The gsdv binary copy of the run.
  attr_reader :binary
end

if E2eCases.run?('own-makefile')
  own = "lease-acquire lease-release:\n\t@echo mine\nlease-take:\n\t@echo mine\nlease-list:\n\t@echo mine\n" \
        "verify-list verify-run verify-show:\n\t@echo mine\n"
  scene('own-makefile', 'Makefile' => own) do |t, file|
    m1_started(t)
    t.wait_for('AGENTS.md records the own Makefile') { file.('AGENTS.md') == "## gsdv\n\n#{OWN_LINE}\n#{VERIFY_OWN_LINE}\n" }
    t.check(file.('Makefile') == own, 'the own Makefile was touched', file.('Makefile'))
    t.check(!File.exist?(File.join(t.workspace, '.gsdv', 'lease.mk')), 'lease.mk was written for an own Makefile')
  end
end

if E2eCases.run?('own-verify')
  lease = "## gsdv\n\n#{LOCAL_LINE}\n"
  two = "verify-list verify-run:\n\t@echo mine\n"
  scene('own-verify', 'AGENTS.md' => lease, 'Makefile' => two) do |t, file|
    waiting(t, file, 'AGENTS.md' => lease, 'Makefile' => two)
    gate_asks(t, 'verify')
    makefile_turn(t, "#{two}verify-show:\n\t@echo mine\n")
    m1_started(t)
    t.wait_for('AGENTS.md records the own targets') { file.('AGENTS.md') == "#{lease}#{VERIFY_OWN_LINE}\n" }
  end
end

if E2eCases.run?('verify')
  lease = "## gsdv\n\n#{LOCAL_LINE}\n"
  scene('verify', 'AGENTS.md' => lease) do |t, file|
    waiting(t, file, 'AGENTS.md' => lease, 'Makefile' => '')
    settle_verify(t, gate_item(t))
    t.check(file.('AGENTS.md') == "#{lease}#{VERIFY_LINE}\n" && file.('Makefile') == '', 'only the record is written', file.('AGENTS.md'))
  end
end

if E2eCases.run?('discuss')
  scene('discuss') do |t, file|
    waiting(t, file, 'AGENTS.md' => '', 'Makefile' => '')
    id = gate_asks(t, 'lease', 'verify')
    t.restart
    sleep 3
    t.check(gate_item(t) == id, 'the same item after a restart')
    t.click_text(/#{id} (in talk )?gsdv /)
    got = -> { t.rows('c-main', '.inputs').map { |row| row['text'] }.find { |text| text.include?("### #{id} ") } }
    text = t.wait_for('c-main got the gate item', 60) { got.() }
    ['gsdv lease setup local', 'gsdv lease setup gsdv', 'gsdv verify setup gsdv', 'verify-list、verify-run、verify-show', 'lease-acquire、lease-release、lease-take、lease-list', '不用 `answer`'].each do |part|
      t.check(text.include?(part), "the gate text has #{part}", text)
    end
    [['answer', id, '只在本机'], ['withdraw', id, '不管了']].each do |argv|
      row = t.run('c-main', argv)
      t.check(row['status'] == 1 && row['err'].include?('closes by itself'), "#{argv.first} refused", row)
    end
    gate_item(t)
  end
end

if E2eCases.run?('setup-gsdv')
  rules = "all:\n\t@echo all\n"
  scene('setup-gsdv', 'Makefile' => rules) do |t, file|
    waiting(t, file, 'AGENTS.md' => '', 'Makefile' => rules)
    id = gate_asks(t, 'lease', 'verify')
    setup(t, 'lease', 'gsdv', GSDV_LINE)
    settle_verify(t, id)
    t.check(file.('AGENTS.md') == "## gsdv\n\n#{GSDV_LINE}\n#{VERIFY_LINE}\n", 'AGENTS.md', file.('AGENTS.md'))
    t.check(file.('Makefile') == "#{rules}include .gsdv/lease.mk\n", 'Makefile', file.('Makefile'))
    t.check(file.('.gsdv/lease.mk').include?('lease-acquire:'), 'lease.mk missing')
  end
end

if E2eCases.run?('setup-local')
  scene('setup-local') do |t, file|
    waiting(t, file, 'AGENTS.md' => '', 'Makefile' => '')
    id = gate_item(t)
    setup(t, 'lease', 'local', LOCAL_LINE)
    settle_verify(t, id)
    t.check(file.('AGENTS.md') == "## gsdv\n\n#{LOCAL_LINE}\n#{VERIFY_LINE}\n", 'AGENTS.md', file.('AGENTS.md'))
    t.check(!File.exist?(File.join(t.workspace, 'Makefile')) && !File.exist?(File.join(t.workspace, '.gsdv', 'lease.mk')),
            'gsdv wrote a Makefile or lease.mk for local')
  end
end

if E2eCases.run?('own-later')
  legacy = "## gsdv\n\n#{LEGACY_LINE}\n#{VERIFY_LINE}\n"
  scene('own-later', 'AGENTS.md' => legacy) do |t, file|
    waiting(t, file, 'AGENTS.md' => legacy, 'Makefile' => '')
    gate_asks(t, 'lease')
    makefile_turn(t, "lease-acquire lease-release lease-take lease-list:\n\t@echo mine\n")
    m1_started(t)
    t.wait_for('AGENTS.md records the own Makefile') { file.('AGENTS.md') == "## gsdv\n\n#{OWN_LINE}\n#{VERIFY_LINE}\n" }
  end
end

if E2eCases.run?('early-click')
  scene('early-click') do |t, file|
    # Start gsdv again with its check held, click `ids` in turn; nothing starts or is refused.
    early = lambda do |ids|
      t.stop
      LeaseGate.hold(t.workspace)
      t.start
      ids.each { |id| t.show(id) }
      sleep 2
      t.check((ids + ['m1']).all? { |id| t.pids(id).empty? }, 'an agent started before the check answered')
      t.check(!t.screen.include?('lease'), 'refused before the check answered', t.screen)
    end
    early.(['n1'])
    LeaseGate.answer(t.workspace, '')
    t.find_text('n1: how this workspace runs its tests')
    t.find_text('is not settled yet: click its item in NS Main')
    early.(%w[n1 c-shop])
    LeaseGate.answer(t.workspace, "## gsdv\n\n#{LeaseGate::LINE}\n")
    t.wait_for('c-shop started') { t.pids('c-shop').size == 1 }
    t.find_text('Main dialogue (c-shop)')
    m1_started(t)
    t.check(t.pids('n1').empty?, 'the click before the last one was carried out too')
  end
end

if E2eCases.run?('leases')
  machines = {lab1: {address: '10.0.0.1', usage: 'svc-a 联调'}, lab2: {address: '10.0.0.2'}}
  files = {'AGENTS.md' => "# Rules\n\n## gsdv\n\n#{GSDV_LINE}\n#{VERIFY_LINE}\n", '.gsdv/machines.json' => machines.to_json}
  scene('leases', files) do |t, file|
    m1_started(t)
    m1 = t.wait_for('m1 identity') { File.size?(t.peer('m1', '.json')) && JSON.parse(File.read(t.peer('m1', '.json'))) }
    m1 = m1.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID')
    t.wait_for('lease.mk installed') { file.('Makefile').include?('include .gsdv/lease.mk') && File.exist?(File.join(t.workspace, '.gsdv', 'lease.mk')) }
    k9 = m1.merge('GSDV_AGENT_ID' => 'k9')
    k8 = m1.merge('GSDV_AGENT_ID' => 'k8')
    k7 = m1.merge('GSDV_AGENT_ID' => 'k7')
    make = ->(scope, *args) { Open3.capture3(scope.merge('GSDV_BIN' => t.binary), 'make', '-s', *args, chdir: t.workspace) }
    made = lambda do |scope, *args|
      out, err, status = make.(scope, *args)
      t.check(status.success?, "make #{args.join(' ')}", err)
      JSON.parse(out)
    end
    refused = lambda do |scope, reasons, *args|
      _, err, status = make.(scope, *args)
      missing = Array(reasons).reject { |reason| err.include?(reason) }
      t.check(!status.success? && missing.empty?, "make #{args.join(' ')} refused with #{missing.inspect}", err)
    end
    row = ->(name) { made.(m1, 'lease-list').fetch('machines').find { |entry| entry['machine'] == name } }
    holders = ->(name) { row.(name).fetch('leases').to_h { |lease| [lease.dig('info', 'holder'), lease['claims']] } }

    listed = made.(m1, 'lease-list').fetch('machines')
    t.check(listed.map { |entry| entry['machine'] } == %w[lab1 lab2] && listed[0]['usage'] == 'svc-a 联调' &&
            !listed[1].key?('usage') && listed.all? { |entry| entry['leases'] == [] }, 'list', listed)
    refused.(m1, 'registered: lab1, lab2', 'lease-acquire', 'MACHINE=lab9')
    refused.(m1, 'empty item', 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-a,')
    refused.(m1, 'unknown mode `rw`', 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-a:rw')
    refused.(m1, 'always exclusive', 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=*:shared')

    a = made.(m1, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-a:shared', 'INFO={"purpose":"e2e run","contact":"m1 tell"}')
    t.check(a.dig('lease', 'info', 'holder') == 'workspace/m1' && a.dig('lease', 'claims') == {'svc-a' => 'shared'}, 'acquire', a)
    made.(k9, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-a:shared', 'INFO={"purpose":"call svc-a"}')
    sharing = {'workspace/m1' => {'svc-a' => 'shared'}, 'workspace/k9' => {'svc-a' => 'shared'}}
    t.check(holders.('lab1') == sharing, 'shared+shared', holders.('lab1'))

    refused.(k8, ['svc-a (exclusive): svc-a shared held by workspace/m1', '"purpose":"e2e run"', 'held by workspace/k9',
                  '"purpose":"call svc-a"', 'nothing changed'], 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-b,svc-a')
    t.check(holders.('lab1') == sharing, 'all or nothing', holders.('lab1'))
    refused.(k8, '* (exclusive): svc-a shared held by workspace/m1', 'lease-acquire', 'MACHINE=lab1')
    b = made.(k8, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-b', 'INFO={"purpose":"deploy svc-b"}')
    t.check(b.dig('lease', 'claims') == {'svc-b' => 'exclusive'}, 'other resource', b)
    again = made.(k8, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-b:shared')
    t.check(again['already'] == true && again.dig('lease', 'claims') == {'svc-b' => 'exclusive'}, 'exclusive + shared again', again)

    refused.(m1, 'svc-a (exclusive): svc-a shared held by workspace/k9', 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-a')
    made.(m1, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-c:shared')
    up = made.(m1, 'lease-acquire', 'MACHINE=lab1', 'RESOURCES=svc-c')
    t.check(up.dig('lease', 'claims') == {'svc-a' => 'shared', 'svc-c' => 'exclusive'} && !up.key?('already'), 'upgrade', up)

    whole = made.(m1, 'lease-acquire', 'MACHINE=lab2', 'INFO={"purpose":"baseline"}')
    t.check(whole.dig('lease', 'claims') == {'*' => 'exclusive'}, 'whole machine', whole)
    refused.(k9, 'svc-d (shared): * exclusive held by workspace/m1', 'lease-acquire', 'MACHINE=lab2', 'RESOURCES=svc-d:shared')

    part = made.(m1, 'lease-release', 'MACHINE=lab1', 'RESOURCES=svc-c')
    t.check(part.dig('lease', 'claims') == {'svc-a' => 'shared'}, 'partial release', part)
    refused.(m1, 'workspace/m1 does not hold svc-z on lab1', 'lease-release', 'MACHINE=lab1', 'RESOURCES=svc-z')
    refused.(k7, 'only its holder releases it', 'lease-release', 'MACHINE=lab1')
    refused.(k9, '--from must name a current holder', 'lease-take', 'MACHINE=lab1', 'FROM=workspace/k3')
    t.keys('C-q')
    t.wait_for('gsdv quit', 30) { !system('pgrep', '-f', "#{t.binary} tui", out: File::NULL) }
    t.stop

    path = File.join(t.workspace, '.gsdv', 'leases.json')
    saved = JSON.parse(File.read(path))
    t.check(saved['lab1'].is_a?(Array), 'saved format', saved)
    saved['lab2'] = {info: {holder: 'workspace/k7', purpose: 'old'}, since: '2026-01-01T00:00:00+08:00'}
    File.write(path, JSON.pretty_generate(saved))
    before = t.pids('m1').size
    t.start
    t.wait_for('m1 back', 60) { t.pids('m1').size > before }
    m1 = t.wait_for('m1 identity') { JSON.parse(File.read(t.peer('m1', '.json'))) rescue nil }
    m1 = m1.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID')
    k9 = m1.merge('GSDV_AGENT_ID' => 'k9')
    k8 = m1.merge('GSDV_AGENT_ID' => 'k8')
    kept = {'workspace/m1' => {'svc-a' => 'shared'}, 'workspace/k9' => {'svc-a' => 'shared'}, 'workspace/k8' => {'svc-b' => 'exclusive'}}
    t.check(holders.('lab1') == kept, 'leases kept over the restart', holders.('lab1'))
    t.check(holders.('lab2') == {'workspace/k7' => {'*' => 'exclusive'}}, 'old leases.json', row.('lab2'))

    over = made.(k8, 'lease-take', 'MACHINE=lab1', 'FROM=workspace/m1', 'RESOURCES=svc-a', 'INFO={"purpose":"take over"}')
    t.check(over.dig('lease', 'claims') == {'svc-a' => 'shared', 'svc-b' => 'exclusive'} &&
            over.dig('lease', 'taken_from') == 'workspace/m1' && over.dig('lease', 'info', 'holder') == 'workspace/k8', 'take', over)
    after = {'workspace/k9' => {'svc-a' => 'shared'}, 'workspace/k8' => {'svc-a' => 'shared', 'svc-b' => 'exclusive'}}
    t.check(holders.('lab1') == after, 'after take', holders.('lab1'))
    refused.(k8, 'workspace/k9 does not hold svc-b on lab1', 'lease-take', 'MACHINE=lab1', 'FROM=workspace/k9', 'RESOURCES=svc-b')
    refused.(m1, 'only its holder releases it', 'lease-release', 'MACHINE=lab1')
    old = made.(m1, 'lease-take', 'MACHINE=lab2', 'FROM=workspace/k7', 'INFO={"purpose":"take the old lease"}')
    t.check(old.dig('lease', 'claims') == {'*' => 'exclusive'} && old.dig('lease', 'taken_from') == 'workspace/k7', 'take of the old lease', old)

    made.(k8, 'lease-release', 'MACHINE=lab1')
    made.(k9, 'lease-release', 'MACHINE=lab1')
    made.(m1, 'lease-release', 'MACHINE=lab2')
    free = made.(m1, 'lease-list').fetch('machines')
    t.check(free.all? { |entry| entry['leases'] == [] }, 'all free', free)
  end
end
RUBY
