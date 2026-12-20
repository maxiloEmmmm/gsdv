#!/usr/bin/env ruby
# Offline native-terminal peer for testing the desktop host and its authenticated agent hook.
require 'digest'
require 'json'
require 'open3'
require 'socket'
require 'securerandom'
require File.join(File.dirname(File.realpath(__FILE__)), 'nmk_why')

STDOUT.sync = true

# gsdv delivers a multi-line message as one line naming a file (`消息在 /tmp/gsdv/<hash>/<id>.agent.md`);
# like a real agent the fixture reads that file. <prefix>.lines keeps every line as it arrived,
# <prefix>.messages the text the agent read. Example: "消息在 /tmp/gsdv/3f/9c.agent.md" -> its text.
def delivered_text(prefix, message)
  message = message.dup.force_encoding('UTF-8')
  File.open(prefix + '.lines', 'a') { |file| file.puts message.to_json }
  path = message[%r{\A消息在 (/tmp/gsdv/\S+\.agent\.md)\z}, 1]
  path ? File.read(path, encoding: 'UTF-8') : message
end
if ARGV.include?('--version')
  puts '1.0.0'
  exit
end
folder = ENV.fetch('NMK_FIXTURE_DIR')
if ARGV.first == 'app-server'
  STDIN.each_line do |line|
    request = JSON.parse(line)
    next unless request['id']
    result = case request['method']
             when 'initialize' then {}
             when 'thread/queue/list', 'thread/queue/delete'
               params = request.fetch('params')
               pending_path = File.join(folder, params.fetch('threadId') + '.pending')
               pending = File.file?(pending_path) ? JSON.parse(File.read(pending_path)) : []
               if request['method'] == 'thread/queue/list'
                 # Use single-item pages to exercise keeping user input ahead of stale messages.
                 offset = params['cursor'].to_i
                 next_cursor = (offset + 1).to_s if offset + 1 < pending.length
                 {data: pending.drop(offset).first(1), nextCursor: next_cursor}
               else
                 removed = pending.reject! { |entry| entry.fetch('id') == params.fetch('queuedSubmissionId') }
                 File.write(pending_path, pending.to_json)
                 {deleted: !removed.nil?}
               end
             else abort "unexpected fixture request #{request['method']}"
             end
    puts({ id: request['id'], result: result }.to_json)
  end
  exit
end
if ARGV.first == 'queue'
  thread = ARGV.fetch(ARGV.index('--thread') + 1)
  message = ARGV.find { |arg| arg.start_with?('--message=') }.delete_prefix('--message=')
  abort 'fixture provider rejected the queue request' if File.exist?(File.join(folder, 'reject-queue'))
  prefix = File.read(File.join(folder, thread + '.thread'))
  message = delivered_text(prefix, message)
  if message.include?('Hold manager delivery for the batch fixture')
    # Accumulate requests behind this delivery without relying on when their processes launch.
    gate = File.join(folder, 'manager-batch-gate')
    File.write(gate, '')
    sleep 0.02 while File.exist?(gate)
  end
  # A test drops <prefix>.queue-error holding an error: this one request fails with it and
  # nothing is queued, like `codex queue` exiting non-zero.
  queue_error = prefix + '.queue-error'
  if File.exist?(queue_error)
    error = File.read(queue_error)
    File.delete(queue_error)
    abort error
  end
  File.open(prefix + '.messages', 'a') { |file| file.puts message.to_json }
  # A test drops <prefix>.fail-next holding a provider error: the turn this message starts
  # fails with it (the agent's loop runs that turn from <prefix>.fail-now).
  File.rename(prefix + '.fail-next', prefix + '.fail-now') rescue nil
  # A test drops <prefix>.fail-queued holding {"times": N, "error": "…"}: each of the next N
  # queued messages (gsdv's re-deliveries included) starts a turn that fails with that error,
  # so a run of failed turns needs no test racing gsdv to re-arm .fail-next between them.
  fail_queued = prefix + '.fail-queued'
  if File.exist?(fail_queued)
    plan = JSON.parse(File.read(fail_queued))
    left = plan.fetch('times').to_i - 1
    if left.positive?
      File.write(fail_queued + '.new', plan.merge('times' => left).to_json)
      File.rename(fail_queued + '.new', fail_queued)
    else
      File.delete(fail_queued)
    end
    File.write(prefix + '.fail-now.new', plan.fetch('error'))
    File.rename(prefix + '.fail-now.new', prefix + '.fail-now')
  end
  # A test drops <prefix>.receipt-delay holding seconds: this one request answers that late,
  # after the turn it started is over (a provider failing a turn at once beats the receipt).
  receipt_delay = prefix + '.receipt-delay'
  if File.exist?(receipt_delay)
    seconds = File.read(receipt_delay).to_f
    File.delete(receipt_delay)
    sleep seconds
  end
  exit
end
unless ENV['GSDV_NMK_TOKEN']
  # Each plain Agent launch appends its argv, so a test can see resume / provider / first prompt.
  File.open(File.join(folder, 'plain.argv'), 'a') { |file| file.puts ARGV.to_json }
  puts 'Workspace terminal'
  if ENV['NMK_FIXTURE_PLAIN_TURNS'] && ENV['GSDV_SPEC_TOKEN']
    # A plain Agent terminal acting like Claude: its status hook reports each typed line as the
    # UserPromptSubmit prompt (busy), and the turn lasts until the test drops <folder>/plain.stop
    # (then Stop, idle). <folder>/plain.json holds its environment for `gsdv spec`.
    require 'io/console'
    plain = File.join(folder, 'plain')
    scope = ENV.to_h.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_SPEC_TOKEN', 'GSDV_AGENT_KIND')
    session = SecureRandom.uuid
    hook = lambda do |payload|
      Open3.capture3(ENV.fetch('GSDV_BIN'), 'agent-status-hook', stdin_data: payload.merge(session_id: session).to_json)
    end
    hook.call(hook_event_name: 'SessionStart')
    File.write(plain + '.json.new', scope.to_json)
    File.rename(plain + '.json.new', plain + '.json')
    STDIN.raw! if STDIN.tty?
    line = ''
    loop do
      bytes = STDIN.readpartial(4096)
      File.open(plain + '.stdin', 'ab') { |file| file.write(bytes) }
      bytes.each_char do |char|
        unless char == "\r" || char == "\n"
          line += char
          next
        end
        hook.call(hook_event_name: 'UserPromptSubmit', prompt: line)
        File.open(plain + '.prompts', 'a') { |file| file.puts line.to_json }
        # <folder>/plain.flap: one model request of this turn fails and is retried, like a
        # provider reconnect (status hook PostModelRequest failed, then PreModelRequest).
        if File.exist?(plain + '.flap')
          File.delete(plain + '.flap')
          hook.call(hook_event_name: 'PostModelRequest', status: 'failed')
          hook.call(hook_event_name: 'PreModelRequest')
          File.write(plain + '.flapped', line)
        end
        sleep 0.05 until File.exist?(plain + '.stop')
        File.delete(plain + '.stop')
        hook.call(hook_event_name: 'Stop')
        File.open(plain + '.stops', 'a') { |file| file.puts line.to_json }
        line = ''
      end
    rescue EOFError
      break
    end
  end
  STDIN.each_line {}
  exit
end
scope = ENV.to_h.slice('GSDV_HOOK_ENDPOINT', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN', 'GSDV_WORKSPACE_DIR')
id = scope.fetch('GSDV_AGENT_ID')
kind = ENV.fetch('GSDV_AGENT_KIND')
prefix = File.join(folder, Digest::SHA256.hexdigest(id))
resume_arg = ARGV.index(kind == 'codex' ? 'resume' : '--resume')
thread = if resume_arg
  ARGV.drop(resume_arg + 1).find { |arg| arg.match?(/\A[0-9a-f-]{36}\z/) } || abort('missing resume UUID')
else
  SecureRandom.uuid
end
File.write(File.join(folder, thread + '.thread'), prefix)
pending_path = File.join(folder, thread + '.pending')
pending_on_open = File.file?(pending_path) ? JSON.parse(File.read(pending_path)) : []
socket_path = File.join(folder, "#{Process.pid}.sock")
server = UNIXServer.new(socket_path) if kind == 'claude'
# Launch facts the protocol E2E checks, all strings (other scripts pass this file as an env):
# argv as JSON (provider flags), TMPDIR, process marker, inherited build environment.
facts = ENV.to_h.slice('TMPDIR', 'GSDV_NMK_PROC', 'CARGO_TARGET_DIR').merge('cwd' => Dir.pwd, 'argv' => ARGV.to_json)
# A test drops <folder>/hang-k to hold the next K before `nmk connect`, like a provider stuck
# at an interactive dialog (Codex's folder trust prompt): that K claims it as hang-<id>
# (facts written, so the test sees its argv) and connects once the test deletes the file.
claim = File.join(folder, "hang-#{id}")
if ENV['GSDV_NMK_ROLE'] == 'k' && (File.exist?(claim) || (File.rename(File.join(folder, 'hang-k'), claim) rescue false))
  File.write(prefix + '.hang.json', scope.merge(facts).to_json)
  puts 'Trust this folder? (fixture dialog)'
  sleep 0.1 while File.exist?(claim)
end
# A test drops <folder>/hang-n-<suffix> to hold the N whose ID ends with -<suffix> the same way
# (never connecting) until the file is deleted.
hang_n = Dir.glob(File.join(folder, 'hang-n-*')).find do |path|
  id.end_with?('-' + File.basename(path).delete_prefix('hang-n-'))
end
if ENV['GSDV_NMK_ROLE'] == 'n' && hang_n
  File.write(prefix + '.hang.json', scope.merge(facts).to_json)
  puts 'Trust this folder? (fixture dialog)'
  sleep 0.1 while File.exist?(hang_n)
end
# Codex runs `nmk connect` as its startup turn (the `! "$GSDV_BIN" nmk connect` command, title
# Working ... Ready). A test drops <folder>/connect-turn-<suffix> (seconds) to make the N whose
# ID ends with -<suffix> run its `nmk connect` inside a turn of that length.
connect_turn = Dir.glob(File.join(folder, 'connect-turn-*')).find do |path|
  id.end_with?('-' + File.basename(path).delete_prefix('connect-turn-'))
end
startup_turn = kind == 'codex' || connect_turn
# A test drops <folder>/fail-start-<suffix> holding an error line: the node whose ID ends with
# -<suffix> prints it and exits before `nmk connect`, like Codex quitting on "account/read
# failed"; every start fails until the test deletes the file.
fail_start = Dir.glob(File.join(folder, 'fail-start-*')).find do |path|
  id.end_with?('-' + File.basename(path).delete_prefix('fail-start-'))
end
if fail_start
  File.write(prefix + '.fail-start.json', facts.to_json)
  puts File.read(fail_start)
  exit 1
end
print "\e]0;Working\a" if startup_turn
_, error, status = if server
  Open3.capture3({'CLAUDE_CODE_MESSAGING_SOCKET'=>socket_path}, ENV.fetch('GSDV_BIN'), 'agent-status-hook', '--nmk',
    stdin_data: {hook_event_name:'SessionStart',session_id:thread}.to_json)
else
  Open3.capture3({'CODEX_THREAD_ID'=>thread}, ENV.fetch('GSDV_BIN'), 'nmk', 'connect')
end
abort error unless status.success?
File.open(prefix + '.json.new', 'w', 0600) { |file| file.write(scope.merge(facts).to_json) }
File.rename(prefix + '.json.new', prefix + '.json')
File.open(prefix + '.pids', 'a') { |file| file.puts Process.pid }
File.open(prefix + '.sessions', 'a') do |file|
  file.puts({thread:thread,resumed:!resume_arg.nil?, pending_on_open:pending_on_open.map { |entry| entry.fetch('id') }}.to_json)
end
puts "#{kind} native session #{id}"
if startup_turn
  sleep File.read(connect_turn).to_f if connect_turn
  print "\e]0;Ready\a"
end
if server
  loop do
    peer = server.accept
    begin
      payload = JSON.parse(peer.readline)
      message = delivered_text(prefix, payload.fetch('message').fetch('content'))
      File.open(prefix + '.messages', 'a') { |file| file.puts message.to_json }
    ensure
      peer.close
    end
  end
else
  require 'time'
  require 'fileutils'
  rollout = File.join(Dir.home, '.codex', 'sessions', 'fixture', "rollout-#{thread}.jsonl")
  FileUtils.mkdir_p(File.dirname(rollout))
  if id == 'k2'
    File.open(rollout, 'a') do |file|
      file.puts({type: 'event_msg', payload: {type: 'token_count', info: {
        model_context_window: 200_000, last_token_usage: {input_tokens: 20_000}
      }}}.to_json)
    end
  end
  # A test drops <prefix>.storm holding N to replay one turn N times via the Codex
  # run-state title, like a provider that cannot record consuming a queued message.
  # Every trigger with content below is read the moment it exists, so tests publish it whole
  # with publish_trigger (fixtures/nmk_trigger.rb): a half-written one would end this loop.
  Thread.new do
    loop do
      # A test drops <prefix>.spawn to make this agent leave a detached grandchild behind,
      # like `nohup runner &`: new process group, reparented to launchd, same environment.
      spawn = prefix + '.spawn'
      if File.exist?(spawn)
        File.delete(spawn)
        pid = Process.spawn('sh', '-c', 'nohup sleep 300 >/dev/null 2>&1 & echo $!', pgroup: true,
                            out: prefix + '.child.new')
        Process.wait(pid)
        File.rename(prefix + '.child.new', prefix + '.child')
      end
      # A test drops <prefix>.run holding a JSON argv to make this agent run
      # `gsdv nmk ARGV...` inside one turn (Working ... Ready), as its own child with its
      # environment, and record what the command returned in <prefix>.ran.
      run = prefix + '.run'
      if File.exist?(run)
        args = JSON.parse(File.read(run))
        File.delete(run)
        print "\e]0;Working\a"
        sleep 0.4
        out, err, status = Open3.capture3(ENV.fetch('GSDV_BIN'), 'nmk', *NmkWhy.args(args))
        File.write(prefix + '.ran.new', {status: status.exitstatus, out: out, err: err}.to_json)
        File.rename(prefix + '.ran.new', prefix + '.ran')
        sleep 0.4
        print "\e]0;Ready\a"
      end
      # A provider failure: <prefix>.fail-now (a queued message started this turn) or
      # <prefix>.fail-turn (a turn of its own, e.g. long work) holds the error; the turn
      # ends with it in the rollout's task_complete, like a 429 or an account limit. Such a
      # turn is over at once, like the real one: Working, the records and Ready follow without
      # a pause, before gsdv can look at the title in between.
      failed = [prefix + '.fail-now', prefix + '.fail-turn'].find { |path| File.exist?(path) }
      if failed
        error = File.read(failed)
        File.delete(failed)
        print "\e]0;Working\a"
        File.open(rollout, 'a') do |file|
          file.puts({timestamp: Time.now.utc.iso8601(6), type: 'event_msg', payload: {type: 'task_started'}}.to_json)
          file.puts({timestamp: Time.now.utc.iso8601(6), type: 'event_msg', payload: {
            type: 'task_complete', last_agent_message: nil, error: {message: error}
          }}.to_json)
        end
        File.write(prefix + '.failed', error)
        print "\e]0;Ready\a"
      end
      # A test drops <prefix>.busy-run holding a JSON argv: one turn starts (Working), waits
      # for <prefix>.go, then runs `gsdv nmk ARGV...` inside that same turn (like a model acting
      # on a message the user steered into the running turn) and records it in <prefix>.ran.
      busy_run = prefix + '.busy-run'
      if File.exist?(busy_run)
        args = JSON.parse(File.read(busy_run))
        File.delete(busy_run)
        print "\e]0;Working\a"
        File.write(prefix + '.busy-running', Process.pid.to_s)
        sleep 0.05 until File.exist?(prefix + '.go')
        File.delete(prefix + '.go')
        out, err, status = Open3.capture3(ENV.fetch('GSDV_BIN'), 'nmk', *NmkWhy.args(args))
        File.write(prefix + '.ran.new', {status: status.exitstatus, out: out, err: err}.to_json)
        File.rename(prefix + '.ran.new', prefix + '.ran')
        File.delete(prefix + '.busy-running')
        sleep 0.4
        print "\e]0;Ready\a"
      end
      # A test drops <prefix>.busy holding seconds to keep this agent in one long turn, like
      # an N writing a document for the user; <prefix>.busy-done appears just before the turn
      # ends (title Ready), so a test can tell the turn ran to its end.
      busy = prefix + '.busy'
      if File.exist?(busy)
        seconds = File.read(busy).to_f
        File.delete(busy)
        print "\e]0;Working\a"
        sleep seconds
        File.write(prefix + '.busy-done', Process.pid.to_s)
        # Keep Working until the halt case has inspected its in-turn guarantees.
        sleep 0.05 while File.exist?(prefix + '.hold-before-ready')
        sleep 0.4
        print "\e]0;Ready\a"
      end
      edit = prefix + '.audit-edit'
      if File.exist?(edit)
        plan = JSON.parse(File.read(edit))
        File.delete(edit)
        print "\e]0;Working\a"
        sleep 0.6
        path = plan.fetch('path')
        former = plan.fetch('old')
        latest = plan.fetch('new')
        patch = "*** Begin Patch\n*** Update File: #{path}\n@@\n-#{former}\n+#{latest}\n*** End Patch"
        File.open(rollout, 'a') do |file|
          file.puts({timestamp: Time.now.utc.iso8601(6), type: 'response_item', payload: {
            type: 'custom_tool_call', name: 'apply_patch', input: patch
          }}.to_json)
        end
        File.write(path, File.read(path).sub(former, latest) + plan.fetch('external', ''))
        print "\e]0;Ready\a"
      end
      storm = prefix + '.storm'
      if File.exist?(storm)
        turns = File.read(storm).to_i
        File.delete(storm)
        turns.times do
          print "\e]0;Working\a"
          sleep 0.4
          print "\e]0;Ready\a"
          sleep 0.4
        end
      end
      sleep 0.1
    end
  end
  # Bytes the user typed into this terminal, so a test can tell where keys went. Character
  # mode like the real CLIs: gsdv holds typed input until the child leaves canonical mode.
  require 'io/console'
  terminal_line = ''
  STDIN.raw! if STDIN.tty?
  loop do
    bytes = STDIN.readpartial(4096)
    File.open(prefix + '.stdin', 'ab') { |file| file.write(bytes) }
    bytes.each_char do |char|
      if char == "\r" || char == "\n"
        # <folder>/line-run-<suffix> holds a JSON argv: each typed line of that N starts a turn
        # that runs `gsdv nmk ARGV...` (like the model acting on the user's message) and
        # records the result in <prefix>.ran.
        line_run = Dir.glob(File.join(folder, 'line-run-*')).find do |path|
          id.end_with?('-' + File.basename(path).delete_prefix('line-run-'))
        end
        if line_run
          print "\e]0;Working\a"
          sleep 0.4
          out, err, status = Open3.capture3(ENV.fetch('GSDV_BIN'), 'nmk', *NmkWhy.args(JSON.parse(File.read(line_run))))
          File.write(prefix + '.ran.new', {status: status.exitstatus, out: out, err: err}.to_json)
          File.rename(prefix + '.ran.new', prefix + '.ran')
          sleep 0.4
          print "\e]0;Ready\a"
        end
        # <folder>/line-fail-<suffix> holds a provider error: each typed line of that N starts a
        # turn that the provider ends with it (task_complete with an error, the typed line
        # recorded as the turn's user message), like Codex refusing a model it does not support.
        line_fail = Dir.glob(File.join(folder, 'line-fail-*')).find do |path|
          id.end_with?('-' + File.basename(path).delete_prefix('line-fail-'))
        end
        if line_fail
          error = File.read(line_fail)
          print "\e]0;Working\a"
          sleep 0.4
          File.open(rollout, 'a') do |file|
            file.puts({timestamp: Time.now.utc.iso8601(6), type: 'event_msg', payload: {type: 'task_started'}}.to_json)
            file.puts({timestamp: Time.now.utc.iso8601(6), type: 'event_msg', payload: {type: 'user_message', message: terminal_line.dup.force_encoding('UTF-8')}}.to_json)
            file.puts({timestamp: Time.now.utc.iso8601(6), type: 'event_msg', payload: {
              type: 'task_complete', last_agent_message: nil, error: {message: error}
            }}.to_json)
          end
          File.write(prefix + '.failed', error)
          sleep 0.2
          print "\e]0;Ready\a"
          terminal_line = ''
          next
        end
        # <prefix>.approval: this line answers a provider dialog (an approval), which the
        # provider does not record as a user message.
        approval = File.exist?(prefix + '.approval') && (File.delete(prefix + '.approval') || true)
        File.open(rollout, 'a') do |file|
          next if approval
          payload = if ENV['NMK_FIXTURE_TYPED_USER_ITEMS']
            {type: 'item_completed', item: {type: 'UserMessage', content: [{type: 'text', text: terminal_line, text_elements: []}]}}
          else
            {type: 'user_message', message: terminal_line}
          end
          file.puts({timestamp: Time.now.utc.iso8601(6), type: 'event_msg', payload: payload}.to_json)
        end
        terminal_line = ''
      else
        terminal_line += char
      end
    end
  rescue EOFError
    break
  end
end
