#!/bin/sh
# NMK v2 under the user's git settings (docs/nmk-v2-pitfalls.md 24) through the real TUI, socket,
# spec checkout and land queue with the fake provider v2: gsdv's HOME has a global
# `core.autocrlf=true` and the workspace is a sparse checkout without gsdv-spec.
#   1. loads after the start read the spec branch the same way each time: no node is "changed",
#      no route question, no mail (also for two project folders sharing one ID, pb02.one and
#      pb02.two, which load as one node);
#   2. a spec edit by the main dialogue replies (the load reads it back);
#   3. a K's delivery with CRLF and LF lines lands on main byte for byte, next to a CRLF file
#      of the trunk that stays as it was.
# Example: sh tests/e2e/third_party/nmk_autocrlf.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

CRLF = "a\r\nb\r\n".b
MIXED = "x\r\ny\nz\r\n".b
scene = NmkScene.new('autocrlf', ms: %w[m1], steps: {'sa0001' => 'Alpha'},
                     files: {'src/crlf.txt' => CRLF,
                             'gsdv-spec/ps/pb02.one/root.md' => "# one\n\n一。\n",
                             'gsdv-spec/ps/pb02.two/root.md' => "# two\n\n二。\n"})
check = scene.method(:check)
blob = ->(path) { IO.popen(['git', '-C', scene.workspace, 'cat-file', 'blob', "main:#{path}"], 'rb', &:read) }
# Questions that ask which M takes a node, and mails about changed documents.
routes = -> { (scene.ledger['questions'] || {}).values.select { |q| q.dig('kind', 'kind') == 'route' } }
doc_mail = -> { (scene.ledger['mail'] || []).select { |m| m['text'].to_s.match?(/ changed workspace/) } }
begin
  # The user's settings from here on: global autocrlf, a sparse checkout without gsdv-spec.
  File.open(File.join(scene.run_dir, 'home', '.gitconfig'), 'a') { |file| file.puts "[core]\n\tautocrlf = true" }
  scene.git('sparse-checkout', 'set', '--no-cone', '/src/')
  check.(!File.exist?(File.join(scene.workspace, 'gsdv-spec')), 'sparse checkout without gsdv-spec')
  check.(blob.('src/crlf.txt') == CRLF, 'trunk CRLF file committed byte for byte')
  # The directory no longer shows `目标分支：main` and there is no origin: the spec branch is
  # gsdv's setting, as after the first import.
  File.write(scene.ledger_path, JSON.pretty_generate(scene.ledger.merge('branches' => {'repos' => {'' => 'main'}})))

  scene.start
  scene.wait_for('document baseline') { (scene.ledger['doc_seen'] || {}).key?('workspace#pb02') }
  scene.open('m1')
  c1 = scene.json('m1', ['start', scene.node('sa0001')])['change']
  scene.open('c-main')
  # 2. A spec edit by the main dialogue replies once the load has it.
  files = File.join(scene.run_dir, 'files')
  FileUtils.mkdir_p(files)
  File.write(File.join(files, 'old.md'), 'Alpha的说明。')
  File.write(File.join(files, 'new.md'), 'Alpha的说明，含导出。')
  row = scene.run('c-main', ['spec', 'edit', 'sa0001', '--old-file', File.join(files, 'old.md'),
                             '--new-file', File.join(files, 'new.md')], 30)
  check.(row['status'].zero? && row['out'].include?('workspace#pa01/ta01/sa0001'), 'spec edit replies', row)
  check.(scene.git('show', "main:gsdv-spec/ps/#{NmkScene::PROJECT}/#{NmkScene::TASK}").include?('含导出'), 'edit on main')
  # 1. Several loads since the start: only the edited step was routed.
  sleep 2
  stray = routes.call.reject { |q| q['text'].to_s.include?('sa0001') }
  check.(stray.empty?, 'no route question for unchanged nodes', stray)
  stray = doc_mail.call.reject { |m| m['text'].include?('sa0001') }
  check.(stray.empty?, 'no mail for unchanged nodes', stray)
  puts 'ok autocrlf + sparse: stable loads (one ID, two folders included), spec edit replies'

  # 3. A delivery with CRLF bytes lands byte for byte.
  tree = scene.json('m1', ['declare', 'k1', c1])['worktrees'].first['path']
  File.binwrite(File.join(tree, 'src', 'mixed.txt'), MIXED)
  scene.git('-c', 'core.autocrlf=false', 'add', '--', 'src/mixed.txt', dir: tree)
  scene.git('commit', '-qm', 'mixed line ends', dir: tree)
  row = scene.run('m1', {argv: ['--json', 'result', 'done', '--case', scene.case_of('sa0001'), '--cmd', 'true',
                                '--change', c1], as: 'k1'})
  check.(row['status'].zero?, 'result', row)
  scene.wait_for("#{c1} landed", 120) { scene.ledger.dig('changes', c1, 'landed_at') }
  check.(blob.('src/mixed.txt') == MIXED, 'delivery landed byte for byte', blob.('src/mixed.txt'))
  check.(blob.('src/crlf.txt') == CRLF, 'trunk CRLF file untouched', blob.('src/crlf.txt'))
  check.(scene.git('show', "main:gsdv-spec/ps/#{NmkScene::PROJECT}/#{NmkScene::TASK}").include?('## [x]sa0001'), 'step checked off')
  puts 'ok landing keeps bytes under autocrlf'
  puts 'PASS nmk_autocrlf'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end
RUBY
