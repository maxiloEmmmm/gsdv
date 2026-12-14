#!/bin/sh
# Probe: what tells a Claude hook of the gsdv Agent itself from the hook of a `claude -p` that the
# Agent ran in its Bash tool (it inherits GSDV_AGENT_ID and GSDV_AGENT_LAUNCH)?
# Runs the real `claude` against a loopback Messages API: the outer session's model calls Bash with
# `claude -p`, both sessions fire the same user-level hooks, and every hook records its payload,
# environment and process ancestry. Prints every environment difference, then checks the rule
# gsdv relies on: CLAUDE_PID in a hook is the Claude running it, so the Agent's hooks name the
# process gsdv started, and a nested Claude names itself, with a shell (not the Agent) as parent.
# Private CLAUDE_CONFIG_DIR / HOME; never touches ~/.claude.
# Example: sh tests/e2e/third_party/claude_nested_session.sh
set -eu
exec "${RUBY:-/usr/bin/ruby}" - "$@" <<'RUBY'
require 'webrick'
require 'json'
require 'tmpdir'
require 'fileutils'
require 'timeout'

# Encode a Messages API stream: a text reply, or one Bash tool call.
# Example: sse(text: 'ok') -> message_start ... message_stop frames.
def sse(text: nil, bash: nil)
  message = {id: "msg_#{rand(1 << 30)}", type: 'message', role: 'assistant', model: 'claude-sonnet-4-6',
             content: [], stop_reason: nil, usage: {input_tokens: 5, output_tokens: 1}}
  block, delta, stop = if bash
    [{type: 'tool_use', id: "toolu_#{rand(1 << 30)}", name: 'Bash', input: {}},
     {type: 'input_json_delta', partial_json: JSON.generate(command: bash, description: 'probe')}, 'tool_use']
  else
    [{type: 'text', text: ''}, {type: 'text_delta', text: text}, 'end_turn']
  end
  [['message_start', {message: message}],
   ['content_block_start', {index: 0, content_block: block}],
   ['content_block_delta', {index: 0, delta: delta}],
   ['content_block_stop', {index: 0}],
   ['message_delta', {delta: {stop_reason: stop, stop_sequence: nil}, usage: {output_tokens: 1}}],
   ['message_stop', {}]].map { |name, data| "event: #{name}\ndata: #{JSON.generate(data.merge(type: name))}\n\n" }.join
end

outer_prompt = 'OuterProbePrompt'
nested_prompt = 'NestedProbePrompt'
server = WEBrick::HTTPServer.new(BindAddress: '127.0.0.1', Port: 0, AccessLog: [],
                                  Logger: WEBrick::Log.new(File::NULL))
server.mount_proc('/') do |req, res|
  unless req.path == '/v1/messages'
    res.status = 404
    next
  end
  messages = JSON.parse(req.body).fetch('messages', [])
  dump = messages.to_json
  answered = messages.any? { |m| Array(m['content']).any? { |c| c.is_a?(Hash) && c['type'] == 'tool_result' } }
  res['Content-Type'] = 'text/event-stream'
  res.body = if answered
    sse(text: 'OuterDone')
  elsif dump.include?(outer_prompt)
    sse(bash: "env > \"$PROBE_TOOL_ENV\"; claude -p #{nested_prompt} --model sonnet --dangerously-skip-permissions")
  else
    sse(text: dump.include?(nested_prompt) ? 'NestedDone' : 'ok')
  end
end
Thread.new { server.start }
status = 1
Dir.mktmpdir('gsdv-claude-nested-') do |dir|
  dir = File.realpath(dir)
  profile = File.join(dir, 'profile')
  work = File.join(dir, 'work')
  FileUtils.mkdir_p([profile, work])
  records = File.join(dir, 'hooks.jsonl')
  hook = File.join(dir, 'probe-hook')
  # Each hook run appends its event, session, environment and parent chain (pid, ppid, command).
  File.write(hook, <<~HOOK)
    #!/usr/bin/ruby
    require 'json'
    payload = JSON.parse(STDIN.read) rescue {}
    chain = []
    pid = Process.ppid
    8.times do
      break if pid <= 1
      ppid, comm = `ps -o ppid=,comm= -p \#{pid}`.strip.split(' ', 2)
      chain << {pid: pid, comm: comm.to_s}
      pid = ppid.to_i
    end
    File.open(#{records.to_json}, 'a') do |f|
      f.puts(JSON.generate(event: payload['hook_event_name'], session: payload['session_id'],
                           prompt: payload['prompt'], env: ENV.to_h, chain: chain))
    end
  HOOK
  File.chmod(0o755, hook)
  hooks = %w[SessionStart UserPromptSubmit Stop SessionEnd].to_h do |event|
    [event, [{hooks: [{type: 'command', command: hook}]}]]
  end
  File.write(File.join(profile, 'settings.json'), JSON.generate(hooks: hooks))
  File.write(File.join(profile, '.claude.json'), JSON.generate(
    hasCompletedOnboarding: true, bypassPermissionsModeAccepted: true, theme: 'dark',
    customApiKeyResponses: {approved: ['local-test-only']}, projects: {work => {hasTrustDialogAccepted: true}}))
  # Allowlisted environment, as gsdv gives its Agent (GSDV_AGENT_ID / GSDV_AGENT_LAUNCH).
  env = {'PATH' => ENV.fetch('PATH'), 'HOME' => dir, 'TERM' => 'xterm-256color', 'LANG' => 'en_US.UTF-8',
         'CLAUDE_CONFIG_DIR' => profile, 'ANTHROPIC_BASE_URL' => "http://127.0.0.1:#{server.config[:Port]}",
         'ANTHROPIC_API_KEY' => 'local-test-only', 'CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC' => '1',
         'GSDV_AGENT_ID' => 'probe-agent', 'GSDV_AGENT_LAUNCH' => 'probe-launch',
         'PROBE_TOOL_ENV' => File.join(dir, 'tool.env')}
  outer_pid = Process.spawn(env, 'claude', '-p', outer_prompt, '--model', 'sonnet',
                            '--dangerously-skip-permissions', chdir: work, unsetenv_others: true,
                            out: File.join(dir, 'outer.out'), err: File.join(dir, 'outer.err'))
  begin
    Timeout.timeout(90) { Process.wait(outer_pid) }
  rescue Timeout::Error
    Process.kill('KILL', outer_pid) rescue nil
    abort "FAIL: outer claude timed out\n#{File.read(File.join(dir, 'outer.err')) rescue ''}"
  end
  rows = File.exist?(records) ? File.readlines(records).map { |line| JSON.parse(line) } : []
  sessions = rows.group_by { |row| row['session'] }
  # `-p` runs fire no UserPromptSubmit: the outer session is the one that started first.
  outer_id = rows.first&.dig('session')
  nested_id = (sessions.keys - [outer_id]).first
  unless outer_id && nested_id && outer_id != nested_id
    warn "outer stdout: #{File.read(File.join(dir, 'outer.out'))}"
    warn "outer stderr: #{File.read(File.join(dir, 'outer.err'))}"
    abort "FAIL: expected an outer and a nested session in the hook records: #{sessions.keys.inspect}"
  end
  outer, nested = sessions.fetch(outer_id), sessions.fetch(nested_id)
  puts "outer session #{outer_id}: #{outer.map { |row| row['event'] }.join(', ')}"
  puts "nested session #{nested_id}: #{nested.map { |row| row['event'] }.join(', ')}"
  harness = env.keys + %w[PWD OLDPWD SHLVL _]
  values = lambda { |group, key| group.map { |row| row['env'][key] }.uniq }
  keys = (outer + nested).flat_map { |row| row['env'].keys }.uniq.sort - harness
  keys.each do |key|
    outer_values, nested_values = values.(outer, key), values.(nested, key)
    next if outer_values == nested_values
    puts "env #{key}: outer=#{outer_values.inspect} nested=#{nested_values.inspect}"
  end
  links = lambda { |row| row['chain'].map { |link| "#{link['pid']}:#{File.basename(link['comm'])}" }.join(' <- ') }
  puts "outer hook ancestry: #{links.(outer.first)}"
  puts "nested hook ancestry: #{links.(nested.first)}"
  tool = File.readlines(File.join(dir, 'tool.env')).to_h { |line| line.chomp.split('=', 2) }
  puts "Bash tool env: CLAUDE_PID=#{tool['CLAUDE_PID']} CLAUDE_CODE_SESSION_ID=#{tool['CLAUDE_CODE_SESSION_ID']}"
  # gsdv's rule (agent_status_hook::claude_pids + AgentHostSlot::accepts_report): a report is the
  # Agent's when the PTY child (here the outer pid) is CLAUDE_PID or CLAUDE_PID's parent.
  pids = lambda do |row|
    pid = row['env']['CLAUDE_PID'].to_i
    at = row['chain'].index { |link| link['pid'] == pid }
    [pid, at && row['chain'][at + 1]&.dig('pid')].compact
  end
  wrong_outer = outer.reject { |row| pids.(row).include?(outer_pid) }
  wrong_nested = nested.select { |row| pids.(row).include?(outer_pid) }
  if wrong_outer.empty? && wrong_nested.empty?
    puts "PASS: every outer hook names the Agent (pid #{outer_pid}) in CLAUDE_PID; every nested " \
         "hook names its own Claude and parent #{nested.map(&pids).uniq.inspect}, not the Agent"
    status = 0
  else
    puts "FAIL: outer hooks not naming the Agent: #{wrong_outer.map { |row| [row['event'], pids.(row)] }.inspect}; " \
         "nested hooks naming it: #{wrong_nested.map { |row| [row['event'], pids.(row)] }.inspect}"
  end
end
server.shutdown
exit status
RUBY
