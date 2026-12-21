#!/bin/sh
# NMK v2 spec writes of an N through the real TUI, socket, spec branch and loads, with the fake
# provider v2 (docs/nmk-v2.md §1 「文档变更就是派活」, docs/nmk-v2-pitfalls.md I, 30, 31):
#   1. add-step commits on the spec branch and replies only once a load has it: the reply names
#      where the new step went (n1's one M), and a `spec edit` of the new step by its bare ID
#      right after finds it;
#   2. `fact` writes the line and mails it on the open change below its node; `amend` needs
#      --invalidates, names unknown cases, and accepts a case title without an ID (new plan,
#      mail on the change);
#   3. `spec drop` of a step cancels its open change and withdraws the change's question;
#   4. a step deleted by a direct commit on the spec branch cancels its open change too;
#   5. gsdv killed while it holds `refs/heads/main.lock` mid-commit leaves no lock behind: the
#      next spec write after a restart commits;
#   6. `branch` lists the spec branch gsdv owns.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'json'
require 'tmpdir'
require File.expand_path('tests/e2e/fixtures/nmk_v2_session.rb')

TASK = 'gsdv-spec/ps/p001.app/t001.task-shop.md'
MISC = 'gsdv-spec/ps/p001.app/t002.task-misc.md'
SHOP = <<~MD
  # shop

  订单相关。

  ## [ ]aaaaa1 导出订单

  导出 CSV。

  ### 需要验证如下
  #### 打开 case {#op01}
  点导出得到文件。
  #### 关闭 case
  关掉窗口。

  ## [ ]bbbbb2 退款

  退款流程。
MD
MISC_TEXT = <<~MD
  # misc

  杂项。

  ## [ ]ccccc3 日志

  记录日志。

  ## [ ]ddddd4 统计

  统计。
MD

source = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
real_git = IO.popen(%w[sh -c command\ -v\ git], &:read).strip
Dir.mktmpdir('gsdv-nmk-spec-', '/tmp') do |run|
  run = File.realpath(run)
  s = NmkV2Session.new(run, source, 'spec')
  # A `git` on the agents' PATH that holds a checkout update (gsdv holds the branch lock then)
  # while <run>/slow exists, so the test can kill gsdv mid-commit.
  slow = File.join(run, 'slow')
  File.write(File.join(s.bin, 'git'), <<~SH)
    #!/bin/sh
    case " $* " in
      *" read-tree -m -u "*)
        if [ -f '#{slow}' ] && [ -z "${GIT_WORK_TREE:-}" ] && [ -z "${GIT_INDEX_FILE:-}" ]; then
          touch '#{slow}.hit'; sleep 20; exit 1
        fi ;;
    esac
    exec '#{real_git}' "$@"
  SH
  File.chmod(0o755, File.join(s.bin, 'git'))
  s.workspace_files('gsdv-spec/r001.root.md' => "# ws\n",
                    'gsdv-spec/ps/p001.app/root.md' => "# app\n\n项目说明。\n",
                    TASK => SHOP, MISC => MISC_TEXT)
  s.write_ledger('agents' => {'n1' => {ns: 'main', role: 'n', label: 'docs'},
                              'm1' => {ns: 'main', role: 'm', label: 'alpha'}},
                 'bindings' => [{n: 'n1', m: 'm1'}],
                 'branches' => {'repos' => {'' => 'main'}},
                 'serials' => {'n' => 1, 'm' => 1})
  files = File.join(run, 'files')
  FileUtils.mkdir_p(files)
  # A fragment file for a spec write, e.g. fragment('body', "导出 Excel。") -> its path.
  fragment = lambda do |name, text|
    path = File.join(files, name)
    File.write(path, text)
    path
  end
  mail = ->(ledger) { ledger.fetch('mail', []) }
  begin
    s.start
    s.baseline
    s.open(1, 'n1')

    # 1. add-step: committed, held until loaded, routed to n1's one M; the new step is found.
    body = fragment.call('step.md', "导出 Excel 文件。\n\n### 需要验证如下\n#### 导出 case {#ex01}\n得到 xlsx。\n")
    row = s.run('n1', ['spec', 'add-step', 'workspace#p001/t001', '--title', '导出 Excel', '--file', body])
    s.check(row['status'].zero? && row['out'].include?('已写入 workspace#p001/t001/'), 'add-step reply', row)
    step = row['out'][%r{workspace#p001/t001/([0-9a-z]{6})}, 1]
    s.check(step && row['out'].include?("文档变更 workspace#p001/t001/#{step} → m1"), 'the reply names the M the new step went to', row)
    s.check(s.show(TASK).include?("#{step} 导出 Excel"), 'the step is on main')
    old = fragment.call('old.md', '导出 Excel 文件。')
    new = fragment.call('new.md', '导出 Excel 文件，带表头。')
    row = s.run('n1', ['spec', 'edit', step, '--old-file', old, '--new-file', new])
    s.check(row['status'].zero? && row['out'].include?("→ m1"), 'spec edit of the new step by its bare ID right after', row)
    ledger = s.saved('both changes mailed to m1') do |l|
      mail.call(l).count { |m| m['m'] == 'm1' && m['kind'] == 'doc_change' && m['text'].include?(step) } >= 2
    end
    s.check(mail.call(ledger).any? { |m| m['text'].start_with?("n1 changed workspace#p001/t001/#{step}: 新增了") }, 'add mail', ledger['mail'])
    row = s.run('n1', ['spec', 'edit', step, '--old-file', old, '--new-file', new, '--no-why'])
    s.check(row['status'] == 1 && row['err'].include?('--why TEXT is required'), 'a spec write needs --why', row)
    puts 'ok add-step / edit: replies after the load, routed to n1\'s M, new step found at once'

    # 2. fact reaches the open change below its node; amend checks its cases.
    row = s.run('n1', ['submit', 'smoke', 'aaaaa1', '跑一遍导出'])
    s.check(row['status'].zero? && row['out'].include?('已请 m1 做 smoke：c1'), 'submit smoke', row)
    row = s.run('n1', ['fact', '测试机：lab-b', '--scope', 'workspace#p001/t001'])
    s.check(row['status'].zero? && row['out'].include?('已发给在做的变更：c1'), 'fact reply', row)
    s.check(s.show(TASK).include?('测试机：lab-b'), 'the fact is in the task document')
    s.saved('the fact mailed on c1') { |l| mail.call(l).any? { |m| m['change'] == 'c1' && m['text'].include?('[约定更新]') } }
    row = s.run('n1', ['amend', 'c1', '关闭改成最小化'])
    s.check(row['status'] == 1 && row['err'].include?('--invalidates'), 'amend without --invalidates refused', row)
    row = s.run('n1', ['amend', 'c1', '--invalidates', '不存在', '关闭改成最小化'])
    s.check(row['status'] == 1 && row['err'].include?('没有 case「不存在」') && row['err'].include?('关闭 case'), 'unknown case named', row)
    row = s.run('n1', ['amend', 'c1', '--invalidates', '关闭 case', '关闭改成最小化'])
    s.check(row['status'].zero? && row['out'].include?('c1 进入 plan 1'), 'amend of a case title without an ID', row)
    ledger = s.saved('amendment recorded') { |l| l.dig('changes', 'c1', 'amendments')&.size == 1 }
    s.check(mail.call(ledger).any? { |m| m['change'] == 'c1' && m['kind'] == 'amended' }, 'amend mailed on c1', ledger['mail'])
    puts 'ok fact mailed below its node; amend refuses no / unknown cases, takes a title without ID'

    # 3. spec drop cancels the step's open change and withdraws its question.
    row = s.run('n1', ['submit', 'research', 'bbbbb2', '查退款'])
    s.check(row['status'].zero? && row['out'].include?('c2'), 'submit research', row)
    s.saved('c2 written') { |l| l.dig('changes', 'c2') }
    s.restart do |l|
      l['questions'] ||= {}
      l['questions']['d9'] = {ns: 'main', asker: {role: 'm', id: 'm1'}, kind: {kind: 'ask'}, change: 'c2',
                              text: '退款走哪个通道？', at: 0, state: {state: 'pending'}}
      l['serials']['question'] = 9
    end
    s.open(1, 'n1')
    row = s.run('n1', ['spec', 'drop', 'workspace#p001/t001/bbbbb2'])
    s.check(row['status'].zero? && row['out'].include?('已取消 c2'), 'drop reply names the cancelled change', row)
    s.check(!s.show(TASK).include?('bbbbb2'), 'the step is gone from main')
    ledger = s.saved('c2 cancelled, d9 withdrawn') do |l|
      l.dig('changes', 'c2', 'cancelled', 'by') == 'n1' && l.dig('questions', 'd9', 'state', 'state') == 'withdrawn'
    end
    s.check(mail.call(ledger).any? { |m| m['change'] == 'c2' && m['kind'] == 'cancelled' }, 'cancel mailed on c2', ledger['mail'])
    puts 'ok spec drop: open change cancelled, its question withdrawn'

    # 4. A step deleted by a direct commit cancels its open change as well.
    row = s.run('n1', ['submit', 'smoke', 'ccccc3', '看日志'])
    s.check(row['status'].zero? && row['out'].include?('c3'), 'submit smoke on ccccc3', row)
    File.write(File.join(s.workspace, MISC), MISC_TEXT.sub("## [ ]ccccc3 日志\n\n记录日志。\n\n", ''))
    s.check(s.git('commit', '-qam', 'drop the log step'), 'direct commit')
    old = fragment.call('old2.md', '统计。')
    new = fragment.call('new2.md', '统计 PV。')
    row = s.run('n1', ['spec', 'edit', 'ddddd4', '--old-file', old, '--new-file', new])
    s.check(row['status'].zero?, 'a later spec write loads the direct commit', row)
    ledger = s.saved('c3 cancelled by gsdv') { |l| l.dig('changes', 'c3', 'cancelled', 'by') == 'gsdv' }
    s.check(mail.call(ledger).any? { |m| m['change'] == 'c3' && m['text'].include?('已从规格中删除') }, 'M told on c3', ledger['mail'])
    puts 'ok direct-commit deletion cancels the step\'s open change'

    # 5. gsdv killed mid-commit (branch lock held) leaves no lock; the next write commits.
    lock = File.join(s.workspace, '.git', 'refs', 'heads', 'main.lock')
    File.write(slow, '')
    old = fragment.call('old3.md', '导出 CSV。')
    new = fragment.call('new3.md', '导出 CSV，UTF-8。')
    publish_trigger(s.peer('n1', '.run'), ['spec', 'edit', 'aaaaa1', '--old-file', old, '--new-file', new,
                                          '--why', 'E2E kill mid-commit'].to_json)
    s.wait_for('the checkout update under the branch lock', 60) { File.exist?(slow + '.hit') }
    s.check(File.exist?(lock), 'the branch lock is held mid-commit')
    s.kill_gsdv
    s.wait_for('the branch lock released after the kill', 15) { !File.exist?(lock) }
    File.delete(slow)
    s.restart
    s.open(1, 'n1')
    row = s.run('n1', ['spec', 'edit', 'aaaaa1', '--old-file', old, '--new-file', new])
    s.check(row['status'].zero? && row['out'].include?('已写入'), 'the next spec write after the kill commits', row)
    s.check(s.show(TASK).include?('导出 CSV，UTF-8。'), 'the edit is on main')
    puts 'ok kill mid-commit: no lasting main.lock, the next write commits'

    # 6. branch lists the spec branch gsdv owns.
    row = s.run('n1', ['branch'])
    s.check(row['status'].zero? && row['out'].include?('workspace：main（gsdv 设置）'), 'branch list', row)
    puts 'PASS nmk_spec'
  rescue
    puts(s.screen) rescue nil
    raise
  ensure
    s.stop
  end
end
RUBY
