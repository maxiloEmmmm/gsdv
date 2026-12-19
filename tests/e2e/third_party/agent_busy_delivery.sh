#!/bin/sh
# Run each interactive CLI with a private workspace and a loopback model endpoint.
# Example: agent_busy_delivery.sh claude -> PASS once the model sees both inputs.
# Native draft acceptance: codex queue, claude inbox, or claude inbox-idle.
# Without arguments every case runs, one CLI process each (E2E_ONLY=<case>[,…] runs only those,
# E2E_ONLY=list lists them); a case is "<client>-<mode>", e.g. E2E_ONLY=claude-inbox runs
# `agent_busy_delivery.sh claude inbox`. Explicit arguments run that one mode and ignore E2E_ONLY.
# Needs the real `codex` and `claude` CLIs on PATH (loopback model, no login).
set -eu
if [ "$#" -eq 0 ]; then
  . "$(dirname "$0")/../fixtures/e2e_cases.sh"
  e2e_cases \
    codex-busy 'codex TUI: idle input and input typed while busy both reach the provider' \
    codex-draft 'codex TUI: busy input with an unsent composer draft (observes whether the draft joins)' \
    codex-queue 'codex queue --thread delivers a busy message; the local draft survives until Enter' \
    codex-queue-idle 'codex queue to an idle thread after folder trust; draft preserved' \
    codex-app 'codex app-server: turn/steer into a busy turn, NMK token in the shell, stale-turn steer refused' \
    claude-busy 'claude TUI: idle input and input typed while busy both reach the provider' \
    claude-draft 'claude TUI: busy input with an unsent composer draft (observes whether the draft joins)' \
    claude-inbox 'claude cross-session inbox delivers a busy message; the local draft survives until Enter' \
    claude-inbox-idle 'claude cross-session inbox to an idle session; draft preserved' \
    claude-stream 'claude -p stream-json: busy input reaches the same process and the reply returns'
  failed=
  for case in codex-busy codex-draft codex-queue codex-queue-idle codex-app \
              claude-busy claude-draft claude-inbox claude-inbox-idle claude-stream; do
    e2e_case "$case" || continue
    client=${case%%-*}
    mode=${case#*-}
    [ "$mode" = busy ] && mode=
    echo "== $case"
    # shellcheck disable=SC2086 # an empty mode passes no argument
    sh "$0" "$client" $mode || failed="$failed $case"
  done
  [ -z "$failed" ] || { echo "FAIL agent_busy_delivery:$failed"; exit 1; }
  exit 0
fi
exec "${RUBY:-/usr/bin/ruby}" - "$@" <<'RUBY'
require 'pty'
require 'io/console'
require 'tmpdir'
require 'webrick'
require 'json'
require 'timeout'
require 'fileutils'
require 'open3'
require 'socket'
require 'securerandom'

# Encode the minimum Responses API / Messages API stream for an assistant reply.
# Example: claude, "receipt" -> message_start ... message_stop SSE frames.
def reply_stream(client, receipt)
  events = if client == 'codex' && receipt == 'ProviderProbeTool'
    response = {id: 'resp_tool', object: 'response', status: 'completed'}
    item = {id: 'fc_probe', type: 'function_call', status: 'completed', call_id: 'call_probe',
            name: 'exec_command', arguments: JSON.generate(cmd: 'test "$GSDV_NMK_TOKEN" = synthetic && echo NMK_SCOPE_AVAILABLE')}
    [['response.created', {response: response.merge(status: 'in_progress')}],
     ['response.output_item.added', {output_index: 0, item: item.merge(status: 'in_progress', arguments: '')}],
     ['response.function_call_arguments.delta', {item_id: item[:id], output_index: 0, delta: item[:arguments]}],
     ['response.output_item.done', {output_index: 0, item: item}],
     ['response.completed', {response: response.merge(output: [item])}]]
  elsif client == 'claude'
    message = {id: 'msg_probe', type: 'message', role: 'assistant', model: 'claude-sonnet-4-6',
               content: [], stop_reason: nil, usage: {input_tokens: 5, output_tokens: 1}}
    [['message_start', {message: message}],
     ['content_block_start', {index: 0, content_block: {type: 'text', text: ''}}],
     ['content_block_delta', {index: 0, delta: {type: 'text_delta', text: receipt}}],
     ['content_block_stop', {index: 0}],
     ['message_delta', {delta: {stop_reason: 'end_turn', stop_sequence: nil}, usage: {output_tokens: 1}}],
     ['message_stop', {}]]
  else
    response = {id: "resp_#{receipt}", object: 'response', status: 'completed', output: []}
    item = {id: "msg_#{receipt}", type: 'message', role: 'assistant',
            status: 'completed', content: [{type: 'output_text', text: receipt}]}
    [['response.created', {response: response.merge(status: 'in_progress')}],
     ['response.output_item.added', {output_index: 0, item: item.merge(status: 'in_progress', content: [])}],
     ['response.output_text.delta', {item_id: item[:id], output_index: 0, content_index: 0, delta: receipt}],
     ['response.output_item.done', {output_index: 0, item: item}],
     ['response.completed', {response: response.merge(output: [item])}]]
  end
  events.map { |name, data| "event: #{name}\ndata: #{JSON.generate(data.merge(type: name))}\n\n" }.join
end

client = ARGV.first
abort 'usage: agent_busy_delivery.sh codex|claude' unless %w[codex claude].include?(client)
first = 'ProbeFirstNmk'
second = 'ProbeSecondNmk'
receipt = 'ProviderReadTwo'
draft = 'UnsentLocalDraft'
idle_queue = client == 'codex' && ARGV[1] == 'queue-idle'
via_queue = client == 'codex' && (ARGV[1] == 'queue' || idle_queue)
via_inbox = client == 'claude' && %w[inbox inbox-idle].include?(ARGV[1])
with_draft = via_queue || via_inbox || ARGV[1] == 'draft'
requests = Queue.new
release = Queue.new
first_seen = false
server = WEBrick::HTTPServer.new(BindAddress: '127.0.0.1', Port: 0, AccessLog: [],
                                  Logger: WEBrick::Log.new(File::NULL))
server.mount_proc('/') do |req, res|
  unless ['/v1/responses', '/v1/messages'].include?(req.path)
    res.status = 404
    next
  end
  body = JSON.parse(req.body)
  # Only user-role content counts: titles, model output and terminal echo cannot satisfy this check.
  messages = body.fetch('messages') { body.fetch('input') }
  inputs = messages.select { |m| m['role'] == 'user' }.map { |m| m['content'].to_json }
  if (via_queue || via_inbox) && inputs.last.to_s.include?(draft) && !inputs.last.include?(second)
    requests << :draft
    reply = 'ProviderReadDraft'
  elsif ARGV[1] == 'app' && messages.any? { |m| m['type'] == 'function_call_output' }
    scope_ok = messages.any? { |m| m['type'] == 'function_call_output' && m['output'].to_s.include?('NMK_SCOPE_AVAILABLE') }
    requests << (scope_ok ? :scope : :missing_scope)
    reply = 'ProviderReadTwo'
  elsif inputs.any? { |m| m.include?(second) }
    requests << (inputs.any? { |m| m.include?(second) && m.include?(draft) } ? :merged : :second)
    reply = ARGV[1] == 'app' ? 'ProviderProbeTool' : receipt
  elsif inputs.any? { |m| m.include?(first) }
    unless first_seen
      first_seen = true
      requests << :first
      Timeout.timeout(15) { release.pop }
    end
    reply = 'ProviderReadOne'
  else
    reply = 'probe'
  end
  res['Content-Type'] = 'text/event-stream'
  res.body = reply_stream(client, reply)
end
worker = Thread.new { server.start }
begin
  Dir.mktmpdir('gsdv-agent-input-') do |dir|
    dir = File.realpath(dir)
    profile = File.join(dir, 'profile')
    FileUtils.mkdir_p(profile)
    url = "http://127.0.0.1:#{server.config[:Port]}"
    # Use an allowlist so credentials, gsdv hooks and parent session IDs never enter the fixture.
    env = {'PATH'=>ENV.fetch('PATH'), 'HOME'=>dir, 'TERM'=>'xterm-256color', 'LANG'=>'en_US.UTF-8',
           'GSDV_STORE_PATH'=>File.join(dir, 'store')}
    if client == 'codex'
      env['CODEX_HOME'] = profile
      # Codex checks for updates on launch and later blocks the TUI with an update prompt.
      File.write(File.join(profile, 'config.toml'), <<~TOML)
        check_for_update_on_startup = false
        model = "gpt-5.4"
        model_provider = "fixture"
        [projects.#{dir.to_json}]
        trust_level = "trusted"
        [model_providers.fixture]
        name = "fixture"
        base_url = "#{url}/v1"
        wire_api = "responses"
        supports_websockets = false
      TOML
      args = %w[codex --no-daemon --no-alt-screen -s read-only -a never]
      if idle_queue
        env['GSDV_PROBE_THREAD_FILE'] = File.join(dir, 'thread')
        config = File.join(profile, 'config.toml')
        File.write(config, File.read(config).sub("[projects.#{dir.to_json}]\ntrust_level = \"trusted\"\n", ''))
        raise 'cannot initialize test repository' unless system('git','-C',dir,'init','-q')
        args += ['--', '!printf %s "$CODEX_THREAD_ID" > "$GSDV_PROBE_THREAD_FILE"']
      end
    else
      env.merge!('CLAUDE_CONFIG_DIR'=>profile, 'ANTHROPIC_BASE_URL'=>url,
                 'ANTHROPIC_API_KEY'=>'local-test-only', 'CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC'=>'1')
      File.write(File.join(profile, '.claude.json'), JSON.generate({hasCompletedOnboarding: true,
        customApiKeyResponses: {approved: ['local-test-only']}, projects: {dir=>{hasTrustDialogAccepted: true}}, theme: 'dark'}))
      args = ['claude', '--bare', '--model', 'sonnet', '--tools', '', '--strict-mcp-config']
    end
    if via_inbox
      inbox_file = File.join(dir, 'inbox-address')
      env['NMK_PROBE_INBOX_FILE'] = inbox_file
      # Obtain only this process's inbox, just as gsdv's SessionStart hook does.
      settings = {crossSessionInbound: 'accept', hooks: {SessionStart: [{hooks: [{
        type: 'command', command: 'printf %s "$CLAUDE_CODE_MESSAGING_SOCKET" > "$NMK_PROBE_INBOX_FILE"'
      }]}]}}
      args.delete('--bare')
      args += ['--settings', settings.to_json]
    end
    if client == 'codex' && ARGV[1] == 'app'
      env['GSDV_NMK_TOKEN'] = 'synthetic'
      Open3.popen3(env, 'codex', 'app-server', '--stdio', chdir: dir, unsetenv_others: true) do |stdin, stdout, stderr, child|
        errors = Thread.new { stderr.read }
        # Wait for a response id while accepting the foreground terminal tool from this synthetic model.
        request = lambda do |id, method, params|
          stdin.puts(JSON.generate(id: id, method: method, params: params))
          loop do
            packet = JSON.parse(stdout.readline)
            break packet if packet['id'] == id
            if packet['method'] == 'item/commandExecution/requestApproval'
              stdin.puts(JSON.generate(id: packet['id'], result: {decision: 'accept'}))
            end
          end
        end
        begin
          Timeout.timeout(30) do
            request.call(1, 'initialize', {clientInfo: {name: 'gsdv', version: 'test'}})
            stdin.puts(JSON.generate(method: 'initialized'))
            params = {cwd: dir, developerInstructions: 'Local test only', approvalPolicy: 'never', sandbox: 'read-only'}
            thread = request.call(2, 'thread/start', params).fetch('result').fetch('thread').fetch('id')
            send_input = lambda { |text| {threadId: thread, input: [{type: 'text', text: text}]} }
            turn = request.call(3, 'turn/start', send_input.call(first)).fetch('result').fetch('turn').fetch('id')
            raise 'first request missing' unless requests.pop == :first
            sent = request.call(4, 'turn/steer', send_input.call(second).merge(expectedTurnId: turn))
            raise sent.inspect unless sent.dig('result', 'turnId') == turn
            release << true
            raise 'second request missing' unless requests.pop == :second
            scope = requests.pop
            raise "provider shell missing node capability: #{scope}" unless scope == :scope
            loop do
              packet = JSON.parse(stdout.readline)
              break if packet['method'] == 'turn/completed' && packet.dig('params', 'turn', 'id') == turn
            end
            stale = request.call(5, 'turn/steer', send_input.call('late').merge(expectedTurnId: turn))
            raise "unexpected stale response: #{stale}" unless stale.dig('error','message').to_s.include?('no active turn')
          end
          puts 'codex: PASS app-server busy steer, shell capability and stale-turn rejection'
        ensure
          release << true
          stdin.close
          Process.kill('KILL', child.pid) rescue nil
          child.join
          errors.join
        end
      end
      next
    end
    if client == 'claude' && ARGV[1] == 'stream'
      args += %w[-p --input-format stream-json --output-format stream-json --verbose]
      Open3.popen3(env, *args, chdir: dir, unsetenv_others: true) do |stdin, stdout, stderr, child|
        errors = Thread.new { stderr.read }
        begin
          Timeout.timeout(25) do
            [first, second].each do |message|
              stdin.puts(JSON.generate(type: 'user', message: {role: 'user', content: message}))
              stdin.flush
              if message == first
                raise 'unexpected first request' unless requests.pop == :first
              end
            end
            release << true
            raise 'unexpected second request' unless requests.pop == :second
            loop do
              packet = JSON.parse(stdout.readline)
              break if packet['type'] == 'assistant' && packet.dig('message', 'content').any? { |b| b['text'] == receipt }
            end
          end
          puts 'claude: PASS stream-json delivered busy input to the same process and returned assistant reply'
        ensure
          release << true
          stdin.close
          Process.kill('KILL', child.pid) rescue nil
          child.join
          errors.join
        end
      end
      next
    end
    reader, writer, pid = PTY.spawn(env, *args, chdir: dir, unsetenv_others: true)
    reader.winsize = [40, 140]
    writer.sync = true
    screen = +''
    # Treat the PTY as an ordinary terminal without kitty keyboard protocol.
    # Report a cursor position when requested so the TUI can finish startup.
    drain = Thread.new do
      loop do
        chunk = reader.readpartial(8192)
        writer.write("\e[1;1R") if chunk.include?("\e[6n")
        screen << chunk
      end
    rescue IOError, EOFError, Errno::EIO
    end
    begin
      Timeout.timeout(25) do
        if idle_queue
          sleep 0.05 until screen.include?('Trust and continue')
          raise 'thread registration preceded folder approval' if File.exist?(env.fetch('GSDV_PROBE_THREAD_FILE'))
          writer.write("1\r")
        end
        until screen.match?(/OpenAI Codex|bypass permissions|for shortcuts|Claude Code.*[vV]\d/m)
          sleep 0.05
        end
        sleep 0.5
        unless ARGV[1] == 'inbox-idle' || idle_queue
          writer.write("\e[200~#{first}\e[201~\r")
          raise 'unexpected first request' unless requests.pop == :first
        end
        writer.write("\e[200~#{draft}\e[201~") if with_draft
        if via_queue
          # Only inspect the isolated session created by this process.
          if idle_queue
            sleep 0.05 until File.size?(env.fetch('GSDV_PROBE_THREAD_FILE'))
            thread = File.read(env.fetch('GSDV_PROBE_THREAD_FILE'))
          else
            db = Dir[File.join(profile, 'state_*.sqlite')].first
            thread, status = Open3.capture2('sqlite3', db, 'select id from threads limit 1')
            raise 'isolated thread lookup failed' unless status.success?
          end
          raise 'isolated thread missing' unless thread.strip.match?(/\A[0-9a-f-]{36}\z/)
          result, status = Open3.capture2e(env, 'codex', 'queue', '--thread', thread.strip,
            '--message', second, chdir: dir, unsetenv_others: true)
          raise result unless status.success?
        elsif via_inbox
          sleep 0.05 until File.size?(inbox_file)
          UNIXSocket.open(File.read(inbox_file).strip.sub(/^uds:/,'')) do |socket|
            socket.puts(JSON.generate(msgV: 1, msg_id: SecureRandom.uuid, type: 'user', priority: 'next',
                                      message: {role: 'user', content: second}))
          end
        else
          writer.write("\e[200~#{second}\e[201~\r")
        end
        # The first model response is intentionally withheld until after both writes.
        sleep 0.4
        release << true
        delivered = requests.pop
        raise 'unexpected second request' unless [:second, :merged].include?(delivered)
        puts "#{client}: existing composer draft included in remote message: #{delivered == :merged}" if with_draft
        raise 'queued message included draft' if (via_queue || via_inbox) && delivered == :merged
        sleep 0.05 until screen.include?(receipt)
        if via_queue || via_inbox
          # Submit only Enter after completion. The TUI must still own the entire original draft.
          sleep 0.8
          writer.write("\r")
          loop { break if requests.pop == :draft }
          puts "#{client}: preserved local draft reached provider after a separate Enter"
        end
      end
      puts "#{client}: PASS idle input reached provider; busy input reached provider and reply rendered"
    rescue Timeout::Error
      # All terminal content comes from a synthetic profile and local model.
      clean = screen.dup.force_encoding('UTF-8').scrub.gsub(/\e\[[0-?]*[ -\/]*[@-~]/, '')
      warn clean[-1800, 1800] || clean
      raise
    ensure
      release << true
      Process.kill('KILL', pid) rescue nil
      Process.wait(pid) rescue nil
      reader.close
      writer.close
      drain.join
    end
  end
ensure
  server.shutdown
  worker.join
end
RUBY
