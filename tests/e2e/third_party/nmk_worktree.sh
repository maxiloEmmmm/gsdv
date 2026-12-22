#!/bin/sh
# NMK v2 per-change worktrees through the real TUI, socket and ledger with the fake provider v2
# (docs/nmk-v2.md §5, pitfalls §10.4 and 21–23):
# - per change: `declare` builds <nmk dir>/worktrees/<change> on nmk/main/<change>, seeded
#   copy-on-write with the workspace's ignored build state; a second ask returns the same tree;
# - a folder left as another repository's worktree is rebuilt, its uncommitted work committed as
#   wip in that repository;
# - a blocked path (a file where the folder goes) fails once per ask: journal attempts == asks,
#   nothing retried by itself, the change held with the reason; once cleared the next ask
#   builds it and lifts the hold;
# - a deleted worktree folder is rebuilt from the branch on the next ask, its commits kept;
# - one K on two changes with uncommitted work in both: each lands alone, no cross-over;
# - work written after the `result` is committed as wip before the landed branch is archived: the
#   archive tag holds it; when that commit fails, tree and branch stay;
# - a store reached through a symlink: trees are returned and rebuilt normally.
# Example: sh tests/e2e/third_party/nmk_worktree.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_scene.rb')

steps = {'sa0001' => 'Alpha', 'sb0002' => 'Beta', 'sc0003' => 'Gamma', 'sd0004' => 'Delta', 'se0005' => 'Epsilon',
         'sf0006' => 'Zeta'}
scene = NmkScene.new('worktree', ms: %w[m1], steps: steps, files: {'.gitignore' => "target/\n"})
check = scene.method(:check)
# Journal rows of one kind for one change. Example: rows.('worktree_prepare', 'c3').size -> 3.
rows = ->(ev, change) { scene.journal.select { |row| row['ev'] == ev && row['change'] == change } }
begin
  FileUtils.mkdir_p(File.join(scene.workspace, 'target'))
  File.write(File.join(scene.workspace, 'target', 'cache.txt'), "warm\n")
  scene.start
  scene.open('m1')
  steps.keys.each { |step| scene.json('m1', ['start', scene.node(step)]) }
  tree = ->(change) { File.join(scene.nmk_dir, 'worktrees', change) }

  # 1. Per change, idempotent, copy-on-write seeded.
  declared = scene.json('m1', %w[declare k13 c1 c4])
  paths = declared['worktrees'].to_h { |row| [row['change'], row['path']] }
  check.(paths == {'c1' => tree.('c1'), 'c4' => tree.('c4')} && declared['worktrees'].all? { |row| row['rebuilt'] },
         'declare builds one tree per change', declared)
  check.(scene.git('symbolic-ref', '--short', 'HEAD', dir: tree.('c1')) == 'nmk/main/c1', 'c1 tree on nmk/main/c1')
  check.(File.read(File.join(tree.('c1'), 'target', 'cache.txt')) == "warm\n", 'the ignored build state is seeded')
  ready = rows.('worktree_ready', 'c1').last
  check.(ready.dig('seed', 'seeded').to_a.include?('target/'), 'seeding journaled', ready)
  again = scene.json('m1', %w[worktree --change c1], as: 'k13')
  check.(again['path'] == tree.('c1') && again['rebuilt'] == false, 'asking again returns the same tree', again)
  scene.wait_for('ledger keeps the tree and the lane') do
    ledger = scene.ledger
    ledger.dig('worktrees', 'c1', 'path') == tree.('c1') && ledger.dig('changes', 'c1', 'base', 'branch') == 'main'
  end
  puts 'ok per change: own tree and branch, seeded copy-on-write, a second ask returns it'

  # 2. A folder holding another repository's worktree is rebuilt; that work is kept as wip there.
  other = File.join(scene.run_dir, 'other')
  FileUtils.mkdir_p(other)
  scene.git('init', '-q', '-b', 'main', dir: other)
  scene.commit(other, 'o.txt', "o\n")
  scene.git('worktree', 'add', '-q', '-b', 'other-work', tree.('c2'), dir: other)
  File.write(File.join(tree.('c2'), 'left.txt'), "unfinished\n")
  declared = scene.json('m1', %w[declare k14 c2])
  row = declared['worktrees'].first
  check.(row['path'] == tree.('c2') && row['rebuilt'], 'the foreign folder is rebuilt for c2', declared)
  check.(scene.git('symbolic-ref', '--short', 'HEAD', dir: tree.('c2')) == 'nmk/main/c2', 'c2 tree on its branch')
  check.(scene.git('log', '-1', '--format=%s', 'other-work', dir: other) == 'wip (gsdv)' &&
         scene.git('show', 'other-work:left.txt', dir: other) == 'unfinished', 'the other repository kept the work as wip')
  check.(!File.exist?(File.join(tree.('c2'), 'left.txt')), 'nothing of the other tree is left in c2')
  puts 'ok foreign tree: rebuilt for c2, its unfinished work committed as wip in its own repository'

  # 3. A blocked path: one attempt per ask, never retried by gsdv, held once with the reason.
  FileUtils.mkdir_p(File.dirname(tree.('c3')))
  File.write(tree.('c3'), "not a folder\n")
  declared = scene.json('m1', %w[declare k15 c3])
  check.(declared['worktrees'].first['error'].to_s.include?('is not a folder'), 'declare reports the failure', declared)
  2.times do
    row = scene.run('m1', {argv: %w[worktree c3], as: 'k15'})
    check.(row['status'] == 1 && row['err'].include?('is not a folder') && row['err'].include?('tried once'), 'worktree c3 fails', row)
  end
  sleep 3
  check.(rows.('worktree_prepare', 'c3').size == 3 && rows.('worktree_failed', 'c3').size == 3,
         'attempts == asks (3)', rows.('worktree_prepare', 'c3') + rows.('worktree_failed', 'c3'))
  blocks = scene.ledger.dig('changes', 'c3', 'blocks')
  check.(blocks.size == 1 && blocks.first['reason'].start_with?('worktree: ') && blocks.first['action'] == 'worktree',
         'c3 held once with the reason', blocks)
  result = scene.run('m1', {argv: ['result', 'x', '--case', scene.case_of('sc0003'), '--cmd', 'true'], as: 'k15'})
  check.(result['status'] == 1 && result['err'].include?('c3 的工作被挡住'), 'result while held is refused', result)
  File.delete(tree.('c3'))
  fixed = scene.json('m1', %w[worktree c3], as: 'k15')
  check.(fixed['path'] == tree.('c3'), 'the cleared path is built', fixed)
  scene.wait_for('the hold is lifted (ledger saved)') { scene.ledger.dig('changes', 'c3', 'blocks').to_a.empty? }
  puts 'ok blocked path: 3 asks, 3 attempts, no retry loop, held once; cleared -> built, hold lifted'

  # 4. A deleted folder is rebuilt from the branch on the next ask; its commits are kept.
  scene.commit(tree.('c1'), 'a1.txt', "alpha\n")
  FileUtils.rm_rf(tree.('c1'))
  before = rows.('worktree_prepare', 'c1').size
  rebuilt = scene.json('m1', %w[worktree --change c1], as: 'k13')
  check.(rebuilt['rebuilt'] && File.read(File.join(tree.('c1'), 'a1.txt')) == "alpha\n", 'c1 rebuilt with its commit', rebuilt)
  check.(rows.('worktree_prepare', 'c1').size == before + 1, 'one attempt for the one ask')
  puts 'ok deleted folder: rebuilt from nmk/main/c1 with its commit, one attempt'

  # 5. One K on two changes, uncommitted work in both: each lands alone.
  File.write(File.join(tree.('c1'), 'a1-more.txt'), "more alpha\n")
  File.write(File.join(tree.('c4'), 'd4.txt'), "delta\n")
  row = scene.run('m1', {argv: ['result', 'alpha', '--case', scene.case_of('sa0001'), '--cmd', 'test -f a1.txt'], as: 'k13'})
  check.(row['status'] == 1 && row['err'].include?('--change C'), 'k13 with two changes names one', row)
  row = scene.run('m1', {argv: ['result', 'alpha', '--case', scene.case_of('sa0001'), '--cmd', 'test -f a1.txt', '--change', 'c1'], as: 'k13'})
  check.(row['status'] == 1 && row['err'].include?('commit your work first'), 'uncommitted work in c1 refused', row)
  scene.git('add', '-A', dir: tree.('c1'))
  scene.git('commit', '-qm', 'alpha more', dir: tree.('c1'))
  check.(scene.git('status', '--porcelain', dir: tree.('c4')) == '?? d4.txt', 'c4 still holds its own uncommitted file')
  scene.git('add', '-A', dir: tree.('c4'))
  scene.git('commit', '-qm', 'delta', dir: tree.('c4'))
  [%w[c1 sa0001 a1.txt], %w[c4 sd0004 d4.txt]].each do |change, step, file|
    reply = scene.json('m1', ['result', "#{change} done", '--case', scene.case_of(step), '--cmd', "test -f #{file}", '--change', change], as: 'k13')
    check.(reply['verify'] == 'running', "#{change} gate running", reply)
  end
  %w[c1 c4].each { |change| scene.wait_for("#{change} landed", 120) { scene.ledger.dig('changes', change, 'landed_at') } }
  landings = scene.journal.select { |row| row['ev'] == 'trunk_advance' }.to_h { |row| [row['change'], row['new']] }
  files = ->(commit) { scene.git('diff-tree', '--no-commit-id', '--name-only', '-r', "#{commit}~1", commit).split("\n").sort }
  c1_files = files.(scene.git('rev-list', '-1', '--grep', '^c1 ', 'main'))
  c4_files = files.(scene.git('rev-list', '-1', '--grep', '^c4 ', 'main'))
  check.(c1_files == %w[a1-more.txt a1.txt] && c4_files == ['d4.txt'], 'each landing holds only its own files',
         {c1: c1_files, c4: c4_files, advances: landings})
  check.(!File.exist?(tree.('c1')) && !File.exist?(tree.('c4')), 'landed changes\' trees are removed')
  puts 'ok one K, two changes: each delivered and landed alone, no file crossed over'

  # 6a. K writes on after its result: the landed change's archive holds that work.
  scene.json('m1', %w[declare k16 c5])
  scene.json('m1', %w[declare k17 c6])
  %w[c5 c6].each { |change| scene.commit(tree.(change), "#{change}.txt", "#{change}\n") }
  { 'c5' => %w[k16 se0005], 'c6' => %w[k17 sf0006] }.each do |change, (k, step)|
    scene.json('m1', ['result', 'done', '--case', scene.case_of(step), '--cmd', "sleep 4; test -f #{change}.txt", '--change', change], as: k)
  end
  %w[c5 c6].each { |change| File.write(File.join(tree.(change), 'late.txt'), "late #{change}\n") }
  held = File.join(scene.workspace, '.git', 'worktrees', 'c6', 'index.lock')
  File.write(held, '')
  %w[c5 c6].each { |change| scene.wait_for("#{change} landed", 60) { scene.ledger.dig('changes', change, 'landed_at') } }
  branches = -> { scene.git('for-each-ref', '--format=%(refname:short)', 'refs/heads/nmk').split }
  scene.wait_for('c5 archived') { !branches.().include?('nmk/main/c5') && !File.exist?(tree.('c5')) }
  check.(scene.git('show', 'nmk/archive/c5:late.txt') == 'late c5', 'the archive tag holds the late work')
  scene.wait_for('c6 kept') { rows.('worktree_failed', 'c6').any? { |row| row['kept'] } }
  sleep 1
  check.(File.read(File.join(tree.('c6'), 'late.txt')) == "late c6\n" && branches.().include?('nmk/main/c6'), 'tree and branch stay when the wip commit fails')
  puts 'ok landed: late work is wip in the archive tag; a failed wip commit keeps tree and branch'
  scene.cleanup

  # 6. A store reached through a symlink.
  real = Dir.mktmpdir('gsdv-nmk-real-', '/tmp')
  link = "#{real}-link"
  File.symlink(real, link)
  begin
    linked = NmkScene.new('wtlink', ms: %w[m1], steps: {'sa0001' => 'Alpha'}, root: link)
    begin
      linked.start
      linked.open('m1')
      linked.json('m1', ['start', linked.node('sa0001')])
      declared = linked.json('m1', %w[declare k13 c1])
      path = declared['worktrees'].first['path']
      check.(path.start_with?(link) && File.directory?(path), 'the tree is under the symlinked store', declared)
      again = linked.json('m1', %w[worktree c1], as: 'k13')
      check.(again['path'] == path && again['rebuilt'] == false, 'a second ask through the symlink returns it', again)
      FileUtils.rm_rf(path)
      rebuilt = linked.json('m1', %w[worktree c1], as: 'k13')
      check.(rebuilt['rebuilt'] && File.directory?(path), 'rebuilt through the symlink', rebuilt)
      puts 'ok symlinked store: returned and rebuilt normally'
    ensure
      linked.cleanup
    end
  ensure
    FileUtils.rm_f(link)
    FileUtils.rm_rf(real)
  end
  puts 'PASS nmk_worktree'
rescue
  puts(scene.screen) rescue nil
  raise
ensure
  scene.cleanup
end
RUBY
