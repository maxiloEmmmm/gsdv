#!/bin/sh
# `GET /nmk/<command>`: every read-only `gsdv nmk` command as JSON over HTTP, through the real TUI,
# socket and remote server with the fake provider v2:
#   1. each address gives what the command itself prints with `--json`, without the word "gsdv";
#      `/nmk` lists them, and every listed address answers; `/nmk/doc` gives the texts of the
#      documents, each level its own part;
#   2. `inbox` shows the mail and leaves it unread: the M still gets it, then the page has none;
#   3. looking is no command: no journal row, and more looks a minute than an agent may read;
#   4. what changes something has no address (404), nor by POST; an unknown change is 404, a wrong
#      parameter 400, each with the reason.
# Example: tests/e2e/third_party/nmk_get.sh [path/to/gsdv]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'net/http'
require 'socket'
require File.expand_path('tests/e2e/fixtures/nmk_v2_docs.rb')

NODE = 'workspace#p001/t001'
LEDGER = {ns: {shop: {label: 'Shop'}},
          agents: {'c-shop' => {ns: 'shop', role: 'main', label: 'Shop'}, 'm1' => {ns: 'main', role: 'm', label: 'alpha'},
                   'n1' => {ns: 'main', role: 'n', label: 'ui'}},
          doc_owner: {'workspace#p001' => 'm1'}, branches: {repos: {'' => 'main'}}, serials: {m: 1, n: 1}}
STEP = ->(title) { "## [ ]aaaaa1 #{title}\n\n说明。\n\n### 需要验证如下\n#### 导出 case\n可用。\n" }

NmkV2Tui.run('nmk-get', LEDGER) do |t|
  file = 'gsdv-spec/ps/p001.shop/t001.task-export.md'
  t.add_files(file => "# export\n\n导出。\n\n#{STEP.('导出')}")
  port = TCPServer.open('127.0.0.1', 0) { |server| server.addr[1] }
  store = File.join(t.run_dir, 'store.json')
  saved = JSON.parse(File.read(store))
  saved['runtime_settings'] = {remote_server_enabled: true, remote_server_host: '127.0.0.1', remote_server_port: port}
  File.write(store, JSON.generate(saved))
  # GET a path: [status, parsed body]. Example: ask.('/nmk/status') -> [200, {…}].
  ask = lambda do |path|
    response = Net::HTTP.get_response(URI("http://127.0.0.1:#{port}#{path}"))
    t.check(response['content-type'] == 'application/json; charset=utf-8', "#{path} is JSON", response.to_hash)
    t.check(response.body !~ /gsdv/i, "#{path} does not name the program", response.body[/.{60}gsdv.{60}/i])
    [response.code.to_i, JSON.parse(response.body)]
  end
  # A text as the page has it. Example: "gsdv 合入，`gsdv nmk log`" -> "系统 合入，`nmk log`".
  part = '[A-Za-z0-9_\\-./#:]'
  unnamed = lambda do |text|
    text.gsub('"${GSDV_BIN:-gsdv}" nmk', 'nmk').gsub('gsdv nmk', 'nmk')
        .gsub(/(?<!#{part})gsdv(?!#{part})/i, '系统').gsub('GSDV', 'NMK').gsub(/gsdv/i, 'nmk')
  end
  plain = lambda do |value|
    case value
    when String then unnamed.(value)
    when Array then value.map(&plain)
    when Hash then value.to_h { |key, one| [unnamed.(key), plain.(one)] }
    else value
    end
  end
  # What agent `id` gets from the command with --json, without its own unread count.
  own = ->(id, *argv) { plain.(JSON.parse(t.run(id, {'argv' => ['--json', *argv]})['out'])).tap { |out| out.delete('unread') } }

  t.start
  t.baseline
  t.open('m1')
  t.open('c-main')
  t.check(t.run('m1', ['start', "#{NODE}/aaaaa1"])['status'].zero?, 'c1 opened')
  t.check(t.run('m1', ['declare', 'k1', 'c1'])['status'].zero?, 'k1 on c1')
  asked = t.run('m1', ['--as', 'k1', 'ask', '要 CSV 吗？', '--change', 'c1'])
  t.check(asked['status'].zero?, 'd1 asked', asked)
  t.saved('d1') { |l| l.dig('questions', 'd1') }

  # 1. The same as the command. (Ages tick, so a second look may be needed.)
  same = lambda do |path, id, *argv|
    3.times do
      code, body = ask.(path)
      return if code == 200 && body == own.(id, *argv)
    end
    t.check(false, "#{path} differs from #{argv.join(' ')}", [ask.(path), own.(id, *argv)])
  end
  same.('/nmk/status?all=1', 'c-main', 'status', '--all')
  same.('/nmk/todo', 'c-main', 'todo')
  same.('/nmk/changes?m=m1&state=all', 'c-main', 'changes', '--m', 'm1', '--state', 'all')
  same.('/nmk/change/c1', 'c-main', 'change', 'c1')
  same.('/nmk/docs/workspace%23p001/t001?all=1', 'c-main', 'docs', NODE, '--all')
  same.('/nmk/questions', 'c-main', 'questions')
  same.('/nmk/question/d1', 'c-main', 'question', 'd1')
  same.('/nmk/overview', 'c-main', 'overview')
  same.('/nmk/declarations?agent=m1', 'm1', 'declarations')
  same.('/nmk/rules?agent=m1', 'm1', 'rules')
  same.('/nmk/whoami?agent=m1&ws=workspace', 'm1', 'whoami')
  same.('/nmk/history?agent=m1', 'm1', 'history')
  code, log = ask.('/nmk/log/c1?n=5')
  t.check(code == 200 && log.to_json.include?('"c1"'), 'the journal of c1', log)
  t.check(ask.('/nmk/changes?ns=shop').last.to_json !~ /"c1"/, 'NS Shop has no change', ask.('/nmk/changes?ns=shop'))
  # Without a NS: the one on screen.
  t.tab('shop', 'M')
  t.wait_for('NS Shop is the shown one') { ask.('/nmk/changes').last == ask.('/nmk/changes?ns=shop').last }
  t.tab('main', 'M')
  t.wait_for('NS Main again') { ask.('/nmk/changes').last.to_json.include?('"c1"') }
  # No password set, as at first: the rest is open, too.
  open = Net::HTTP.get_response(URI("http://127.0.0.1:#{port}/api/workspace"))
  t.check(open.code == '200', 'no login without a password', open.code)
  _, index = ask.('/nmk')
  t.check(index['pages'].size == 15, 'the list', index)
  index['pages'].each do |page|
    code, = ask.(page['url'].sub("http://127.0.0.1:#{port}", ''))
    t.check(code == 200, "#{page['url']} answers", ask.(page['url'].sub("http://127.0.0.1:#{port}", '')))
  end
  puts "ok the same as the command: #{index['pages'].map { |page| page['url'][%r{/nmk/(\w+)}, 1] }.join(', ')}"

  # The texts themselves: one of any level, with what is under it, all of an NS, a file of docs/.
  FileUtils.mkdir_p(File.join(t.workspace, 'gsdv-spec', 'ps', 'p001.shop', 'docs'))
  t.add_files('gsdv-spec/ps/p001.shop/docs/why.md' => "# why\n\n为什么。\n")
  t.keys('-l', "\e[I")
  doc = ->(path) { ask.("/nmk/doc#{path}").last['documents'] }
  t.wait_for('the file of docs/', 50) { doc.('/workspace%23p001')&.dig(0, 'files') == ['why.md'] }
  step = doc.("/#{NODE.sub('#', '%23')}/aaaaa1")
  t.check(step.size == 1 && step[0].values_at('node', 'level', 'title', 'parent', 'completed') == ["#{NODE}/aaaaa1", 'step', '导出', NODE, false] &&
          step[0]['text'].sub(/ \{#\h{4}\}/, '') == "说明。\n\n### 需要验证如下\n#### 导出 case\n可用。", 'a step: its section', step)
  task = doc.("/#{NODE.sub('#', '%23')}")
  t.check(task.map { |one| one['text'] } == ["# export\n\n导出。"], 'a task: what is outside its steps', task)
  t.check(doc.('/workspace')[0]['text'].start_with?('# Requirements') && doc.('/workspace%23p001')[0]['text'] == '# shop', 'a repository, a project')
  all = doc.('/workspace?below=1')
  t.check(all.map { |one| one['level'] } == %w[repo project task step] && all.all? { |one| one['text'] }, 'with everything under it', all)
  t.check(doc.('') == all && doc.('?ns=shop') == [], 'all of the NS on screen; of another', [doc.(''), doc.('?ns=shop')])
  t.check(ask.('/nmk/doc/workspace%23p001?file=why.md').last['text'].include?('为什么'), 'a file of docs/')
  wrong = ['/nmk/doc/workspace%23p001?file=../root.md', '/nmk/doc/nope', '/nmk/doc?x=1'].map { |path| ask.(path).first }
  t.check(wrong == [404, 404, 400], 'nothing else is read', wrong)
  puts 'ok doc: the text of a repository, project, task or step, of all under it, of an NS'

  # 2. Mail: looked at, not read.
  own.('m1', 'inbox')
  t.add_files(file => "# export\n\n导出。\n\n#{STEP.('导出').sub('说明。', '说明，改过。')}")
  t.keys('-l', "\e[I")
  t.saved('mail for m1', 50) { |l| l.fetch('mail', []).any? { |mail| mail['m'] == 'm1' && !mail['read_m'] } }
  unread = -> { t.ledger.fetch('mail', []).count { |mail| mail['m'] == 'm1' && !mail['read_m'] } }
  before = unread.call
  looks = Array.new(2) { ask.('/nmk/inbox?agent=m1').last }
  k = ask.('/nmk/inbox?agent=m1&as=k1').last
  sleep 1
  t.check(looks[0]['mail'].size + looks[0]['wake'].size >= 1 && looks.uniq.size == 1 && unread.call == before, 'looked at twice, still unread', [looks, t.ledger['mail']])
  t.check(k.key?('changes'), 'the mail of k1', k)
  got = own.('m1', 'inbox')
  t.check(got == looks[0], 'm1 gets the same', [got, looks[0]])
  t.check(ask.('/nmk/inbox?agent=m1').last['mail'].empty?, 'read by m1: none left')
  t.check(ask.('/nmk/inbox').first == 400, 'a main dialogue has no mail', ask.('/nmk/inbox'))
  puts 'ok inbox: shown, still unread for the M'

  # 3. No command.
  rows = t.events('cmd').size
  30.times { t.check(ask.('/nmk/status').first == 200, 'no read limit') }
  sleep 1
  t.check(t.events('cmd').size == rows, 'no journal row', t.events('cmd').last(3))
  puts 'ok a look is no command: 30 in a row, none in the journal'

  # 4. Nothing to change here.
  %w[cancel/c1 activate/workspace answer/d1 start/x worktree spec].each do |path|
    code, body = ask.("/nmk/#{path}")
    t.check(code == 404 && body.dig('error', 'message').include?('nmk'), "#{path} has no address", [code, body])
  end
  posted = Net::HTTP.post(URI("http://127.0.0.1:#{port}/nmk/change/c1"), '')
  t.check(posted.code == '405', 'nor by POST', posted.code)
  t.check(ask.('/nmk/change/c99').first == 404 && ask.('/nmk/changes?state=x').first == 400 && ask.('/nmk/changes?ws=gone').first == 404,
          'wrong ones say so', [ask.('/nmk/change/c99'), ask.('/nmk/changes?state=x'), ask.('/nmk/changes?ws=gone')])
  t.check(t.ledger.dig('changes', 'c1', 'cancelled').nil? && t.ledger.dig('questions', 'd1', 'state', 'state') == 'pending', 'nothing changed', t.ledger['changes'])
  puts "ok only reads: #{ask.('/nmk/change/c99').last.dig('error', 'message')}"
end
RUBY
