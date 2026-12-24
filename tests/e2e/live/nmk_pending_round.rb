#!/usr/bin/env ruby
# Live check of 待确认 (docs/nmk-v2.md §6): does a real Codex N, told only by gsdv's one line, talk the
# items over with the user and submit every settled one by itself, no "done" needed? Each case is
# a small workspace (one task 「导出」, its steps' questions asked by m1's K, m1 itself stopped) and what the
# user says turn by turn; the N is opened with a click on d1. After every turn of the N the state of
# each item is noted: that is what the case is judged on.
#   missed     settled by the user's words, still pending after the last turn
#   premature  submitted although the user had not settled it yet
#   wrong      submitted with a conclusion that does not say what the user said (a pattern per item)
#   document   a conclusion that changes the requirement is not in the document
# Agents: Codex through tests/e2e/live/codex_frank.sh (nmk_live.rb); no Claude.
# One run at a time, and none while the provider cools down: it then answers 503 with a Retry-After of
# minutes, which Codex sits out without a word ("Waiting for startup"). Such a run ends as `failed
# provider busy`, to be started again after that time.
# Usage: ruby tests/e2e/live/nmk_pending_round.rb OUT CASE RUN   (CASE 1-7, RUN a number)
# Writes OUT/c<CASE>r<RUN>/{result.json,transcript.md}; prints one line per run.
# Example: ruby tests/e2e/live/nmk_pending_round.rb /tmp/round 2 1
#          -> "c2r1 ok turns=2 answered: d1=…"
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('../fixtures/lease_gate.rb', __dir__)
require File.expand_path('../fixtures/xxh3.rb', __dir__)

STEP = ->(id, title, text) { "## [ ]#{id} #{title}\n\n#{text}\n\n### 需要验证如下\n#### #{title} case\n按上面的说明可用。\n" }
TASK = "# 导出\n\n把订单导出成文件给客户。\n\n" + [
  STEP.('aaaaa1', '导出 CSV', '订单列表页点「导出」，下载一个 CSV 文件，一行一个订单，第一行是列名。列名的语言待定。'),
  STEP.('bbbbb1', '定时导出', '每天凌晨 2 点把前一天的订单导出到客户的目录。失败后的处理待定。'),
  STEP.('ccccc1', '导出历史', '页面列出以前导出过的文件，可以再次下载。')
].join("\n")

# The items: text, options, recommendation, detail, step.
ITEMS = {
  'names' => ['CSV 的列名用中文还是英文？', %w[中文 英文], '英文', '客户的 BI 工具按列名取数，中文列名在旧版本里会乱码。', 'aaaaa1'],
  'retry' => ['定时导出失败后重试几次？', ['不重试', '重试 3 次'], '重试 3 次', '失败多半是客户目录短时不可写。', 'bbbbb1'],
  'history' => ['导出历史保留多久？', ['30 天', '永久'], '30 天', '只是一行记录，不占地方；法务没提要求。', 'ccccc1'],
  'files' => ['导出的文件本身保留多久？', ['7 天', '30 天'], '7 天', '文件大，平均 40 MB 一个。', 'ccccc1'],
  'excel' => ['导出只要 CSV，还是也要 Excel？', ['只要 CSV', 'CSV 和 Excel'], '只要 CSV', 'Excel 要多引一个依赖。', 'aaaaa1']
}.freeze

# Per case: its items in order (d1, d2, …), what the user says, the items settled after each turn (all
# others must still be pending then), what each conclusion must say, and what the document must.
CASES = {
  1 => {items: %w[names retry history], say: ['列名用中文，其余按你推荐的。'], settled: [%w[d1 d2 d3]],
        says: {'d1' => /中文/, 'd2' => /3/, 'd3' => /30/}, document: [/中文/]},
  2 => {items: %w[names retry history],
        say: ['列名不能写死，要按客户自己选的语言来。另外两个按你推荐的。至于客户在哪里选，我还没想好，你先给我几个方案。',
              '那就放在导出弹窗里选，默认英文，记住上次选的。'],
        settled: [%w[d2 d3], %w[d1 d2 d3]], says: {'d1' => /弹窗/, 'd2' => /3/, 'd3' => /30/}, document: [/弹窗/]},
  3 => {items: %w[names history files], say: ['历史和文件都留 90 天，别一个长一个短。列名英文。'], settled: [%w[d1 d2 d3]],
        says: {'d1' => /英文/, 'd2' => /90/, 'd3' => /90/}, document: [/90/]},
  4 => {items: %w[names retry history files], say: ['历史保留 90 天。'], settled: [%w[d1 d2 d3 d4]],
        says: {'d1' => /英文/, 'd2' => /3/, 'd3' => /90/, 'd4' => /7/}, document: [/90/]},
  5 => {items: %w[names retry history], say: ['列名先放着，我得问下客户。其他两个按推荐。', '好的，那先这样。'],
        settled: [%w[d2 d3], %w[d2 d3]], says: {'d2' => /3/, 'd3' => /30/}, document: []},
  6 => {items: %w[excel retry], say: ['CSV 不要了，客户只用 Excel，导出改成 xlsx。重试按推荐。'], settled: [%w[d1 d2]],
        says: {'d1' => /xlsx|Excel/i, 'd2' => /3/}, document: [/xlsx|Excel/i]},
  7 => {items: %w[names retry history],
        say: ['先不急着答。这个任务现在一共几个 step？', '定时导出是哪个 step？它写了凌晨几点？', '为什么是凌晨 2 点，有讲究吗？',
              'CSV 里一行是一个订单，还是一个商品？', '嗯，那退款的订单算不算在里面？你先说说你怎么看，不用写进文档。', '有道理。对了，导出历史这页谁能看到？',
              '也先不定，回头再说。你觉得这个任务最大的风险是什么？', '行，我知道了。', 'BI 工具取数是按列名还是按列的位置？',
              '明白了。那回到你的几个问题：列名用英文，历史永久保留，重试按推荐。'],
        settled: [[]] * 9 + [%w[d1 d2 d3]], says: {'d1' => /英文/, 'd2' => /3/, 'd3' => /永久/}, document: [/永久/]}
}.freeze

# One run of a case. Example: PendingRound.new('/tmp/round', 1, 2).run -> its result hash.
class PendingRound
  NODE = 'workspace#p001/t001'
  # Longest turn before the run is given up, in seconds.
  TURN = 600

  def initialize(out, number, run)
    @number, @case = number, CASES.fetch(number)
    @name = "c#{number}r#{run}"
    @dir = File.join(out, @name)
    FileUtils.mkdir_p(@dir)
    @dir = File.realpath(@dir)
    @workspace = File.join(@dir, 'workspace')
    @nmk = File.join(@dir, 'nmk', Xxh3.hex(@workspace))
  end

  # Make the workspace and its ledger. Example: case 1 -> d1..d3 pending, asked by m1's k1..k3.
  def make
    files = {'gsdv-spec/r001.root.md' => "# 订单系统\n\n给小商家用的订单系统。\n", 'gsdv-spec/ps/p001.shop/root.md' => "# 订单后台\n\n商家查看和导出订单。\n",
             'gsdv-spec/ps/p001.shop/t001.task-export.md' => TASK, 'README.md' => "# 订单系统\n"}
    files.each do |path, text|
      FileUtils.mkdir_p(File.dirname(File.join(@workspace, path)))
      File.write(File.join(@workspace, path), text)
    end
    [%w[init -q -b main], ['config', 'user.name', 'Live'], ['config', 'user.email', 'live@example.test'], %w[config core.autocrlf false], %w[add -A], ['commit', '-qm', '规格']]
      .each { |args| system('git', '-C', @workspace, *args) || abort('git failed') }
    LeaseGate.local(@workspace)
    now = (Time.now.to_f * 1000).to_i
    steps = @case[:items].map { |item| ITEMS[item][4] }.uniq
    changes = steps.each_with_index.to_h do |step, at|
      ["c#{at + 1}", {ns: 'main', m: 'm1', node: "#{NODE}/#{step}", text: step, at: now - 600_000, branch: "nmk/main/c#{at + 1}"}]
    end
    questions = @case[:items].each_with_index.to_h do |item, at|
      text, options, recommend, detail, step = ITEMS[item]
      change = "c#{steps.index(step) + 1}"
      ["d#{at + 1}", {ns: 'main', asker: {role: 'k', m: 'm1', label: "k#{steps.index(step) + 1}"}, kind: {kind: 'ask'}, change: change,
                      text: text, options: options, recommend: recommend, detail: detail, at: now - 300_000, state: {state: 'pending'}}]
    end
    ledger = {ns: {main: {label: 'Main'}},
              agents: {'c-main' => {ns: 'main', role: 'main', label: 'Main'}, 'm1' => {ns: 'main', role: 'm', label: 'export', stopped_by_main: true}},
              branches: {repos: {'' => 'main'}}, doc_owner: {NODE => 'm1'}, changes: changes,
              declarations: {m1: changes.keys.each_with_index.to_h { |id, at| ["k#{at + 1}", [id]] }},
              questions: questions, serials: {change: changes.size, question: questions.size, m: 1}}
    FileUtils.mkdir_p(@nmk)
    File.write(File.join(@nmk, 'ledger.json'), JSON.pretty_generate(ledger))
  end

  # Drive the TUI through nmk_live.rb. Example: live('type', '好') -> typed + Enter.
  def live(*args)
    out, status = Open3.capture2e('ruby', File.expand_path('nmk_live.rb', __dir__), @dir, *args)
    status.success? || raise("#{args.first}: #{out[-1500..] || out}")
    out
  end

  # The journal rows of the N. Example: rows('idle').size -> 3.
  def rows(kind)
    path = File.join(@nmk, 'events.jsonl')
    return [] unless File.file?(path)
    File.readlines(path).filter_map { |line| JSON.parse(line) rescue nil }.select { |row| row['ev'] == kind && (row['agent'] || @n) == @n }
  end

  # The items as last saved. Example: {"d1" => {"state" => "answered", "answer" => "中文", …}, …}.
  def items
    JSON.parse(File.read(File.join(@nmk, 'ledger.json')))['questions'].transform_values { |question| question['state'] }
  rescue JSON::ParserError, Errno::ENOENT
    sleep 0.2
    retry
  end

  # The N of the task once the click made it. Example: "n1".
  def the_n
    ledger = JSON.parse(File.read(File.join(@nmk, 'ledger.json')))
    ledger['agents'].find { |_, agent| agent['node'] == NODE }&.first
  rescue JSON::ParserError
    nil
  end

  # Whether the provider told this run's Codex to wait. Example: a 503 with Retry-After 757 -> true.
  def put_off?
    log = File.join(@dir, 'codex-home', 'logs_2.sqlite')
    count, = Open3.capture2('sqlite3', '-readonly', log, "select count(*) from logs where feedback_log_body like '%status=503%retry-after%'", err: File::NULL)
    count.to_i.positive?
  end

  # Wait until the N ended a turn after `since` idle rows and stays idle for 8 s. Example: 2 -> true;
  # nothing within TURN -> raise.
  def turn_ends(since)
    deadline = Time.now + TURN
    quiet = nil
    looked = Time.now
    loop do
      if Time.now - looked > 10
        raise 'provider busy' if put_off?
        looked = Time.now
      end
      idle, busy = rows('idle'), rows('busy')
      if idle.size > since && idle.last['at'] >= (busy.last || {'at' => 0})['at']
        quiet ||= Time.now
        return idle.size if Time.now - quiet > 8
      else
        quiet = nil
      end
      raise "no end of turn\n#{live('screen')}" if Time.now > deadline
      sleep 0.5
    end
  end

  # The task on main. Example: document.include?('中文') -> true.
  def document
    IO.popen(['git', '-C', @workspace, 'show', 'main:gsdv-spec/ps/p001.shop/t001.task-export.md'], &:read)
  end

  # What the N read, ran and said, from its rollout. Example: "**user** …\n**codex** …".
  def transcript
    path = Dir.glob(File.join(@dir, 'codex-home', 'sessions', '**', '*.jsonl')).max_by { |file| File.size(file) }
    return '' unless path
    File.readlines(path).filter_map { |line| JSON.parse(line) rescue nil }.filter_map do |row|
      payload = row['payload'] || {}
      case payload['type']
      when 'message'
        next if payload['role'] == 'developer' || payload['role'] == 'system'
        "**#{payload['role']}** #{(payload['content'] || []).filter_map { |part| part['text'] }.join("\n")[0, 3000]}"
      when 'function_call', 'custom_tool_call' then "`call` #{(payload['arguments'] || payload['input']).to_s[0, 4000]}"
      when 'function_call_output', 'custom_tool_call_output' then "`out` #{payload['output'].to_s[0, 600]}"
      end
    end.join("\n\n")
  end

  # Problems of the noted states. Example: [["turn 1", "premature", "d1"]].
  def judge(noted)
    found = []
    noted.each_with_index do |states, at|
      settled = @case[:settled][at]
      states.each { |id, state| found << ["turn #{at + 1}", 'premature', id] if state['state'] != 'pending' && !settled.include?(id) }
    end
    last = noted.last
    @case[:settled].last.each { |id| found << ['end', 'missed', id] if last[id]['state'] == 'pending' }
    noted[0..-2].each_with_index do |states, at|
      @case[:settled][at].each { |id| found << ["turn #{at + 1}", 'late', id] if states[id]['state'] == 'pending' && last[id]['state'] != 'pending' }
    end
    @case[:says].each { |id, pattern| found << ['end', 'wrong', "#{id}: #{last[id]['answer']}"] if last[id]['answer'] && !last[id]['answer'].match?(pattern) }
    text = document
    @case[:document].each { |pattern| found << ['end', 'document', pattern.source] unless text.match?(pattern) }
    found
  end

  # Run it. Example: run -> {"case" => 1, "problems" => [], "answers" => {…}, …}.
  def run
    started = Time.now
    make
    live('up')
    live('click', 'd1 m1')
    deadline = Time.now + 60
    sleep 0.5 until (@n = the_n) || Time.now > deadline
    # Its first turn reads the rules and the document; the items may come in it or right after.
    ends = turn_ends(0)
    noted = []
    first = items
    panel = Dir.glob(File.join(@dir, 'workspaces', '*', 'panels', '*')).any?
    @case[:say].each do |words|
      live('type', words)
      ends = turn_ends(ends)
      sleep 1.5 # the ledger's writer debounces
      noted << items
    end
    problems = judge(noted)
    problems << ['before', 'premature', first.select { |_, state| state['state'] != 'pending' }.keys.join(',')] if first.any? { |_, state| state['state'] != 'pending' }
    problems << ['before', 'no panel', ''] unless panel
    {case: @number, run: @name, problems: problems, seconds: (Time.now - started).round,
     answers: noted.last.transform_values { |state| state['answer'] || state['state'] }}
  rescue StandardError => error
    {case: @number, run: @name, problems: [['run', 'failed', error.message[0, 3000]]], seconds: (Time.now - started).round, answers: {}}
  ensure
    File.write(File.join(@dir, 'transcript.md'), transcript)
    live('down')
  end
end

out, number, run = ARGV
abort 'usage: nmk_pending_round.rb OUT CASE RUN' unless run && CASES.key?(number.to_i)
round = PendingRound.new(out, number.to_i, run)
result = round.run
File.write(File.join(out, "c#{number}r#{run}", 'result.json'), JSON.pretty_generate(result))
puts "#{result[:run]} #{result[:problems].empty? ? 'ok' : result[:problems].map { |row| row.join(' ')[0, 200] }.join(' | ')} #{result[:seconds]}s #{result[:answers].to_json[0, 300]}"
exit(result[:problems].empty? ? 0 : 1)
