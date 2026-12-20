#!/bin/sh
# Exercise the NMK agent protocol end to end in the terminal UI on a private tmux server
# (no desktop window): restart summary, digests, await, deterministic routing, K<->K CC,
# worktree cap, repeat breaker, process cleanup, user pause and the disk guard, halt keeping
# its caller until the turn ends, every resume restarting open work, the offline N catch-up
# digest, session providers, project-owned build settings, new trees seeded with the shared
# checkout's ignored build state (copy-on-write). Every N command takes effect at once.
# Each change has a branch. A development result names every case of its step (verification
# v2: `--case ID --cmd CMD`); its `--cmd` run (journal `verify`, reply `verify: running`) gates
# the delivery before it joins the trial worktree; the run is in the ledger before it runs and
# a repeated result is a duplicate. A development delivery whose commands passed is accepted by
# gsdv (journal `auto_accept`, the N reads one 「[自动验收]」 line) and squashed into trunk; a smoke
# delivery reaches the N, whose accept takes effect at once. `await` keeps a delivery in the
# trial worktree until M reviews it. Held work (landing, M's block) is in its N's inbox; the N
# retries it with `continue`. A landing on a moved trunk re-runs only the `--cmd` cases.
# Removed with the Makefile Suite contract (no longer tested here): Suite verdicts
# missing / failed / invalid and the stale Catalog, an invalid gate or landing Suite held as a
# block item and the N's `continue` of it, `nmk run` (streamed probe progress, queue
# cancellation, lease handoff, run-slot reuse), lease holds.
# Round blocks (a separate gsdv; case land-queue-blocks) covers the lane with block items.
# A trunk commit that conflicts with a delivery in the trial worktree returns it to its K
# (signed by gsdv); a failed squash of an accepted change returns it too.
# Worktrees, trial and landing preserve bytes under hostile Git config and attributes.
# During startup the status line shows the Git checks and agents wait. First starts journal
# the real provider. A question withdrawn before N sees it leaves no message in its inbox.
# One N per intent: every round's documents are one intent's (`意图：e2e`), so its N n-i-e2e
# submits, judges and continues; the old per-node ledgers of round seven and the main gsdv are
# rehomed to it on load.
# Round seven (a separate gsdv; case intent-n-rehome, rounds 8 and 9 included): the old step N's
# open change and question move to the intent's N, which reads them on opening; development is
# only for a step and its delivery is accepted for its N; `--node` and `notify` are refused.
# Round eight (inside the same separate gsdv): M reports a defect in another step to that
# step's N (the intent's), which gets it once, submits the mouse step's fix and answers M.
# Round nine (same gsdv): gsdv picks the K of every dispatch (`--to` is refused, no K portrait);
# smoke is still dispatched by gsdv directly.
# Round seven also checks: the K launches with its per-role effort; the user's menu choice of
# the K's agent holds; spec lint skips legacy verification lines and
# rejects step headings and IDs next to `.`; a landing held by the user's untracked file goes on
# with the N's `continue` and re-runs its `--cmd` cases on the moved trunk (purpose `land`).
# Round yield (a separate gsdv; case held-yield, O-47): held idle Ks
# give their worktree to a K that needs a slot and get it back, rebuilt from their branch.
# Round decisions (a separate gsdv; case decision-holds, O-53 / O-54):
# Ks `depend` on a pending decision and go on with its answer once it is answered (or
# withdrawn); each plan works from the spec commit recorded at its first dispatch. Orbit round 7:
# the hold reads 「等 dX 答复」 and leads the overview rows (O-60), its N is told it answers dX
# (O-61), the N and its K see the decision already open (O-57). Round 7 decisions: a released
# answer joins the plan basis (show, edit notes, O-58); an amend takes effect at once and leaves
# holds that wait for a decision alone.
# Step-starts (a separate round-7 gsdv with three more steps; case step-starts): the tree's Start scheduling and
# Schedule all unfinished ask the intent's N once ([开工]), skipping steps with open development
# and shipped ones; `start-steps` is removed; a stopped N's terminal hint on a step row (O-52);
# an N's submits take effect at once whoever opened the turn.
# Cases: E2E_ONLY=<case>[,<case>…] runs only those, E2E_ONLY=list lists them. Each separate
# round above is one case; the main gsdv (sections 1-16) is one sequence on one ledger, so its
# cases are stop points that run every section before them: main-recovery (1), main-restart
# (1-4), main-landing (1-9), main-guards (1-16). The old NMK_PROTOCOL_ONLY still works as an
# alias: decisions, yield, round7, step-starts, blocks, main (the whole main gsdv), restart
# (= main-recovery), worktree (= main-restart), landing (= main-landing).
# Example: nmk_protocol.sh target/debug/gsdv
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/lease_gate.rb')
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require 'shellwords'
require 'timeout'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cases.rb')
require 'digest'
require 'securerandom'
require 'time'

# The main gsdv's cases in run order; each one stops the main gsdv after its sections.
MAIN_STAGES = %w[main-recovery main-restart main-landing main-guards].freeze

E2eCases.declare({
  'decision-holds' => 'Ks depend on a pending decision and resume with its answer or withdrawal; plans keep their dispatch spec commit (O-53/O-54/O-57/O-58/O-60/O-61)',
  'held-yield' => 'worktree cap 3: a held idle K yields its tree (wip commit) to the fix K, gets it back rebuilt from its branch with the deferred tell (O-47)',
  'intent-n-rehome' => 'old per-node ledger: step N work moves to the intent N; development only for steps; M reports a defect; gsdv picks the K; held landing re-runs --cmd (rounds 7-9)',
  'step-starts' => 'Start scheduling / Schedule all unfinished ask the intent N once ([开工]); start-steps removed; stopped N terminal hint (O-52)',
  'land-queue-blocks' => 'land queue FIFO with --cmd rerun on landing, bounce signed by gsdv, block items held in the N inbox, continue redoes once, no polling',
  'main-recovery' => 'main gsdv 1: restart recovery summaries (open work, provider backlog dropped), the source N gets the user input',
  'main-restart' => 'main gsdv 1-4: restart summary, batch digest, show cap, dispatch/await, per-K worktree seeded with ignored build state',
  'main-landing' => 'main gsdv 1-9 (runs 1-4 first): resume, auto-accept, smoke routing, trial/landing, conflict bounce, byte-exact git',
  'main-guards' => 'main gsdv 1-16 (runs 1-9 first): dedupe and breaker, worktree cap, one change per K, pause/resume, disk guard, journal timestamps',
}, legacy: 'NMK_PROTOCOL_ONLY', legacy_map: {
  'decisions' => 'decision-holds', 'yield' => 'held-yield', 'round7' => 'intent-n-rehome', 'step-starts' => 'step-starts',
  'blocks' => 'land-queue-blocks', 'main' => MAIN_STAGES, 'restart' => 'main-recovery', 'worktree' => 'main-restart', 'landing' => 'main-landing',
})

# Poll until the block returns a value. Example: wait for k1's first digest.
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result = yield; return result if result; sleep 0.1 } }
rescue Timeout::Error
  screen = (TmuxCapture.capture(@socket, 'nmk:0.0') rescue '')
  abort "timed out: #{label}\n#{File.read(@store) rescue ''}\nscreen:\n#{screen}"
end

# Run only against the private tmux server. Example: send F8 to the NMK pane.
def tmux(*args)
  out, err, status = Open3.capture3('tmux', '-L', @socket, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Wait for terminal text. Example: shown('Keyboard').
def shown(text)
  until_true("missing #{text}") { screen('nmk:0.0').include?(text) }
end

# Terminal column of a text in a captured line; CJK and full-width characters take two cells.
# Example: column("│c1 合入：x Progress", 'Progress') -> 11.
def column(line, text)
  line[0, line.index(text)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# Click the first visible occurrence of a text, e.g. click_on('Progress').
def click_on(text, target = 'nmk:0.0')
  frame = until_true("visible #{text}") { screen = screen(target); screen if screen.include?(text) }
  row = frame.lines.index { |line| line.include?(text) }
  x = column(frame.lines[row], text) + 2
  tmux('send-keys', '-l', '-t', target, "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# The NMK settings table shows the project rows (K with its own effort) and the
# per-role global defaults, and its [Cancel] button closes it unsaved.
def settings_table_renders
  target = 'nmk:0.0'
  click = lambda do |text|
    line, y = until_true("visible #{text}") do
      screen(target).lines.each_with_index.find { |row, _| row.include?(text) }
    end
    x = line.index(text) + text.length / 2 + 1
    tmux('send-keys', '-l', '-t', target, "\e[<0;#{x};#{y + 1}M\e[<0;#{x};#{y + 1}m")
  end
  click.call('NMK Settings')
  table = until_true('settings table') do
    screen = screen(target)
    screen if screen.include?('Shared Codex provider') && screen.include?('[Cancel]')
  end
  rows = table.lines
  abort "project K row lacks its effort: #{table}" unless rows.any? { |l| l.match?(/\bK\s+D ▾\s+D\s+medium ▾/) }
  %w[N M].each do |role|
    abort "global #{role} defaults: #{table}" unless rows.any? { |l| l.match?(/\b#{role}\s+gpt-6\.2-astra\s+xhigh ▾\s+claude-opus-5-5\s+high ▾/) }
  end
  abort "global K defaults: #{table}" unless rows.any? { |l| l.match?(/\bK\s+gpt-6\.2-sol\s+high ▾\s+claude-opus-5-5\s+high ▾/) }
  click.call('[Cancel]')
  until_true('Cancel did not close the table') { !screen(target).include?('Shared Codex provider') }
end

# Read the private ledger. Example: registry['changes']['c1'].
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# The root repository's lane on main in the ledger (the old `trunk` and `integration`).
# Example: lane['head'] -> "1b42…"; lane['trial'] -> the trial worktree record or nil.
def lane(branch = 'main')
  (registry['lanes'] || []).find { |item| item['key'] == {'repo' => '', 'branch' => branch} } || {}
end

# Fixture-recorded scope of a running agent. Example: identity('m1') -> its env.
def identity(id)
  path = File.join(@log, Digest::SHA256.hexdigest(id) + '.json')
  until_true("provider #{id} did not start") { JSON.parse(File.read(path)) if File.size?(path) }
end

# A file in a checkout gsdv updates (a landing, a spec edit), '' while git has it unlinked
# between removing and writing it. Example: checkout_text(File.join(@workspace, 'f.txt')) -> "user f\n".
def checkout_text(path)
  File.read(path)
rescue Errno::ENOENT
  ''
end

# Fixture file prefix of an agent. Example: prefix('m1') + '.run'.
def prefix(id)
  File.join(@log, Digest::SHA256.hexdigest(id))
end

# Journal rows of this workspace. Example: journal.select { |row| row['ev'] == 'stop' }.
# The workspace's NMK folder of the current round's store, found once its journal exists.
# Example: nmk_dir -> ".../store/nmk/3f2a…".
def nmk_dir
  @nmk_dir ||= until_true('journal folder missing') do
    Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).map { |f| File.dirname(f) }.first
  end
end

def journal
  path = File.join(nmk_dir, 'events.jsonl')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Digests an agent received, one per provider handoff.
def digests(id)
  path = File.join(@log, Digest::SHA256.hexdigest(id) + '.messages')
  File.file?(path) ? File.readlines(path).map { |line| JSON.parse(line) } : []
end

# Wait for a digest containing text. Example: received('k1', 'recovery for k1').
def received(id, text, seconds = 30)
  until_true("#{id} never received #{text.inspect}; got #{digests(id).inspect}", seconds) do
    digests(id).find { |digest| digest.include?(text) }
  end
end

# Run `gsdv nmk` as an agent. Example: cli(m1, 'show').
def cli(scope, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  abort "nmk #{args.join(' ')} as #{env['GSDV_AGENT_ID']} via #{env['GSDV_HOOK_ENDPOINT']}: #{err}" unless status.success?
  JSON.parse(out)
end

# Expect a rejection. Example: rejected(k1, 'tell goes', 'tell', 'm1', 'hi').
def rejected(scope, reason, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  _, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
  abort "#{args.join(' ')}: expected #{reason.inspect}, got #{err.inspect}" unless !status.success? && err.include?(reason)
end

# Assert that an agent was not woken during a short window. Example: quiet('m1') { ... }.
def quiet(id, seconds = 2.5)
  before = digests(id).size
  yield
  sleep seconds
  abort "#{id} was woken: #{digests(id).drop(before).inspect}" unless digests(id).size == before
end

# Make an agent leave a detached `nohup sleep` behind and return its PID. Example: detached_child('k2').
def detached_child(id)
  prefix = File.join(@log, Digest::SHA256.hexdigest(id))
  File.delete(prefix + '.child') if File.exist?(prefix + '.child')
  File.write(prefix + '.spawn', '')
  pid = until_true("#{id} did not spawn its runner") { File.size?(prefix + '.child') && File.read(prefix + '.child').to_i }
  abort "#{id} runner #{pid} is not running" unless alive?(pid)
  @children.concat(E2eCleanup.claim([pid]))
  pid
end

# Check a process without signalling it. Example: alive?(812) -> true.
def alive?(pid)
  Process.kill(0, pid)
  true
rescue Errno::ESRCH, Errno::EPERM
  false
end

# A menu asked for "Start agent" that offers "Stop agent": gsdv already started this N to
# prepare its pending items. Example: prepared_menu?('Start agent', "… Stop agent …") -> true.
def prepared_menu?(item, text)
  item == 'Start agent' && text.include?('Quick actions') && text.include?('Stop agent')
end

# The user opens an N gsdv already started to prepare: close the menu, click its `>_` (which
# ends the prepare mode: the user is here) and go back to the tree. Example: open_prepared('Mouse').
def open_prepared(label)
  tmux('send-keys', '-t', 'nmk:0.0', 'Escape')
  until_true('quick actions did not close') { !screen('nmk:0.0').include?('Quick actions') }
  tree = /#{Regexp.escape(label)}[^│]*>_/
  frame = until_true("no >_ for #{label}") { text = screen('nmk:0.0'); text if text.match?(tree) }
  row = frame.lines.index { |line| line.match?(tree) }
  line = frame.lines[row]
  x = column(line, line[line.index('>_', line.index(label))..]) + 1
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
  until_true("#{label} terminal did not open") { screen('nmk:0.0').include?('[F7 Back]') }
  tmux('send-keys', '-t', 'nmk:0.0', 'F7')
  until_true("#{label} terminal did not close") { !screen('nmk:0.0').include?('[F7 Back]') }
end

# Right-click a visible label and pick a menu item. Example: node_menu('Keyboard', 'Pause workspace').
def node_menu(label, item)
  screen = until_true("missing #{label}") { text = screen('nmk:0.0'); text if text.include?(label) }
  # Prefer the tree row (label then its >_ button) over an open terminal's title.
  tree = /#{Regexp.escape(label)} >_/
  row = screen.lines.index { |line| line.match?(tree) } || screen.lines.index { |line| line.include?(label) }
  x = screen.lines[row].index(label) + 2
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<2;#{x};#{row + 1}M\e[<2;#{x};#{row + 1}m")
  # A stopped agent's terminal already reads "Agent is stopped. Right-click → Start agent"
  # (O-52); the menu entry is the occurrence that does not follow "→ ".
  entry = /(?<!→ )#{Regexp.escape(item)}/
  menu = until_true("menu lacks #{item}") do
    text = screen('nmk:0.0')
    text if text.match?(entry) || prepared_menu?(item, text)
  end
  return open_prepared(label) unless menu.match?(entry)
  row = menu.lines.index { |line| line.match?(entry) }
  x = menu.lines[row].index(entry) + item.length / 2 + 1
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
end

# Type a user instruction in a particular N's actual terminal before submit.
def user_submit_turn(label, id, reply_tab: false, prompt: 'Submit the change')
  screen = until_true("visible N #{label}") do
    frame = screen('nmk:0.0')
    frame if frame.lines.any? { |line| reply_tab ? reply_tab?(line, label) : line.include?(label) }
  end
  row = screen.lines.index { |line| reply_tab ? reply_tab?(line, label) : line.include?(label) }
  line = screen.lines[row]
  x = reply_tab ? 2 : line.index(label)
  x = line.index('>_', x) || x unless reply_tab
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x + 1};#{row + 1}M\e[<0;#{x + 1};#{row + 1}m")
  input = prefix(id) + '.stdin'
  prior = File.size?(input).to_i
  tmux('send-keys', '-l', '-t', 'nmk:0.0', prompt)
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true("#{id} did not receive a user prompt") do
    File.size?(input).to_i > prior && File.binread(input).byteslice(prior..).include?((prompt + "\r").b)
  end
end

# The reply-list row of a node: its name, with the ancestors that tell it from same-named Ns
# (`repo / … / node`), or only its end after "…" when cut, then the count.
# The list may sit right of the expanded rail, so every `│` cell is tried.
# Example: reply_tab?("Keyboard          2│…", 'Keyboard') -> true.
def reply_tab?(line, node)
  line.split('│').any? do |cell|
    title = cell.strip.sub(/\s+\d+\z/, '').sub(/\s+(?:waited|已等) .*\z/, '')
    next false if title == cell.strip
    title == node || title.end_with?(" / #{node}") || (title.start_with?('…') && node.end_with?(title.delete_prefix('…')))
  end
end

# Run an N's verdict on a delivery; it takes effect at once (no draft, no `done`).
# Example: act(n, 'accept', 'c3', 1) -> {"accepted" => true, …}.
def act(n, action, change, round, *feedback)
  response = cli(n, action, change, round.to_s, *feedback)
  abort "#{action} did not take effect for #{change}: #{response}" if response['pending']
  response
end

# Wait until gsdv accepted a delivery by itself (journal `auto_accept`) and its N read the line.
# Example: auto_accepted('c4', leaf) -> the journal row.
def auto_accepted(change, n, round = 1)
  row = until_true("#{change} round #{round} was not accepted by gsdv", 60) do
    journal.find { |r| r['ev'] == 'auto_accept' && r['change'] == change && r['round'] == round }
  end
  received(n, "[自动验收] #{change} 第 #{round} 轮", 60)
  row
end

# `result` arguments naming every case of a step with the command gsdv runs for it.
# Example: cmd_cases('k3f9' => 'true') -> ["--case", "k3f9", "--cmd", "true"].
def cmd_cases(commands)
  commands.flat_map { |id, command| ['--case', id, '--cmd', command] }
end

# A shell loop that waits while `path` exists, so a `--cmd` run stays in flight.
# Example: wait_while('/tmp/x/hold') -> "while [ -e '/tmp/x/hold' ]; do sleep 0.05; done".
def wait_while(path)
  "while [ -e '#{path}' ]; do sleep 0.05; done"
end

# Worktree folders on disk right now. Example: ["k1", "k2", "k3"].
def tree_dirs
  Dir.children(File.join(nmk_dir, 'worktrees')).sort
end

# Run git in a directory as the user would, with the test HOME's global config.
# Example: git(@workspace, 'status').
def git(dir, *args)
  out, err, status = Open3.capture3({ 'HOME' => @home }, 'git', '-c', 'user.name=t', '-c', 'user.email=t@t', *args, chdir: dir)
  abort "git #{args.join(' ')}: #{err}" unless status.success?
  out
end

# Stage exact fixture bytes even when global attributes normalize text.
def stage_exact(dir, *paths)
  paths.each do |path|
    blob = git(dir, 'hash-object', '-w', '--no-filters', '--', path).strip
    git(dir, 'update-index', '--add', '--cacheinfo', "100644,#{blob},#{path}")
  end
end

# Compare files byte for byte. Example: same_bytes!(k1_tree, @workspace, %w[win.bat], 'k1').
def same_bytes!(dir, reference, names, what)
  names.each do |name|
    want = File.binread(File.join(reference, name))
    got = File.binread(File.join(dir, name))
    abort "#{what}: #{name} is #{got.inspect}, expected #{want.inspect}" unless got == want
  end
end

# Digests of an agent containing text. Example: count('k1', 'recovery') -> 2.
def count(id, text)
  digests(id).count { |digest| digest.include?(text) }
end

# Keep an agent in one long turn and wait until gsdv saw it start. Example: long_turn(leaf, 3).
def long_turn(id, seconds)
  File.delete(prefix(id) + '.busy-done') if File.exist?(prefix(id) + '.busy-done')
  rows = journal.size
  publish_trigger(prefix(id) + '.busy', seconds.to_s)
  until_true("#{id} never became busy") { journal.drop(rows).any? { |row| row['ev'] == 'busy' && row['agent'] == id } }
end

# Round 7: a fresh gsdv with two projects of one intent (e2e) and a ledger an older gsdv wrote
# with one N per node. The old step N's open change and question move to the intent's N
# n-i-e2e (journal `n_rehome`), which gets them on opening; development is only for a step and
# its deliveries go to that N; `--node` and `notify` are gone. Runs in the tmux session "nmk",
# which it removes again. With step_starts: its own gsdv (folder rs) with three more steps checks
# the tree's start actions instead (case step-starts).
# Example: round7(tmp, binary) / round7(tmp, binary, step_starts: true).
def round7(tmp, binary, step_starts: false)
  root = File.join(tmp, step_starts ? 'rs' : 'r7')
  @workspace = File.join(root, 'workspace')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  spec = File.join(@workspace, 'gsdv-spec')
  desktop = File.join(spec, 'ps', 'p001.desktop')
  server = File.join(spec, 'ps', 'p002.server')
  FileUtils.mkdir_p([desktop, server, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  # The repository's default (spec) branch is declared in its root.md.
  File.write(spec + '/r001.root.md', "# Requirements\n\n意图：e2e\n")
  File.write(desktop + '/root.md', "# Desktop\n")
  # A `###` checkbox heading in a step body is body text, never a node of its own.
  File.write(desktop + '/t001.task-navigation.md', "# Navigation\n\n## [ ]aaaaaa Keyboard\n\n### [ ]dddddd Nested heading\n\n## [ ]bbbbbb Mouse\n")
  File.write(server + '/root.md', "# Server\n")
  File.write(server + '/t002.task-api.md', "# Api\n\n## [ ]cccccc Login\n")
  doc = desktop + '/t001.task-navigation.md'
  File.open(doc, 'a') { |file| file.write("\n### 需要验证如下\n#### Scroll once case {#d2f2}\n") }
  File.write(doc, File.read(doc).sub("### [ ]dddddd Nested heading", "### 需要验证如下\n#### Shortcut opens case {#k3f9}\n#### Shortcut speed case {#b7q0}\np95 ≤ 300ms.\nLegacy note: the runner is nmk-run.\n\n### [ ]dddddd Nested heading"))
  if step_starts
    File.open(doc, 'a') { |f| f.write("\n## [ ]eeeeee Touch\n\n### 需要验证如下\n#### Touch case {#t1c1}\n\n## [ ]gggggg Swipe\n\n## [x]ffffff Shipped\n") }
  end
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  repo_n = 'n-root-r001'
  # One N per intent: every document here (root.md `意图：e2e`) is n-i-e2e's.
  ni = 'n-i-e2e'
  project_n = "#{repo_n}-p001"
  task_n = "#{project_n}-t001"
  keyboard = "#{task_n}-aaaaaa"
  mouse = "#{task_n}-bbbbbb"
  nested = "#{task_n}-dddddd"
  server_n = "#{repo_n}-p002"
  # The ledger of per-node Ns: the keyboard step's N submitted c1 (pending review, an open and
  # an answered question); an older ledger's project N submitted c2 (accepted) for a step with
  # `--node`, and c3 for the task (not a step).
  pending = [{round: 1, summary: 'Keyboard done', results: {}, status: 'pending'}]
  legacy = ->(node, kind, reviews) { {source_n: project_n, node: node, manager: 'm1', kind: kind, text: "Legacy #{node}", workers: [], results: {}, reviews: reviews} }
  own = {source_n: keyboard, manager: 'm1', kind: 'development', text: 'Keyboard', workers: [], results: {}, reviews: pending}
  nmk = {enabled: false, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}, branches: {repos: {'' => 'main'}},
         changes: {c1: own,
                   c2: legacy.(mouse, 'development', [{round: 1, summary: 'Mouse done', results: {}, status: 'accepted'}]),
                   c3: legacy.(task_n, 'smoke', pending),
                   # An older gsdv projected `###` headings as nodes: c9 and a session of that N
                   # remain in the ledger and are ignored on loading.
                   c9: legacy.(nil, 'development', pending).merge(source_n: nested)},
         decisions: {d1: {source_n: keyboard, manager: 'm1', change_id: 'c1', question: 'Which shortcut opens search?', answer: nil},
                     d2: {source_n: keyboard, manager: 'm1', change_id: 'c1', question: 'Old question', answer: 'Settled'}},
         sessions: {nested => {codex: SecureRandom.uuid}},
         # Role settings: K's Codex and every role's Claude effort is medium.
         models: {roles: [{claude: {effort: 'medium'}}, {claude: {effort: 'medium'}},
                          {codex: {effort: 'medium'}, claude: {effort: 'medium'}}]},
         # The user picked Codex for k1 from its menu; M's dispatch --provider must not win.
         providers: {k1: 'codex'}}
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '160', '-y', '48', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  shown('[Ctrl+Q]')
  tmux('send-keys', '-t', 'nmk:0.0', 'F8')
  # Nothing is journaled until an agent starts; the folder is looked up on first use.
  @nmk_dir = nil

  if step_starts
    touch = "#{task_n}-eeeeee"
    swipe = "#{task_n}-gggggg"
    shipped = "#{task_n}-ffffff"
    request = '[开工] 用户从树上开始了'
    tmux('send-keys', '-t', 'nmk:0.0', 'Home', 'Right', 'Right', 'Right')
    # The tree's Start scheduling asks the step's N (the intent's) to submit it, and starts it.
    rows = journal.size
    node_menu('Mouse', 'Start scheduling')
    asked = received(ni, request)
    abort "Mouse start note #{asked}" unless asked.include?('Mouse（') && !asked.include?('Touch（')
    started = until_true('start_steps not journaled') { journal.drop(rows).find { |row| row['ev'] == 'start_steps' } }
    abort "start_steps row #{started}" unless started['n'] == ni && started['steps'].size == 1
    mn = identity(ni)
    # The user has not typed into the N: its submits take effect at once all the same.
    owned = -> { registry.fetch('changes', {}).count { |_, c| c['source_n'] == ni } }
    before = owned.call
    smoke = cli(mn, 'submit', 'smoke', 'bbbbbb', 'Different request')
    abort "a smoke submit did not take effect: #{smoke}" if smoke['pending'] || !smoke['change_id']
    until_true('the smoke change was not saved') { owned.call == before + 1 }
    change = cli(mn, 'submit', 'development', 'bbbbbb', 'Mouse scrolling').fetch('change_id')
    received('m1', "submit #{change} development")
    until_true('the development change was not saved') { owned.call == before + 2 }
    # `ask-n` is gone: an N asks the user with `ask-user` (one line, choices, its pick).
    rejected(mn, 'ask-user QUESTION', 'ask-n', change, 'Which wheel step?')
    asked = cli(mn, 'ask-user', '滚轮一格滚几行？', '--option', '1', '--option', '3', '--recommend', '3')
    question = until_true('the question was not saved') { registry.dig('decisions', asked.fetch('decision_id')) }
    abort "ask-user #{question}" unless question['kind'] == 'user' && question['options'] == %w[1 3] && question['recommend'] == '3'
    cli(mn, 'withdraw', asked.fetch('decision_id'), '文档里写明了 3 行')
    # `start-steps` is gone: the task menu asks the N once for every unfinished step without an
    # open development change (not Keyboard's c1 nor Mouse's, not the shipped step).
    rejected(mn, 'removed', 'start-steps')
    node_menu('navigation', 'Schedule all unfinished')
    all = until_true('the task start did not reach the N') { digests(ni).find { |d| d.include?(request) && d.include?('Touch（') } }
    abort "task start note #{all}" unless all.include?('Swipe（') && !all.include?('Keyboard（') &&
                                          !all.include?('Mouse（') && !all.include?('Shipped（')
    touch_change = cli(mn, 'submit', 'development', 'eeeeee', 'Touch gestures').fetch('change_id')
    received('m1', "submit #{touch_change} development")
    # The Stop on a step row stops its N; opening a step of a stopped N says so (O-52).
    node_menu('Swipe', 'Stop agent')
    until_true('the N was not stopped') { registry.dig('agent_configs', ni, 'stopped') }
    screen = screen('nmk:0.0')
    row = screen.lines.index { |line| line.include?('Swipe >_') }
    x = screen.lines[row].index('Swipe >_') + 'Swipe '.length + 1
    tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
    shown('Agent is stopped. Right-click → Start agent')
    abort 'the stopped N was started by opening it' if registry.dig('agent_configs', ni, 'stopped') != true
    puts 'PASS O-52: a step row of a stopped N reads "Agent is stopped. Right-click → Start agent"'
    tmux('send-keys', '-t', 'nmk:0.0', 'F7')
    until_true('the stopped pane did not close') { !screen('nmk:0.0').include?('Right-click → Start agent') }
    node_menu('Swipe', 'Start agent')
    until_true('the N did not start again') { registry.dig('agent_configs', ni, 'stopped') != true }
    abort 'a per-step N was started' if [touch, swipe, shipped, keyboard, mouse].any? { |id| File.exist?(prefix(id) + '.json') }
    puts 'PASS step starts: Start scheduling and Schedule all unfinished ask the intent\'s N once ([开工]), skipping open and shipped steps; its submits take effect at once; start-steps is removed'
    tmux('kill-session', '-t', 'nmk')
    return
  end

  # The workspace row lists the intent's N; a step row's Start agent starts it.
  until_true('the workspace row lacks N · e2e') { screen('nmk:0.0').lines.any? { |line| line.include?('◆') && line.include?('N · e2e') } }
  tmux('send-keys', '-t', 'nmk:0.0', 'Home')
  %w[Right Right Right].each { |key| tmux('send-keys', '-t', 'nmk:0.0', key) }
  shown('Keyboard')
  node_menu('Keyboard', 'Start agent')
  n = identity(ni)
  digest = received(ni, 'delivery c1 round 1')
  abort "the N lacks the old step N's open question: #{digest}" unless digest.include?('decision d1') && digest.include?('Which shortcut opens search?')
  moved = journal.select { |row| row['ev'] == 'n_rehome' && row['by'] == 'upgrade' && row['to'] == ni }.map { |row| row['id'] }
  abort "n_rehome rows #{moved}" unless (%w[c1 c3 d1] - moved).empty? && !moved.include?('c2')
  view = cli(n, 'show')
  abort "the N's changes #{view['changes'].keys}" unless view['changes'].keys.sort == %w[c1 c3]
  abort "the N lacks d1: #{view['pending_decisions']}" unless view['pending_decisions'].key?('d1')
  abort "a ### heading became a node: #{view['nodes']}" if view['nodes'].any? { |node| node['id'] == nested }
  abort "nodes #{view['nodes'].map { |node| node['kind'] }}" unless view['nodes'].map { |node| node['kind'] }.sort == %w[project project repo step step step task task]
  abort "the ignored c9 changed: #{registry.dig('changes', 'c9')}" unless registry.dig('changes', 'c9', 'source_n') == nested
  abort "c1 lost its node: #{registry.dig('changes', 'c1')}" unless registry.dig('changes', 'c1', 'node') == keyboard
  puts 'PASS round 7: the old step N\'s open change and question are the intent\'s N\'s (n_rehome), read on opening'

  # Development is only for a step; the delivery returns to the step's N.
  rejected(n, '开发变更只为 step 提交', 'submit', 'development', task_n, 'Task-wide work')
  rejected(n, '开发变更只为 step 提交', 'submit', 'development', project_n, 'Project-wide work')
  rejected(n, 'NODE TEXT', 'submit', 'development', 'For the step', '--node', keyboard)
  rejected(n, 'NODE TEXT', 'submit', 'smoke', 'Walk it without a node')
  # The N's submit takes effect at once, whoever opened the turn.
  submitted = cli(n, 'submit', 'development', 'aaaaaa', 'Keyboard shortcuts')
  change = submitted.fetch('change_id')
  abort "development source #{submitted}" unless submitted['source_n'] == ni
  m1 = identity('m1')
  first = received('m1', "submit #{change} development plan 0 from #{ni}")
  abort "submit digest does not say gsdv picks the K: #{first}" unless first.include?('gsdv picks the K') &&
                                                                       !first.include?('K 画像')
  # Round 9: gsdv picks the K; M cannot name one, and a stale plan leaves no K behind.
  rejected(m1, 'unexpected arguments', 'dispatch', change, 'x', '--plan', '0', '--to', 'k1')
  rejected(m1, 'pass its plan', 'dispatch', change, 'x', '--plan', '7')
  abort "a refused dispatch created a K: #{registry['workers']}" unless registry.fetch('workers', {}).empty?
  worker = cli(m1, 'dispatch', change, 'Implement the shortcuts', '--plan', '0').fetch('worker_id')
  k = identity(worker)
  abort "the user's menu choice for k1 was lost: #{registry['providers']}" unless worker == 'k1' &&
    registry.dig('providers', worker) == 'codex'
  abort "k1 did not launch with its K effort: #{k['argv']}" unless JSON.parse(k['argv']).include?('model_reasoning_effort="medium"')
  abort 'K injected a Cargo directory' if k.key?('CARGO_TARGET_DIR')
  received(worker, 'Implement the shortcuts')
  worktree = registry.dig('worktrees', worker, 'path')
  abort 'the worktree did not check out the change branch' unless git(worktree, 'branch', '--show-current').strip == registry.dig('changes', change, 'branches', worker)
  rejected(k, '--evidence', 'result', change, 'Unverified claim', '--plan', '0', '--evidence', '- [x] fabricated')
  # Every case of the step is named with the command gsdv runs on trunk + the branch: k3f9's
  # waits while `hold` exists and prints what it saw, b7q0's always passes.
  hold = File.join(root, 'hold-gate')
  keyboard_cases = cmd_cases('k3f9' => "#{wait_while(hold)}; test -f keys.txt && echo keys present", 'b7q0' => 'true')
  3.times do |attempt|
    failed = cli(k, 'result', change, "Missing implementation #{attempt + 1}", '--plan', '0', *keyboard_cases)
    abort "failed gate did not run: #{failed}" unless failed['verify'] == 'running'
    until_true("gate failure #{attempt + 1} was not persisted") do
      if attempt < 2
        registry.dig('changes', change, 'verify_failures')&.size == attempt + 1
      else
        digests('m1').any? { |digest| digest.include?("#{change} failed three consecutive --cmd runs") }
      end
    end
  end
  received(worker, "Your result #{change} plan 0 is not recorded: case k3f9 的 --cmd 没有通过")
  abort 'failed gate opened a review' if registry.dig('changes', change, 'reviews')&.any?
  abort 'a failed gate recorded the result' if registry.dig('changes', change, 'results', worker)
  File.write(File.join(worktree, 'keys.txt'), "keys\n")
  rejected(k, 'uncommitted', 'result', change, 'Shortcuts done', '--plan', '0', *keyboard_cases)
  git(worktree, 'add', '--', 'keys.txt')
  git(worktree, 'commit', '-m', 'Implement shortcuts')
  settings_table_renders

  # The gate is in the ledger before it runs: hold its k3f9 command, then check the record, a
  # repeat (duplicate) and another text (refused while the gate is in flight).
  # The user meanwhile has an untracked keys.txt of their own in the repository directory:
  # the landing that follows gsdv's acceptance is held by it (an item in the step N's inbox).
  File.write(File.join(@workspace, 'keys.txt'), "user keys\n")
  File.write(hold, '')
  begin
    result = cli(k, 'result', change, 'Shortcuts done', '--plan', '0', *keyboard_cases)
    abort "gate did not run: #{result}" unless result['verify'] == 'running'
    run = until_true('the gate was not recorded before it ran') do
      verify = registry.dig('changes', change, 'verify')
      verify if verify && verify['state'] == 'running'
    end
    abort "gate record #{run}" unless run['purpose'] == 'gate' && run['worker'] == worker && run['text'] == 'Shortcuts done' &&
                                   run['head'] == git(worktree, 'rev-parse', 'HEAD').strip &&
                                   run.dig('verified', 'cases').keys.sort == %w[b7q0 k3f9]
    repeat = cli(k, 'result', change, 'Shortcuts done', '--plan', '0', *keyboard_cases)
    abort "a repeated result was not a duplicate: #{repeat}" unless repeat['duplicate']
    rejected(k, 'still running', 'result', change, 'Shortcuts done differently', '--plan', '0', *keyboard_cases)
    # Each run has a checkout of its own (no run-slot pool), removed when the run is over.
    run_dirs = -> { Dir.glob(File.join(File.dirname(@store), 'nmk', '*', 'runs', '*', 'r*')).reject { |d| d.end_with?('.tmp') } }
    until_true('the running gate has no checkout of its own') { !run_dirs.call.empty? }
  ensure
    FileUtils.rm_f(hold)
  end
  # Every case passed: gsdv accepts the delivery itself; the step N reads one line, no verdict.
  auto_accepted(change, ni)
  until_true('a --cmd checkout outlived its run') { run_dirs.call.empty? }
  abort 'the N was asked to judge the delivery' if digests(ni).any? { |d| d.include?("delivery #{change} round 1") }
  verified = registry.dig('changes', change, 'deliveries', worker, 'verified') || {}
  abort "delivery proofs #{verified}" unless verified['cases'] == {'k3f9' => {'cmd' => keyboard_cases[3]}, 'b7q0' => {'cmd' => 'true'}} &&
                                            verified['tree'].to_s.match?(/\A\h{40}\z/)
  land_hold = until_true("the landing of #{change} was not held by the user's keys.txt") do
    registry.dig('changes', change, 'blocks')&.find { |block| block['action'] == 'land' }
  end
  abort "land hold reason #{land_hold}" unless land_hold['reason'].include?('keys.txt')
  received(ni, "#{change} 合入被挡：")
  abort "the user's keys.txt was overwritten" unless File.read(File.join(@workspace, 'keys.txt')) == "user keys\n"
  # Three failed gates and the passed one: each kept its case logs; only the pass saw keys.txt.
  verdicts = journal.select { |row| row['ev'] == 'verify' && row['change'] == change && row.key?('verdict') }
  abort "gate verdicts #{verdicts}" unless verdicts.map { |row| [row['purpose'], row['verdict']] } == [%w[gate failed]] * 3 + [%w[gate passed]] &&
                                          verdicts.first(3).all? { |row| row['case'] == 'k3f9' }
  logs = Dir.glob(File.join(nmk_dir, 'evidence', change, '*', 'k3f9.log')).map { |file| File.read(file) }
  abort "k3f9 logs #{logs}" unless logs.size == 4 && logs.count("keys present\n") == 1
  user_submit_turn('navigation', ni)
  smoke = cli(n, 'submit', 'smoke', task_n, 'Walk the navigation flow')
  abort "task smoke #{smoke}" unless smoke['source_n'] == ni
  # Smoke is still dispatched by gsdv itself, without an M turn or a portrait.
  abort "smoke was not dispatched directly: #{smoke}" unless smoke['worker_id']
  abort 'smoke reached M' if digests('m1').any? { |d| d.include?("submit #{smoke['change_id']}") }
  until_true('task smoke not saved') { registry.dig('changes', smoke.fetch('change_id'), 'target') == task_n || registry.dig('changes', smoke.fetch('change_id'), 'node') == task_n }
  puts 'PASS round 7: development only for a step, accepted for its N by gsdv; its held landing is in its inbox; --node is refused'

  # Round 8: while working on the keyboard change, M finds a defect in the mouse step. It
  # reports it to the mouse step's N (the intent's N) instead of fixing it inside the change.
  rows = journal.size
  defect = 'Wheel scrolls twice per notch; repro: scroll the list once; impact: keyboard e2e flakes'
  rejected(n, 'only a manager may report', 'report', change, 'bbbbbb', defect)
  rejected(m1, 'is the step of', 'report', change, 'aaaaaa', defect)
  rejected(m1, 'no node p001', 'report', change, 'p001', defect)
  reported = cli(m1, 'report', change, 'bbbbbb', defect)
  report_id = reported.fetch('decision_id')
  abort "report #{reported}" unless reported['source_n'] == ni
  again = cli(m1, 'report', change, mouse, defect)
  abort "repeated report #{again}" unless again['duplicate'] && again['decision_id'] == report_id
  saved = until_true('report not saved') { registry.dig('decisions', report_id) }
  abort "saved report #{saved}" unless saved['kind'] == 'report' && saved['answerer'] == ni &&
                                        saved['change_id'] == change && saved['manager'] == 'm1' && saved['answer'].nil? &&
                                        saved['question'].start_with?('关于 ') && saved['question'].include?('Mouse')
  abort "the change took on the fix: #{registry.dig('changes', change, 'workers')}" unless registry.dig('changes', change, 'workers') == [worker]
  row = until_true('report not journaled') { journal.drop(rows).find { |r| r['ev'] == 'report' } }
  abort "report row #{row}" unless row['agent'] == 'm1' && row['decision'] == report_id && row['node'] == mouse && row['n'] == ni && row['change'] == change
  puts 'PASS round 8: M reports a defect in another step to its intent\'s N by step ID; duplicates and wrong targets are refused'
  rejected(n, 'removed', 'notify', 'Project root: shortcuts move to the settings page')
  puts 'PASS round 7: notify is removed'

  # Round 8: the N gets the report once, decides on a fix and answers; the answer returns to M,
  # and the fix is the mouse step's change.
  first = received(ni, "report #{report_id} from m1")
  abort "report digest #{first}" unless first.include?(defect) && first.include?("while working on #{change}") &&
                                         first.include?("#{change} will not carry the fix")
  abort "pending report #{cli(n, 'show')['pending_decisions']}" unless cli(n, 'show').dig('pending_decisions', report_id, 'kind') == 'report'
  fix = cli(n, 'submit', 'development', 'bbbbbb', 'Fix the double wheel scroll').fetch('change_id')
  fixes = [fix] + 6.times.map { |i| cli(n, 'submit', 'development', 'bbbbbb', "Mouse fix #{i + 2}").fetch('change_id') }
  answered = cli(n, 'answer', report_id, "Fix submitted as #{fix}")
  abort "the answer did not take effect: #{answered}" unless answered['answered']
  until_true('the answer was not saved') { registry.dig('decisions', report_id, 'answer') == "Fix submitted as #{fix}" }
  answer = received('m1', "answer #{report_id} about #{change} from #{ni}")
  abort "answer to M #{answer}" unless answer.include?(defect) && answer.include?("Fix submitted as #{fix}")
  abort "fix #{registry.dig('changes', fix)}" unless registry.dig('changes', fix, 'source_n') == ni && registry.dig('changes', fix, 'node') == mouse
  sleep 1
  abort 'the report was delivered twice' unless count(ni, "report #{report_id}") == 1
  puts 'PASS round 8: the N gets the report once, submits the mouse step\'s fix and the answer reaches M'

  # Round 9: gsdv picks the K. Seven mouse fixes go to seven Ks (k1, free after its keyboard
  # change was accepted, then new ones), none queued behind another's work; a follow-up submit
  # reaches M without a portrait; dispatching a fix again keeps its K and branch.
  FileUtils.mkdir_p(File.join(@workspace, 'src', 'keys'))
  File.write(File.join(@workspace, 'src', 'keys', 'map.rs'), "// keys\n")
  File.write(desktop + '/t001.task-navigation.md',
             "# Navigation\n\n## [ ]aaaaaa Keyboard\n\nKey handling lives in `src/keys/`.\n\n### 需要验证如下\n#### Shortcut opens case {#k3f9}\n#### Shortcut speed case {#b7q0}\np95 ≤ 300ms.\n\n### [ ]dddddd Nested heading\n\n## [ ]bbbbbb Mouse\n")
  fix_replies = fixes.map { |id| cli(m1, 'dispatch', id, "Implement #{id}", '--plan', '0') }
  fix_workers = fix_replies.map { |reply| reply['worker_id'] }
  abort "fix Ks #{fix_replies}" unless fix_workers.uniq.size == fixes.size && fix_replies.none? { |r| r['queued_behind'] }
  followup = cli(n, 'submit', 'development', 'aaaaaa', 'Keyboard follow-up').fetch('change_id')
  digest = received('m1', "submit #{followup} development plan 0")
  abort "follow-up submit: #{digest}" unless digest.include?('gsdv picks the K') && !digest.include?('K 画像')
  rejected(m1, 'gsdv nmk show [CHANGE]', 'show', '--workers', followup)
  cli(m1, 'dispatch', followup, 'Follow-up on the keyboard work', '--plan', '0')
  fix_branch = registry.dig('changes', fix, 'branches').to_h.values.first
  holder = registry.dig('changes', fix, 'workers')
  again = cli(m1, 'dispatch', fix, 'Continue the mouse fix', '--plan', '0')
  abort "redispatch moved the fix: #{again} (held by #{holder})" unless fix_branch && again['branch'] == fix_branch &&
                                                                       [again['worker_id']] == holder
  puts 'PASS round 9: gsdv picks the K (no --to / --new, no portrait); a redispatch keeps its K and branch'

  _, _, landed_early = Open3.capture3('git', '-C', @workspace, 'cat-file', '-e', 'main:keys.txt')
  abort 'the held landing reached trunk' if landed_early.success?
  git(@workspace, 'add', '--', 'gsdv-spec', 'src')
  git(@workspace, 'commit', '-m', 'Advance trunk after gate')
  File.write(File.join(@workspace, "notes.txt"), "staged user notes\n")
  git(@workspace, 'add', '--', 'notes.txt')
  # The user's keys.txt is gone; the N continues the held landing. The trunk moved in code
  # meanwhile, so the landing re-runs the --cmd cases (purpose land) on the new candidate; its
  # k3f9 command waits on the hold, so the Step column shows the recheck.
  File.delete(File.join(@workspace, 'keys.txt'))
  before = git(@workspace, 'rev-parse', 'HEAD').strip
  File.write(hold, '')
  advances = journal.count { |row| row['ev'] == 'trunk_advance' && row['change'] == change }
  cli(n, 'continue', change)
  begin
    # Show the Step column in the running terminal while the landing run is in flight.
    tmux('send-keys', '-t', 'nmk:0.0', 'Home', 'Right', 'Right', 'Right')
    until_true('Step landing badge') { screen('nmk:0.0').lines.any? { |row| row.include?('Keyb') && row.match?(/Merge recheck|⟳/) } }
    abort 'the landing run advanced the checkout' if File.exist?(File.join(@workspace, 'keys.txt'))
  ensure
    FileUtils.rm_f(hold)
  end
  until_true('accepted change was not squashed') do
    git(@workspace, 'log', '-1', '--format=%s').start_with?("spec(aaaaaa):")
  end
  commits = git(@workspace, 'log', '--format=%s', "#{before}..HEAD").lines
  abort "expected a squash and a checkbox commit: #{commits}" unless commits.length == 2 && commits.last.start_with?("#{change} ")
  # Squash and check-off moved the trunk in one advance (one CAS). The journal is written
  # after the ref moves, so wait for its line.
  head = git(@workspace, 'rev-parse', 'HEAD').strip
  landed = until_true('the landing journaled no trunk advance') do
    rows = journal.select { |row| row['ev'] == 'trunk_advance' && row['change'] == change }
    rows if rows.size > advances
  end
  abort "expected one trunk advance: #{landed}" unless landed.size == advances + 1 && landed.last['new'] == head
  until_true("the landed change kept its block items: #{registry.dig('changes', change, 'blocks')}") { registry.dig('changes', change, 'blocks').to_a.empty? }
  abort 'the landing reset nothing' unless registry.dig('changes', change, 'verify_failures').to_a.empty?
  abort 'accepted step was not checked' unless File.read(doc).include?('## [x]aaaaaa Keyboard')
  abort 'squash used the wrong git identity' unless git(@workspace, 'log', '-1', '--format=%ae').strip == 'nmk@example.test'
  abort 'an unrelated staged file was lost' unless git(@workspace, 'diff', '--cached', '--name-only').split == ['notes.txt']
  abort 'the delivered file did not land' unless File.read(File.join(@workspace, 'keys.txt')) == "keys\n"
  until_true('landing badge did not clear') { screen('nmk:0.0').lines.none? { |row| row.include?('Keyb') && row.match?(/Merge recheck|⟳/) } }
  git(@workspace, 'restore', '--staged', '--', 'notes.txt')
  File.delete(File.join(@workspace, 'notes.txt'))
  land_run = journal.find { |row| row['ev'] == 'verify' && row['change'] == change && row['purpose'] == 'land' && row['verdict'] == 'passed' }
  abort 'moving trunk bypassed the landing --cmd run' unless land_run

  old_fragment = File.join(root, 'old.md')
  new_fragment = File.join(root, 'new.md')
  File.write(old_fragment, 'Shortcut opens case')
  # A plain `## ` heading is step text now; a step heading is a node boundary and stays refused.
  File.write(new_fragment, "Shortcut opens case\n## [ ]eeeeee Background")
  rejected(n, 'node boundary', 'spec', 'edit', 'aaaaaa', '--old-file', old_fragment, '--new-file', new_fragment)
  File.write(new_fragment, "Shortcut opens case (see #{change}.)")
  rejected(n, 'ledger ID', 'spec', 'edit', 'aaaaaa', '--old-file', old_fragment, '--new-file', new_fragment)
  File.write(new_fragment, 'Shortcut and menu open case')
  edited = cli(n, 'spec', 'edit', 'aaaaaa', '--old-file', old_fragment, '--new-file', new_fragment)
  abort "spec edit did not uncheck an affected case: #{edited}" unless edited['unticked'] &&
    File.read(doc).include?('## [ ]aaaaaa Keyboard') && File.read(doc).include?('Shortcut and menu open case {#k3f9}')
  former = '#### Shortcut and menu open case {#k3f9}'
  latest = '#### Direct unapproved case {#k3f9}'
  edit = prefix(ni) + '.audit-edit'
  # N's documents live in its repository's spec checkout (G1=a); the audit looks there.
  spec_doc = until_true('spec checkout of the task missing') do
    Dir.glob(File.join(nmk_dir, 'spec', '*', 'gsdv-spec', 'ps', 'p001.desktop', 't001.task-navigation.md')).first
  end
  until_true('spec checkout did not follow the spec edit') { checkout_text(spec_doc).include?(former) }
  rows = journal.size
  publish_trigger(edit, {path: spec_doc, old: former, new: latest}.to_json)
  until_true('an attributed direct spec edit was not restored') do
    journal.drop(rows).any? { |row| row['ev'] == 'audit' && row['agent'] == ni && row['restored']&.any? }
  end
  abort 'the required text was not restored' unless File.read(spec_doc).include?(former)
  rows = journal.size
  File.write(edit, {path: spec_doc, old: former, new: latest, external: "\nUser changed the same document\n"}.to_json)
  until_true('an ambiguous edit was not reported') do
    journal.drop(rows).any? { |row| row['ev'] == 'audit' && row['agent'] == ni && row['observed']&.any? }
  end
  abort 'the user edit was reverted' unless File.read(spec_doc).include?('User changed the same document')
  File.write(spec_doc, git(@workspace, 'show', 'HEAD:gsdv-spec/ps/p001.desktop/t001.task-navigation.md'))
  puts 'PASS git-native dispatch, commit-required delivery, squash and staged edit preservation'

  # An old-style `--node` change of a per-node N added to the store is the intent N's once loaded.
  tmux('respawn-pane', '-k', '-t', 'nmk:0.0', '-c', @workspace, 'exec sleep 600')
  sleep 1.5
  data = JSON.parse(File.read(@store))
  data['workspaces'][0]['nmk']['changes']['c90'] = legacy.(mouse, 'development', pending)
  data['workspaces'][0]['nmk']['changes']['c2']['landed_at'] = ((Time.now.to_f - 8 * 24 * 60 * 60) * 1000).to_i
  expired_dir = File.join(nmk_dir, 'evidence', 'c2', 'expired')
  live_dir = File.join(nmk_dir, 'evidence', followup, 'live')
  FileUtils.mkdir_p([expired_dir, live_dir])
  File.write(File.join(expired_dir, 'meta.json'), '{}')
  File.write(File.join(live_dir, 'meta.json'), '{}')
  File.write(@store, JSON.generate(data))
  tmux('respawn-pane', '-k', '-t', 'nmk:0.0', '-c', @workspace, "exec #{command}")
  shown('[Ctrl+Q]')
  # The restarted gsdv projected the workflow (c90 is the N's inbox, not a user question).
  until_true('restarted gsdv did not load the workflow') { screen('nmk:0.0').include?('desktop') }
  until_true("the old --node change did not move: #{registry.dig('changes', 'c90')}") do
    registry.dig('changes', 'c90', 'source_n') == ni && registry.dig('changes', 'c90', 'node') == mouse
  end
  until_true('expired evidence was not pruned') { !File.exist?(expired_dir) }
  abort 'evidence for an open change was pruned' unless File.exist?(live_dir)
  puts 'PASS round 7: an old --node change is the intent N\'s, its node kept; expired evidence is pruned'
  tmux('kill-session', '-t', 'nmk')
end

# Round blocks: a separate gsdv whose ledger starts with accepted changes in the land queue,
# a `--cmd` gate recorded as running and an M hold from an older store. The landing `--cmd` run
# of the queue head waits on a hold file, so the next change waits (strict FIFO); its command
# then fails, the accepted round goes back to its K (signed by gsdv) and the changes behind it
# land: a smoke change, a development change whose candidate changed in code (its `--cmd` cases
# run again, squash and check-off in one advance), one whose candidate changed only in another
# step's document (no run), one refused by an uncommitted edit (a block item) and one whose
# step document is edited (lands without its check-off). The gate runs again after the
# restart, records its result and gsdv accepts it. No timer looks at the shared checkout: a
# user commit stays unseen until a continue. The held items are their Ns' inbox, not the user's
# list (no rail count, no reply row; the Progress tab shows them); the N's `continue` redoes an
# action once (still held: same item, new reason), M's hold is released and its K told.
# Example: round_blocks(tmp, binary) in the tmux session "blocks".
def round_blocks(tmp, binary)
  root = File.join(tmp, 'b')
  @workspace = File.join(root, 'ws')
  other = File.join(root, 'other')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  hold = File.join(root, 'hold-runs')
  bin = File.join(root, 'bin')
  desktop = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  FileUtils.mkdir_p([desktop, other, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  step = ->(id, title) { "## [ ]#{id} #{title}\n\n### 需要验证如下\n#### #{title} works case {##{id[0, 1]}001}\n\n" }
  File.write(File.join(@workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n\n意图：e2e\n")
  File.write(File.join(desktop, 'root.md'), "# Desktop\n")
  t001 = File.join(desktop, 't001.task-first.md')
  t002 = File.join(desktop, 't002.task-second.md')
  t003 = File.join(desktop, 't003.task-third.md')
  File.write(t001, "# First\n\n" + step.('aaaaaa', 'Alpha') + step.('bbbbbb', 'Beta') + "## [ ]cccccc Gamma\n\n" +
                   step.('gggggg', 'Gate') + step.('hhhhhh', 'Hotel'))
  File.write(t002, "# Second\n\n" + step.('dddddd', 'Delta') + step.('eeeeee', 'Echo'))
  File.write(t003, "# Third\n\n" + step.('ffffff', 'Foxtrot'))
  # The landing run of c1 and the resumed gate of c7 wait while the hold file exists.
  wait = wait_while(hold)
  %w[e.txt e2.txt].each { |name| File.write(File.join(@workspace, name), "base\n") }
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  base = git(@workspace, 'rev-parse', 'HEAD').strip
  branch = lambda do |name, files|
    git(@workspace, 'switch', '-q', '-c', name, 'main')
    files.each { |path, text| File.write(File.join(@workspace, path), text) }
    git(@workspace, 'add', '-A')
    git(@workspace, 'commit', '-q', '-m', name)
    head = git(@workspace, 'rev-parse', 'HEAD').strip
    git(@workspace, 'switch', '-q', 'main')
    head
  end
  files = {
    'c1' => {'a.txt' => "alpha\n"},
    'c2' => {'b.txt' => "beta\n"},
    'c3' => {'c.txt' => "gamma\n"},
    'c4' => {'d.txt' => "delta\n"},
    'c5' => {'e.txt' => "echo\n", 'e2.txt' => "echo two\n"},
    'c6' => {'f.txt' => "foxtrot\n"},
    'c7' => {'g.txt' => "gate\n"},
  }
  heads = files.to_h { |id, paths| [id, branch.("nmk/#{id}", paths)] }
  # c4 passed its --cmd gate on a trunk that had c2 and c3 but not c3's check-off: at landing
  # the candidate differs only in t001 (another step's document), so its run is skipped.
  tested = branch.('scratch', files['c2'].merge(files['c3'], files['c4']))
  tested_tree = git(@workspace, 'rev-parse', "#{tested}^{tree}").strip
  git(@workspace, 'branch', '-D', 'scratch')
  task = 'n-root-r001-p001-t001'
  second = 'n-root-r001-p001-t002'
  third = 'n-root-r001-p001-t003'
  # `verified`: the delivery's proofs. c1 and c3 passed their gates on no recorded tree, so
  # their --cmd cases run again at landing; c5 and c6 have none (no --cmd: they land directly).
  accepted = lambda do |id, source, kind, verified = nil|
    {source_n: source, manager: 'm1', kind: kind, text: "#{id} work", workers: ['k1'],
     dispatch_rounds: {k1: 0}, results: {k1: 'done'}, branches: {k1: "nmk/#{id}"},
     merges: {k1: {integrated: {files: files.fetch(id).keys}}},
     deliveries: {k1: {plan: 0, branch: "nmk/#{id}", head: heads.fetch(id), verified: verified}.compact},
     reviews: [{round: 1, summary: 'done', results: {k1: 'done'}, status: 'accepted'}]}
  end
  # The command of c7's gate; a repeated result names it again.
  c7_cmd = "#{wait}; test -f g.txt"
  changes = {
    # c1's command fails on the landing candidate (once the hold is gone).
    c1: accepted.('c1', "#{task}-aaaaaa", 'development', {cases: {a001: {cmd: "#{wait}; echo alpha breaks on this trunk; exit 4"}}}),
    c2: accepted.('c2', "#{task}-cccccc", 'smoke'),
    c3: accepted.('c3', "#{task}-bbbbbb", 'development', {cases: {b001: {cmd: 'test -f c.txt'}}}).merge(verify_failures: ['an older failure']),
    c4: accepted.('c4', "#{second}-dddddd", 'development', {tree: tested_tree, cases: {d001: {cmd: 'test -f d.txt'}}}),
    c5: accepted.('c5', "#{second}-eeeeee", 'development'),
    c6: accepted.('c6', "#{third}-ffffff", 'development'),
    # A gate recorded as running when gsdv stopped: it runs again from the start.
    c7: {source_n: "#{task}-gggggg", manager: 'm1', kind: 'development', text: 'c7 work', workers: ['k2'],
         dispatch_rounds: {k2: 0}, dispatch_seq: {k2: 1}, results: {}, branches: {k2: 'nmk/c7'},
         verify_failures: ['an earlier gate failure'],
         verify: {purpose: 'gate', worker: 'k2', plan: 0, head: heads.fetch('c7'), branch: 'nmk/c7', text: 'Gate ready',
                  verified: {cases: {g001: {cmd: c7_cmd}}}, state: 'running', attempt: 7}},
    # M's hold on k3's work until c1 lands: a block item its N continues.
    c8: {source_n: "#{task}-hhhhhh", manager: 'm1', kind: 'development', text: 'c8 work', workers: ['k3'],
         dispatch_rounds: {k3: 0}, dispatch_seq: {k3: 2}, results: {},
         blocks: [{id: 8, action: {work: {agent: 'k3'}}, reason: 'waits for c1', since: 0}]},
  }
  # Every change was cut from the root repository's main lane.
  main_lane = {repo: '', branch: 'main'}
  changes.each_value { |change| change[:base] = main_lane }
  nmk = {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}, branches: {repos: {'' => 'main'}},
         workers: {k1: {manager: 'm1', label: 'K1'}, k2: {manager: 'm1', label: 'K2'}, k3: {manager: 'm1', label: 'K3'}},
         changes: changes, lanes: [{key: main_lane, head: base}], land_queue: %w[c1 c2 c3 c4 c5 c6]}
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk},
                                   {path: other, agent_kind: 'codex'}]}.to_json)
  # The user's uncommitted edits: c5's e.txt, and c6's step document.
  File.write(File.join(@workspace, 'e.txt'), "user edit\n")
  File.write(t003, File.read(t003) + "User note on Foxtrot.\n")
  File.write(hold, '')
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  @nmk_dir = until_true('journal folder missing') do
    Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).map { |f| File.dirname(f) }.first
  end
  landed = ->(id) { registry.dig('changes', id, 'landed_at') }

  # The step N of a held change continues it at once (gsdv started it to work its inbox),
  # e.g. continue_held.("n-i-e2e", 'c5').
  continue_held = ->(n, change) { cli(identity(n), 'continue', change) }
  verify_rows = ->(id) { journal.select { |row| row['ev'] == 'verify' && row['change'] == id } }

  # The recorded gate starts again (a new attempt); the queue head's landing run starts and
  # the change behind it waits for it.
  until_true('the recorded gate did not run again') { verify_rows.('c7').any? { |row| row['state'] == 'running' && row['attempt'] != 7 } }
  until_true('the queue head landing run did not start') { verify_rows.('c1').any? { |row| row['state'] == 'running' && row['purpose'] == 'land' } }
  # While the gate is in flight, the same result is a duplicate and another text waits (G7).
  k2 = identity('k2')
  repeat = cli(k2, 'result', 'c7', 'Gate ready', '--plan', '0', *cmd_cases('g001' => c7_cmd))
  abort "a repeated result was not a duplicate: #{repeat}" unless repeat['duplicate']
  rejected(k2, 'still running', 'result', 'c7', 'Gate ready, said differently', '--plan', '0', *cmd_cases('g001' => c7_cmd))
  abort 'a repeated result started another gate' unless verify_rows.('c7').count { |row| row['state'] == 'running' } == 1
  sleep 1.5
  abort 'c2 landed while the queue head was in its landing run' if landed.('c2') || File.exist?(File.join(@workspace, 'b.txt'))
  File.delete(hold)

  # c1's command fails on its landing candidate: the accepted round goes back to k1 (signed by
  # gsdv); the rest of the queue lands behind it.
  failed = until_true('the landing run of c1 did not fail') { verify_rows.('c1').find { |row| row.key?('verdict') } }
  abort "c1 landing verdict #{failed}" unless failed['purpose'] == 'land' && failed['verdict'] == 'failed' && failed['case'] == 'a001'
  until_true('the failed landing did not return c1') { registry.dig('changes', 'c1', 'reviews', -1, 'status').then { |s| s.is_a?(Hash) && s.key?('returned') } }
  returned = received('k1', '--cmd failed on the landing candidate')
  abort "k1 return #{returned}" unless returned.include?('Returned by gsdv (round 1)') && returned.include?('alpha breaks on this trunk')
  until_true('changes behind the returned head did not land') { %w[c2 c3 c4 c6].all? { |id| landed.(id) } }
  abort 'the returned change landed' if landed.('c1') || File.exist?(File.join(@workspace, 'a.txt'))
  abort "c1 is still in the land queue: #{registry['land_queue']}" if registry['land_queue'].to_a.include?('c1')
  abort 'c2 did not land' unless File.read(File.join(@workspace, 'b.txt')) == "beta\n"
  t001_head = git(@workspace, 'show', "HEAD:gsdv-spec/ps/p001.desktop/t001.task-first.md")
  abort 'c3 was not checked off' unless t001_head.include?('## [x]bbbbbb Beta')
  land_runs = journal.select { |row| row['ev'] == 'verify' && row['purpose'] == 'land' && row['verdict'] == 'passed' }
  abort "c3's candidate changed in code but skipped its --cmd run" unless land_runs.any? { |row| row['change'] == 'c3' }
  abort "c4's candidate changed only in another step's document but ran its --cmd run" if journal.any? { |row| row['ev'] == 'verify' && row['change'] == 'c4' }
  %w[c3 c4].each do |id|
    advances = journal.select { |row| row['ev'] == 'trunk_advance' && row['change'] == id }
    abort "#{id} moved the trunk #{advances.size} times" unless advances.size == 1
  end
  abort 'c3 kept its failure count after landing' unless registry.dig('changes', 'c3', 'verify_failures').to_a.empty?
  t002_head = git(@workspace, 'show', "HEAD:gsdv-spec/ps/p001.desktop/t002.task-second.md")
  abort 'c4 was not checked off' unless t002_head.include?('## [x]dddddd Delta')
  # c6's step document has the user's edit: the code lands, the check-off waits.
  abort 'c6 code did not land' unless File.read(File.join(@workspace, 'f.txt')) == "foxtrot\n"
  abort 'c6 check-off did not wait' unless registry.dig('changes', 'c6', 'tick_pending')
  abort 'c6 overwrote the edited document' unless File.read(t003).include?('User note on Foxtrot.')
  abort 'c6 was checked off over the edit' unless git(@workspace, 'show', 'HEAD:gsdv-spec/ps/p001.desktop/t003.task-third.md').include?('## [ ]ffffff')
  # c5 is refused by the uncommitted e.txt: a block item, and it does not hold c6.
  c5 = until_true('the refused landing was not held') { registry.dig('changes', 'c5', 'blocks')&.find { |b| b['action'] == 'land' } }
  abort "c5 reason #{c5}" unless c5['reason'].include?('e.txt')
  abort 'the user edit was overwritten' unless File.read(File.join(@workspace, 'e.txt')) == "user edit\n"
  # The gate ran again after the restart and recorded the result; a passing gate keeps the
  # count of earlier failures (only a landing or a withdrawal clears it).
  until_true('the resumed gate did not record the result') { registry.dig('changes', 'c7', 'results', 'k2') == 'Gate ready' }
  abort 'the gate kept its ledger record' if registry.dig('changes', 'c7', 'verify')
  abort 'a passing gate cleared the failure count' unless registry.dig('changes', 'c7', 'verify_failures') == ['an earlier gate failure']
  abort "c7 delivery proofs #{registry.dig('changes', 'c7', 'deliveries', 'k2')}" unless
    registry.dig('changes', 'c7', 'deliveries', 'k2', 'verified', 'cases') == {'g001' => {'cmd' => c7_cmd}}
  # c7's gate passed every case: gsdv accepts it and it lands behind the returned head.
  until_true('the resumed gate was not accepted by gsdv') { journal.any? { |row| row['ev'] == 'auto_accept' && row['change'] == 'c7' } }
  until_true('c7 did not land') { landed.('c7') && git(@workspace, 'show', 'main:g.txt') == "gate\n" }
  puts 'PASS round blocks: gate record resumed and accepted by gsdv; strict FIFO; a failed landing run returns the head to its K; held changes skipped; code-only vs document-only --cmd rerun; one advance per landing; deferred check-off'

  # The canvas shows the held work on the steps and their task; the rail and the reply list do
  # not (the holds are their Ns' inbox), the Progress tab names them.
  frame = screen('nmk:0.0')
  abort "the rail counts holds:\n#{frame}" if frame.lines.any? { |line| line.include?('b/ws Blocked') || line.include?('b/ws Question') }
  tmux('send-keys', '-t', 'nmk:0.0', 'Home', 'Right', 'Right')
  until_true('the task does not show its held changes') do
    screen('nmk:0.0').lines.any? { |line| line.include?('first >_') && line.match?(/(Blocked |×)c8\b/) }
  end
  tmux('send-keys', '-t', 'nmk:0.0', 'Right')
  until_true('the held step is not marked') do
    screen('nmk:0.0').lines.any? { |line| line.include?('Hotel') && line.include?('Blocked c8') }
  end
  frame = screen('nmk:0.0')
  abort "a hold reached the user's list:\n#{frame}" if frame.include?('[Continue]') || frame.lines.any? { |line| reply_tab?(line, 'Hotel') }
  click_on('Progress')
  until_true('Progress does not name the holds') do
    frame = screen('nmk:0.0')
    frame.include?('Echo · Held:') && frame.include?('Hotel · Held: waits for c1')
  end
  abort "the returned c1 is shown as held:\n#{frame}" if frame.include?('Alpha · Held:')
  puts 'PASS round blocks: steps and task show the block items; the rail and the user list do not; Progress names them'

  # gsdv started the N of the held changes (the intent's, n-i-e2e) to work its inbox (it read
  # both holds); an agent turn is one of the moments the shared checkout is looked at, so wait
  # until it and k1 (which got c1 back) are idle.
  ni = 'n-i-e2e'
  held_ns = [ni]
  # A hold reaches its N as its label only ("c5 合入被挡：…", "c8 …").
  identity(ni)
  %w[c5 c8].each do |id|
    until_true("#{ni} never read the hold on #{id}; got #{digests(ni).inspect}") do
      digests(ni).any? { |d| d.match?(/^\d+\. #{id} .*(被挡|等 )/) }
    end
  end
  # One N reads its items in as many digests as they came in batches: idle means nothing new
  # reached it and no turn started for a while.
  until_true('the agents did not go idle', 60) do
    last = {}
    journal.each { |r| last[r['agent']] = r['ev'] if %w[busy idle].include?(r['ev']) }
    next false unless (held_ns + ['k1']).all? { |id| last[id] == 'idle' } && last.values.none?('busy')
    rows = journal.size
    read = digests(ni).size
    sleep 3
    digests(ni).size == read && journal.drop(rows).none? { |r| r['ev'] == 'busy' }
  end
  sleep 1
  # Nothing polls the shared checkout: a user commit stays unseen without a trigger. The
  # landing of c6 allowed one check-off try; it found the document edited and waits.
  until_true('the check-off of c6 was not tried') { journal.any? { |row| row['ev'] == 'land' && row['change'] == 'c6' && row['outcome'] == 'check_waits' } }
  until_true('the ledger did not settle on the trunk head') do
    lane['head'] == git(@workspace, 'rev-parse', 'HEAD').strip
  end
  git(@workspace, 'add', '--', t003)
  git(@workspace, 'commit', '-q', '-m', 'User note')
  user_head = git(@workspace, 'rev-parse', 'HEAD').strip
  seen = lane['head']
  sleep 3
  abort 'something polled the shared checkout' unless lane['head'] == seen && seen != user_head

  # c5: the user reverts e.txt but edits e2.txt; continue -> still refused: same item, reason
  # updated. The continue also looks at the shared checkout (the user commit) and lets the
  # deferred check-off of c6 go in now that its document is committed.
  git(@workspace, 'checkout', '--', 'e.txt')
  File.write(File.join(@workspace, 'e2.txt'), "another user edit\n")
  rows = journal.size
  continue_held.(ni, 'c5')
  until_true('the still-refused landing kept its old reason') do
    now = registry.dig('changes', 'c5', 'blocks')&.find { |b| b['action'] == 'land' }
    now && now['id'] == c5['id'] && now['reason'].include?('e2.txt') && now['reason'] != c5['reason'] &&
      journal.drop(rows).any? { |row| row['ev'] == 'block' && row['change'] == 'c5' && row['new'] == false }
  end
  until_true('the continue did not look at the shared checkout') { lane['head'] != seen }
  until_true('the deferred check-off did not go in') { !registry.dig('changes', 'c6', 'tick_pending') }
  abort 'c6 was not checked off' unless git(@workspace, 'show', 'HEAD:gsdv-spec/ps/p001.desktop/t003.task-third.md').include?('## [x]ffffff Foxtrot')

  # The N continues c5 again. The user has meanwhile switched the repository directory to
  # a branch of their own: the directory no longer holds main, so the landing only moves main
  # (one CAS) and leaves the directory as it is.
  git(@workspace, 'checkout', '--', 'e2.txt')
  git(@workspace, 'switch', '-q', '-c', 'user-topic')
  rows = journal.size
  continue_held.(ni, 'c5')
  until_true('the continue did not land c5') { landed.('c5') }
  abort 'c5 did not land on main' unless git(@workspace, 'show', 'main:e.txt') == "echo\n"
  abort 'c5 was not checked off on main' unless git(@workspace, 'show', 'main:gsdv-spec/ps/p001.desktop/t002.task-second.md').include?('## [x]eeeeee Echo')
  abort 'the landing moved the directory off its branch' unless git(@workspace, 'branch', '--show-current').strip == 'user-topic'
  abort 'the landing wrote into the directory on another branch' unless File.read(File.join(@workspace, 'e.txt')) == "base\n" &&
                                                                       git(@workspace, 'status', '--porcelain').empty?
  abort 'the landing was not a single ref move' unless lane['head'] == git(@workspace, 'rev-parse', 'main').strip
  abort "c5 kept its item: #{registry.dig('changes', 'c5', 'blocks')}" if registry.dig('changes', 'c5', 'blocks')&.any?
  git(@workspace, 'switch', '-q', 'main')
  abort 'c5 did not land' unless File.read(File.join(@workspace, 'e.txt')) == "echo\n"
  abort 'the continue was not journaled' unless journal.drop(rows).any? { |row| row['ev'] == 'continue' && row['change'] == 'c5' }

  # M's hold on c8: the N's continue releases it (gsdv cannot tell what it waited for).
  continue_held.(ni, 'c8')
  until_true('the hold on c8 was not released') { registry.dig('changes', 'c8', 'blocks').to_a.empty? }
  # The held K was not resumed at the start; it starts now and hears why.
  received('k3', 'The N released the hold on c8')
  puts 'PASS round blocks: no polling; the N\'s continue redoes once and refreshes the reason, lands (only moving main while the directory is on another branch) and releases a hold'
  tmux('kill-session', '-t', 'nmk')
end

# Round yield (O-47, orbit round 4 01:41:54): a separate gsdv with GSDV_NMK_MAX_WORKTREES=3. Three
# Ks `depend` on the fix change and idle with uncommitted work, filling every slot; the fix's K
# still gets a slot: the K held longest yields its tree (its work committed as `wip (gsdv)` on its
# branch, its process stopped, not parked). A tell to it is deferred and it stays down while held;
# the overview shows 「已让出 worktree · 等 cN」. When the fix lands the hold is released: the K
# gets the free K's slot, its tree is rebuilt from its branch with the fix merged in, and it
# resumes with the release note and the deferred tell. Example: round_yield(tmp, binary).
def round_yield(tmp, binary)
  root = File.join(tmp, 'yield')
  @workspace = File.join(root, 'workspace')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  FileUtils.mkdir_p([project, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n意图：e2e\n")
  File.write(project + '/root.md', "# Desktop\n")
  File.write(project + '/t001.task-navigation.md', "# Navigation\n\n## [ ]aaaaaa Keyboard\n\n### 需要验证如下\n#### Keyboard flow case {#k3f9}\n")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  # One N per intent: the step is n-i-e2e's.
  ni = 'n-i-e2e'
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: {enabled: false, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}, branches: {repos: {'' => 'main'}}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=3', 'GSDV_NMK_EVICT_IDLE_SECS=1']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '160', '-y', '48', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  shown('[Ctrl+Q]')
  tmux('send-keys', '-t', 'nmk:0.0', 'F8')
  tmux('send-keys', '-t', 'nmk:0.0', 'Home')
  %w[Right Right Right].each { |key| tmux('send-keys', '-t', 'nmk:0.0', key) }
  shown('Keyboard')
  node_menu('Keyboard', 'Start agent')
  n = identity(ni)
  user_submit_turn('Keyboard', ni)
  fix = cli(n, 'submit', 'development', 'aaaaaa', 'Shared fix').fetch('change_id')
  works = (1..3).map { |i| cli(n, 'submit', 'development', 'aaaaaa', "Feature #{i}").fetch('change_id') }
  m1 = identity('m1')
  @nmk_dir = until_true('journal folder missing') do
    Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).map { |f| File.dirname(f) }.first
  end
  held = works.map { |change| cli(m1, 'dispatch', change, "Work on #{change}", '--plan', '0').fetch('worker_id') }
  abort "dispatch did not create k1..k3: #{held}" unless held == %w[k1 k2 k3]
  # Each K leaves uncommitted work and runs `depend FIX` in a turn of its own, then idles.
  held.zip(works).each do |k, change|
    identity(k)
    received(k, "Work on #{change}")
    tree = until_true("#{k} worktree") { registry.dig('worktrees', k, 'path') }
    File.write(File.join(tree, "#{k}-wip.txt"), "#{k} half done\n")
    publish_trigger(prefix(k) + '.run', ['depend', fix].to_json)
    ran = until_true("#{k} depend did not run") { JSON.parse(File.read(prefix(k) + '.ran')) if File.exist?(prefix(k) + '.ran') }
    abort "#{k} depend: #{ran}" unless ran['status'].zero?
    sleep 0.3
  end
  abort "trees before the fix: #{registry['worktrees'].keys}" unless registry['worktrees'].keys.sort == held
  sleep 1.5
  # The fix's K needs a slot: k1, held and idle longest, yields its tree instead of k4 waiting for
  # a free K, and is not queued again after the yield.
  rows = journal.size
  abort 'dispatch of the fix' unless cli(m1, 'dispatch', fix, 'Make the shared fix', '--plan', '0').fetch('worker_id') == 'k4'
  yielded = until_true('no held K yielded its worktree') { journal.drop(rows).find { |row| row['ev'] == 'worktree_yield' } }
  abort "yield #{yielded}" unless yielded['agent'] == 'k1' && yielded['change'] == works[0] && yielded['for'] == 'k4'
  after_yield = journal.drop(rows).drop_while { |row| row['ev'] != 'worktree_yield' }
  abort 'k4 queued again after the yield' if after_yield.any? { |row| row['ev'] == 'worktree_queued' }
  k4 = identity('k4')
  received('k4', 'Make the shared fix')
  abort "k4 not in its worktree: #{k4['cwd']}" unless k4.fetch('cwd') == File.join(nmk_dir, 'worktrees', 'k4')
  k1_tree = File.join(nmk_dir, 'worktrees', 'k1')
  until_true('k1 tree still on disk') { !File.exist?(k1_tree) }
  branch = registry.dig('changes', works[0], 'branches', 'k1')
  until_true("k1's work is not the wip commit on #{branch}") { git(@workspace, 'log', '-1', '--format=%s', branch).strip == 'wip (gsdv)' }
  abort 'wip lost k1-wip.txt' unless git(@workspace, 'show', "#{branch}:k1-wip.txt") == "k1 half done\n"
  abort 'k1 was parked' if registry.dig('workers', 'k1', 'parked')
  abort "cap exceeded: #{tree_dirs}" if tree_dirs.size > 3
  %w[k2 k3].each { |k| abort "#{k} lost its tree" unless registry.dig('worktrees', k) }
  puts 'PASS O-47: three held Ks fill the cap; the fix K gets the slot of the one held longest (wip on its branch, not parked)'

  # While held and treeless, k1 stays down: a tell waits in its mailbox, the reply says so.
  starts = journal.count { |row| row['ev'] == 'start' && row['agent'] == 'k1' }
  told = cli(k4, 'tell', 'k1', 'Interface note: the fix renames load()', '--change', works[0])
  abort "tell was not deferred: #{told}" unless told['deferred'].to_s.include?('gave up its worktree')
  sleep 1
  abort 'the tell started the held k1' unless journal.count { |row| row['ev'] == 'start' && row['agent'] == 'k1' } == starts
  overview = until_true('the overview lacks the yielded K') do
    out, _, status = Open3.capture3(m1.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'),
                                    @binary, 'nmk', 'overview', '--markdown')
    out if status.success? && out.include?("已让出 worktree · 等 #{fix}")
  end
  abort 'overview' unless overview
  puts 'PASS O-47: a tell to the yielded K is deferred (it is not started); the overview shows 已让出 worktree · 等 the fix'

  # The fix passes its gate and gsdv accepts it; its landing releases the three holds that wait
  # for it. The released Ks resume together: k2 and k3 keep their trees (no K released in the
  # same batch takes another's), k1 waits for a slot and gets the fix K's once that K is free,
  # rebuilt from its branch with its wip, then reads the release note and the deferred tell.
  k4_tree = k4.fetch('cwd')
  File.write(File.join(k4_tree, 'fix.txt'), "fix\n")
  git(k4_tree, 'add', '--', 'fix.txt')
  git(k4_tree, 'commit', '-qm', 'Shared fix')
  rows = journal.size
  starts = journal.count { |row| row['ev'] == 'start' && row['agent'] == 'k1' }
  cli(k4, 'result', fix, 'Fix done', '--plan', '0', *cmd_cases('k3f9' => 'test -f fix.txt'))
  auto_accepted(fix, ni)
  received('k1', "released the hold on #{works[0]}", 60)
  note = received('k1', 'Your worktree was taken back while you waited on a hold')
  abort "release note lacks the branch: #{note}" unless note.include?(branch)
  received('k1', 'Interface note: the fix renames load()')
  until_true('k1 not restarted') { journal.count { |row| row['ev'] == 'start' && row['agent'] == 'k1' } > starts }
  abort "k1 resumed in #{identity('k1')['cwd']}" unless identity('k1').fetch('cwd') == k1_tree
  abort 'k1 tree lost its wip' unless File.read(File.join(k1_tree, 'k1-wip.txt')) == "k1 half done\n"
  abort "k1 tree is not on #{branch}" unless git(k1_tree, 'branch', '--show-current').strip == branch
  churn = journal.drop(rows).select { |row| row['ev'] == 'worktree_yield' }
  abort "a K released in the same batch gave up its tree: #{churn}" unless churn.empty?
  %w[k2 k3].each do |k|
    received(k, "released the hold on #{works[held.index(k)]}")
    abort "#{k} lost its tree" unless registry.dig('worktrees', k)
  end
  abort "cap exceeded: #{tree_dirs}" if tree_dirs.size > 3
  until_true('the fix did not land', 60) { Open3.capture2('git', '-C', @workspace, 'show', 'main:fix.txt').first == "fix\n" }
  puts 'PASS O-47: the fix lands by itself and releases the holds; the released Ks resume together (no churn); k1 gets the free slot, rebuilt from its branch with its wip, then the deferred tell'
  tmux('kill-session', '-t', 'nmk')
end

# Round decisions (O-53 / O-54, orbit round 6 21:41–21:59): a separate gsdv, one intent (e2e) and
# its N n-i-e2e. O-53 replays d24: the intent's N asks the user (d1); k1 and k2 `depend d1`
# instead of idling after a progress; a quiet turn of a K that waits for d1 is not 「未交付」 and
# its card and the overview read 「等 d1」; M's `block … 等 d2` registers a decision as well, and
# withdrawing d2 releases k3 with 「d2 已撤回」; the N answers d1: in that same step k1 and k2 are
# released with the answer and m1 is told. O-54: each plan's first dispatch records the spec
# commit; the N edits the step while k1 works on plan 0 and is told the edit does not reach K;
# k1's show still gives the plan 0 snapshot (without the new text); the amend's plan 1 carries the
# new commit.
# Example: round_decisions(tmp, binary).
def round_decisions(tmp, binary)
  root = File.join(tmp, 'decisions')
  @workspace = File.join(root, 'workspace')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  bin = File.join(root, 'bin')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  FileUtils.mkdir_p([project, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  doc = 'gsdv-spec/ps/p001.desktop/t001.task-navigation.md'
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n意图：e2e\n")
  File.write(project + '/root.md', "# Desktop\n")
  File.write(File.join(@workspace, doc), "# Navigation\n\n导航任务。\n\n## [ ]aaaaaa Keyboard\n\n按天统计完成数。\n\n### 需要验证如下\n#### Keyboard flow case {#k3f9}\n")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  leaf = 'n-root-r001-p001-t001-aaaaaa'
  task = 'n-root-r001-p001-t001'
  # One N per intent: every document here is n-i-e2e's.
  ni = 'n-i-e2e'
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: {enabled: false, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}, branches: {repos: {'' => 'main'}}}}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1',
         'GSDV_NMK_PARK_AFTER_SECS=600']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '160', '-y', '48', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  shown('[Ctrl+Q]')
  tmux('send-keys', '-t', 'nmk:0.0', 'F8')
  tmux('send-keys', '-t', 'nmk:0.0', 'Home')
  %w[Right Right Right].each { |key| tmux('send-keys', '-t', 'nmk:0.0', key) }
  shown('Keyboard')
  node_menu('Keyboard', 'Start agent')
  n = identity(ni)
  user_submit_turn('Keyboard', ni)
  works = %w[A B C].map { |name| cli(n, 'submit', 'development', 'aaaaaa', "统计 #{name}").fetch('change_id') }
  m1 = identity('m1')
  @nmk_dir = until_true('journal folder missing') do
    Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).map { |f| File.dirname(f) }.first
  end
  # 21:41:15 d24: the day boundary's time zone is the user's to decide; the N asks.
  d1 = cli(n, 'ask-user', '日界按哪个时区归日？', '--option', 'Asia/Shanghai', '--option', 'UTC',
           '--recommend', 'Asia/Shanghai').fetch('decision_id')
  plan0 = git(@workspace, 'rev-parse', 'main').strip
  ks = works.map { |change| cli(m1, 'dispatch', change, "实现 #{change}；日界时区等 #{d1}", '--plan', '0').fetch('worker_id') }
  abort "dispatch did not create k1..k3: #{ks}" unless ks == %w[k1 k2 k3]
  # O-54: the first dispatch of each plan records the spec commit it works from.
  works.each do |change|
    spec = until_true("#{change} plan 0 snapshot not saved") { registry.dig('changes', change, 'plan_specs', '0') }
    abort "#{change} plan 0 snapshot: #{spec.inspect}" unless spec['commit'] == plan0 && spec['document'] == doc
  end
  assignment = received('k1', "assignment #{works[0]} plan 0")
  abort "assignment lacks the spec line: #{assignment}" unless assignment.include?('Spec of plan 0') && assignment.include?("show #{plan0}:#{doc}")
  puts 'PASS O-54: each plan 0 dispatch records the spec commit; the assignment names it and how to read it'

  # 21:45 k2 / 21:46 k3 only wrote progress 「等 d24」 and idled. Now they `depend d1`.
  %w[k1 k2].each_with_index do |k, i|
    received(k, "assignment #{works[i]} plan 0")
    publish_trigger(prefix(k) + '.run', ['depend', d1].to_json)
    ran = until_true("#{k} depend did not run") { JSON.parse(File.read(prefix(k) + '.ran')) if File.exist?(prefix(k) + '.ran') }
    abort "#{k} depend: #{ran}" unless ran['status'].zero? && ran['out'].include?("#{d1} is answered")
    File.delete(prefix(k) + '.ran')
    until_true("#{k} hold does not wait for #{d1}") do
      registry.dig('changes', works[i], 'blocks').to_a.any? { |block| block['waits_for'] == [{'decision' => d1}] }
    end
    # O-60: a `depend` hold has no reason text; its label leads with what it waits for (below).
    reason = registry.dig('changes', works[i], 'blocks').to_a.find { |block| block['waits_for'] }['reason']
    abort "#{k} hold reason #{reason.inspect}" unless reason == ''
  end
  # O-61 (orbit 00:24:33): the N is told where d1 is answered (by itself) and that the hold goes
  # on by itself, not to continue it.
  hold_note = received(ni, "#{works[0]} k1 等 #{d1} 答复")
  abort "hold note #{hold_note}" unless hold_note.include?("等 #{d1}：由你答复") && !hold_note.include?('continue') &&
                                       hold_note.include?('goes on by itself')
  puts "PASS O-61: the N of a change whose K waits for #{d1} is told it answers it and the hold goes on by itself"
  # A quiet turn of a K that waits for d1 is not 「未交付」 (O-42 applied to decisions).
  rows = journal.size
  File.delete(prefix('k1') + '.busy-done') if File.exist?(prefix('k1') + '.busy-done')
  publish_trigger(prefix('k1') + '.busy', '0.5')
  until_true('the quiet turn of k1 did not end') { File.exist?(prefix('k1') + '.busy-done') && journal.drop(rows).any? { |row| row['agent'] == 'k1' && row['ev'] == 'idle' } }
  sleep 3
  abort 'a K waiting for a decision was reported as undelivered' if journal.drop(rows).any? { |row| row['ev'] == 'undelivered' }
  abort 'm1 was told a K waiting for d1 left its work undelivered' if count('m1', '一轮结束但没交付') > 0
  overview = until_true('the overview lacks 等 d1') do
    out, _, status = Open3.capture3(m1.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'),
                                    @binary, 'nmk', 'overview', '--markdown')
    out if status.success? && out.include?("等 #{d1}")
  end
  abort "overview marks a waiting K undelivered: #{overview}" if overview.include?('空闲 · 未交付')
  # O-60 (orbit 00:26: 「k2 waits for decisio…」 in the narrow panel): the reason cell is exactly
  # 「等 d1 答复」 (the card's 「等 d1」 is not repeated), the open changes table leads with 等 d1.
  abort "overview reason cell: #{overview}" unless overview.include?("| 等 #{d1} 答复 |") && !overview.include?('waits for')
  abort "overview open-change flag: #{overview}" unless overview.include?("| 等 #{d1}，阻塞 1 |")
  puts "PASS O-60: the overview's blocked list and open changes lead with 等 #{d1}"
  # A card's status line is exactly 「等 d1」 (the dispatch text it replaces also names d1).
  card_waits = -> { screen('nmk:0.0').lines.count { |line| line.split('│').first.to_s.strip == "等 #{d1}" } }
  until_true('the K cards lack 等 d1') { card_waits.call == 2 }
  puts "PASS O-53: k1 and k2 depend on #{d1} (a decision, not a change); a quiet turn is not undelivered; cards and overview read 等 #{d1}"

  # M's block naming a decision registers it too; withdrawing it releases the K with the reason.
  d2 = cli(n, 'ask-user', '统计口径要不要含已归档的任务？').fetch('decision_id')
  received('k3', "assignment #{works[2]} plan 0")
  blocked = cli(m1, 'block', works[2], '口径没定', '--worker', 'k3', '--wait', d2)
  abort "block reply #{blocked}" unless blocked['waits_for'] == [{'decision' => d2}]
  cli(n, 'withdraw', d2, '口径已在 step 里写明')
  released = received('k3', "released the hold on #{works[2]}")
  abort "k3 release lacks the withdrawal: #{released}" unless released.include?("#{d2} 已撤回：口径已在 step 里写明")
  received('m1', "#{d2} 已撤回")
  abort 'k1 was released by the withdrawal of another decision' if count('k1', 'released the hold') > 0
  puts "PASS O-53: m1's block --wait #{d2} waits for the decision; withdrawing #{d2} releases k3 with 「#{d2} 已撤回」 and tells m1"

  # Orbit round 7 addendum: the N's amend of the third change takes effect at once and
  # leaves the holds that wait for d1 alone (their release is gsdv's, on d1's answer).
  rows = journal.size
  amended = cli(n, 'amend', works[2], '--invalidates', 'Keyboard flow case', '口径不含已归档的任务')
  abort "amend did not take effect: #{amended}" if amended['pending']
  until_true("#{works[2]} not on plan 1") { registry.dig('changes', works[2], 'amendments').to_a.size == 1 }
  abort 'the amend continued a hold that waits for d1' if journal.drop(rows).any? { |row| row['ev'] == 'continue' }
  abort 'k1 or k2 was released by the amend' if count('k1', 'released the hold') + count('k2', 'released the hold') > 0
  works[0, 2].each do |change|
    held = registry.dig('changes', change, 'blocks').to_a.any? { |block| block['waits_for'] == [{'decision' => d1}] }
    abort "#{change} lost its wait for #{d1} on done" unless held
  end
  puts "PASS immediate: the N's amend of #{works[2]} takes effect at once and leaves the holds that wait for #{d1} alone"

  # O-57 (orbit 00:22:45: the api step N asked d29/d30 again while d28 was open; k3 then
  # depended on d29): the N's show lists its open d1; a K's show CHANGE lists it too.
  pending = cli(n, 'show').fetch('pending_decisions')
  abort "N pending_decisions #{pending}" unless pending.key?(d1)
  seen = cli(identity('k1'), 'show', works[0]).fetch('node_decisions')
  abort "k1 node_decisions #{seen}" unless seen.dig(d1, 'to') == ni
  puts "PASS O-57: the N and its K see #{d1} before asking again"
  # O-58 (orbit 00:28:49: bftc wrote the contract while k3 waited for d28): the N edits the task
  # while k1 and k2 wait for d1. The note lists both changes: the edit does not interrupt their K,
  # which reads it at its next dispatch; only a voided case needs an amend.
  task_old = File.join(root, 'task-old.md')
  task_new = File.join(root, 'task-new.md')
  File.write(task_old, '导航任务。')
  File.write(task_new, '导航任务。日界按 Asia/Shanghai 的 00:00。')
  edited = cli(n, 'spec', 'edit', task, '--old-file', task_old, '--new-file', task_new)
  works[0, 2].each_with_index do |change, i|
    line = edited['note'].to_s.lines.find { |l| l.start_with?("#{change}（") }
    abort "the N's task note for #{change}: #{edited}" unless line&.include?("正由 k#{i + 1} 开发") &&
                                                             line.include?('K 会在下次派工读到') &&
                                                             line.include?("amend #{change} --invalidates") &&
                                                             !line.include?('要 K 按')
  end
  puts "PASS O-58: the N's task edit while k1 / k2 wait for #{d1} reaches them at their next dispatch; only a voided case needs an amend"
  # 21:55:46 wj47 `answer d24`: the user answered; k1 and k2 go on with the answer at once.
  rows = journal.size
  answered = cli(n, 'answer', d1, 'Asia/Shanghai：日界按 Asia/Shanghai 的 00:00')
  abort "answer did not take effect: #{answered}" unless answered['answered']
  %w[k1 k2].each_with_index do |k, i|
    note = received(k, "released the hold on #{works[i]}")
    abort "#{k} release lacks the answer: #{note}" unless note.include?("#{d1} 已答复") && note.include?('Asia/Shanghai')
    received('m1', "released the hold on #{works[i]}")
  end
  released = journal.drop(rows).select { |row| row['ev'] == 'auto_continue' && row['why'].to_s.include?(d1) }.map { |row| row['change'] }
  abort "auto_continue rows for #{d1}: #{released}" unless released.sort == works[0, 2].sort
  until_true('the cards still read 等 d1') { card_waits.call.zero? }
  puts "PASS O-53: #{d1}'s answer releases k1 and k2 in the same step with 「Asia/Shanghai」 and tells m1"
  # O-58: the release records d1's answer on the plan each K was on; it is part of that plan's basis
  # (show's spec.decisions, the release note says so). The withdrawn d2 recorded nothing.
  works[0, 2].each_with_index do |change, i|
    answers = until_true("#{change} plan 0 answers") { registry.dig('changes', change, 'plan_answers', '0') }
    abort "#{change} plan answers #{answers}" unless answers.size == 1 && answers[0]['decision'] == d1 &&
                                                    answers[0]['worker'] == "k#{i + 1}" && answers[0]['from'] == ni &&
                                                    answers[0]['answer'].include?('Asia/Shanghai')
  end
  abort "withdrawn #{d2} recorded on #{works[2]}" if registry.dig('changes', works[2], 'plan_answers')
  abort 'k1 release note lacks the plan basis' unless received('k1', "released the hold on #{works[0]}").include?('本 plan 的规格依据')
  basis = cli(identity('k1'), 'show', works[0]).dig('spec', 'decisions')
  abort "k1 show spec.decisions #{basis}" unless basis.size == 1 && basis[0]['decision'] == d1 && basis[0]['plan'].zero?
  puts "PASS O-58: releasing k1 / k2 records #{d1}'s answer on plan 0 of #{works[0]} / #{works[1]}; k1's show lists it under spec.decisions"

  # O-54 (21:50:01 24edf0 `spec edit` before the amend): the N changes the step while k1
  # develops plan 0. The reply says k1 reads it at its next dispatch; k1's show keeps the plan 0
  # spec until then.
  old_frag = File.join(root, 'old.md')
  new_frag = File.join(root, 'new.md')
  File.write(old_frag, '按天统计完成数。')
  File.write(new_frag, '按天统计完成数，并返回 daily_window_end（数组末项日期）。')
  edited = cli(n, 'spec', 'edit', leaf, '--old-file', old_frag, '--new-file', new_frag)
  plan1 = git(@workspace, 'rev-parse', 'main').strip
  abort "spec edit did not commit: #{edited}" unless edited['commit'] == plan1 && plan1 != plan0
  line = edited['note'].to_s.lines.find { |l| l.start_with?("#{works[0]}（") }
  abort "spec edit lacks the in-development note: #{edited}" unless line&.include?('正由 k1 开发') &&
                                                                  line.include?('K 会在下次派工读到') &&
                                                                  line.include?("`gsdv nmk amend #{works[0]} --invalidates")
  shown_c1 = cli(identity('k1'), 'show', works[0])
  abort "k1 show is not the plan 0 snapshot: #{shown_c1['spec']}" unless shown_c1.dig('spec', 'plan') == 0 && shown_c1.dig('spec', 'commit') == plan0
  abort "k1 show still gives the latest document: #{shown_c1['node']}" if shown_c1['node'].key?('document')
  read = Open3.capture2(*Shellwords.split(shown_c1.dig('spec', 'read'))).first
  abort "plan 0 snapshot read: #{read}" unless read.include?('按天统计完成数。') && !read.include?('daily_window_end')
  mine = cli(identity('k1'), 'show').dig('assignments', works[0], 'spec', 'commit')
  abort "k1's own show: #{mine}" unless mine == plan0
  puts "PASS O-54: the N's edit during development is told k1 reads it at its next dispatch; k1's show keeps the plan 0 snapshot without daily_window_end"

  # The amend takes effect at once: plan 1 starts, and its first dispatch carries the new commit.
  amended = cli(n, 'amend', works[0], '--invalidates', 'Keyboard flow case', '加 daily_window_end：数组末项日期')
  abort "amend did not take effect: #{amended}" if amended['pending']
  until_true("#{works[0]} not on plan 1") { registry.dig('changes', works[0], 'amendments').to_a.size == 1 }
  # k1 still works on plan 0 and M has not redispatched: no --plan value works, and the refusal
  # says to stop and wait for the new assignment instead of retrying a plan number.
  k1_scope = identity('k1')
  stale = "#{works[0]} is now on plan 1 and M has not given you that assignment yet: stop work on #{works[0]} and end this turn"
  rejected(k1_scope, stale, 'ask', works[0], '仍按 plan 0 在做？', '--plan', '0')
  rejected(k1_scope, stale, 'ask', works[0], '改报 plan 1？', '--plan', '1')
  rejected(k1_scope, stale, 'ask', '日界按哪个时区？')
  rejected(k1_scope, 'progress is not needed', 'progress', works[0], '仍按 plan 0 在做')
  puts "PASS stale plan: after the amend and before M's redispatch, k1's ask on #{works[0]} (plan named or inferred) is told to stop and wait for the new assignment; progress is refused as not needed"
  cli(m1, 'dispatch', works[0], '按 plan 1 加 daily_window_end', '--plan', '1')
  specs = until_true('plan 1 snapshot not saved') { s = registry.dig('changes', works[0], 'plan_specs'); s if s&.key?('1') }
  abort "plan specs after the amend: #{specs}" unless specs.dig('0', 'commit') == plan0 && specs.dig('1', 'commit') == plan1
  received('k1', "Spec of plan 1: the step as of spec commit #{plan1}")
  rejected(k1_scope, "#{works[0]} is on plan 1 for you; use --plan 1", 'ask', works[0], '旧的计划号？', '--plan', '0')
  puts "PASS stale plan: once k1 holds plan 1 of #{works[0]}, --plan 0 is told the plan number to use"
  shown_c1 = cli(identity('k1'), 'show', works[0])
  read = Open3.capture2(*Shellwords.split(shown_c1.dig('spec', 'read'))).first
  abort "plan 1 snapshot read: #{read}" unless shown_c1.dig('spec', 'plan') == 1 && read.include?('daily_window_end')
  puts "PASS O-54: after the amend, plan 1's dispatch records the new commit; k1 reads daily_window_end only from plan 1"
  abort "plan 1 basis lost #{d1}" unless shown_c1.dig('spec', 'decisions').to_a.map { |d| d['decision'] } == [d1]

  # O-58 (orbit 00:29: the api N offered to amend c34 for what k3 already had from d28): k2 delivers
  # its plan 0 with every case passed, so gsdv accepts it; the N's show keeps d1's answer as
  # that plan's basis.
  k2 = identity('k2')
  k2_tree = k2.fetch('cwd')
  File.write(File.join(k2_tree, 'stats-b.txt'), "Asia/Shanghai\n")
  git(k2_tree, 'add', '--', 'stats-b.txt')
  git(k2_tree, 'commit', '-qm', 'Stats B')
  cli(k2, 'result', works[1], '按 d1 的日界统计', '--plan', '0', *cmd_cases('k3f9' => 'test -f stats-b.txt'))
  auto_accepted(works[1], ni)
  abort "the N was asked to judge #{works[1]}" if digests(ni).any? { |d| d.include?("delivery #{works[1]} round 1") }
  until_true("#{works[1]} did not land") { Open3.capture2('git', '-C', @workspace, 'show', 'main:stats-b.txt').first == "Asia/Shanghai\n" }
  reviewed = cli(n, 'show', works[1]).dig('spec', 'decisions').to_a
  abort "the N's show of #{works[1]}: #{reviewed}" unless reviewed.map { |d| d['decision'] } == [d1]
  puts "PASS auto-accept: #{works[1]}'s delivery with every case passed is accepted and lands without the N; its plan 0 basis keeps #{d1}'s answer"
  tmux('kill-session', '-t', 'nmk')
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@socket = "gsdv-nmk-protocol-#{Process.pid}"
# Detached runners this test made agents start; killed in `ensure` if gsdv missed one.
@children = []
dir = Dir.mktmpdir('nmk-protocol', '/tmp')
begin
  tmp = File.realpath(dir)
  # Each separate round is its own gsdv in its own folder.
  round_decisions(tmp, binary) if E2eCases.run?('decision-holds')
  round_yield(tmp, binary) if E2eCases.run?('held-yield')
  round7(tmp, binary) if E2eCases.run?('intent-n-rehome')
  round7(tmp, binary, step_starts: true) if E2eCases.run?('step-starts')
  round_blocks(tmp, binary) if E2eCases.run?('land-queue-blocks')
  # The main gsdv runs up to its last selected stage.
  main_stop = MAIN_STAGES.reverse.find { |stage| E2eCases.run?(stage) }
  exit unless main_stop
  @workspace = File.join(tmp, 'workspace')
  project = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  @log = File.join(tmp, 'providers')
  @store = File.join(tmp, 'store', 'store.json')
  @binary = File.join(tmp, 'gsdv')
  bin = File.join(tmp, 'bin')
  FileUtils.mkdir_p([project, @log, File.dirname(@store), tmp + '/home', bin], mode: 0o700)
  @home = File.join(tmp, 'home')
  # The user's global git config would rewrite bytes on every NMK git operation (I-29).
  File.write(File.join(@home, '.gitconfig'), "[core]\n\tautocrlf = true\n[apply]\n\twhitespace = fix\n[diff]\n\tnoprefix = true\n")
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n意图：e2e\n")
  File.write(project + '/root.md', "# Desktop\n")
  File.write(project + '/t001.task-navigation.md', "# Navigation\n\n## [ ]aaaaaa Keyboard\n\n### 需要验证如下\n#### Keyboard flow case {#k3f9}\n")
  # Every development result runs this --cmd: it checks the project-owned build setting reached it.
  build_check = cmd_cases('k3f9' => 'test "$CARGO_TARGET_DIR" = project-defined')
  File.write(@workspace + '/shared.txt', "line one\n")
  File.write(@workspace + '/legacy.txt', "legacy\n")
  # Bytes NMK must move verbatim from the committed blobs: a CRLF script, a
  # mixed file, an LF file an attribute wants as CRLF, a binary with CR bytes.
  @exact = {
    'win.bat' => "@echo off\r\necho hi\r\n",
    'mixed.md' => "one\r\ntwo\n",
    'eol.cfg' => "a=1\n",
    'logo.bin' => "\x89PNG\r\n\x1a\n\x00\r\nend".b,
    '.gitattributes' => "* text=auto\neol.cfg text eol=crlf\n",
  }
  @exact.each { |name, bytes| File.binwrite(File.join(@workspace, name), bytes) }
  # Ignored build state of the shared checkout, with old mtimes: every new tree gets it cloned
  # at the same paths. cache/ is tracked on the trunk but untracked and ignored here (until
  # round 4 checked k2's tree): the tree keeps its tracked copy.
  @built = { 'target/debug/project-output' => 'local', 'node_modules/pkg/index.js' => "module.exports = 1\n" }
  File.write(@workspace + '/.gitignore', "target/\nnode_modules/\n")
  @built.each_key { |name| FileUtils.mkdir_p(File.dirname(File.join(@workspace, name))) }
  @built.each { |name, bytes| File.write(File.join(@workspace, name), bytes) }
  FileUtils.mkdir_p(@workspace + '/cache')
  File.write(@workspace + '/cache/seed.txt', "tracked\n")
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  # Model a trunk committed with exact bytes, then let hostile user configuration
  # try to rewrite those bytes while NMK checks out the worker.
  stage_exact(@workspace, *@exact.keys)
  git(@workspace, 'commit', '-q', '-m', 'base')
  git(@workspace, 'rm', '-q', '--cached', 'cache/seed.txt')
  File.write(@workspace + '/.git/info/exclude', "cache/\n")
  File.write(@workspace + '/cache/seed.txt', "local\n")
  @built_at = Time.utc(2001, 2, 3, 4, 5, 6)
  @built.each_key { |name| File.utime(@built_at, @built_at, File.join(@workspace, name)) }
  leaf = 'n-root-r001-p001-t001-aaaaaa'
  # One N per intent: the keyboard leaf's N is n-i-e2e (root.md `意图：e2e`).
  ni = 'n-i-e2e'
  # Restart scenario: k1 holds open work from before the restart and both M and K have a
  # backlog of old gsdv messages plus one typed user prompt in their Codex queues.
  m1_thread = SecureRandom.uuid
  k1_thread = SecureRandom.uuid
  [m1_thread, k1_thread].each do |thread|
    old = (1..5).map { |n| {id: "old#{n}", input: [{type: 'text', text: "[NMK message from k2]\nstale #{n}"}]} }
    File.write(File.join(@log, thread + '.pending'), (old + [{id: 'user', input: [{type: 'text', text: 'my own note'}]}]).to_json)
  end
  # c0 was accepted long ago: the restart summary and the first ledger delta leave it out.
  # Its legacy.txt is already in the initial trunk commit.
  accepted = {source_n: leaf, manager: 'm1', kind: 'development', text: 'Old accepted work', workers: ['k1'],
              results: {k1: 'old'}, merges: {k1: {landed: {files: ['legacy.txt']}}},
              reviews: [{round: 1, summary: 'done', results: {}, status: 'accepted'}]}
  # The ledger also carries the removed desktop queue (`resources`); loading ignores it.
  nmk = {enabled: false, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}, branches: {repos: {'' => 'main'}}, workers: {k1: {manager: 'm1', label: 'Legacy', active: {change: 'c1', seq: 0}}},
         changes: {c0: accepted,
                   c1: {source_n: leaf, manager: 'm1', kind: 'development', text: 'Legacy work',
                        workers: ['k1'], instructions: {k1: 'Finish the legacy work'},
                        progress: {k1: 'Half of the legacy work is saved'}, results: {}}},
         resources: {desktop: [{id: 'grant1', change_id: 'c1', worker: 'k1', plan: 0}]},
         sessions: {m1: {codex: m1_thread}, k1: {codex: k1_thread}}}
  # The workspace's own Agent runs on a named Codex provider; NMK sessions inherit it.
  LeaseGate.local(@workspace)
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', agent_model_provider: 'fixtureprov',
                                    nmk: nmk}]}.to_json)
  # k1's thread predates recorded providers; its Codex rollout says it was created on archived-provider.
  rollout = File.join(tmp, 'home', '.codex', 'sessions', '2026', '11', '30')
  FileUtils.mkdir_p(rollout)
  File.write(File.join(rollout, "rollout-2026-11-30T01-00-00-#{k1_thread}.jsonl"),
             {type: 'session_meta', payload: {id: k1_thread, model_provider: 'archived-provider'}}.to_json + "\n")
  @free = File.join(tmp, 'free-mb')
  File.write(@free, '100000')
  env = ['env', '-i', "HOME=#{tmp}/home", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{tmp}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'CARGO_TARGET_DIR=project-defined', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1000', "GSDV_NMK_FAKE_FREE_FILE=#{@free}",
         'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_MAX_WORKTREES=3', 'GSDV_NMK_EVICT_IDLE_SECS=1',
         "GSDV_NMK_STARTUP_HOLD_FILE=#{tmp}/startup-hold"]
  @hold = File.join(tmp, 'startup-hold')
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '160', '-y', '48', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  # Files of a worker's private tree. Example: tree_file('k3', 'b.txt').
  tree_file = ->(worker, name) { File.join(nmk_dir, 'worktrees', worker, name) }
  # Integration status of one delivery, e.g. integrated.(c5, 'k3') -> {"files" => ["b.txt"]}.
  integrated = ->(change, worker) { registry.dig('changes', change, 'merges', worker).then { |s| s.is_a?(Hash) && s['integrated'] } }
  # Deliveries in the integration worktree, e.g. ["c2/k2", "c5/k3"].
  entries = -> { (lane.dig('trial', 'entries') || []).map { |e| "#{e['change_id']}/#{e['worker']}" } }
  shown('[Ctrl+Q]')
  tmux('send-keys', '-t', 'nmk:0.0', 'F8')

  # 1. Restart: one summary per agent, provider backlog dropped, user input kept.
  m1 = identity('m1')
  k1 = identity('k1')
  received('m1', '[NMK recovery for m1]')
  received('k1', '[NMK recovery for k1]')
  sleep 1
  abort "m1 got more than the summary: #{digests('m1')}" unless digests('m1').size == 1
  abort "k1 got more than the summary: #{digests('k1')}" unless digests('k1').size == 1
  # Only open changes, no ledger dump of accepted work, and no closing tail (the skills say it).
  # The stored sessions predate the recorded role rules (an older gsdv): the same digest first
  # gives each resumed session the current rules once (O-31), then its recovery summary.
  %w[m1 k1].each do |id|
    abort "#{id} resumed without the rules update" unless digests(id).first.start_with?('[NMK digest') &&
                                                           digests(id).first.scan('[NMK 规则已更新]').size == 1
  end
  # The rules item is one line pointing at `gsdv nmk rules`, which prints the full rules (the
  # same text a new session launches with); reading them is not a show.
  { m1 => 'm', k1 => 'k' }.each do |agent, role|
    id = agent.fetch('GSDV_AGENT_ID')
    item = digests(id).first.lines.find { |line| line.include?('[NMK 规则已更新]') }.sub(/\A\d+\. /, '').chomp
    abort "#{id} rules item is #{item.bytesize} bytes: #{item}" unless item.bytesize < 200 && item.include?('nmk rules')
    env = agent.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
    rules = nil
    4.times do
      rules, err, status = Open3.capture3(env, @binary, 'nmk', 'rules')
      abort "nmk rules as #{id}: #{err}" unless status.success?
      abort "#{id} rules: #{rules[0, 300]}" unless rules.start_with?("Your gsdv NMK role is #{role}. Node ID: #{id}.") &&
                                                  rules.include?('## 工作循环') && rules.bytesize > 8000
    end
    puts "SIZE #{id}: rules item #{item.bytesize} B, `nmk rules` #{rules.bytesize} B"
  end
  # The K's recovery names its assignment in one line and points at `show c1`, which has the
  # assignment text, worktree and branch; the summary no longer pastes them. The old store's
  # progress note is read and dropped (K progress notes are gone).
  k_summary = digests('k1').first
  k_summary = k_summary[k_summary.index('[NMK recovery for k1]')..]
  abort "k1 summary pastes its assignment: #{k_summary}" if k_summary.include?('Finish the legacy work') ||
                                                             k_summary.include?('Half of the legacy work')
  abort "k1 summary lacks the show line: #{k_summary}" unless k_summary.include?("- c1 plan 0 (development): run `\"${GSDV_BIN:-gsdv}\" nmk show c1` first")
  abort "k1 summary is #{k_summary.bytesize} bytes: #{k_summary}" unless k_summary.bytesize < 1000
  puts "SIZE k1 recovery #{k_summary.bytesize} B"
  shown_c1 = cli(k1, 'show', 'c1').fetch('assignment')
  abort "k1 show c1 assignment #{shown_c1}" unless shown_c1['instructions'] == 'Finish the legacy work' &&
                                                   !shown_c1.key?('progress') &&
                                                   shown_c1['worktree'].to_s.end_with?('/worktrees/k1')
  summary = digests('m1').first
  summary = summary[summary.index('[NMK recovery for m1]')..]
  abort "m1 summary lists accepted c0 or a full ledger: #{summary}" if summary.include?('c0 ') || summary.include?('Ledger delta')
  abort "m1 summary has a closing tail: #{summary}" if summary.include?('gsdv already handled the mechanical routing')
  abort "k1 summary has a closing tail: #{digests('k1').first}" if digests('k1').first.include?('Act on the current plan only')
  [m1_thread, k1_thread].each do |thread|
    left = JSON.parse(File.read(File.join(@log, thread + '.pending'))).map { |entry| entry['id'] }
    abort "backlog not dropped for #{thread}: #{left}" unless left == ['user']
  end
  # Work in flight before the restart resumes in a private worktree, never the shared checkout.
  k1_tree = until_true('k1 worktree not saved') { registry.dig('worktrees', 'k1', 'path') }
  abort "k1 resumed in #{k1['cwd']}, not its worktree #{k1_tree}" unless k1.fetch('cwd') == k1_tree
  abort 'k1 summary does not name its worktree' unless digests('k1').first.include?("Your private worktree: #{k1_tree}")
  @nmk_dir = File.dirname(File.dirname(k1_tree))
  abort "k1 TMPDIR #{k1['TMPDIR']}" unless k1['TMPDIR'] == File.join(nmk_dir, 'tmp', 'k1') && File.directory?(k1['TMPDIR'])
  abort "m1 got a K TMPDIR: #{m1['TMPDIR']}" if m1['TMPDIR'].to_s.start_with?(nmk_dir)
  abort "k1 process marker #{k1['GSDV_NMK_PROC']}" unless k1['GSDV_NMK_PROC'].to_s.include?('/k1/')
  same_bytes!(k1_tree, @workspace, @exact.keys, 'k1 worktree')
  # Codex sessions carry the workspace's provider and run no global hooks; a saved session
  # resumes on the provider it was created on (k1: read from its rollout), recorded and reported.
  { m1 => 'fixtureprov', k1 => 'archived-provider' }.each do |agent, provider|
    argv = JSON.parse(agent.fetch('argv'))
    abort "provider #{provider} missing: #{argv}" unless argv.include?("model_provider=\"#{provider}\"")
    abort "hooks not disabled: #{argv}" unless argv.include?('features.hooks=false')
    %w[agents.enabled=false features.sleep_tool=false].each do |flag|
      abort "in-turn wait tools not disabled (#{flag}): #{argv}" unless argv.include?(flag)
    end
  end
  until_true('session providers not recorded') do
    registry.dig('session_providers', 'm1', 'codex') == 'fixtureprov' &&
      registry.dig('session_providers', 'k1', 'codex') == 'archived-provider'
  end
  # The first start after the restart journals the provider read from the rollout, not "".
  until_true('k1 start lacks its provider') { journal.any? { |row| row['ev'] == 'start' && row['agent'] == 'k1' } }
  starts = journal.select { |row| row['ev'] == 'start' && row['agent'] == 'k1' }.map { |row| row['model_provider'] }
  abort "k1 start journaled provider #{starts}" unless starts == ['archived-provider']
  until_true('k1 provider mismatch not journaled') do
    journal.any? { |row| row['ev'] == 'session_provider' && row['agent'] == 'k1' && row['session_provider'] == 'archived-provider' }
  end
  until_true('the old desktop queue field was kept') { !registry.key?('resources') }
  puts 'PASS restart: one recovery summary per agent in a private worktree, backlog dropped, user input kept'

  # Open the leaf N from the graph.
  tmux('send-keys', '-t', 'nmk:0.0', 'Home')
  %w[Right Right Right].each { |key| tmux('send-keys', '-t', 'nmk:0.0', key) }
  shown('Keyboard')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  n = identity(ni)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', 'Submit the changes')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true('the source N did not receive user input') do
    path = prefix(ni) + '.stdin'
    File.file?(path) && File.binread(path).include?("Submit the changes\r")
  end
  # main-recovery stops after the restart summaries (section 1).
  exit if main_stop == 'main-recovery'

  # 2. Batch digest: a K question and an N submit inside one coalescing window -> one M turn.
  before = digests('m1').size
  # M is in a turn while both arrive, so they wait in one mailbox whatever the machine load
  # (the 300 ms window alone raced the background submit check under load).
  long_turn('m1', 2)
  # Sent concurrently: two sequential CLI launches of a debug binary can exceed the 300 ms window.
  ask = Thread.new { cli(k1, 'ask', 'c1', 'Keep the legacy flag?', '--plan', '0') }
  c2 = cli(n, 'submit', 'development', 'aaaaaa', 'Feature A').fetch('change_id')
  ask.value
  digest = received('m1', 'Feature A')
  abort "not one batched digest: #{digests('m1').drop(before)}" unless digests('m1').size == before + 1 &&
    digest.include?('· 2 events') && digest.include?('Keep the legacy flag?')
  rejected(n, 'NODE TEXT', 'submit', 'smoke', 'x', '--node', 'n-root-r001-p001-t001')
  puts 'PASS batch: K question and N submit arrive as one M digest'

  # 3. No in-turn polling: the 4th show in one turn is refused.
  errors = 4.times.map do
    env = m1.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
    Open3.capture3(env, @binary, 'nmk', 'show')[1]
  end
  abort "show was not limited: #{errors}" unless errors.last.include?('Stop polling')
  cli(m1, 'answer', 'q1', 'Keep it')
  received('k1', 'Keep it')

  # 4. Dispatch creates k2 (k1 is busy) in its own worktree; await turns a verified result
  # into an M wake instead of the automatic review.
  dispatched = cli(m1, 'dispatch', c2, 'Implement feature A', '--plan', '0')
  abort "dispatch reused a busy K: #{dispatched}" unless dispatched.fetch('worker_id') == 'k2'
  k2 = identity('k2')
  tree = until_true('k2 worktree not saved') { registry.dig('worktrees', 'k2', 'path') }
  abort "k2 did not start in its worktree: #{k2['cwd']} vs #{tree}" unless tree && k2.fetch('cwd') == tree
  abort 'K lost the project build environment' unless k2['CARGO_TARGET_DIR'] == 'project-defined'
  abort 'NMK created a worker build directory' if File.exist?(File.join(nmk_dir, 'build', 'k2'))
  # k2's new tree got the shared checkout's ignored build state with the same mtimes; the
  # tree's tracked cache/seed.txt stayed; worktree_ready says what was cloned and skipped.
  @built.each do |name, bytes|
    path = File.join(tree, name)
    abort "k2's tree lacks #{name}" unless File.file?(path) && File.read(path) == bytes
    abort "#{name} lost its mtime: #{File.mtime(path)}" unless File.mtime(path) == @built_at
  end
  abort 'seeding overwrote a tracked file' unless File.read(File.join(tree, 'cache/seed.txt')) == "tracked\n"
  seed = until_true('k2 worktree_ready missing') do
    journal.find { |row| row['ev'] == 'worktree_ready' && row['agent'] == 'k2' }
  end['seed'] || {}
  abort "worktree_ready seed: #{seed}" unless seed['seeded'] == %w[node_modules/ target/] && seed['ms'].is_a?(Integer) &&
                                              seed['skipped'] == [{ 'path' => 'cache/', 'reason' => 'present in the tree' }]
  # The shared checkout is clean again for the later rounds.
  File.write(@workspace + '/.git/info/exclude', '')
  git(@workspace, 'reset', '-q', '--', 'cache/seed.txt')
  File.write(@workspace + '/cache/seed.txt', "tracked\n")
  until_true('k2 session provider not recorded') { registry.dig('session_providers', 'k2', 'codex') == 'fixtureprov' }
  received('k2', 'Implement feature A')
  abort 'await did not register' unless cli(m1, 'await', c2).fetch('awaiting')
  same_bytes!(tree, @workspace, @exact.keys, 'k2 worktree')
  File.write(File.join(tree, 'feature.txt'), "feature A\n")
  File.binwrite(File.join(tree, 'win.bat'), @exact['win.bat'] + "echo k2\r\n")
  File.binwrite(File.join(tree, 'k2.bin'), "\x00\r\n\xff".b)
  stage_exact(tree, 'feature.txt', 'win.bat', 'k2.bin')
  git(tree, 'commit', '-qm', 'Feature A')
  cli(k2, 'result', c2, 'Feature A done', '--plan', '0', *build_check)
  received('m1', "result #{c2} plan 0")
  # The result goes to the integration worktree, not to the shared checkout.
  until_true('integrated status missing') { integrated.(c2, 'k2') }
  @integration = lane.dig('trial', 'cwd')
  abort "integration worktree at #{@integration}" unless File.fnmatch(File.join(nmk_dir, 'trial', 'workspace-*', 'main-*'), @integration)
  abort 'feature.txt missing from the integration worktree' unless File.exist?(File.join(@integration, 'feature.txt'))
  abort 'feature.txt reached the shared checkout before acceptance' if File.exist?(File.join(@workspace, 'feature.txt'))
  same_bytes!(@integration, tree, %w[win.bat k2.bin feature.txt], 'integration worktree')
  same_bytes!(@integration, @workspace, @exact.keys - ['win.bat'], 'integration worktree')
  # The trial tree, new too, starts from the same build state.
  @built.each do |name, bytes|
    path = File.join(@integration, name)
    abort "trial tree lacks #{name}" unless File.file?(path) && File.read(path) == bytes
  end
  abort 'NMK created a --cmd build directory' unless Dir.glob(File.join(nmk_dir, 'runs', '**', 'target-r*')).empty?
  abort 'awaited change went to review' if registry.dig('changes', c2, 'reviews')
  # The desktop queue is gone: `--needs` is an unknown flag now.
  rejected(m1, 'unexpected arguments', 'dispatch', c2, 'x', '--plan', '0', '--needs', 'desktop')
  puts 'PASS show limit, await wake, per-K worktree with project-owned build settings and seeded build state, result in the integration worktree only'
  # main-restart stops after the worktree cases (restart and batch run first as setup).
  exit if main_stop == 'main-restart'

  # 5. k1 resumes its open c1 from trunk with the previously accepted c0 already there.
  # Its --cmd passing and one K: gsdv accepts the delivery itself, without M and without a verdict.
  abort 'k1 resumed without the landed c0' unless File.read(File.join(k1_tree, 'legacy.txt')) == "legacy\n"
  quiet('m1') do
    cli(k1, 'result', 'c1', 'Legacy done', '--plan', '0', *build_check)
    auto_accepted('c1', ni)
  end
  until_true('legacy work was sent again') { registry.dig('changes', 'c1', 'merges', 'k1') == 'empty' }
  abort 'the N was asked to judge c1' if digests(ni).any? { |d| d.include?('delivery c1 round 1') }
  # 7. Smoke goes to a free K that delivered on this leaf, without M. A smoke delivery has no
  # verified cases: M reviews it and it reaches the N, whose accept takes effect at once.
  c3 = nil
  smoker = nil
  peer = nil
  quiet('m1') do
    c3 = cli(n, 'submit', 'smoke', 'aaaaaa', 'Smoke the keyboard leaf').fetch('change_id')
    smoker = until_true('smoke not routed') { registry.dig('changes', c3, 'workers')&.first }
    abort "smoke went to #{smoker}" unless %w[k1 k2].include?(smoker)
    received(smoker, 'Smoke the keyboard leaf')
    peer = smoker == 'k1' ? 'k2' : 'k1'
    # 8. K<->K note: delivered to the peer, copied to the ledger, M not woken.
    cli(identity(smoker), 'tell', peer, 'The empty-state API is empty_view()', '--change', c3)
    received(peer, "note from #{smoker} about #{c3}")
  end
  rejected(k1, 'tell goes from M', 'tell', 'm1', 'freeform to M')
  until_true('note missing from ledger') { registry.fetch('log', []).any? { |note| note['from'] == smoker && note['to'] == peer } }
  # The next M digest carries the CC and the ledger delta.
  question = cli(identity(smoker), 'ask', c3, 'Which empty-state copy?', '--plan', '0').fetch('question_id')
  digest = received('m1', 'Which empty-state copy?')
  abort "digest lacks CC/delta: #{digest}" unless digest.include?("#{smoker} -> #{peer}: The empty-state API") && digest.include?('Ledger delta')
  cli(m1, 'answer', question, 'The default copy')
  received(smoker, 'The default copy')
  # A smoke result has no gate: M reviews it, and the delivery goes to the N.
  cli(identity(smoker), 'result', c3, 'Smoke walked: the leaf works', '--plan', '0')
  received('m1', "result #{c3} plan 0")
  cli(m1, 'review', c3, 'Smoke walked: the leaf works', '--plan', '0')
  received(ni, "delivery #{c3} round 1")
  abort "gsdv accepted a smoke delivery: #{journal.select { |r| r['ev'] == 'auto_accept' && r['change'] == c3 }}" if
    journal.any? { |r| r['ev'] == 'auto_accept' && r['change'] == c3 }
  accepted = act(n, 'accept', c3, 1)
  abort "smoke accept #{accepted}" unless accepted['accepted']
  until_true('the smoke accept was not recorded') { registry.dig('changes', c3, 'reviews', 0, 'status') == 'accepted' }
  # A tell's --change is context, not a filter: notes naming the now accepted c3 (the sender's
  # change, not the receiver's) still reach the K, from a peer K and from M. In a replay k6 told
  # k5 about its own c6, c6 landed before k5 idled, and the note was dropped.
  cli(identity(smoker), 'tell', peer, 'Peer note about a landed change', '--change', c3)
  received(peer, "note from #{smoker} about #{c3}\nPeer note about a landed change")
  cli(m1, 'tell', peer, 'M note about a landed change', '--change', c3)
  received(peer, "note from m1 about #{c3}\nM note about a landed change")
  puts 'PASS gsdv accepts a passing development delivery itself; smoke routing, its delivery to the N and an accept that takes effect at once; K<->K CC without waking M; a tell naming a closed change still arrives'

  # 9. A result that conflicts with trunk leaves conflict markers in the K's tree.
  # The merge brings in the user's commit without feature A of another change.
  c4 = cli(n, 'submit', 'development', 'aaaaaa', 'Empty state').fetch('change_id')
  cli(m1, 'dispatch', c4, 'Handle the empty state', '--plan', '0')
  received('k1', 'Handle the empty state')
  until_true('k1 tree not on the empty-state change') { registry.dig('worktrees', 'k1', 'change') == c4 }
  File.write(File.join(@workspace, 'shared.txt'), "line one from the shared checkout\n")
  git(@workspace, 'commit', '-qm', 'Edit on trunk', '--', 'shared.txt')
  File.write(File.join(k1_tree, 'shared.txt'), "line one from k1\n")
  git(k1_tree, 'commit', '-qam', 'Edit on the empty state')
  rejected(k1, 'conflicts with the trunk', 'result', c4, 'Empty state handled', '--plan', '0', *build_check)
  abort 'conflict markers missing' unless File.read(File.join(k1_tree, 'shared.txt')).include?('<<<<<<<')
  abort 'conflict reached the shared checkout' unless File.read(File.join(@workspace, 'shared.txt')).include?('shared checkout')
  abort "k1's tree got pending feature A of #{c2} merged in" if File.exist?(File.join(k1_tree, 'feature.txt'))
  File.write(File.join(k1_tree, 'shared.txt'), "line one from the shared checkout\nline two from k1\n")
  File.binwrite(File.join(k1_tree, 'mixed.md'), "one\r\ntwo\nthree\r\n")
  File.binwrite(File.join(k1_tree, 'eol.cfg'), "a=1\nb=2\n")
  stage_exact(k1_tree, 'shared.txt', 'mixed.md', 'eol.cfg')
  git(k1_tree, 'commit', '-qm', 'Resolve the trunk conflict')
  cli(k1, 'result', c4, 'Empty state handled after merge', '--plan', '0', *build_check)
  # 9b. gsdv accepts it and lands only it in the shared checkout; feature A, which waits for
  # M's review (`await`), stays in the trial worktree.
  auto_accepted(c4, ni)
  until_true('accepted change did not reach the shared checkout') { checkout_text(File.join(@workspace, 'shared.txt')).include?('line two from k1') }
  until_true('the change not recorded in the shared checkout') do
    registry.dig('changes', c4, 'merges', 'k1', 'landed', 'files')&.sort == %w[eol.cfg mixed.md shared.txt]
  end
  abort 'pending feature A reached the shared checkout' if File.exist?(File.join(@workspace, 'feature.txt'))
  # Landed byte for byte: CRLF and mixed lines kept, the eol=crlf attribute ignored, and the
  # files the change did not touch (including k2's pending win.bat edit) unchanged.
  { 'mixed.md' => "one\r\ntwo\nthree\r\n", 'eol.cfg' => "a=1\nb=2\n", 'win.bat' => @exact['win.bat'],
    'logo.bin' => @exact['logo.bin'] }.each do |name, bytes|
    got = File.binread(File.join(@workspace, name))
    abort "landing changed #{name}: #{got.inspect}" unless got == bytes
  end
  until_true("integration should hold only feature A: #{entries.()}") { entries.() == ["#{c2}/k2"] }
  until_true('integration lacks the landed content') { checkout_text(File.join(@integration, 'shared.txt')).include?('line two from k1') }
  until_true('landing not journaled') { journal.any? { |row| row['ev'] == 'land' && row['change'] == c4 && row['outcome'] == 'landed' } }
  puts 'PASS a conflict merges only trunk into the K branch; gsdv accepts and lands only that change; an awaited delivery stays in the trial worktree'

  # 9d. The N amends an open change (at once); M's plan 1 dispatch merges the latest trunk into
  # the same worktree and keeps the K's work.
  ca = cli(n, 'submit', 'development', 'aaaaaa', 'Feature W1').fetch('change_id')
  cli(m1, 'dispatch', ca, 'Write a-only.txt', '--plan', '0')
  received('k1', 'Write a-only.txt')
  until_true('k1 tree not on cA') { registry.dig('worktrees', 'k1', 'change') == ca }
  File.write(File.join(k1_tree, 'a-only.txt'), "only A\n")
  git(k1_tree, 'add', '--', 'a-only.txt')
  git(k1_tree, 'commit', '-qm', 'Feature W1')
  File.write(File.join(@workspace, 'trunk.txt'), "trunk update\n")
  git(@workspace, 'add', '--', 'trunk.txt')
  git(@workspace, 'commit', '-qm', 'Advance trunk during the work')
  amended = cli(n, 'amend', ca, '--invalidates', 'Keyboard flow case', 'Also keep A short')
  abort "amend did not take effect: #{amended}" if amended['pending']
  until_true('amend was not applied') { registry.dig('changes', ca, 'amendments') == ["作废：Keyboard flow case\nAlso keep A short"] }
  cli(m1, 'dispatch', ca, 'Plan 1 of W1', '--plan', '1')
  received('k1', 'Plan 1 of W1')
  until_true('k1 tree not refreshed for plan 1') { registry.dig('worktrees', 'k1', 'plan') == 1 && File.exist?(File.join(k1_tree, 'trunk.txt')) }
  trunk_head = git(@workspace, 'rev-parse', 'HEAD').strip
  merge_head = Open3.capture2('git', '-C', k1_tree, 'rev-parse', '-q', '--verify', 'MERGE_HEAD').first.strip
  _, _, in_branch = Open3.capture3('git', '-C', k1_tree, 'merge-base', '--is-ancestor', trunk_head, 'HEAD')
  abort 'redispatch did not merge current trunk' unless merge_head == trunk_head || in_branch.success?
  abort "k1 lost its #{ca} work on the refresh" unless File.read(File.join(k1_tree, 'a-only.txt')) == "only A\n"
  abort 'k1 was moved by the refresh' unless identity('k1')['cwd'] == k1_tree
  puts 'PASS a new plan of the same change refreshes the K tree from the shared checkout and keeps its work'
  puts 'PASS worktrees, integration and landing keep bytes under a global core.autocrlf=true and .gitattributes'
  # main-landing stops after the landing cases.
  exit if main_stop == 'main-landing'

  # 10. Dedupe and breaker: one delivery, then the 3rd repeat stops the sending K. A K that work
  # waits on is restarted once (journal `breaker` restart true, a new process); a second trip
  # before a turn of real progress leaves it stopped.
  # Trip `id` with the block until it is stopped for good; returns the journal breaker rows.
  # Example: trip_for_good('k1') { publish_trigger(…storm…) } -> [restart true, restart false].
  trip_for_good = lambda do |id, &trip|
    rows = []
    2.times do
      from = journal.size
      token = identity(id)['GSDV_NMK_TOKEN']
      trip.call
      row = until_true("breaker did not trip on #{id}", 20) do
        journal.drop(from).find { |r| r['ev'] == 'breaker' && r['agent'] == id }
      end
      rows << row
      break unless row['restart']
      until_true("#{id} was not restarted after its first trip", 20) { identity(id)['GSDV_NMK_TOKEN'] != token }
      received(id, '[NMK 熔断重启]')
    end
    until_true("#{id} not stopped after a second trip") { registry.dig('unhealthy', id) }
    rows
  end
  3.times { cli(k2, 'tell', 'k1', 'Same note again') }
  received('k1', 'Same note again')
  sleep 2.5
  abort 'duplicate note delivered twice' unless digests('k1').count { |d| d.include?('Same note again') } == 1
  # k2 leaves a detached runner behind (nohup, own process group, PPID 1); the breaker stops it.
  k2_child = detached_child('k2')
  k2_trips = trip_for_good.call('k2') { cli(identity('k2'), 'tell', 'k1', 'Same note again') }
  until_true("k2's detached runner #{k2_child} survived the breaker", 10) { !alive?(k2_child) }
  received('m1', 'breaker tripped on k2')
  # Provider replay storm: k1 runs turns with no new input and no command -> restarted once
  # (it holds ca), then stopped.
  k1_trips = trip_for_good.call('k1') do
    publish_trigger(File.join(@log, Digest::SHA256.hexdigest('k1') + '.storm'), '5')
  end
  abort "k1 (holding #{ca}) was not restarted once: #{k1_trips}" unless k1_trips.map { |r| r['restart'] } == [true, false]
  puts "PASS dedupe delivers once; repeated sends and replayed turns trip the breaker (restarts: k2 #{k2_trips.map { |r| r['restart'] }}, k1 #{k1_trips.map { |r| r['restart'] }}); detached runners stopped"

  # 11. Each v2 change has one K, and gsdv starts no K without a worktree for it: at the cap
  # (3; k1 and k2, stopped by the breaker, keep theirs) c5 gets a new k3 and the next three
  # dispatches wait for a K.
  user_submit_turn('Keyboard', ni)
  c5 = cli(n, 'submit', 'development', 'aaaaaa', 'Feature B').fetch('change_id')
  c6 = cli(n, 'submit', 'development', 'aaaaaa', 'Feature C').fetch('change_id')
  queued_changes = [c5] + %w[k4 k5 k6].map do |worker|
    cli(n, 'submit', 'development', 'aaaaaa', "Feature for #{worker}").fetch('change_id')
  end
  replies = queued_changes.map { |change| cli(m1, 'dispatch', change, "Work on #{change}", '--plan', '0') }
  workers = replies.map { |reply| reply['worker_id'] }
  abort "batch: #{replies}" unless workers == ['k3', nil, nil, nil] && replies.all? { |reply| reply['queued'] }
  # The K that ends up doing the waiting work: k3, once it is free.
  kq = 'k3'
  k3 = identity('k3')
  k3_tree = until_true('k3 worktree not saved') { registry.dig('worktrees', 'k3', 'path') }
  abort "k3 not in its worktree: #{k3['cwd']}" unless k3.fetch('cwd') == k3_tree
  15.times do
    abort "cap exceeded: #{tree_dirs} / #{registry['worktrees'].keys}" if tree_dirs.size > 3 || registry['worktrees'].size > 3
    abort "a K started without a worktree: #{registry['workers'].keys}" if registry['workers'].size > 3
    sleep 0.1
  end
  puts 'PASS at the worktree cap gsdv holds the extra dispatches instead of starting Ks'

  # 12. One active change per K: c6 waits for a K and reaches k3 only after c5 is delivered (it
  # is older than the other waiting ones); k3's tree then holds c6 alone, so c6's patch carries
  # none of c5's work (I-13). Both pass their --cmd gate: gsdv accepts and lands each.
  queued = cli(m1, 'dispatch', c6, 'Feature C on the same K', '--plan', '0')
  abort "c6 did not wait for a K: #{queued}" unless queued['queued'] && queued['worker_id'].nil?
  rejected(k3, 'not assigned', 'result', c6, 'too early', '--plan', '0')
  File.write(File.join(k3_tree, 'b.txt'), "b\n")
  git(k3_tree, 'add', '--', 'b.txt')
  git(k3_tree, 'commit', '-qm', 'Feature B')
  sleep 0.5
  abort 'k3 got c6 before delivering c5' if digests('k3').any? { |d| d.include?('Feature C on the same K') }
  cli(k3, 'result', c5, 'Feature B done', '--plan', '0', *build_check)
  auto_accepted(c5, ni)
  received('k3', 'Feature C on the same K')
  until_true('k3 tree still holds c5') { registry.dig('worktrees', 'k3', 'change') == c6 && !File.exist?(File.join(k3_tree, 'b.txt')) }
  File.write(File.join(k3_tree, 'c.txt'), "c\n")
  git(k3_tree, 'add', '--', 'c.txt')
  git(k3_tree, 'commit', '-qm', 'Feature C')
  cli(k3, 'result', c6, 'Feature C done', '--plan', '0', *build_check)
  auto_accepted(c6, ni)
  second = until_true("k3's c6 did not land") { registry.dig('changes', c6, 'merges', 'k3').then { |st| st['landed'] if st.is_a?(Hash) } }
  abort "c6 carried c5's work: #{second}" unless second['files'] == ['c.txt']
  until_true('b.txt and c.txt did not land') { %w[b.txt c.txt].all? { |f| File.exist?(File.join(@workspace, f)) } }
  abort 'feature A reached the shared checkout' if File.exist?(File.join(@workspace, 'feature.txt'))
  abort 'feature A left the integration worktree' unless File.exist?(File.join(@integration, 'feature.txt'))
  puts "PASS a waiting change reaches the K after its active one, starts on a clean tree, and each lands once gsdv accepted it"

  # 13. k3, free again, takes the waiting dispatches one by one, oldest first, each on a clean
  # tree and accepted by gsdv; no other K starts and the cap holds.
  queued_changes.drop(1).each_with_index do |change, index|
    received(kq, "Work on #{change}")
    until_true("#{kq} tree not on #{change}") { registry.dig('worktrees', kq, 'change') == change }
    abort "a K started without a worktree: #{registry['workers'].keys}" if registry['workers'].size > 3
    abort "cap exceeded: #{tree_dirs}" if tree_dirs.size > 3
    break if index == 2
    file = "k#{index + 4}.txt"
    File.write(File.join(k3_tree, file), "#{file} work\n")
    git(k3_tree, 'add', '--', file)
    git(k3_tree, 'commit', '-qm', "Feature for #{change}")
    cli(k3, 'result', change, "#{change} done", '--plan', '0', *build_check)
    auto_accepted(change, ni)
    # The next result checks the other in-flight branches; let this one land (its branch goes)
    # first, so the check does not race the deletion.
    until_true("#{change} did not land", 60) { registry.dig('changes', change, 'landed_at') }
  end
  c5d = queued_changes.last
  k6_tree = identity(kq).fetch('cwd')
  File.write(tree_file.(kq, 'k6.txt'), "k6 work\n")
  git(k6_tree, 'add', '--', 'k6.txt')
  git(k6_tree, 'commit', '-qm', 'Feature for k6')
  # M awaits c5d: its delivery stays in the trial worktree until M reviews it.
  cli(m1, 'await', c5d)
  cli(identity(kq), 'result', c5d, 'k6 done', '--plan', '0', *build_check)
  received('m1', "result #{c5d} plan 0")
  until_true("#{c5d} not in the trial worktree") { entries.().include?("#{c5d}/#{kq}") }
  puts 'PASS waiting dispatches go to the freed K in order; no K starts without a worktree'

  # 13b. A new trunk commit makes a delivery in the trial worktree conflict. The next trial
  # rebuild returns that delivery to k6 and keeps the unrelated entries.
  File.write(File.join(@workspace, 'k6.txt'), "user version\n")
  git(@workspace, 'add', '--', 'k6.txt')
  git(@workspace, 'commit', '-qm', 'Add k6.txt on trunk')
  c8 = cli(n, 'submit', 'development', 'aaaaaa', 'Feature E').fetch('change_id')
  cli(m1, 'dispatch', c8, 'Feature E work', '--plan', '0')
  received(kq, 'Feature E work')
  until_true('k6 tree not switched to c8') { registry.dig('worktrees', kq, 'change') == c8 }
  File.write(tree_file.(kq, 'e.txt'), "e\n")
  git(k6_tree, 'add', '--', 'e.txt')
  git(k6_tree, 'commit', '-qm', 'Feature E')
  cli(identity(kq), 'result', c8, 'Feature E done', '--plan', '0', *build_check)
  auto_accepted(c8, ni)
  until_true("k6's tree not back on #{c5d} with conflict markers") do
    registry.dig('worktrees', kq, 'change') == c5d && File.read(tree_file.(kq, 'k6.txt')).include?('<<<<<<<')
  end
  held = entries.()
  abort "bounced delivery still in trial worktree: #{held}" if held.include?("#{c5d}/#{kq}")
  abort "other deliveries dropped by the rebuild: #{held}" unless held.include?("#{c2}/k2")
  until_true('c8 did not land') { File.exist?(File.join(@workspace, 'e.txt')) }
  File.write(tree_file.(kq, 'k6.txt'), "user version\nk6 work\n")
  git(k6_tree, 'add', '--', 'k6.txt')
  git(k6_tree, 'commit', '-qm', 'Resolve k6.txt conflict')
  cli(identity(kq), 'result', c5d, 'k6.txt conflict resolved', '--plan', '0', *build_check)
  auto_accepted(c5d, ni)
  until_true('the resolved k6 delivery did not land') { checkout_text(File.join(@workspace, 'k6.txt')) == "user version\nk6 work\n" }
  until_true('bounce not journaled') { journal.any? { |row| row['ev'] == 'bounce' && row['change'] == c5d && row['agent'] == kq } }
  puts 'PASS a conflicting trunk commit returns one delivery of the trial worktree and preserves the others'

  # 14. The user pauses and resumes the workspace from a node's menu; pausing also stops
  # processes an agent detached (M here). k6 holds open work: every resume restarts it, and
  # M's summary names it as resumed.
  user_submit_turn('Keyboard', ni)
  c7 = cli(n, 'submit', 'development', 'aaaaaa', 'Feature D').fetch('change_id')
  cli(m1, 'dispatch', c7, 'Feature D work', '--plan', '0')
  received(kq, 'Feature D work')
  m1_child = detached_child('m1')
  old_token = m1.fetch('GSDV_NMK_TOKEN')
  k6_token = identity(kq).fetch('GSDV_NMK_TOKEN')
  node_menu('Keyboard', 'Pause workspace')
  until_true('user pause not recorded') { registry.dig('environment_pause', 'reported_by') == 'user' }
  until_true("m1's detached runner survived the pause", 10) { !alive?(m1_child) }
  rejected(m1, 'Unknown live agent', 'show')
  node_menu('Keyboard', 'Resume workspace')
  until_true('resume not recorded') { registry['environment_pause'].nil? }
  m1 = until_true('m1 did not restart after resume') { identity('m1').then { |id| id if id['GSDV_NMK_TOKEN'] != old_token } }
  summary = until_true('no recovery summary after resume') do
    found = digests('m1').select { |d| d.include?('[NMK recovery for m1]') }
    found.last if found.size == 2
  end
  abort "m1 summary does not name k6 as resumed: #{summary}" unless summary.match?(/gsdv resumes these workers[^\n]*#{kq}/)
  k6 = until_true('k6 did not restart after the first resume') { identity(kq).then { |id| id if id['GSDV_NMK_TOKEN'] != k6_token } }
  received(kq, "[NMK recovery for #{kq}]")
  puts 'PASS user pause and resume from the node menu; pause stops detached runners; open work resumes'

  # 14b. M halts from inside its own turn: the command result reaches it, the others stop now,
  # M stops when its turn ends. After the user resumes (second resume in this process), M is
  # told the pause is over and not to halt again, and k6 restarts once more.
  k6_token = k6.fetch('GSDV_NMK_TOKEN')
  # N is in the middle of a long turn (writing a document for the user) when M halts.
  pause_reason = 'by m1 (reason: Simulated disk full)'
  pause_notes = -> { digests(ni).select { |d| d.include?('[NMK workspace paused]') && d.include?(pause_reason) } }
  # The resume note itself: a digest that holds both the earlier user resume and this pause
  # must not count, or 14c stops N before the note reaches it.
  resume_notes = -> { digests(ni).select { |d| d.include?('[NMK workspace resumed]') && d.include?("#{pause_reason} and resumed") } }
  n_token = n.fetch('GSDV_NMK_TOKEN')
  rows_before_halt = journal.size
  File.write(prefix(ni) + '.hold-before-ready', '')
  long_turn(ni, 3)
  publish_trigger(prefix('m1') + '.run', ['halt', 'Simulated disk full'].to_json)
  ran = until_true('halt result never reached m1') { JSON.parse(File.read(prefix('m1') + '.ran')) if File.exist?(prefix('m1') + '.ran') }
  abort "halt failed inside m1's turn: #{ran}" unless ran['status'] == 0 && JSON.parse(ran['out'])['environment_paused']
  until_true('halt pause not recorded') { registry.dig('environment_pause', 'reported_by') == 'm1' }
  rejected(k6, 'Unknown live agent', 'show')
  until_true('m1 kept running after its halt turn') do
    Open3.capture3(m1.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'), @binary, 'nmk', 'show')[1].include?('Unknown live agent')
  end
  # gsdv appends journal rows off its UI thread: m1 is gone from the socket's view before its
  # stop row need be in the file, so wait for that row itself, then check the order.
  rows = until_true('m1 stop not journaled') do
    all = journal
    all if all.drop(rows_before_halt).any? { |row| row['ev'] == 'stop' && row['agent'] == 'm1' }
  end
  halted = rows.rindex { |row| row['ev'] == 'cmd' && row['agent'] == 'm1' && row.dig('command', 'op') == 'halt' }
  stopped = rows.rindex { |row| row['ev'] == 'stop' && row['agent'] == 'm1' }
  abort 'm1 was stopped before its halt returned' unless halted && stopped && stopped > halted
  # N is neither stopped nor interrupted: its turn runs to the end, then it is told.
  until_true("N's turn was cut by the halt", 15) { File.exist?(prefix(ni) + '.busy-done') }
  abort "N heard of M1's pause inside its turn: #{pause_notes.call.last}" unless pause_notes.call.empty?
  abort 'the halt stopped N' if journal.drop(rows_before_halt).any? { |row| row['ev'] == 'stop' && row['agent'] == ni }
  abort 'N was restarted' unless identity(ni)['GSDV_NMK_TOKEN'] == n_token
  File.delete(prefix(ni) + '.hold-before-ready')
  until_true('N was not told about the pause') { pause_notes.call.size == 1 }
  note = digests(ni).reverse.find { |d| d.include?('[NMK workspace paused]') }
  abort "pause note lacks who and why: #{note}" unless note.include?('by m1 (reason: Simulated disk full)')
  abort 'pause row does not list N as informed' unless journal.reverse.find { |row| row['ev'] == 'pause' }['informed'] == [ni]
  cli(n, 'show')
  rejected(n, 'paused', 'submit', 'smoke', 'aaaaaa', 'During the pause')
  old_token = m1.fetch('GSDV_NMK_TOKEN')
  node_menu('Keyboard', 'Resume workspace')
  m1 = until_true('m1 did not restart after the second resume') { identity('m1').then { |id| id if id['GSDV_NMK_TOKEN'] != old_token } }
  summary = received('m1', 'by m1 (reason: Simulated disk full)')
  abort "m1 summary lacks the do-not-halt note: #{summary}" unless summary.include?('do not run `halt` again')
  k6 = until_true('k6 did not restart after the second resume') { identity(kq).then { |id| id if id['GSDV_NMK_TOKEN'] != k6_token } }
  received(kq, 'by m1 (reason: Simulated disk full)')
  until_true('resume note kept after everyone was told') { registry['resume_note'].nil? }
  until_true('N was not told about the resume') { resume_notes.call.size == 1 }
  abort 'N got the halt advice' if digests(ni).last.include?('do not run `halt`')
  puts 'PASS halt returns to its caller before it stops; every resume restarts open work with the pause explained'
  puts 'PASS a halt neither stops nor cuts N; N hears of the pause after its turn and of the resume'

  # 14c. N is offline (the user stopped it) when M escalates a question and k6 delivers, which
  # gsdv accepts: opening N gives one digest with both, and opening it again repeats nothing.
  node_menu('Keyboard', 'Stop agent')
  until_true('N did not stop') do
    Open3.capture3(n.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'), @binary, 'nmk', 'show')[1].include?('Unknown live agent')
  end
  ask = cli(m1, 'escalate', c7, 'Which accent color?')
  cli(k6, 'result', c7, 'Feature D done', '--plan', '0', *build_check)
  until_true('c7 was not accepted by gsdv', 60) { journal.any? { |row| row['ev'] == 'auto_accept' && row['change'] == c7 } }
  node_menu('Keyboard', 'Start agent')
  n = identity(ni)
  digest = received(ni, "[自动验收] #{c7} 第 1 轮")
  abort "catch-up digest lacks the question: #{digest}" unless digest.include?("decision #{ask.fetch('decision_id')}") && digest.include?('Which accent color?')
  old_token = m1.fetch('GSDV_NMK_TOKEN')
  node_menu('Keyboard', 'Pause workspace')
  until_true('pause not recorded') { registry.dig('environment_pause', 'reported_by') == 'user' }
  node_menu('Keyboard', 'Resume workspace')
  until_true('resume not recorded') { registry['environment_pause'].nil? }
  m1 = until_true('m1 did not restart after the third resume') { identity('m1').then { |id| id if id['GSDV_NMK_TOKEN'] != old_token } }
  old_n = n.fetch('GSDV_NMK_TOKEN')
  node_menu('Keyboard', 'Stop agent')
  node_menu('Keyboard', 'Start agent')
  n = until_true('N did not restart') { identity(ni).then { |id| id if id['GSDV_NMK_TOKEN'] != old_n } }
  sleep 2.5
  abort 'catch-up digest repeated' unless digests(ni).count { |d| d.include?("[自动验收] #{c7}") } == 1
  puts 'PASS an N opened after missing an auto-acceptance and a question gets them once'

  # 14c2. M asks N something and withdraws it while N is in a turn: N never sees either.
  long_turn(ni, 2)
  asked = cli(m1, 'escalate', c7, 'Short-lived question?').fetch('decision_id')
  cli(m1, 'withdraw', asked, 'Settled with k6')
  until_true("N's turn did not end", 15) { File.exist?(prefix(ni) + '.busy-done') }
  until_true('cancellation not journaled') do
    journal.any? { |row| row['ev'] == 'cancelled' && row['agent'] == ni && row['decisions'] == [asked] }
  end
  sleep 1
  abort "N received the withdrawn question: #{digests(ni).last}" if digests(ni).any? { |d| d.include?("decision #{asked}") }
  puts 'PASS a question withdrawn in the same batch reaches N neither as a question nor as a withdrawal'

  # 14d. Pending branches survive a restart. Agents wait for Git startup to finish. M awaits
  # c9, so its delivery stays in the trial worktree with feature A.
  n = identity(ni)
  c9 = cli(n, 'submit', 'development', 'aaaaaa', 'Feature F').fetch('change_id')
  cli(m1, 'dispatch', c9, 'Feature F work', '--plan', '0')
  received(kq, 'Feature F work')
  until_true('k6 tree not switched to c9') { registry.dig('worktrees', kq, 'change') == c9 }
  File.write(tree_file.(kq, 'f.txt'), "f\n")
  git(k6_tree, 'add', '--', 'f.txt')
  git(k6_tree, 'commit', '-qm', 'Feature F')
  cli(m1, 'await', c9)
  cli(identity(kq), 'result', c9, 'Feature F done', '--plan', '0', *build_check)
  received('m1', "result #{c9} plan 0")
  before = until_true('c9 not in the trial worktree') { e = entries.(); e if e.include?("#{c9}/#{kq}") }
  abort "nothing pending before the restart: #{before}" unless before.include?("#{c2}/k2")
  old_token = m1.fetch('GSDV_NMK_TOKEN')
  rows_before = journal.size
  File.write(@hold, '')
  tmux('respawn-pane', '-k', '-t', 'nmk:0.0', '-c', @workspace, "exec #{command}")
  shown('NMK startup · Checking git')
  abort 'm1 started before the startup checks' unless identity('m1')['GSDV_NMK_TOKEN'] == old_token
  File.delete(@hold)
  until_true('startup status left on screen') { !screen('nmk:0.0').include?('NMK startup') }
  m1 = until_true('m1 did not restart with gsdv') { identity('m1').then { |id| id if id['GSDV_NMK_TOKEN'] != old_token } }
  until_true('trial worktree not checked after restart') do
    journal.drop(rows_before).any? { |row| row['ev'] == 'integration' && row['entries'] == before }
  end
  abort "trial worktree entries changed by the restart: #{entries.()} vs #{before}" unless entries.() == before
  %w[f.txt feature.txt].each { |f| abort "#{f} lost from the trial worktree" unless File.exist?(File.join(@integration, f)) }
  tmux('send-keys', '-t', 'nmk:0.0', 'Home')
  %w[Right Right Right].each { |key| tmux('send-keys', '-t', 'nmk:0.0', key) }
  node_menu('Keyboard', 'Start agent')
  fresh = ->(id) { until_true("#{id} did not start after the restart") { identity(id).then { |x| x if x['GSDV_HOOK_ENDPOINT'] == m1['GSDV_HOOK_ENDPOINT'] } } }
  n = fresh.(ni)
  # A conflicting trunk commit after the trial is prepared: M reviews c9, gsdv accepts it, the
  # squash fails, and the accepted round goes back to k6, signed by gsdv (O-67).
  File.write(File.join(@workspace, 'f.txt'), "user f\n")
  git(@workspace, 'add', '--', 'f.txt')
  git(@workspace, 'commit', '-qm', 'Add f.txt on trunk while the delivery waits for review')
  cli(m1, 'review', c9, 'Feature F ready', '--plan', '0')
  auto_accepted(c9, ni)
  received(ni, "accepted #{c9} round 1 could not be squashed into main")
  until_true('the failed landing did not return the round') { registry.dig('changes', c9, 'reviews', -1, 'status').then { |s| s.is_a?(Hash) && s.key?('returned') } }
  abort 'the failed landing changed the shared checkout' unless File.read(File.join(@workspace, 'f.txt')) == "user f\n"
  received(kq, 'Accepted, but gsdv could not squash it into main')
  received(kq, "assignment #{c9} plan 1 from gsdv")
  abort 'the return re-dispatch is signed by m1' if digests(kq).any? { |digest| digest.include?("assignment #{c9} plan 1 from m1") }
  until_true('no redispatch row by gsdv') do
    journal.any? { |row| row['ev'] == 'redispatch' && row['change'] == c9 && row['by'] == 'gsdv' && row['agent'] == kq }
  end
  until_true("k6's tree not back on c9 with conflict markers") do
    registry.dig('worktrees', kq, 'change') == c9 && File.read(tree_file.(kq, 'f.txt')).include?('<<<<<<<')
  end
  File.write(tree_file.(kq, 'f.txt'), "user f\nf\n")
  git(k6_tree, 'add', '--', 'f.txt')
  git(k6_tree, 'commit', '-qm', 'Resolve f.txt conflict')
  cli(fresh.(kq), 'result', c9, 'Feature F on top of the user edit', '--plan', '1', *build_check)
  auto_accepted(c9, ni, 2)
  until_true('c9 did not land after the restart') { checkout_text(File.join(@workspace, 'f.txt')) == "user f\nf\n" }
  until_true('c9 still in the trial worktree') { !entries.().include?("#{c9}/#{kq}") }
  abort 'pending feature A landed with c9' if File.exist?(File.join(@workspace, 'feature.txt'))
  puts 'PASS startup holds agents; pending deliveries survive restart; a conflicting landing returns (signed by gsdv) and redelivers'

  # 15. Disk guard: free space under the floor pauses the workspace and refuses commands.
  File.write(@free, '10')
  until_true('disk guard did not pause') { registry.dig('environment_pause', 'reported_by') == 'disk guard' }
  # Pausing stops every live agent of the workspace, so their capabilities are revoked.
  rejected(m1, 'Unknown live agent', 'dispatch', c2, 'x', '--plan', '0')
  puts 'PASS disk floor pauses the workspace and stops its agents'

  # 16. Timestamped journal and the log file next to the store.
  journal = File.join(nmk_dir, 'events.jsonl')
  wanted = %w[start stop mail digest delivered busy idle cmd worktree_prepare worktree_ready dispatch_queued
              merge integration bounce landing land reaped breaker pause resume session_provider
              cancelled]
  read_rows = -> { File.file?(journal) ? File.readlines(journal).map { |line| JSON.parse(line) } : [] }
  events = nil
  60.times do
    rows = read_rows.call
    (events = rows; break) if (wanted - rows.map { |row| row['ev'] }).empty?
    sleep 0.5
  end
  abort "journal incomplete: missing #{wanted - read_rows.call.map { |row| row['ev'] }}" unless events
  abort 'journal rows lack timestamps' unless events.all? { |row| row['at'].is_a?(Integer) && row['at'] > 1_600_000_000_000 }
  # Journal and log share one time base: local time with its UTC offset, e.g. ...T12:19:50.123+08:00.
  stamp = /\A\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}[+-]\d\d:\d\d\z/
  bad = events.reject { |row| row['time'].to_s.match?(stamp) && (Time.iso8601(row['time']).to_r * 1000 - row['at']).abs < 1 }
  abort "journal times disagree with at: #{bad.first(2)}" unless bad.empty?
  log = File.join(File.dirname(@store), 'gsdv.log')
  until_true('gsdv.log missing') { File.size?(log) }
  line = File.readlines(log).first
  abort "gsdv.log time is not local with offset: #{line}" unless line.split(' ').first.match?(stamp)
  puts 'PASS journal has timestamped events; gsdv.log uses local timestamps'
ensure
  E2eCleanup.kill_and_wait(@children || [])
  E2eCleanup.stop_tmux(@socket)
  E2eCleanup.remove_dir(dir)
end
RUBY
