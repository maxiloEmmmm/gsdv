#!/bin/sh
# Finished work leaves ledger.json for `done/<ID>.json` beside it (docs/nmk-workflow.md 「台账」), through
# the real TUI, store writer and commands with the fake provider v2:
#   1. a landed change, a cancelled one and an answered question go to files of their own; the ledger keeps
#      a short record of each; `change`, `question` and `questions --all` still say everything; a verdict on
#      a finished round is refused;
#   2. `done/` cannot be written: the finished change stays in the ledger in full and is shown; writable
#      again, it goes with the next change of the ledger;
#   3. a file that is gone: the rest of the change is shown and the reply names the file;
#   4. the ledger of an older gsdv with everything in it: it is moved out at the start by itself, the files
#      hold the same as before, and another start changes nothing.
# Example: sh tests/e2e/third_party/nmk_done.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

steps = {'sa0001' => 'Alpha', 'sb0002' => 'Beta', 'sc0003' => 'Gamma', 'sd0004' => 'Delta'}
scene = NmkScene.new('done', ms: %w[m1], steps: steps)
check = scene.method(:check)
folder = File.join(scene.nmk_dir, 'done')
file = ->(id) { File.join(folder, "#{id}.json") }
raw = -> { JSON.parse(File.read(scene.ledger_path)) }
start = ->(step, k) { scene.json('m1', ['start', scene.node(step)])['change'].tap { |c| scene.json('m1', ['declare', k, c]) } }
land = lambda do |step, k, c|
  scene.commit(File.join(scene.nmk_dir, 'worktrees', c), "#{step}.txt", "#{c}\n")
  row = scene.run('m1', {argv: ['result', "done with #{c}", '--case', scene.case_of(step), '--cmd', 'true', '--change', c], as: k})
  check.(row['status'].zero?, "#{c} delivered", row)
  scene.wait_for("#{c} landed", 120) { scene.ledger.dig('changes', c, 'landed_at') }
end
begin
  scene.start
  scene.open('c-main')
  scene.open('m1')

  # 1. Moved out, and still all there.
  a = start.('sa0001', 'k1')
  detail = File.join(scene.run_dir, 'detail.md')
  File.write(detail, "到现在为止是这样做的：一次导出一个文件。\n")
  q = scene.run('m1', {argv: ['--json', 'ask', '导出几个文件？', '--detail-file', detail, '--change', a], as: 'k1'}).then { |row| JSON.parse(row['out'])['question'] }
  scene.wait_for('the question') { scene.ledger.dig('questions', q) }
  # Beta waits for the answer: what lets it go on quotes it.
  b = start.('sb0002', 'k2')
  scene.json('m1', ['block', b, '等答复', '--wait', q])
  answered = scene.run('c-main', ['answer', q, '只要一个，按日期命名'])
  check.(answered['status'].zero?, 'answered', answered)
  met = scene.wait_for('Beta goes on') { scene.ledger['mail'].to_a.find { |m| m['kind'] == 'dependency_met' && m['change'] == b } }
  check.(met['text'].include?('只要一个，按日期命名'), 'the mail quotes the answer', met)
  scene.wait_for('the question moved') { raw.().dig('questions', q, 'in_done') }
  short = raw.().dig('questions', q)
  check.(short['detail'].nil? && short.dig('state', 'state') == 'answered' && short.dig('state', 'answer') == '' && short['text'] == '导出几个文件？', 'the short record', short)
  said = scene.run('c-main', ['question', q])['out']
  check.(said.include?('已答：只要一个，按日期命名') && said.include?('一次导出一个文件'), 'question says everything', said)
  all = scene.run('c-main', ['questions', '--all'])['out']
  check.(all.include?('只要一个，按日期命名'), 'questions --all as well', all)
  land.('sa0001', 'k1', a)
  scene.json('c-main', ['cancel', b, '先不做'])
  scene.wait_for('Alpha moved') { raw.().dig('changes', a, 'in_done') && !raw.().dig('changes', a).key?('delivery') && !raw.().dig('changes', a).key?('reviews') }
  kept = JSON.parse(File.read(file.(a)))
  check.(kept.dig('delivery', 'text') == "done with #{a}" && kept['reviews'].size == 1, 'the file holds it', kept)
  told = scene.run('m1', ['change', a])['out']
  ["结果：done with #{a}", '验收 #1 已通过', "case #{scene.case_of('sa0001')} --cmd true", '已合入', '已答：只要一个，按日期命名'].each { |word| check.(told.include?(word), "change says #{word}", told) }
  shown = scene.json('m1', ['change', a])['change']
  check.(shown['delivery'] == kept['delivery'] && shown['reviews'] == kept['reviews'], 'change --json as before', shown)
  row = scene.run('m1', ['accept', a, '1'])
  check.(row['status'] == 1 && row['err'].include?("#{a} has landed"), 'a verdict on it', row)
  landed = scene.run('m1', ['changes', '--state', 'landed'])['out']
  check.(landed.include?(a), 'still in the list', landed)
  puts 'ok moved out: a landed change and an answered question in their files, commands say everything'

  # 2. No room for the files.
  c = start.('sc0003', 'k3')
  File.chmod(0o555, folder)
  land.('sc0003', 'k3', c)
  sleep 2
  check.(raw.().dig('changes', c, 'delivery') && !raw.().dig('changes', c, 'in_done') && !File.exist?(file.(c)), 'Gamma stays in the ledger', raw.().dig('changes', c))
  check.(scene.run('m1', ['change', c])['out'].include?("结果：done with #{c}"), 'and is shown')
  File.chmod(0o755, folder)
  scene.json('c-main', ['deactivate', scene.node('sd0004')])
  scene.wait_for('Gamma moved') { raw.().dig('changes', c, 'in_done') && File.exist?(file.(c)) }
  puts 'ok done/ not writable: it stays in the ledger in full; writable again, it goes with the next write'

  # 3. A file is gone.
  text = File.read(file.(a))
  File.delete(file.(a))
  told = scene.run('m1', ['change', a])['out']
  check.(told.include?('已合入') && told.include?('做完的内容读不出来') && told.include?("done/#{a}.json"), 'the reply names the file', told)
  File.write(file.(a), text)
  puts 'ok a file gone: the rest is shown, the reply names it'

  # 4. An older gsdv's ledger.
  scene.stop
  full = scene.ledger
  # More than one write of the ledger takes along.
  many = (101..140).map { |n| "d#{n}" }
  many.each { |id| full['questions'][id] = full['questions'][q].merge('text' => "问题 #{id}") }
  File.write(scene.ledger_path, JSON.pretty_generate(full))
  FileUtils.rm_rf(folder)
  size = File.size(scene.ledger_path)
  scene.start
  scene.wait_for('moved at the start') { [a, c].all? { |id| raw.().dig('changes', id, 'in_done') } && [q, *many].all? { |id| raw.().dig('questions', id, 'in_done') } }
  check.(File.size(scene.ledger_path) < size, 'the ledger is smaller', [size, File.size(scene.ledger_path)])
  now = scene.ledger
  same = ->(kind, id) { now.dig(kind, id) == full.dig(kind, id) }
  check.([a, b, c].all? { |id| same.('changes', id) } && [q, *many].all? { |id| same.('questions', id) }, 'the same as before', now)
  files = Dir.children(folder).sort.to_h { |name| [name, File.read(File.join(folder, name))] }
  scene.stop
  scene.start
  sleep 2
  scene.stop
  check.(files == Dir.children(folder).sort.to_h { |name| [name, File.read(File.join(folder, name))] } && scene.ledger['changes'] == now['changes'], 'another start changes nothing')
  puts 'ok an older ledger: moved out at the start by itself, nothing lost'
  puts 'PASS nmk_done'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  File.chmod(0o755, folder) if File.directory?(folder)
  scene.cleanup
end
RUBY
