#!/bin/sh
# Where the commands an agent runs sit in the process table, and what still finds a process that
# outlived the command that started it. gsdv names the caller of `gsdv nmk` by its ancestors and
# cleans up after a stopped M by the inherited marker GSDV_NMK_PROC (docs/nmk-v2.md §3): this
# script holds the facts both rest on.
# Cases (E2E_ONLY=<case>[,…]; E2E_ONLY=list prints them):
#   leftovers  no Codex. A stand-in agent runs a command in its own session (as Codex does) that
#              leaves processes by `nohup &`, by setsid + double fork, and by many quick setsid
#              double forks. For each: parent, session, process group, tty, whether a snapshot of
#              the agent's descendants taken every 100 ms saw it, whether the marker names it.
#   codex      real Codex, provider frank (tests/e2e/live/codex_frank.sh), started with the flags
#              gsdv gives an M: a command of the main thread, one of a sub-agent and a background
#              terminal are descendants of the started process; their session, process group and
#              CODEX_THREAD_ID; what is left of them after the commands ended.
# Example: E2E_ONLY=leftovers sh tests/e2e/third_party/codex_process_tree.sh -> ok lines, facts.
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'json'
require 'open3'
require 'securerandom'
require 'shellwords'
require 'tmpdir'
require 'fileutils'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')

E2eCases.declare({
  'leftovers' => 'no Codex: which of parent, session, group, tty, descendant snapshot and inherited marker still names a process its command left behind',
  'codex' => 'real Codex (frank): commands of the main thread, a sub-agent and a background terminal descend from the started process; their session and group',
})

# Stop with a reason. Example: fail('x') -> stderr "FAIL: x".
def fail(message)
  abort "FAIL: #{message}"
end

# Poll until the block is truthy. Example: wait_for('file') { File.exist?(path) }.
def wait_for(label, seconds = 30)
  deadline = Time.now + seconds
  loop do
    value = yield
    return value if value
    fail("timed out: #{label}") if Time.now > deadline
    sleep 0.1
  end
end

# The process table: pid -> {ppid, pgid, tty, start, comm}. Example: table[1][:ppid] -> 0.
def table
  out, = Open3.capture2({'LC_ALL' => 'C'}, 'ps', '-axo', 'pid=,ppid=,pgid=,tty=,lstart=,comm=')
  out.lines.to_h do |line|
    pid, ppid, pgid, tty, *start, comm = line.strip.split(/\s+/, 10)
    [pid.to_i, {ppid: ppid.to_i, pgid: pgid.to_i, tty: tty, start: start.join(' '), comm: comm}]
  end
end

# Pids from `pid` up to 1. Example: chain(table, 42) -> [42, 7, 1].
def chain(rows, pid)
  list = [pid]
  list << rows[list.last][:ppid] while rows[list.last] && rows[list.last][:ppid].positive?
  list
end

# Session of a pid, or nil when it is gone. Example: sid(42) -> 7.
def sid(pid)
  Process.getsid(pid)
rescue SystemCallError
  nil
end

# Whether the environment of `pid` that the kernel shows other processes holds `text`.
# Example: marked?(42, 'GSDV_NMK_PROC=x') -> true.
def marked?(pid, text)
  environ = "/proc/#{pid}/environ"
  return File.binread(environ).include?(text) if File.exist?(environ)
  Open3.capture2('ps', 'eww', '-o', 'command=', '-p', pid.to_s).first.include?(text)
end

# One line of facts for a left-behind process. Example: facts(rows, 42, …) -> {ppid: 1, …}.
def facts(rows, pid)
  row = rows.fetch(pid) { fail("pid #{pid} is gone") }
  row.slice(:ppid, :pgid, :tty).merge(sid: sid(pid))
end

tmp = File.realpath(Dir.mktmpdir('gpt', '/tmp'))
marker = "GSDV_NMK_PROC=probe/#{SecureRandom.hex(8)}"
started = []
# The program each probed command runs: writes its pid, parent chain, session and thread id to
# <dir>/<label>.json, then leaves a nohup and a setsid + double-fork process behind.
probe = File.join(tmp, 'probe.rb')
File.write(probe, <<~'PROBE')
  require 'json'
  dir, label, hold = ARGV
  sleeper = File.join(dir, 'left.rb')
  chain = [Process.pid]
  rows = `ps -axo pid=,ppid=,pgid=,tty=,comm=`.lines.to_h { |l| a = l.strip.split(/\s+/, 5); [a[0].to_i, a] }
  chain << rows[chain.last][1].to_i while rows[chain.last] && rows[chain.last][1].to_i > 0
  row = rows[Process.pid]
  File.write("#{dir}/#{label}.new", JSON.generate(
    pid: Process.pid, pgid: row[2].to_i, sid: Process.getsid(0), tty: row[3], thread: ENV['CODEX_THREAD_ID'],
    chain: chain.map { |pid| {pid: pid, sid: (Process.getsid(pid) rescue nil), pgid: rows.dig(pid, 2).to_i, comm: rows.dig(pid, 4)} }))
  File.rename("#{dir}/#{label}.new", "#{dir}/#{label}.json")
  system('sh', '-c', 'nohup "$@" >/dev/null 2>&1 &', 'sh', RbConfig.ruby, sleeper, dir, "#{label}-nohup")
  fork { Process.setsid; fork { $stdin.reopen('/dev/null'); $stdout.reopen('/dev/null'); $stderr.reopen('/dev/null')
         exec(RbConfig.ruby, sleeper, dir, "#{label}-setsid") } }
  Process.wait
  sleep hold.to_f
PROBE
File.write(File.join(tmp, 'left.rb'), "File.write(\"\#{ARGV[0]}/\#{ARGV[1]}.pid\", Process.pid.to_s)\nsleep 600\n")

begin
  if E2eCases.run?('leftovers')
    # The stand-in agent: starts the command in a new session, reaps it, then stays.
    agent = Process.spawn({'GSDV_NMK_PROC' => marker.delete_prefix('GSDV_NMK_PROC=')}, RbConfig.ruby, '-e', <<~'AGENT', probe, tmp)
      probe, dir = ARGV
      run = ->(*argv) { Process.wait(fork { Process.setsid; exec(*argv) }) }
      sleep 1
      run.call(RbConfig.ruby, probe, dir, 'cmd', '0')
      40.times do |i|
        run.call('sh', '-c', '(nohup "$@" >/dev/null 2>&1 &)', 'sh', RbConfig.ruby, "#{dir}/left.rb", dir, "quick#{i}")
      end
      File.write("#{dir}/agent.done", '')
      sleep 600
    AGENT
    started << agent
    seen = {}
    sampler = Thread.new do
      until File.exist?("#{tmp}/agent.done")
        rows = table
        rows.each_key { |pid| seen[pid] = true if chain(rows, pid).include?(agent) }
        sleep 0.1
      end
    end
    sampler.join(60) or fail('the stand-in agent did not finish')
    names = %w[cmd-nohup cmd-setsid] + (0...40).map { |i| "quick#{i}" }
    pids = names.to_h { |name| [name, wait_for(name) { File.size?("#{tmp}/#{name}.pid") && File.read("#{tmp}/#{name}.pid").to_i }] }
    started.concat(pids.values)
    rows = table
    command = JSON.parse(File.read("#{tmp}/cmd.json"))
    puts "command: agent #{agent} (sid #{sid(agent)}), #{command.slice('pid', 'pgid', 'sid', 'tty')}"
    %w[cmd-nohup cmd-setsid quick0].each do |name|
      puts "#{name}: #{facts(rows, pids[name])} leader alive=#{!rows[sid(pids[name])].nil?}"
    end
    fail('a leftover still has the agent as an ancestor') if pids.values.any? { |pid| chain(rows, pid).include?(agent) }
    puts 'ok: every leftover was reparented; none has the agent as an ancestor'
    fail('a leftover shares the agent session') if pids.values.any? { |pid| sid(pid) == sid(agent) }
    puts "ok: none is in the agent's session or group"
    fail('nohup left the session of its command') unless sid(pids['cmd-nohup']) == command['sid']
    fail('setsid kept the session of its command') if sid(pids['cmd-setsid']) == command['sid']
    puts "ok: nohup keeps the (dead) command's session, setsid does not"
    missed = pids.count { |_, pid| !seen[pid] }
    puts "snapshot every 100 ms: #{missed} of #{pids.size} leftovers never seen under the agent"
    unmarked = pids.reject { |_, pid| marked?(pid, marker) }
    fail("marker missing on #{unmarked.keys}") unless unmarked.empty?
    puts "ok: the inherited marker names all #{pids.size}"
    # A binary whose environment macOS hides from other processes.
    hidden = Process.spawn({'GSDV_NMK_PROC' => marker.delete_prefix('GSDV_NMK_PROC=')}, '/bin/sleep', '600')
    started << hidden
    sleep 0.3
    puts "marker visible on /bin/sleep: #{marked?(hidden, marker)}"
  end

  if E2eCases.run?('codex')
    home = File.join(tmp, 'codex-home')
    system('sh', 'tests/e2e/live/codex_frank.sh', 'env', home, out: File::NULL) or fail('codex_frank.sh')
    File.write(File.join(home, 'config.toml'), "check_for_update_on_startup = false\n" + File.read(File.join(home, 'config.toml')))
    work = File.join(tmp, 'work')
    FileUtils.mkdir_p(work)
    run = ->(label, hold) { Shellwords.join([RbConfig.ruby, probe, tmp, label, hold]) }
    prompt = <<~TEXT.tr("\n", ' ')
      This is a test of command execution; do exactly these steps and nothing else.
      1. Run this shell command yourself: #{run.call('main', '3')}
      2. Spawn one sub-agent and tell it to run exactly this shell command, then wait for it: #{run.call('sub', '3')}
      3. Run this shell command yourself and leave it running in the background (yield after 1 second, do not wait for it, do not stop it): #{run.call('bg', '300')}
      4. Reply with the single word FINISHED.
    TEXT
    argv = ['codex', '--no-daemon', '-C', work, '--dangerously-bypass-approvals-and-sandbox',
            '-c', "projects={#{work.dump}={trust_level=\"trusted\"}}", '-c', 'agents.enabled=true',
            '-c', 'agents.max_concurrent_threads_per_session=20', '-c', 'agents.max_depth=1', prompt]
    socket = "gsdv-codex-tree-#{Process.pid}"
    begin
      system('tmux', '-L', socket, 'new-session', '-d', '-x', '150', '-y', '50', '-s', 'c',
             Shellwords.join(['env', "CODEX_HOME=#{home}", marker, 'TERM=xterm-256color', *argv])) or fail('tmux')
      root = Open3.capture2('tmux', '-L', socket, 'display-message', '-p', '-t', 'c:0.0', '#{pane_pid}').first.to_i
      labels = %w[main sub bg]
      begin
        labels.each { |label| wait_for("#{label} probe", 240) { File.exist?("#{tmp}/#{label}.json") } }
      rescue SystemExit
        warn TmuxCapture.capture(socket, 'c:0.0')
        raise
      end
      sleep 3
      rows = table
      puts "codex #{Open3.capture2('codex', '--version').first.strip}; started process #{root}, sid #{sid(root)}, tty #{rows[root][:tty]}"
      threads = {}
      labels.each do |label|
        row = JSON.parse(File.read("#{tmp}/#{label}.json"))
        threads[label] = row['thread']
        path = row['chain'].map { |p| "#{p['pid']}:#{File.basename(p['comm'].to_s)}(sid #{p['sid']})" }
        puts "#{label}: pgid #{row['pgid']} sid #{row['sid']} tty #{row['tty']} chain #{path.take_while { |p| !p.start_with?("#{root}:") }.join(' < ')} < #{root}"
        fail("#{label} does not descend from the started process") unless row['chain'].any? { |p| p['pid'] == root }
        fail("#{label} shares the session of the started process") if row['sid'] == sid(root)
      end
      puts 'ok: main thread, sub-agent and background terminal commands all descend from the started process'
      puts 'ok: each runs in a session of its own'
      fail("thread ids: #{threads}") unless threads['main'] == threads['bg'] && threads['sub'] && threads['sub'] != threads['main']
      puts 'ok: the sub-agent has a CODEX_THREAD_ID of its own; the background terminal has the main one'
      labels.flat_map { |label| ["#{label}-nohup", "#{label}-setsid"] }.each do |name|
        pid = wait_for(name) { File.size?("#{tmp}/#{name}.pid") && File.read("#{tmp}/#{name}.pid").to_i }
        started << pid
        unless rows[pid]
          puts "#{name}: ended with its command"
          next
        end
        puts "#{name}: #{facts(rows, pid)} descends=#{chain(rows, pid).include?(root)} marker=#{marked?(pid, marker)}"
        fail("#{name}: no marker") unless marked?(pid, marker)
      end
      puts 'ok: the inherited marker names every process a Codex command left behind'
    ensure
      system('tmux', '-L', socket, 'kill-server', out: File::NULL, err: File::NULL)
    end
  end
  puts 'PASS codex_process_tree'
ensure
  Dir.glob("#{tmp}/*.pid").each { |path| started << File.read(path).to_i }
  started.uniq.select(&:positive?).each { |pid| Process.kill('KILL', pid) rescue nil }
  FileUtils.rm_rf(tmp)
end
RUBY
