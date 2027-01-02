#!/bin/sh
# NMK v2 across several repositories under a non-git top level (docs/nmk-multirepo-design.md,
# pitfalls G) through the real TUI, socket, spec checkouts, worktrees and land queue with the fake
# provider v2. Two repositories svc/alpha and svc/beta, each with its spec on main declared by
# `目标分支：main` in its root.md (no origin, no gsdv setting yet):
#   1. beta's directory sits on branch feature with an uncommitted edit of its spec: the load
#      still reads main (docs), the directory and its edit are untouched, no worktree is
#      registered in either repository;
#   2. n1's `spec add-step beta#p001/t001` lands on beta's main before `## References`; the
#      directory on feature does not move;
#   3. `branch beta release/1.0 --from main` creates the target branch; m1's change on a
#      beta step gets its worktree in beta on nmk/main/<change>, and lands on beta's
#      release/1.0 (not main); alpha's change lands on alpha's main; nothing crosses repositories.
#   4. svc/gamma with three steps joins the workspace later: no mail, no 待确认 for them; an edit
#      of one of its steps (direct commit) afterwards is routed;
#   5. svc/delta has no spec: n1's `spec init delta` and the project it adds are routed.
# Example: sh tests/e2e/third_party/nmk_multirepo.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

TASK = <<~MD
  # work

  任务说明。

  ## [ ]%<id>s %<title>s

  %<title>s的说明。

  ### 需要验证如下
  #### %<title>s case {#c%<case>s}
  %<title>s 可用。

  ## References
  [1] https://example.com/spec
MD
LEDGER = {doc_active: {alpha: true, beta: true, gamma: true, delta: true}, agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'}, 'm1' => {ns: 'main', role: 'm', label: 'repos'}},
          bindings: [{n: 'n1', m: 'm1'}], serials: {n: 1, m: 1}}

NmkV2Tui.run('multirepo', LEDGER) do |t|
  top = t.workspace
  git_env = {'HOME' => File.join(t.run_dir, 'home'), 'GIT_CONFIG_NOSYSTEM' => '1'}
  git = lambda do |dir, *args|
    out, err, status = Open3.capture3(git_env, 'git', '-C', dir, *args)
    raise "git #{args.join(' ')} in #{dir}: #{err}" unless status.success?
    out.strip
  end
  # The top level is no repository: only svc/alpha and svc/beta are.
  FileUtils.rm_rf([File.join(top, '.git'), File.join(top, 'gsdv-spec')])
  repos = {'alpha' => ['aaaaa1', 'Alpha', '001'], 'beta' => ['bbbbb2', 'Beta', '002']}
  repos.each do |name, (id, title, case_id)|
    dir = File.join(top, 'svc', name)
    FileUtils.mkdir_p(File.join(dir, 'gsdv-spec', 'ps', 'p001.app'))
    File.write(File.join(dir, 'gsdv-spec', "r00#{case_id[-1]}.root.md"), "# #{name}\n\n目标分支：main\n")
    File.write(File.join(dir, 'gsdv-spec', 'ps', 'p001.app', 'root.md'), "# app\n\n项目说明。\n")
    File.write(File.join(dir, 'gsdv-spec', 'ps', 'p001.app', 't001.task-work.md'), format(TASK, id: id, title: title, case: case_id))
    git.(dir, 'init', '-q', '-b', 'main')
    git.(dir, 'config', 'user.name', 'NMK Fixture')
    git.(dir, 'config', 'user.email', 'nmk@example.test')
    git.(dir, 'add', '-A')
    git.(dir, 'commit', '-qm', 'trunk')
    LeaseGate.local(dir)
  end
  LeaseGate.local(top)
  alpha = File.join(top, 'svc', 'alpha')
  beta = File.join(top, 'svc', 'beta')
  root_of = ->(dir) { git.(dir, 'ls-tree', '--name-only', 'main', 'gsdv-spec/').lines.map(&:strip).find { |p| p.end_with?('.root.md') } }
  # beta's directory on feature with an uncommitted edit of its task.
  git.(beta, 'switch', '-q', '-c', 'feature')
  beta_task = File.join(beta, 'gsdv-spec', 'ps', 'p001.app', 't001.task-work.md')
  File.write(beta_task, File.read(beta_task).sub('Beta的说明。', 'feature 上的改动。'))
  edited = File.read(beta_task)

  t.start
  t.baseline

  # 1. beta read from main; its directory untouched; no worktree registered.
  t.open('c-main')
  docs = JSON.parse(t.run('c-main', ['--json', 'docs', '--all'])['out'])['rows']
  nodes = docs.map { |row| row['node'] }
  t.check(nodes.include?('alpha#p001/t001/aaaaa1') && nodes.include?('beta#p001/t001/bbbbb2'), 'both repositories in the tree', nodes)
  t.check(git.(beta, 'branch', '--show-current') == 'feature' && File.read(beta_task) == edited, 'beta directory untouched')
  t.check([alpha, beta].all? { |dir| git.(dir, 'worktree', 'list').lines.size == 1 }, 'no worktree registered before any change')
  puts 'ok spec checkouts follow main; beta on feature with its edit untouched; no worktree registered'

  # 2. add-step into beta lands on beta's main before References.
  t.open('n1')
  body = File.join(t.run_dir, 'step.md')
  File.write(body, "导出 Excel。\n\n### 需要验证如下\n#### 导出 Excel case\n可用。\n")
  row = t.run('n1', ['spec', 'add-step', 'beta#p001/t001', '--title', '导出 Excel', '--file', body])
  step = row['out'].to_s[%r{beta#p001/t001/([0-9a-z]{6})}, 1]
  t.check(row['status'].zero? && step, 'add-step into beta', row)
  text = git.(beta, 'show', 'main:gsdv-spec/ps/p001.app/t001.task-work.md')
  t.check(text.index("## [ ]#{step} 导出 Excel").to_i > text.index('## [ ]bbbbb2').to_i &&
          text.index("## [ ]#{step} 导出 Excel").to_i < text.index('## References').to_i, 'new step before References', text)
  t.check(!git.(alpha, 'log', '--format=%s', 'main').include?('导出 Excel'), 'alpha untouched')
  t.check(git.(beta, 'branch', '--show-current') == 'feature' && File.read(beta_task) == edited, 'beta directory still untouched')
  puts 'ok add-step landed on beta main before References; alpha and the beta directory untouched'

  # 3. Target branch per repository; worktrees and landings in the change's repository.
  # The add-step mailed m1, so gsdv may have started it already.
  t.open('m1') unless t.pids('m1').last && t.alive?(t.pids('m1').last)
  row = t.run('n1', ['branch', 'beta', 'release/1.0', '--from', 'main'])
  t.check(row['status'].zero?, 'branch beta release/1.0 --from main', row)
  t.check(git.(beta, 'rev-parse', 'release/1.0') == git.(beta, 'rev-parse', 'main'), 'release/1.0 created at main')
  t.saved('beta target release/1.0') { |l| l.dig('branches', 'repos', 'svc/beta') == 'release/1.0' }
  start = ->(node) { JSON.parse(t.run('m1', ['--json', 'start', node])['out'])['change'] }
  cb = start.('beta#p001/t001/bbbbb2')
  ca = start.('alpha#p001/t001/aaaaa1')
  tree_b = JSON.parse(t.run('m1', ['--json', 'declare', 'k1', cb])['out'])['worktrees'].first['path']
  tree_a = JSON.parse(t.run('m1', ['--json', 'declare', 'k2', ca])['out'])['worktrees'].first['path']
  t.check(git.(beta, 'worktree', 'list').include?(tree_b) && !git.(alpha, 'worktree', 'list').include?(tree_b), 'beta change tree in beta')
  t.check(git.(tree_b, 'branch', '--show-current') == "nmk/main/#{cb}", 'beta change branch', git.(tree_b, 'branch', '--show-current'))
  [[tree_b, 'k1', cb, 'c002', 'beta.txt'], [tree_a, 'k2', ca, 'c001', 'alpha.txt']].each do |tree, k, change, case_id, file|
    File.write(File.join(tree, file), "#{change}\n")
    git.(tree, 'add', file)
    git.(tree, 'commit', '-qm', file)
    row = t.run('m1', {argv: ['--json', 'result', 'done', '--case', case_id, '--run', "test -f #{file}", '--change', change], as: k})
    t.check(row['status'].zero?, "#{k} result", row)
  end
  # Each is accepted by m1 once its test passed.
  [cb, ca].each do |change|
    t.saved("#{change} delivered to m1") { |l| l.dig('changes', change, 'reviews').to_a.last.to_h['status'] == 'pending' }
    row = t.run('m1', ['accept', change, '1'])
    t.check(row['status'].zero?, "m1 accepts #{change}", row)
  end
  t.saved('both landed', 120) { |l| l.dig('changes', cb, 'landed_at') && l.dig('changes', ca, 'landed_at') }
  t.check(git.(beta, 'show', 'release/1.0:beta.txt') == cb, 'beta change on release/1.0')
  _, _, on_main = Open3.capture3(git_env, 'git', '-C', beta, 'cat-file', '-e', 'main:beta.txt')
  t.check(!on_main.success?, 'beta main untouched by the change')
  t.check(git.(alpha, 'show', 'main:alpha.txt') == ca, 'alpha change on alpha main')
  _, _, crossed = Open3.capture3(git_env, 'git', '-C', alpha, 'cat-file', '-e', 'main:beta.txt')
  t.check(!crossed.success?, 'nothing crossed repositories')
  puts 'ok per-repository target branch, worktree and landing; nothing crossed repositories'

  # 4. A repository that joins later is only a baseline; its later edits are routed.
  gamma = File.join(top, 'svc', 'gamma')
  gamma_task = File.join(gamma, 'gsdv-spec', 'ps', 'p001.app', 't001.task-work.md')
  FileUtils.mkdir_p(File.dirname(gamma_task))
  File.write(File.join(gamma, 'gsdv-spec', 'r003.root.md'), "# gamma\n\n目标分支：main\n")
  File.write(File.join(gamma, 'gsdv-spec', 'ps', 'p001.app', 'root.md'), "# app\n\n项目说明。\n")
  File.write(gamma_task, "# work\n\n任务说明。\n\n" + %w[c d e].each_with_index.map { |c, i| "## [ ]#{c * 5}#{i + 1} #{c}\n\n#{c}的说明。\n\n### 需要验证如下\n#### #{c} case\n可用。\n" }.join("\n"))
  delta = File.join(top, 'svc', 'delta')
  FileUtils.mkdir_p(delta)
  File.write(File.join(delta, 'README.md'), "delta\n")
  [gamma, delta].each do |dir|
    git.(dir, 'init', '-q', '-b', 'main')
    git.(dir, 'config', 'user.name', 'NMK Fixture')
    git.(dir, 'config', 'user.email', 'nmk@example.test')
    # What a clone has: its remote's default branch, which decides nothing.
    git.(dir, 'symbolic-ref', 'refs/remotes/origin/HEAD', 'refs/remotes/origin/main')
    git.(dir, 'add', '-A')
    git.(dir, 'commit', '-qm', 'trunk')
    LeaseGate.local(dir) if dir == gamma
  end
  t.restart
  ledger = t.saved('gamma recorded') { |l| l.dig('doc_repos', 'svc/gamma') }
  t.check(!ledger['doc_repos'].key?('svc/delta'), 'no branch of delta is taken', ledger['doc_repos'])
  t.check(ledger['doc_seen'].keys.count { |id| id.start_with?('gamma#p001/t001/') } == 3, 'gamma steps in the baseline', ledger['doc_seen'].keys)
  about = ->(l, name) { l['mail'].to_a.count { |m| m['text'].include?(name) } + l['questions'].to_h.values.count { |q| q.dig('kind', 'node').to_s.include?(name) } }
  sleep 2
  t.check(about.(t.ledger, 'gamma').zero?, 'no mail or 待确认 for a repository seen first', t.ledger.slice('mail', 'questions'))
  File.write(gamma_task, File.read(gamma_task).sub('d的说明。', 'd的新说明。'))
  git.(gamma, 'commit', '-qam', 'edit d')
  t.restart
  ledger = t.saved('the edit in gamma asks which M') { |l| about.(l, 'gamma') == 1 }
  t.check(ledger['questions'].values.any? { |q| q['kind'] == {'kind' => 'route', 'node' => 'gamma#p001/t001'} && q['text'].include?('3 个 step') }, 'one item for the task of the edited step', ledger['questions'])
  puts 'ok a repository that joins later: baseline only, a later edit routed'

  # 5. spec init in a repository without a spec: the new nodes are routed.
  t.open('n1')
  body = File.join(t.run_dir, 'root.md')
  File.write(body, "delta 的说明。\n")
  row = t.run('n1', ['spec', 'init', 'delta', '--file', body])
  t.check(row['status'] != 0 && row['err'].include?('delta：还没定分支') && row['err'].include?('gsdv nmk branch'), 'no document without a branch', row)
  t.check(git.(delta, 'rev-list', '--count', 'main') == '1', 'nothing was written on the default branch')
  row = t.run('n1', ['branch', 'delta', 'release/2.0', '--from', 'main'])
  t.check(row['status'].zero? && row['out'].include?('delta 的文档从现在起写在 release/2.0 上'), 'its branch', row)
  row = t.run('n1', ['spec', 'init', 'delta', '--file', body])
  t.check(row['status'].zero? && row['out'].include?('→ m1'), 'spec init is routed to m1', row)
  row = t.run('n1', ['spec', 'add-project', 'delta', '--name', 'app', '--file', body])
  t.check(row['status'].zero? && row['out'].include?('→ m1'), 'the project after it too', row)
  puts 'ok spec init in a repository without a spec is routed'

  # 6. The branch of a repository has its documents and its code; nobody takes the default one.
  t.check(git.(delta, 'rev-list', '--count', 'main') == '1' && git.(delta, 'ls-tree', '-r', '--name-only', 'release/2.0').include?('gsdv-spec/'), 'the documents are on the branch that was set')
  # A repository an older gsdv read by itself: no setting, no line, only the record of what it read.
  root = File.join(gamma, 'gsdv-spec', 'r003.root.md')
  File.write(root, File.read(root).sub("目标分支：main\n", "gamma 的说明。\n"))
  git.(gamma, 'commit', '-qam', 'no line')
  t.restart { |ledger| ledger['branches']&.fetch('repos', {})&.delete('svc/gamma') }
  t.open('n1')
  row = t.run('n1', ['branch', 'gamma'])
  t.check(row['status'].zero? && row['out'].include?('gamma：main（gsdv 设置）'), 'its branch is kept', row)
  step = t.run('n1', ['branch', 'gamma#ccccc1', 'hotfix', '--from', 'main'])
  t.check(step['status'].zero? && step['out'].include?('它的文档仍写在 gamma 的分支 main 上'), 'a step of its own: told where its documents stay', step)
  row = t.run('n1', ['branch', 'gamma', 'hotfix'])
  t.check(row['status'].zero? && row['out'].include?('main 上的文档不会自己搬过来'), 'another branch: told that documents stay', row)
  row = t.run('n1', ['branch', 'gamma', '--unset'])
  t.check(row['status'].zero? && t.saved('gamma has none') { |l| !l.dig('branches', 'repos').to_h.key?('svc/gamma') && !l['doc_repos'].key?('svc/gamma') }, 'taken back', row)
  puts 'ok no branch, no documents: the default branch of the remote is never taken'
  puts 'PASS nmk_multirepo'
end
RUBY
