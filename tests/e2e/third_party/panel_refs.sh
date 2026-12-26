#!/bin/sh
# Panels a document refers to (`panel:<uuid>`, docs/live-panel-design.md §8.5), through the real TUI:
#   1. NMK runs: `gsdv panel save` commits the open panel to the spec branch and prints the
#      reference; its bound Markdown file and image are inside; it raises no document change;
#   2. two repositories with documents: --repo is asked for; an unknown panel or repository is refused;
#   3. a click on a document shows it in a panel over the one shown, the agent keeps the center; a
#      click on its reference opens that panel over it; closing goes back one by one, an update by the
#      agent at once; the document follows its new text; [Edit] opens the editor in the center;
#   3b. the `docs/` folders of the repository and its project are in the 文档 tab, a click shows a
#      file; a link, a path in the text and a path by repository name open that file over the
#      document, closing leads back, a file already open below comes back; a missing one says so;
#      new text appears; a file only on the disk, uncommitted, is listed, followed and linked too;
#   4. saving with the same --uuid overwrites the file, the document stays;
#   5. `spec graph` accepts the reference and lists only the panel nobody refers to;
#   5b. the panel's edge dragged to the far left leaves the agent 30 columns beside the list, also
#      with a share saved too large; it is dragged back, and the list's edge keeps the same room;
#   6. without NMK the file goes into the repository's working tree, uncommitted; outside gsdv the
#      command fails instead of printing a reference.
# Example: tests/e2e/third_party/panel_refs.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'base64'
require 'open3'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

PNG = Base64.decode64('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==')
REFERENCE = /\Apanel:([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})\n\z/

NmkV2Tui.run('prefs', {branches: {repos: {'' => 'main', 'web' => 'main'}}}) do |t|
  # `gsdv ARGV` like from a terminal of gsdv; `inside` false: no gsdv around it.
  gsdv = lambda do |*argv, inside: true|
    env = t.instance_variable_get(:@env).dup
    env['GSDV_PANEL_SCOPE'] = JSON.generate(workspace: t.workspace, terminal: 'agent:c-main')
    env['GSDV_WORKSPACE_DIR'] = t.workspace
    if inside
      env['GSDV_HOOK_ENDPOINT'] = t.wait_for('the hook socket') { Dir[File.join(t.run_dir, "gsdv-#{Process.uid}", '*.sock')].max_by { |path| File.mtime(path) } }
    end
    out, err, status = Open3.capture3(env, t.instance_variable_get(:@binary), *argv, chdir: t.workspace)
    [out, err, status.exitstatus]
  end
  File.write(File.join(t.run_dir, 'bound.md'), "text of the bound file\n")
  File.binwrite(File.join(t.run_dir, 'dot.png'), PNG)
  open_panel = lambda do |value|
    layout = {op: 'layout', title: 'Architecture', layout: 'right', blocks: [
      {id: 'v', type: 'stat', label: 'version', value: value},
      {type: 'row', children: [{type: 'md', file: File.join(t.run_dir, 'bound.md')}, {type: 'image', path: File.join(t.run_dir, 'dot.png')}]}]}
    _, err, code = gsdv.('panel', 'send', '--id', 'arch', JSON.generate(layout))
    t.check(code.zero?, 'the panel opens', err)
    t.find_text(value)
  end

  # A second repository with documents.
  web = File.join(t.workspace, 'web')
  FileUtils.mkdir_p(File.join(web, 'gsdv-spec'))
  File.write(File.join(web, 'gsdv-spec', 'w001.root.md'), "# web\n")
  [%w[init -q -b main], ['config', 'user.name', 'NMK Fixture'], ['config', 'user.email', 'nmk@example.test'],
   %w[add -A], %w[commit -qm first]].each { |args| system(t.git_env, 'git', '-C', web, *args) || raise('nested repository') }
  File.open(File.join(t.workspace, '.git', 'info', 'exclude'), 'a') { |list| list.puts '/web/' }

  t.start
  t.baseline
  open_panel.('first-version')
  out, err, code = gsdv.('panel', 'save', '--id', 'arch', '--repo', 'workspace')
  t.check(code.zero? && out =~ REFERENCE, 'save prints the reference', [out, err, code])
  uuid = out[REFERENCE, 1]
  file = "gsdv-spec/.panels/#{uuid}.json"
  saved = JSON.parse(t.on_main(file))
  text = JSON.generate(saved)
  t.check(text.include?('first-version') && text.include?('text of the bound file') && text.include?('data:image/png;base64,') && !text.include?(t.run_dir), 'on its own', saved)
  sleep 1
  t.check(t.events('doc_change').empty? && t.ledger.fetch('questions', {}).empty?, 'no document change, no question', t.events('doc_change'))
  puts 'ok save: committed to the spec branch, with its file and image, nothing else happens'

  t.add_files('gsdv-spec/r001.root.md' => "# Requirements\n\n结构见 [1]。\n\n## References\n1. panel:#{uuid} — 架构图\n2. https://example.com/rfc — 另一条\n")
  t.keys('-l', "\e[I")
  _, err, code = gsdv.('panel', 'save', '--id', 'arch')
  t.check(code == 1 && err.include?('--repo NAME'), 'two repositories: --repo', err)
  _, err, code = gsdv.('panel', 'save', '--id', 'nope', '--repo', 'web')
  t.check(code == 1 && err.include?('unknown panel id'), 'unknown panel', err)
  _, err, code = gsdv.('panel', 'save', '--id', 'arch', '--repo', 'nowhere')
  t.check(code == 1 && err.include?('nowhere'), 'unknown repository', err)
  puts 'ok refused: no --repo with two repositories, unknown panel, unknown repository'

  # A document opens in a panel, its reference over it, both over the open panel; the agent's
  # terminal keeps the center.
  gsdv.('panel', 'close', '--id', 'arch')
  t.wait_for('the panel closed') { !t.screen.include?('first-version') }
  t.open('c-main')
  t.find_text('(c-main)')
  t.tab('main', 'Documents')
  # The agent has the keyboard, so F3 is the agent's: the mouse closes.
  close = -> { t.click_text('[×]', offset: 1) }
  document = -> { t.click_text(/ workspace/, offset: 1); t.find_text('结构见') }
  reference = -> { t.click_text(/panel:#{uuid[0, 8]}/, offset: 8); t.find_text('first-version') }
  document.call
  t.check(t.screen.include?('(c-main)') && t.screen.include?('[Edit]'), 'the document is beside the agent', t.screen)
  t.check(t.find_text(/2\. https:/)[1] > t.find_text(/1\. panel:/)[1], 'each reference on its own line', t.screen)
  reference.call
  t.find_text('text of the bound file')
  t.check(t.screen.include?('(c-main)'), 'the agent stays', t.screen)
  t.click_text('↗ Architecture')
  close.call
  t.find_text('结构见')
  close.call
  t.wait_for('both closed') { !t.screen.include?('结构见') && !t.screen.include?('first-version') }
  # The panel it was saved from is open behind another: its tab comes to the front, no copy.
  open_panel.('live-version')
  gsdv.('panel', 'open', '--id', 'other', '--title', 'Other one', '--layout', 'right', '--md', 'text of the other panel')
  t.find_text('text of the other panel')
  document.call
  t.click_text(/panel:#{uuid[0, 8]}/, offset: 8)
  t.find_text('live-version')
  t.check(!t.screen.include?('↗') && !t.screen.include?('结构见') && !t.screen.include?('first-version'), 'the open panel itself', t.screen)
  gsdv.('panel', 'send', '--id', 'arch', {op: 'layout', title: 'Next topic', layout: 'right', blocks: [{type: 'md', text: 'about something else'}]}.to_json)
  t.find_text('about something else')
  document.call
  reference.call
  t.check(t.screen.include?('↗ Architecture'), 'under another title it is another panel: the file shows', t.screen)
  t.click_text('↗ Architecture')
  close.call
  t.find_text('结构见')
  close.call
  gsdv.('panel', 'close', '--id', 'arch')
  left = t.find_text('text of the other panel')[0]
  document.call
  reference.call
  t.check(t.find_text('first-version')[0] == left && !t.screen.include?('text of the other panel') && !t.screen.include?('Other one'), 'it covers the other panel', t.screen)
  # A click on a document that is covered brings it to the front.
  document.call
  t.check(!t.screen.include?('first-version'), 'the document itself again', t.screen)
  reference.call
  t.click_text('↗ Architecture')
  close.call
  t.find_text('结构见')
  # The document changes while it shows.
  t.add_files('gsdv-spec/r001.root.md' => "# Requirements\n\n新版结构见 [1]。\n\n## References\n1. panel:#{uuid} — 架构图\n2. https://example.com/rfc — 另一条\n")
  t.keys('-l', "\e[I")
  t.find_text('新版结构见')
  close.call
  t.find_text('text of the other panel')
  document.call
  gsdv.('panel', 'set', '--id', 'other', '--block', 'md', '--md', 'the agent answered')
  t.find_text('the agent answered')
  t.check(!t.screen.include?('结构见'), 'an answer of the agent shows', t.screen)
  document.call
  t.click_text('[Edit]', offset: 1)
  t.find_text(/Root +\[F7 Back\]/)
  t.find_text('the agent answered')
  t.keys('-l', 'typed here ')
  t.find_text('typed here')
  t.click_text('[Discard]', offset: 2)
  t.wait_for('the draft gone') { !t.screen.include?('typed here') }
  # Both ways out by mouse lead back to the agent the editor was opened over.
  center = -> { t.events('center').last.slice('agent', 'doc') }
  t.check(center.call['doc'], 'the editor in the center', center.call)
  t.click_text('[Exit Markdown]', offset: 2)
  t.wait_for('back from Exit Markdown') { center.call['agent'] }
  agent = center.call
  document.call
  t.click_text('[Edit]', offset: 1)
  t.find_text(/Root +\[F7 Back\]/)
  t.click_text('[F7 Back]', offset: 2)
  t.wait_for('back from Back') { center.call == agent }
  t.wait_for('the editor gone') { !t.screen.include?('[Exit Markdown]') }
  document.call
  sleep 2.5
  t.restart
  t.find_text('the agent answered')
  t.check(!t.screen.include?('结构见') && t.on_main(file).include?('first-version'), 'only the open panel is back; the file stays', t.screen)
  puts 'ok documents: beside the agent, the reference over it, closing goes back one by one, an open panel is shown itself, new text appears, Edit takes the center, both ways out lead back to the agent'

  # docs/ folders, and references to files.
  t.wait_for('the panel of the restart') { t.screen.include?('the agent answered') }
  t.add_files('gsdv-spec/r001.root.md' => "# Requirements\n\n先看 [总体设计](docs/design.md)，约定见ps/p001.shop/docs/contract_v2.md。\n\n## References\n1. web/gsdv-spec/notes.md — 网页\n2. docs/none.md — 没有\n3. panel:#{uuid} — 架构图\n",
              'gsdv-spec/docs/design.md' => "# Design\n\n整体怎么分层。\n\n排法见 `ui/list.md`。\n",
              'gsdv-spec/docs/ui/list.md' => "# List\n\n列表怎么排。\n\n回到 [上一份](../design.md#part)。\n",
              'gsdv-spec/docs/ui/shot.png' => 'no text',
              'gsdv-spec/ps/p001.shop/docs/contract_v2.md' => "# Contract\n\n两边的约定。\n")
  File.write(File.join(web, 'gsdv-spec', 'notes.md'), "# Notes\n\n网页的笔记。\n")
  system(t.git_env, 'git', '-C', web, 'add', '-A') && system(t.git_env, 'git', '-C', web, 'commit', '-qm', 'notes') || raise('notes')
  t.keys('-l', "\e[I")
  t.tab('main', 'Documents')
  t.click_text(/▸ workspace/)
  t.click_text(/▸ docs\//)
  files = ['design.md', 'ui/list.md', 'contract_v2.md'].map { |name| t.find_text(/ #{Regexp.escape(name)}/)[1] }
  t.check(files == files.sort && !t.screen.include?('shot.png'), 'the files of both folders', t.screen)
  t.click_text(/ contract_v2\.md/, offset: 2)
  t.find_text('两边的约定。')
  close.call
  # Tab N has the same folder, folded on its own.
  t.tab('main', 'N')
  t.find_text(/▸ +docs\//)
  t.check(!t.screen.include?('list.md'), 'still closed here', t.screen)
  t.click_text(/▸ +docs\//)
  t.click_text(/ ui\/list\.md/, offset: 2)
  t.find_text('列表怎么排。')
  close.call
  t.click_text(/▾ +docs\//)
  t.wait_for('the folder closed') { !t.screen.include?('list.md') }
  t.tab('main', 'Documents')
  t.find_text(/ ui\/list\.md/)
  document = -> { t.click_text(/▾ workspace/, offset: 3); t.find_text('先看') }
  document.call
  t.check(!t.screen.include?('(docs/design.md)'), 'a link shows its text only', t.screen)
  t.click_text(/总体设计/, offset: 1)
  t.find_text('整体怎么分层。')
  t.click_text('ui/list.md`', offset: 2)
  t.find_text('列表怎么排。')
  t.click_text(/上一份/, offset: 1)
  t.wait_for('the one open below') { t.screen.include?('整体怎么分层。') && !t.screen.include?('列表怎么排。') }
  t.add_files('gsdv-spec/docs/design.md' => "# Design\n\n新的分层。\n")
  t.keys('-l', "\e[I")
  t.find_text('新的分层。')
  close.call
  t.find_text('先看')
  t.click_text(/ps\/p001\.shop\/docs/, offset: 1)
  t.find_text('两边的约定。')
  close.call
  t.click_text(/web\/gsdv-spec\/notes\.md/, offset: 1)
  t.find_text('网页的笔记。')
  close.call
  t.click_text(/docs\/none\.md/, offset: 1)
  t.find_text('docs/none.md: no such file')
  t.check(t.screen.include?('先看'), 'the document stays', t.screen)
  close.call
  # On the disk is enough: written, changed and deleted without a commit.
  put = File.join(t.workspace, 'gsdv-spec', 'ps', 'p001.shop', 'docs', 'so', 'event.md')
  FileUtils.mkdir_p(File.dirname(put))
  File.write(put, "# Events\n\n第一批事件。\n\n还有 [第二份](more.md)。\n")
  File.write(File.join(File.dirname(put), 'more.md'), "# More\n\n第二份的内容。\n")
  t.click_text(/ so\/event\.md/, offset: 2)
  t.find_text('第一批事件。')
  File.write(put, "# Events\n\n第一批事件，改过。\n\n还有 [第二份](more.md)。\n")
  t.find_text('第一批事件，改过。')
  t.click_text(/第二份/, offset: 1)
  t.find_text('第二份的内容。')
  close.call
  close.call
  document.call
  close.call
  File.delete(put)
  t.wait_for('the deleted file gone') { !t.screen.include?('so/event.md') && t.screen.include?('so/more.md') }
  File.delete(File.join(File.dirname(put), 'more.md'))
  t.check(IO.popen([t.git_env, 'git', '-C', t.workspace, 'status', '--short', '--', 'gsdv-spec'], &:read).empty?, 'gsdv committed nothing of it')
  puts 'ok docs folders: listed at their level, a click shows a file; links and paths open it over the document'

  open_panel.('second-version')
  # Right after the start the documents are not read yet: refused, never put in the wrong place.
  out, err, code = t.wait_for('the documents read') do
    result = gsdv.('panel', 'save', '--id', 'arch', '--repo', 'workspace', '--uuid', uuid)
    result unless result[1].include?('still reading')
  end
  t.check(code.zero? && out[REFERENCE, 1] == uuid && t.on_main(file).include?('second-version'), 'the same UUID is overwritten', [out, err])
  spare = gsdv.('panel', 'save', '--id', 'arch', '--repo', 'workspace').first[REFERENCE, 1]
  graph = JSON.parse(gsdv.('spec', 'graph').first)
  t.check(graph['lints'].empty? && graph['problems'].empty?, 'the reference is well-formed', graph)
  t.check(graph['unused_panels'].map { |row| row['panel'] } == ["panel:#{spare}"], 'only the spare one is unused', graph['unused_panels'])
  puts 'ok update keeps the UUID; spec graph takes the reference and lists the unused panel'

  # NMK keeps running behind the Agents view: the file still goes to the spec branch.
  # The switch at the left end of the bottom line: the same cells lead there and back; F1 too.
  bottom = -> { t.screen.lines.map(&:chomp).rindex { |line| line.include?(' Agents ') && line.include?(' N:M:K ') } + 1 }
  row = bottom.call
  t.click(12, row)
  t.check(t.nmk_shown?, 'N:M:K is shown already')
  t.click(3, row)
  t.wait_for('the Agents view') { !t.nmk_shown? }
  t.check(bottom.call == row, 'the switch stays where it is', t.screen)
  t.click(12, row)
  t.wait_for('N:M:K again') { t.nmk_shown? }
  t.show('c-main'); t.find_text('(c-main)')
  t.keys('F1')
  t.wait_for('Agents by F1 from a terminal with the keyboard') { !t.nmk_shown? }
  open_panel.('behind-agents')
  _, err, code = gsdv.('panel', 'save', '--id', 'arch', '--repo', 'workspace', '--uuid', uuid)
  t.check(code.zero? && t.on_main(file).include?('behind-agents'), 'committed from the Agents view', err)
  puts 'ok the Agents view shows while NMK runs: still committed'

  # Dragging the panel's edge never takes the agent's room beside the list of the view, and the edge
  # stays within reach. The vertical lines are the columns with a bar on most rows.
  row = bottom.call
  t.click(12, row)
  t.wait_for('N:M:K again') { t.nmk_shown? }
  t.show('c-main'); t.find_text('(c-main)')
  t.find_text('behind-agents')
  bars = lambda do
    lines = t.screen.lines.map(&:chomp)[4..38]
    lines.flat_map { |line| line.enum_for(:scan, /│/).map { t.cells(line[0, $~.begin(0)]) + 1 } }.tally.select { |_, rows| rows > 25 }.keys.sort.last(2)
  end
  drag = lambda do |from, to|
    t.keys('-l', "\e[<0;#{from};20M\e[<32;#{(from + to) / 2};20M\e[<32;#{to};20M\e[<0;#{to};20m")
    sleep 0.5
    bars.call
  end
  room = ->(lines) { lines[1] - lines[0] - 1 }
  before = bars.call
  far = drag.(before[1], 2)
  t.check(far[1] < before[1] && room.(far) >= 30, 'the agent keeps 30 columns', [before, far])
  t.check(t.screen.include?('(c-main)'), 'the agent still shows', t.screen)
  back = drag.(far[1], before[1])
  t.check(back[1] == before[1], 'the edge is dragged back', [before, far, back])
  wide = drag.(back[0], back[1] + 10)
  t.check(wide[1] == back[1] && wide[0] > back[0] && room.(wide) == 30, "the list's edge leaves the agent the same room", [back, wide])
  narrow = drag.(wide[1], wide[1] + 20)
  t.check(narrow == [wide[0], wide[1] + 20], "a press on the panel's edge moves the panel", [wide, narrow])
  far = drag.(narrow[1], 2)
  t.check(room.(far) >= 30 && t.screen.include?('(c-main)'), 'the wide list gives way too', [narrow, far])
  # The share the user dragged to is kept as it was, and comes right when drawn.
  saved = -> { Dir[File.join(t.run_dir, 'workspaces', '**', 'panels', '*.json')].filter_map { |path| JSON.parse(File.read(path))['user_split'] rescue nil } }
  t.wait_for('the share saved') { saved.call.any? { |share| (share - 0.85).abs < 0.001 } }
  t.stop
  t.start
  t.show('c-main'); t.find_text('(c-main)')
  t.find_text('behind-agents')
  t.check(bars.call == far, 'a share saved too large leaves the agent its room', [far, bars.call])
  puts 'ok the edge of the panel: the agent keeps 30 columns, the edge can be dragged back, also after a restart'

  t.stop
  t.start('agents')
  open_panel.('plain-version')
  out, err, code = gsdv.('panel', 'save', '--id', 'arch', '--repo', 'web')
  path = File.join(web, 'gsdv-spec', '.panels', "#{out[REFERENCE, 1]}.json")
  t.check(code.zero? && File.read(path).include?('plain-version'), 'in the working tree', [out, err])
  status = IO.popen([t.git_env, 'git', '-C', web, 'status', '--short'], &:read)
  t.check(status.include?('?? gsdv-spec/.panels/'), 'uncommitted', status)
  out, err, code = gsdv.('panel', 'save', '--id', 'arch', inside: false)
  t.check(code == 1 && out.empty? && err.include?('nothing was saved'), 'outside gsdv', [out, err])
  puts 'ok without NMK: written into the repository for the user to commit; outside gsdv it fails'
end
RUBY
