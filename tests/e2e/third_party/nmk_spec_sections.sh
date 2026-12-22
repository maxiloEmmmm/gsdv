#!/bin/sh
# NMK v2 spec edit node boundaries through the real TUI, socket, spec branch and loads with the
# fake provider v2: a task file is split only by step headings (`## [ ]<id> title`) and the
# trailing `## References`; any other heading (`## 验收范围`, a step's `## 附录`) is body text of
# its node. The N n1 (bound to m1) edits task t001 and step aaaaa1:
#   1. a paragraph under the task's `## 验收范围` commits to main;
#   2. that heading line together with its paragraph commits;
#   3. text under step aaaaa1's `## 附录` plus a new `## 附录二` commits; the step's cases and
#      the next step stay;
#   4. a task edit carrying a step heading line is refused naming the step heading and the
#      right form;
#   5. gluing text onto a step heading (removing its newline) is refused; the heading stays;
#   6. a `## References` entry edit commits; 7. `add-step` lands after the last step, before
#      `## References`.
# Example: sh tests/e2e/third_party/nmk_spec_sections.sh [gsdv binary]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

TASK_FILE = 'gsdv-spec/ps/p001.shop/t001.task-sections.md'
TASK_TEXT = <<~MD
  # sections

  窗口相关的需求。

  ## 验收范围

  只验收打开与关闭。

  范围之外的需求另开 task。

  ## [ ]aaaaa1 窗口打开

  从入口打开窗口。

  ### 需要验证如下
  #### 打开 case {#op01}
  点击入口后窗口出现。

  ## 附录

  附录说明。

  ## [ ]bbbbb2 窗口关闭

  关闭窗口。

  ## References
  [1] https://example.com/rfc
MD
TASK = 'workspace#p001/t001'
LEDGER = {agents: {'n1' => {ns: 'main', role: 'n', label: 'ui'}, 'm1' => {ns: 'main', role: 'm', label: 'alpha'}},
          bindings: [{n: 'n1', m: 'm1'}], branches: {repos: {'' => 'main'}}, serials: {n: 1, m: 1}}

NmkV2Tui.run('sections', LEDGER) do |t|
  t.add_files(TASK_FILE => TASK_TEXT)
  files = File.join(t.run_dir, 'files')
  FileUtils.mkdir_p(files)
  doc = -> { t.on_main(TASK_FILE) }
  # n1's `spec edit NODE` from `old` to `new`; returns its result row.
  edit = lambda do |node, old, new|
    File.write(File.join(files, 'old.md'), old)
    File.write(File.join(files, 'new.md'), new)
    t.run('n1', ['spec', 'edit', node, '--old-file', File.join(files, 'old.md'), '--new-file', File.join(files, 'new.md')])
  end
  committed = lambda do |what, row, text|
    t.check(row['status'].zero? && doc.call.include?(text), what, [row, doc.call])
    puts "ok #{what}"
  end

  t.start
  t.baseline
  t.open('n1')

  committed.call('1 paragraph under ## 验收范围', edit.call(TASK, '只验收打开与关闭。', '只验收打开、关闭与重开。'), '只验收打开、关闭与重开。')
  committed.call('2 the heading with its paragraph', edit.call(TASK, "## 验收范围\n\n只验收", "## 验收与回归范围\n\n只验收"),
                 "## 验收与回归范围\n\n只验收")
  row = edit.call('aaaaa1', "附录说明。\n", "附录说明，含补充。\n\n## 附录二\n\n补充内容。\n")
  committed.call('3 a step appendix and a new section', row, "附录说明，含补充。\n\n## 附录二\n\n补充内容。\n")
  t.check(doc.call.include?("### 需要验证如下\n#### 打开 case {#op01}\n点击入口后窗口出现。\n\n## 附录\n") &&
          doc.call.include?("补充内容。\n\n## [ ]bbbbb2 窗口关闭\n"), '3: cases and the next step kept', doc.call)

  before = doc.call
  row = edit.call(TASK, "## [ ]aaaaa1 窗口打开\n\n从入口打开窗口。", "## [ ]aaaaa1 窗口打开\n\n从入口或快捷键打开窗口。")
  t.check(row['status'] != 0 && row['err'].include?('step 标题行') && row['err'].include?('正确写法'), '4 step heading in a task edit refused', row)
  t.check(doc.call == before, '4: nothing written')
  puts 'ok 4 a step heading in a task edit is refused naming the boundary and the right form'
  row = edit.call(TASK, "另开 task。\n\n", '另开 task。')
  t.check(row['status'] != 0 && row['err'].include?('node boundary'), '5 gluing onto a step heading refused', row)
  t.check(doc.call.include?("另开 task。\n\n## [ ]aaaaa1 窗口打开\n"), '5: the heading stays', doc.call)
  puts 'ok 5 gluing text onto a step heading is refused; the heading stays'

  committed.call('6 a References entry', edit.call(TASK, "[1] https://example.com/rfc\n", "[1] https://example.com/rfc-v2\n"),
                 "## References\n[1] https://example.com/rfc-v2\n")
  File.write(File.join(files, 'step.md'), "最小化窗口。\n")
  row = t.run('n1', ['spec', 'add-step', TASK, '--title', '窗口最小化', '--file', File.join(files, 'step.md')])
  step = row['out'].to_s[%r{#{Regexp.escape(TASK)}/([0-9a-z]{6})}, 1]
  text = doc.call
  at = text.index("## [ ]#{step} 窗口最小化").to_i
  t.check(row['status'].zero? && step && at > text.index('## [ ]bbbbb2').to_i && at < text.index('## References').to_i &&
          text.end_with?("## References\n[1] https://example.com/rfc-v2\n"), '7 add-step before ## References', [row, text])
  puts 'ok 7 add-step lands after the last step, before ## References'
  puts 'PASS nmk_spec_sections'
end
RUBY
