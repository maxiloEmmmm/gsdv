#!/bin/sh
# Exercise the NMK agent protocol end to end in the terminal UI on a private tmux server
# (no desktop window): restart summary, digests, await, deterministic routing, K<->K CC,
# worktree cap, repeat breaker, process cleanup, user pause and the disk guard, halt keeping
# its caller until the turn ends, every resume restarting open work, the offline N catch-up
# digest, session providers, project-owned build settings, and holding a K's worktree until a verdict.
# Each change has a branch. Delivery runs its Suite gate before joining the trial worktree;
# the gate is in the ledger before it runs and a repeated result is a duplicate. Held work
# (landing, Suite environment, M's block) becomes a block item the user continues once.
# Round blocks (a separate gsdv; NMK_PROTOCOL_ONLY=blocks) covers the lane with block items.
# A confirmed acceptance squashes that branch into trunk. Returns remove only their own
# delivery. Overlaps with a pending delivery wait, while conflicts with trunk go back to K.
# Worktrees, trial and landing preserve bytes under hostile Git config and attributes.
# During startup the status line shows the Git checks and agents wait. First starts journal
# the real provider. A question withdrawn before N sees it leaves no message in its inbox.
# Round seven (a separate gsdv first; NMK_PROTOCOL_ONLY=round7 stops after it): only a
# step's N submits development and gets the delivery back; `--node` is refused; notify
# reaches only running descendants; a step N gets its open change and question on opening.
# Round eight (inside the same separate gsdv): M reports a defect in another step to that
# step's N, which gets it once on opening, submits its own fix and answers M.
# Round nine (v2 batch 4, same gsdv): a development submit reaches M with a bounded K portrait
# (Ks of the step first, in-flight overlaps, paths named in the step body); development
# dispatch must name `--to K` or `--new`; smoke is still dispatched by gsdv directly.
# Round seven also checks: Enter typed while N's turn runs does not open a user turn; a flat
# the K launches with its per-role effort; M's `dispatch --provider` does not override the user's menu choice; spec
# lint skips legacy verification lines and rejects step headings and IDs next to `.`.
# Round yield (a separate gsdv first; NMK_PROTOCOL_ONLY=yield runs only it, O-47): held idle Ks
# give their worktree to a K that needs a slot and get it back, rebuilt from their branch.
# Round decisions (a separate gsdv first; NMK_PROTOCOL_ONLY=decisions runs only it, O-53 / O-54):
# Ks `depend` on a pending decision and go on with its answer once the user sends it (or its
# withdrawal); each plan works from the spec commit recorded at its first dispatch. Orbit round 7:
# the hold reads 「等 dX 答复」 and leads the overview rows (O-60), its N is told where dX is
# answered (O-61), the step N and its K see the decisions already open above them (O-57). Round 7
# decisions: a released answer joins the plan basis (show, edit notes, delivery note, O-58), and
# `done` passes over holds that wait for a decision, and holds that wait are not in the N's block
# list at all (they are not items awaiting the user). The main gsdv's
# return re-dispatch is signed by gsdv and journaled as `redispatch` (O-67).
# Step-starts also covers O-62 (a permission withdrawn before its N saw it is not delivered with
# the withdrawal); the main gsdv covers `notify --to` (O-56).
# NMK_PROTOCOL_ONLY=step-starts (round 7 only) also covers O-46's one-time submit permission,
# its withdrawal told to the resumed N (O-51), a stopped N's terminal hint (O-52) and the N form
# of `ask-n` (O-55).
# NMK_PROTOCOL_ONLY also accepts worktree and landing to stop after the corresponding cases,
# blocks to run only the round of block items, and main to run only the main gsdv.
# Example: nmk_protocol.sh target/debug/gsdv
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/nmk_for_user.rb')
require 'shellwords'
require 'timeout'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/nmk_trigger.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require 'digest'
require 'securerandom'
require 'time'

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

# Save a positive limit through the real NMK settings form, e.g. 1 -> 3 while a run is queued.
def suite_limit(old_value, value)
  target = 'nmk:0.0'
  click_text = lambda do |pattern|
    line, y = until_true("visible #{pattern.inspect}") do
      screen(target).lines.each_with_index.find { |row, _| row.match?(pattern) }
    end
    x = line.match(pattern).end(0)
    tmux('send-keys', '-l', '-t', target, "\e[<0;#{x};#{y+1}M\e[<0;#{x};#{y+1}m")
  end
  click_text.call(/NMK Settings/)
  click_text.call(/Suite concurrency[^\d]*?#{old_value}\b/)
  tmux('send-keys', '-t', target, 'BSpace')
  tmux('send-keys', '-l', '-t', target, value.to_s)
  tmux('send-keys', '-t', target, 'Enter')
  until_true("Suite concurrency saved as #{value}") do
    JSON.parse(File.read(@store)).dig('nmk_defaults', 'suite_concurrency') == value
  end
end

# Terminal column of a text in a captured line; CJK and full-width characters take two cells.
# Example: column("│c1 合入：x [Continue]", '[Continue]') -> 11.
def column(line, text)
  line[0, line.index(text)].each_char.sum do |char|
    code = char.ord
    code.between?(0x1100, 0x115F) || code.between?(0x2E80, 0xA4CF) || code.between?(0xAC00, 0xD7A3) ||
      code.between?(0xF900, 0xFAFF) || code.between?(0xFE30, 0xFE4F) || code.between?(0xFF00, 0xFF60) ? 2 : 1
  end
end

# Click the first visible occurrence of a text, e.g. click_on('[Continue]').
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
  out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkForUser.args(args))
  abort "nmk #{args.join(' ')} as #{env['GSDV_AGENT_ID']} via #{env['GSDV_HOOK_ENDPOINT']}: #{err}" unless status.success?
  JSON.parse(out)
end

# Expect a rejection. Example: rejected(k1, 'tell goes', 'tell', 'm1', 'hi').
def rejected(scope, reason, *args)
  env = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
  _, err, status = Open3.capture3(env, @binary, 'nmk', *NmkForUser.args(args))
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

# Open the named N in the native reply viewport.
def focus_reply_tab(label)
  screen = until_true("reply tab missing for #{label}") do
    text = screen('nmk:0.0')
    text if text.lines.any? { |line| reply_tab?(line, label) }
  end
  row = screen.lines.index { |line| reply_tab?(line, label) }
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;3;#{row + 1}M\e[<0;3;#{row + 1}m")
end

# Confirm drafts in the N's terminal and wait for them to be applied before leaving.
# Example: confirm_drafts('Keyboard', keyboard).
def confirm_drafts(label, id, expect: nil, absent: nil)
  until_true("#{id} drafts were not persisted") { registry.dig('drafts', id).to_a.any? }
  focus_reply_tab(label)
  shown('Pending · type done to send')
  # Something the reply area must show before done, e.g. the block list heading.
  shown(expect) if expect
  # Something it must not show, e.g. a block list of holds that wait for a decision.
  if absent
    frame = screen('nmk:0.0')
    abort "the reply area shows #{absent.inspect}:\n#{frame}" if frame.include?(absent)
  end
  receipts = count(id, '[NMK done]')
  input = prefix(id) + '.stdin'
  prior = File.size?(input).to_i
  tmux('send-keys', '-l', '-t', 'nmk:0.0', 'done')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  # gsdv runs `done` itself (O-35): the provider sees it typed and erased, never submitted.
  until_true("#{id} did not see done typed and erased on its terminal") do
    File.size?(input).to_i > prior && File.binread(input).byteslice(prior..).include?("done\x7f\x7f\x7f\x7f")
  end
  abort "#{id} received a submitted done" if File.binread(input).byteslice(prior..).include?("\r")
  until_true("#{id} did not apply the drafts after done") { registry.dig('drafts', id).to_a.empty? }
  # A later user turn starts after the provider receives this confirmation digest.
  until_true("#{id} did not receive the confirmation receipt") { count(id, '[NMK done]') > receipts }
  frame = screen('nmk:0.0')
  key = frame.include?('Typing is paused') ? 'Escape' : 'F7'
  tmux('send-keys', '-t', 'nmk:0.0', key)
end

# Draft a verdict and confirm it in the source N's reply tab. Example: verdict(n, 'return', 'c1', 1, 'Try again').
def verdict(n, action, change, round, *feedback)
  response = cli(n, action, change, round.to_s, *feedback)
  abort "#{action} did not draft a verdict for #{change}: #{response}" unless response['pending']
  confirm_drafts('Keyboard', n.fetch('GSDV_AGENT_ID'))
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

# Round 7: a fresh gsdv with two projects and an old ledger. Only a step's N submits
# development and gets its deliveries; `--node` is gone; a repo/project/task N's notify
# reaches only its running descendants; a step N that was not running gets its open change
# and question in its first digest. Runs in the tmux session "nmk", which it removes again. Example: round7(tmp, binary).
def round7(tmp, binary)
  root = File.join(tmp, 'r7')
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
  File.write(spec + '/r001.root.md', "# Requirements\n\n目标分支：main\n意图：e2e\n")
  File.write(desktop + '/root.md', "# Desktop\n")
  # A `###` checkbox heading in a step body is body text, never a node of its own.
  File.write(desktop + '/t001.task-navigation.md', "# Navigation\n\n## [ ]aaaaaa Keyboard\n\n### [ ]dddddd Nested heading\n\n## [ ]bbbbbb Mouse\n")
  File.write(server + '/root.md', "# Server\n")
  File.write(server + '/t002.task-api.md', "# Api\n\n## [ ]cccccc Login\n")
  doc = desktop + '/t001.task-navigation.md'
  File.open(doc, 'a') { |file| file.write("\n### 需要验证如下\n#### Scroll once case {#d2f2}\n") }
  File.write(doc, File.read(doc).sub("### [ ]dddddd Nested heading", "### 需要验证如下\n#### Shortcut opens case {#k3f9}\n#### benchmark Shortcut case 需要达到 p95 ≤ 300ms {#b7q0}\nLegacy note: the runner is nmk-run.\n\n### [ ]dddddd Nested heading"))
  if ENV['NMK_PROTOCOL_ONLY'] == 'step-starts'
    File.open(doc, 'a') { |f| f.write("\n## [ ]eeeeee Touch\n\n### 需要验证如下\n#### Touch case {#t1c1}\n\n## [ ]gggggg Swipe\n\n## [x]ffffff Shipped\n") }
  end
  # The Suite contract's sample project: nmk-run checks every required input itself and
  # exits 2 on a bad one; `stale-catalog` makes the Catalog name a Suite nmk-run rejects.
  File.write(File.join(@workspace, 'Makefile'), <<~MAKE)
    .PHONY: nmk-catalog nmk-run lease-acquire lease-hold lease-release
    SUITES := keyboard keyboard-benchmark
    nmk-catalog:
    \t@exec ruby suite.rb catalog
    nmk-run:
    \t@case " $(SUITES) " in *" $$NMK_SUITE "*) ;; *) echo "nmk-run: unknown NMK_SUITE '$$NMK_SUITE'" >&2; exit 2;; esac
    \t@case "$$NMK_OUTPUT_DIR" in /*) ;; *) echo "nmk-run: NMK_OUTPUT_DIR must be absolute" >&2; exit 2;; esac
    \t@test -d "$$NMK_OUTPUT_DIR" && test -z "$$(ls -A "$$NMK_OUTPUT_DIR")" || { echo "nmk-run: NMK_OUTPUT_DIR must be an empty directory" >&2; exit 2; }
    \t@if [ "$$NMK_SUITE" = keyboard ] && [ -z "$$NMK_LEASE" ]; then echo "nmk-run: keyboard needs NMK_LEASE" >&2; exit 2; fi
    \t@if [ "$$NMK_SUITE" != keyboard ] && [ -n "$$NMK_LEASE" ]; then echo "nmk-run: $$NMK_SUITE holds no lease" >&2; exit 2; fi
    \t@exec ruby suite.rb run
    lease-acquire:
    \t@exec ruby suite.rb acquire
    lease-hold:
    \t@exec ruby suite.rb hold
    lease-release:
    \t@exec ruby suite.rb release
  MAKE
  File.write(File.join(@workspace, 'suite.rb'), <<~'SUITE')
    require 'json'
    case_name = 'aaaaaa/k3f9'
    abort 'gsdv injected a Cargo directory' if ENV.key?('CARGO_TARGET_DIR')
    # Lease, heartbeat and pause files live in the NMK store directory, three levels above the
    # run checkout (<nmk_dir>/runs/<repo-key>/rN).
    store = File.expand_path('../../..')
    lease = File.join(store, 'fixture-desktop-lease')
    case ARGV.fetch(0)
    when 'acquire'
      File.open(lease, File::WRONLY | File::CREAT | File::EXCL) { |file| file.puts('fixture-desktop') }
      puts JSON.generate(lease_id: 'fixture-desktop')
      exit
    when 'hold'
      File.write(File.join(store, 'fixture-hold.pid'), Process.pid.to_s)
      sleep
    when 'release'
      abort 'release without lease' unless File.read(lease).strip == ENV.fetch('LEASE')
      File.delete(lease)
      exit
    when 'catalog'
      # A run held before its lease, while this file exists: the test inspects the ledger meanwhile.
      hold = File.join(store, 'hold-catalog')
      if File.exist?(hold)
        warn "catalog held pid=#{Process.pid}"
        require 'timeout'
        Timeout.timeout(40) { sleep 0.05 while File.exist?(hold) }
      end
      benchmark = File.exist?('stale-catalog') ? 'keyboard-bench' : 'keyboard-benchmark'
      puts JSON.generate(suites: [
        {name: 'keyboard', cases: (File.exist?('missing-suite') ? [] : [case_name]), exclusive: ['desktop']},
        {name: benchmark, cases: ['aaaaaa/b7q0']}
      ])
      exit
    end
    suite = ENV.fetch('NMK_SUITE')
    benchmark = suite == 'keyboard-benchmark'
    abort 'Suite started without its lease' unless benchmark || File.read(lease).strip == ENV.fetch('NMK_LEASE')
    pause = File.join(store, 'pause-fixture-probe')
    if !benchmark && File.exist?(pause)
      warn "live case #{case_name} pid=#{Process.pid}"
      require 'timeout'
      Timeout.timeout(25) { sleep 0.05 while File.exist?(pause) }
    end
    if File.exist?('invalid-suite')
      warn 'simulated unavailable Suite runner'
      exit 3
    end
    passed = benchmark || File.exist?('keys.txt')
    outcome = {status: passed ? 'passed' : 'failed'}
    outcome[:detail] = 'keys.txt is missing' unless passed
    outcome[:target] = File.exist?('wrong-target') ? 'p95 ≤ 5s' : 'p95 ≤ 300ms' if benchmark
    File.write(File.join(ENV.fetch('NMK_OUTPUT_DIR'), 'report.txt'), "#{suite} #{outcome[:status]}\n")
    puts JSON.generate(cases: {(benchmark ? 'aaaaaa/b7q0' : case_name) => outcome})
  SUITE
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  repo_n = 'n-root-r001'
  project_n = "#{repo_n}-p001"
  task_n = "#{project_n}-t001"
  keyboard = "#{task_n}-aaaaaa"
  mouse = "#{task_n}-bbbbbb"
  nested = "#{task_n}-dddddd"
  server_n = "#{repo_n}-p002"
  # The ledger: the keyboard step's N submitted c1 (pending review, an open and an answered
  # question); an older ledger's project N submitted c2 (accepted) for a step with `--node`,
  # and c3 for the task (not a step).
  pending = [{round: 1, summary: 'Keyboard done', results: {}, status: 'pending'}]
  legacy = ->(node, kind, reviews) { {source_n: project_n, node: node, manager: 'm1', kind: kind, text: "Legacy #{node}", workers: [], results: {}, reviews: reviews} }
  own = {source_n: keyboard, manager: 'm1', kind: 'development', text: 'Keyboard', workers: [], results: {}, reviews: pending}
  nmk = {enabled: false, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'},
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
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: nmk}]}.to_json)
  env = ['env', '-i', "HOME=#{@home}", "PATH=#{bin}:#{ENV.fetch('PATH')}", "TMPDIR=#{root}",
         "GSDV_STORE_PATH=#{@store}", "NMK_FIXTURE_DIR=#{@log}", 'LANG=en_US.UTF-8', 'TERM=xterm-256color',
         'NMK_FIXTURE_TYPED_USER_ITEMS=1', 'GSDV_NMK_TICK_MS=200', 'GSDV_NMK_MIN_FREE_MB=1', 'GSDV_NMK_PARK_AFTER_SECS=600', 'GSDV_NMK_RUN_DIRS=2']
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '160', '-y', '48', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  shown('[Ctrl+Q]')
  tmux('send-keys', '-t', 'nmk:0.0', 'F8')
  # Nothing is journaled until an agent starts; the folder is looked up on first use.
  @nmk_dir = nil

  if ENV['NMK_PROTOCOL_ONLY'] == 'step-starts'
    touch = "#{task_n}-eeeeee"
    swipe = "#{task_n}-gggggg"
    shipped = "#{task_n}-ffffff"
    request = '用户指令：提交开发'
    tmux('send-keys', '-t', 'nmk:0.0', 'Home', 'Right', 'Right', 'Right')
    node_menu('Mouse', 'Start scheduling')
    received(mouse, request)
    mn = identity(mouse)
    # Start scheduling opens the N but the user has not typed there: a submit its permission does
    # not cover is only a draft for the user's done (it creates no change).
    silent_draft = lambda do |scope, *args|
      reply = cli(scope, *args)
      abort "#{args.join(' ')} of a silent N did not draft: #{reply}" unless reply['pending']
      reply
    end
    owned = ->(id) { registry.fetch('changes', {}).count { |_, c| c['source_n'] == id } }
    mouse_before = owned.(mouse)
    silent_draft.(mn, 'submit', 'smoke', 'Different request')
    abort 'a drafted smoke made a change' unless owned.(mouse) == mouse_before
    change = cli(mn, 'submit', 'development', 'Mouse scrolling').fetch('change_id')
    received('m1', "submit #{change} development")
    # The permission is used up: a second development submit is a draft too, not a second change.
    silent_draft.(mn, 'submit', 'development', 'Duplicate')
    abort 'the used permission made another change' unless owned.(mouse) == mouse_before + 1
    # O-55: an N that copies K's `ask-n … --plan` form is told the N form, not "only a worker".
    rejected(mn, '不带 --plan', 'ask-n', change, 'Which wheel step?', '--plan', '0')
    node_menu('navigation', 'Start agent')
    tn = identity(task_n)
    # Opened, not talked to: start-steps is a draft and starts nothing; the user's 开始全部 below
    # is a user turn, where it runs at once.
    silent_draft.(tn, 'start-steps')
    abort "a drafted start-steps granted #{registry['submit_grants']}" unless (registry['submit_grants'] || {}).empty?
    user_submit_turn('navigation', task_n, prompt: '开始全部')
    result = cli(tn, 'start-steps')
    abort "wrong Task start result #{result}" unless result.fetch('queued').sort == [touch, swipe].sort &&
      result.fetch('active').sort == [keyboard, mouse].sort && result.fetch('failed').empty?
    received(touch, request)
    received(swipe, request)
    # O-46: each started step holds a one-time submit permission in the ledger, shown on the tree.
    grants = -> { registry['submit_grants'] || {} }
    until_true('start-steps did not record the permissions') { grants.call.keys.sort == [swipe, touch].sort }
    abort "permission source #{grants.call}" unless grants.call.values.all? { |grant| grant['by'] == task_n }
    # The step row carries the mark: 「Submit granted」, or ⇡ when the column is too narrow.
    until_true('the step rows lack the permission mark') do
      screen('nmk:0.0').match?(/Touch >_ (Submit granted|⇡)/)
    end
    # O-46 (orbit 01:43:36 / 01:43:41): a second digest right after start-steps (the task N's
    # notify) no longer takes the permission away; Touch submits in a turn the user did not open.
    cli(tn, 'notify', '文档变更：Touch 手势阈值 12px')
    received(touch, '手势阈值 12px')
    sleep 0.5
    touch_change = cli(identity(touch), 'submit', 'development', 'Touch gestures').fetch('change_id')
    received('m1', "submit #{touch_change} development")
    until_true('the used permission stayed') { !grants.call.key?(touch) }
    used = journal.find { |row| row['ev'] == 'submit_grant_used' && row['step'] == touch }
    abort "submit_grant_used #{used}" unless used && used['change'] == touch_change && used['by'] == task_n
    # Results go back to whoever started the work: the task N hears the change number once.
    touch_result = received(task_n, '[已提交] Touch（')
    abort "Touch's result #{touch_result}" unless touch_result.include?("已提交为 #{touch_change}（来自你的 start-steps）")
    touch_before = owned.(touch)
    silent_draft.(identity(touch), 'submit', 'development', 'Second change')
    abort 'the used permission of Touch made another change' unless owned.(touch) == touch_before
    # The result's digest was a gsdv turn of the task N: the user asks again in a turn of theirs.
    user_submit_turn('navigation', task_n, prompt: '再开始全部')
    repeated = cli(tn, 'start-steps')
    abort "repeat queued duplicate work #{repeated}" unless repeated.fetch('queued').empty? &&
      repeated.fetch('active').sort == [touch, swipe, keyboard, mouse].sort
    abort 'started a completed sibling' if File.exist?(prefix(shipped) + '.json')
    abort 'started a different Task' if File.exist?(prefix("#{server_n}-t002-cccccc") + '.json')

    # G7: the user's Stop of a step N revokes its unused permission; a new start grants anew.
    node_menu('Swipe', 'Stop agent')
    until_true('Swipe stopped') { registry.dig('agent_configs', swipe, 'stopped') }
    until_true('Stop kept the permission') { !grants.call.key?(swipe) }
    revoked = journal.find { |row| row['ev'] == 'submit_grant_revoked' && row['step'] == swipe }
    abort "submit_grant_revoked #{revoked}" unless revoked && revoked['why'] == 'stopped by the user'
    # The task N that started Swipe hears that no change will come from that start.
    swipe_result = received(task_n, '[未提交] Swipe（')
    abort "Swipe's withdrawal for the task N #{swipe_result}" unless swipe_result.include?('用户停止了它的 N')
    # O-51 (orbit 18:24:20 Stop, 21:40:02 submit on the resumed session): the ledger keeps the
    # withdrawal and the stopped N hears about it first thing when it starts again.
    revocation = registry.dig('submit_revocations', swipe)
    abort "submit_revocations #{registry['submit_revocations']}" unless revocation && revocation['why'] == 'stopped_by_user' &&
      revocation.dig('grant', 'by') == task_n
    # O-52: opening the stopped N says so and names its start entry instead of a blank terminal.
    screen = screen('nmk:0.0')
    row = screen.lines.index { |line| line.include?('Swipe >_') }
    x = screen.lines[row].index('Swipe >_') + 'Swipe '.length + 1
    tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
    shown('Agent is stopped. Right-click → Start agent')
    abort 'the stopped N was started by opening it' if registry.dig('agent_configs', swipe, 'stopped') != true
    puts 'PASS O-52: the terminal of a stopped N reads "Agent is stopped. Right-click → Start agent"'
    # Close the pane first: node_menu clicks the first visible "Start agent", which would be the hint.
    tmux('send-keys', '-t', 'nmk:0.0', 'F7')
    until_true('the stopped pane did not close') { !screen('nmk:0.0').include?('Right-click → Start agent') }
    node_menu('Swipe', 'Start agent')
    received(swipe, '[提交授权已作废]')
    received(swipe, '用户停止了本 step 的 N')
    # The user answers a provider approval in Swipe while a turn runs: Swipe is present from now
    # on (its submit is judged, not drafted) and the turn stays gsdv's.
    long_turn(swipe, 3)
    File.write(prefix(swipe) + '.approval', '')
    user_submit_turn('Swipe', swipe, prompt: 'Approve')
    # The old 「任意一轮有效」 no longer holds: the refusal names the withdrawal and its reason,
    # not "ask the user to say it again".
    rejected(identity(swipe), '提交授权已作废', 'submit', 'development', 'Swipe gestures')
    _, refusal, = Open3.capture3(identity(swipe).slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'),
                                 @binary, 'nmk', 'submit', 'development', 'Swipe gestures')
    abort "the refusal still suggests saying it again: #{refusal}" if refusal.include?('再发一条') || !refusal.include?('用户停止了本 step 的 N')
    abort "the withdrawal note came twice: #{digests(swipe)}" unless count(swipe, '[提交授权已作废]') == 1
    puts 'PASS O-51: a withdrawn permission reaches the resumed N once ([提交授权已作废] + reason); its submit is refused with the withdrawal, not "say it again"'
    # The Quick actions grid truncates long captions to its column width.
    node_menu('navigation', 'Schedule all unfinished')
    until_true('Task menu resumed Swipe and sent again') { count(swipe, request) == 2 }
    abort "menu permission source #{grants.call}" unless grants.call.dig(swipe, 'by') == 'user'
    abort "a new permission kept the withdrawal #{registry['submit_revocations']}" if registry.dig('submit_revocations', swipe)
    abort 'duplicate start of Mouse' unless count(mouse, request) == 1
    abort 'Touch was asked again after its submit' unless count(touch, request) == 1
    # O-62 (orbit 00:50:20–00:52:20, 3df242): Start scheduling starts the N with its permission in
    # the first digest; the user stops it before that digest went out (here: still in its
    # connect turn), then starts it again. That digest carries the withdrawal only, not the
    # withdrawn permission ahead of it.
    node_menu('Swipe', 'Stop agent')
    until_true('Swipe not stopped again') { registry.dig('agent_configs', swipe, 'stopped') && !grants.call.key?(swipe) }
    sessions = File.readlines(prefix(swipe) + '.sessions').size
    connect = File.join(@log, 'connect-turn-gggggg')
    File.write(connect, '30')
    node_menu('Swipe', 'Start scheduling')
    until_true('Swipe did not start in a connect turn') { File.readlines(prefix(swipe) + '.sessions').size > sessions }
    until_true('Start scheduling did not grant') { grants.call.key?(swipe) }
    revoked_rows = -> { journal.count { |row| row['ev'] == 'submit_grant_revoked' && row['step'] == swipe } }
    before = revoked_rows.call
    node_menu('Swipe', 'Stop agent')
    until_true('the undelivered permission was not withdrawn') { revoked_rows.call > before }
    File.delete(connect)
    abort "the permission went out before the Stop: #{digests(swipe).last}" unless count(swipe, request) == 2
    node_menu('Swipe', 'Start agent')
    until_true('the withdrawal did not reach the restarted N') { count(swipe, '[提交授权已作废]') == 2 }
    sleep 1.5
    abort "the withdrawn permission came with its withdrawal: #{digests(swipe).last}" unless count(swipe, request) == 2
    puts 'PASS O-62: a permission withdrawn before its N saw it is dropped; the restarted N gets only [提交授权已作废]'
    # The user's own grants (tree menu) report to nobody; the task N's results came once each.
    abort "task N results #{digests(task_n).grep(/\[(已|未)提交\]/)}" unless count(task_n, '[已提交] Touch（') == 1 && count(task_n, '[未提交] Swipe（') == 1
    puts 'PASS results: the task N got [已提交] Touch（…）已提交为 c… and [未提交] Swipe（…）once each; the user-granted withdrawals told it nothing'
    node_menu('Shipped', 'Start agent')
    identity(shipped)
    node_menu('navigation', 'Stop completed Step agen')
    until_true('only completed Step stopped') { registry.dig('agent_configs', shipped, 'stopped') }
    # Keyboard was already developing (c1): the scheduling menus had nothing to send it. Its
    # pending delivery may make gsdv start it to prepare, never with a submit request.
    abort 'sent a submit request to a Step N with nothing to send' if count(keyboard, request) > 0
    keyboard_starts = journal.select { |row| row['ev'] == 'start' && row['agent'] == keyboard }.size
    keyboard_prepares = journal.count { |row| row['ev'] == 'prepare' && row['agent'] == keyboard && row['state'] == 'started' }
    abort "Keyboard started other than to prepare: #{keyboard_starts} starts, #{keyboard_prepares} prepares" unless keyboard_starts == keyboard_prepares
    [task_n, touch, swipe, mouse].each { |id| cli(identity(id), 'show') }
    node_menu('Mouse', 'Start scheduling')
    until_true('explicit Step request delivered for an open change') { count(mouse, request) == 2 }
    puts 'PASS Step context submit, Task chat and context start, completed-only stop'
    puts 'PASS O-46: start-steps records one-time permissions that survive a following digest; a submit uses one up; the user Stop revokes it'
    tmux('kill-session', '-t', 'nmk')
    return
  end

  # Start the non-descendants first (they move the selection), then the desktop chain.
  # The compact tree shows the repository as [ ▤ ] and the current project in the header;
  # other projects are in its ▾ picker.
  node_menu('[ ▤ ]', 'Start agent')
  identity(repo_n)
  # The workspace N's row sits above the repository row.
  header, row = until_true('project picker') do
    screen('nmk:0.0').lines.each_with_index.find { |l, _| l.include?('▤') && l.include?('▾') }
  end
  x = header.index('▾', header.index('▤') + 1) + 1
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
  node_menu('server', 'Start agent')
  identity(server_n)
  tmux('send-keys', '-t', 'nmk:0.0', 'Home')
  %w[Right Right Right].each { |key| tmux('send-keys', '-t', 'nmk:0.0', key) }
  shown('Keyboard')
  node_menu('Keyboard', 'Start agent')
  kb = identity(keyboard)
  digest = received(keyboard, 'delivery c1 round 1')
  hold_n = prefix(keyboard) + '.hold-before-ready'
  File.write(hold_n, '')
  begin
    long_turn(keyboard, 0.1)
    # An animated title colors each character, so its raw row no longer holds the label
    # as one run; the idle sibling Mouse stays plain.
    until_true('Step N animates its own title, Task and Project in the tree') do
      raw = screen('nmk:0.0', '-e').lines
      plain = raw.map { |r| r.gsub(/\e\[[0-9;:]*m/, '') }
      %w[desktop navigation Keyboard].all? do |label|
        at = plain.index { |r| r.include?(label) }
        at && !raw[at].include?(label)
      end && raw.any? { |r| r.include?('Mouse') }
    end
  ensure
    FileUtils.rm_f(hold_n)
  end
  until_true('Step N titles return to their normal color') do
    raw = screen('nmk:0.0', '-e').lines
    plain = raw.map { |r| r.gsub(/\e\[[0-9;:]*m/, '') }
    %w[desktop navigation Keyboard].all? { |label| (at = plain.index { |r| r.include?(label) }) && raw[at].include?(label) }
  end
  abort "step N lacks its open question: #{digest}" unless digest.include?('decision d1') && digest.include?('Which shortcut opens search?')
  node_menu('navigation', 'Start agent')
  tn = identity(task_n)
  node_menu('desktop', 'Start agent')
  pn = identity(project_n)
  view = cli(pn, 'show')
  abort "project N still lists c1: #{view['changes'].keys}" unless view['changes'].keys.sort == %w[c2 c3]
  abort "project N still has d1: #{view['pending_decisions']}" unless view['pending_decisions'].empty?
  abort "nodes lack kinds: #{view['nodes']}" unless view['nodes'].map { |n| n['kind'] }.sort == %w[project step step task]
  abort "a ### heading became a node: #{view['nodes']}" if view['nodes'].any? { |n| n['id'] == nested }
  abort "the ignored c9 changed: #{registry.dig('changes', 'c9')}" unless registry.dig('changes', 'c9', 'source_n') == nested
  puts 'PASS round 7: a step N that was not running gets its open change and question on opening'

  # Development comes only from a step's N, for its own step; the delivery returns there.
  rejected(tn, '开发变更由 step 的 N 提交', 'submit', 'development', 'Task-wide work')
  rejected(pn, '开发变更由 step 的 N 提交', 'submit', 'development', 'Project-wide work')
  rejected(pn, '--node', 'submit', 'development', 'For the step', '--node', keyboard)
  rejected(pn, '--node', 'submit', 'smoke', 'For the step', '--node', keyboard)
  # Enter while the N's turn runs answers the provider (an approval, a queued message); it
  # reaches the terminal through the input event but does not open a user turn. That Enter is
  # the user's first line here, so Keyboard is present from now on (before it, a submit of this
  # silent N would only be a draft) and the submits below are judged by who opened the turn.
  long_turn(keyboard, 3)
  # An approval answers a provider dialog: the provider records no user message for it, so
  # the turn stays gsdv's (a message steered into the turn would count, see nmk_multirepo O-24).
  File.write(prefix(keyboard) + '.approval', '')
  user_submit_turn('Keyboard', keyboard, reply_tab: true, prompt: 'Approve')
  rejected(kb, '不是由用户开启', 'submit', 'development', 'Typed during a turn')
  rejected(kb, '不是由用户开启', 'submit', 'development', 'Automatic checkout')
  until_true('the keyboard turn did not end') { File.exist?(prefix(keyboard) + '.busy-done') }
  until_true('the keyboard N did not become idle') do
    journal.reverse.find { |row| row['agent'] == keyboard && %w[busy idle].include?(row['ev']) }&.fetch('ev') == 'idle'
  end
  user_submit_turn('Keyboard', keyboard, reply_tab: true)
  submitted = cli(kb, 'submit', 'development', 'Keyboard shortcuts')
  change = submitted.fetch('change_id')
  abort "development source #{submitted}" unless submitted['source_n'] == keyboard
  m1 = identity('m1')
  first = received('m1', "submit #{change} development plan 0 from #{keyboard}")
  abort "submit digest lacks the K portrait: #{first}" unless first.include?("K 画像（#{change} · step Keyboard") &&
                                                             first.include?('- 还没有 K') && first.include?('--to K` or `--new`')
  # Round 9: development names its K (D9); --to and --new exclude each other.
  rejected(m1, 'needs --to K or --new', 'dispatch', change, 'Implement the shortcuts', '--plan', '0')
  rejected(m1, 'exclude each other', 'dispatch', change, 'x', '--plan', '0', '--new', '--to', 'k1')
  rejected(m1, 'pass its plan', 'dispatch', change, 'x', '--plan', '7', '--new')
  abort "a refused dispatch created a K: #{registry['workers']}" unless registry.fetch('workers', {}).empty?
  worker = cli(m1, 'dispatch', change, 'Implement the shortcuts', '--plan', '0', '--new', '--provider', 'claude').fetch('worker_id')
  k = identity(worker)
  abort "M's --provider overrode the user's menu choice: #{registry['providers']}" unless worker == 'k1' &&
    registry.dig('providers', worker) == 'codex' && registry.dig('dispatch_providers', worker) == 'claude'
  abort "k1 did not launch with its K effort: #{k['argv']}" unless JSON.parse(k['argv']).include?('model_reasoning_effort="medium"')
  abort 'K injected a Cargo directory' if k.key?('CARGO_TARGET_DIR')
  received(worker, 'Implement the shortcuts')
  worktree = registry.dig('worktrees', worker, 'path')
  abort 'the worktree did not check out the change branch' unless git(worktree, 'branch', '--show-current').strip == registry.dig('changes', change, 'branches', worker)
  rejected(k, '--evidence', 'result', change, 'Unverified claim', '--plan', '0', '--evidence', '- [x] fabricated')
  3.times do |attempt|
    failed = cli(k, 'result', change, "Missing implementation #{attempt + 1}", '--plan', '0')
    abort "failed gate did not queue: #{failed}" unless failed['gate'] == 'queued'
    until_true("gate failure #{attempt + 1} was not persisted") do
      if attempt < 2
        registry.dig('changes', change, 'suite_failures')&.size == attempt + 1
      else
        digests('m1').any? { |digest| digest.include?("#{change} failed three consecutive Suite runs") }
      end
    end
  end
  abort 'failed gate opened a review' if registry.dig('changes', change, 'reviews')&.any?

  File.write(File.join(worktree, 'invalid-suite'), "invalid")
  git(worktree, 'add', '--', 'invalid-suite')
  git(worktree, 'commit', '-m', 'Temporarily invalidate the fixture runner')
  invalid = cli(k, 'result', change, 'Suite infrastructure unavailable', '--plan', '0')
  abort "invalid gate did not queue: #{invalid}" unless invalid['gate'] == 'queued'
  received('m1', "#{change} plan 0 gate Suite is held")
  held = until_true('the invalid gate was not held as a block item') do
    registry.dig('changes', change, 'blocks')&.find { |block| block['action'] == 'suite' }
  end
  abort "held gate left the ledger: #{registry.dig('changes', change, 'suite')}" unless registry.dig('changes', change, 'suite', 'state') == 'queued'
  abort 'a held gate recorded the result' if registry.dig('changes', change, 'results', worker)
  # The user continues it: one more run, still without valid evidence, so the item stays
  # with its reason updated (a new evidence directory) and its identity kept.
  rows = journal.size
  click_on('[Continue]')
  until_true('continue did not run the gate once more') do
    block = registry.dig('changes', change, 'blocks')&.find { |item| item['action'] == 'suite' }
    journal.drop(rows).any? { |row| row['ev'] == 'continue' && row['change'] == change } &&
      journal.drop(rows).any? { |row| row['ev'] == 'block' && row['change'] == change && row['new'] == false } &&
      block && block['id'] == held['id'] && block['reason'] != held['reason']
  end
  abort 'continue ran the gate more than once' unless journal.drop(rows).count { |row| row['ev'] == 'suite' && row['state'] == 'running' } == 1
  git(worktree, 'rm', '--', 'invalid-suite')
  git(worktree, 'commit', '-m', 'Restore the fixture runner')
  File.write(File.join(worktree, 'keys.txt'), "keys\n")
  rejected(k, 'uncommitted', 'result', change, 'Shortcuts done', '--plan', '0')
  git(worktree, 'add', '--', 'keys.txt')
  git(worktree, 'commit', '-m', 'Implement shortcuts')
  # One contract outcome per flag; nmk-run exiting 2 on its input (stale-catalog) fails the gate.
  {
    'missing-suite' => ->(report) { report.dig('cases', 'aaaaaa/k3f9', 'verdict') == 'missing' },
    'wrong-target' => lambda do |report|
      report.dig('cases', 'aaaaaa/b7q0', 'verdict') == 'failed' &&
        report.dig('cases', 'aaaaaa/b7q0', 'detail').include?('target mismatch')
    end,
    'stale-catalog' => lambda do |report|
      report['verdict'] == 'failed' && report['detail'].include?('rejected its input') &&
        report['detail'].include?("unknown NMK_SUITE 'keyboard-bench'")
    end
  }.each do |flag, expected|
    File.write(File.join(worktree, flag), flag)
    git(worktree, 'add', '--', flag)
    git(worktree, 'commit', '-m', "Exercise #{flag}")
    cli(k, 'result', change, flag, '--plan', '0')
    until_true("the #{flag} gate was not classified") do
      reports = Dir.glob(File.join(nmk_dir, 'evidence', change, '*', 'meta.json')).map { |file| JSON.parse(File.read(file)) }
      reports.any? { |report| expected.call(report['assessment']) }
    end
    git(worktree, 'rm', '--', flag)
    git(worktree, 'commit', '-m', "Clear #{flag}")
  end

  # Wait at a real recipe boundary so early progress is required for the test to proceed.
  FileUtils.rm_f(File.join(nmk_dir, 'fixture-hold.pid'))
  pause = File.join(nmk_dir, 'pause-fixture-probe')
  File.write(pause, '')
  args = [k.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'),
          @binary, 'nmk', 'run', change, '--plan', '0']
  progress_line = lambda do |pipe, pattern|
    Timeout.timeout(20) do
      loop do
        line = pipe.gets or raise "probe exited before #{pattern}"
        break line if pattern.match?(line)
      end
    end
  end
  settings_table_renders
  suite_limit(2, 1)
  # Ctrl-C reaches a foreground CLI, whose SIGINT is not ignored. A script started with `&` by a
  # non-interactive shell inherits SIGINT ignored, and so would these runs: install Ruby's
  # handler so the runs spawned below start with the default action, as from a terminal.
  trap('INT', 'DEFAULT')
  # Capture PIDs before Ctrl-C and verify both the recipe and the lease heartbeat exit.
  begin
    Open3.popen3(*args) do |_, _, first_log, first|
      evidence = progress_line.call(first_log, /Checking out/)[/\(evidence (.+)\)/, 1]
      runner = progress_line.call(first_log, /live case/)[/pid=(\d+)/, 1].to_i
      heartbeat = until_true('missing heartbeat PID') do
        pid_file = File.join(nmk_dir, 'fixture-hold.pid')
        File.read(pid_file).to_i if File.size?(pid_file)
      end
      Open3.popen3(*args) do |_, second_out, second_log, second|
        progress_line.call(second_log, /Waiting for a Suite worktree slot/)
        abort 'queued run started above limit 1' if IO.select([second_log], nil, nil, 0.3)
        suite_limit(1, 3)
        progress_line.call(second_log, /Waiting for exclusive resource desktop/)
        suite_limit(3, 1)
        Open3.popen3(*args) do |_, _, queued_log, queued|
          progress_line.call(queued_log, /Waiting for a Suite worktree slot/)
          abort 'new run started above the lowered limit' if IO.select([queued_log], nil, nil, 0.3)
          abort 'shrink killed running probes' unless first.alive? && second.alive?
          Process.kill('INT', queued.pid)
          abort 'queued probe survived Ctrl-C' if queued.value.success?
        end
        Process.kill('INT', first.pid)
        abort 'active probe survived Ctrl-C' if first.value.success?
        progress_line.call(second_log, /live case/)
        until_true('cancelled probe retained a process') { !alive?(runner) && !alive?(heartbeat) }
        abort 'partial probe diagnostics were lost' unless File.read(File.join(evidence, 'keyboard.stderr.log')).include?("pid=#{runner}")
        File.delete(pause)
        reply = JSON.parse(Timeout.timeout(20) { second_out.read })
        abort "waiting probe did not finish: #{reply}" unless second.value.success? && reply['probe'] == 'passed' &&
          File.file?(File.join(reply.fetch('evidence'), 'meta.json'))
      end
    end
  ensure
    FileUtils.rm_f(pause)
  end
  probe = cli(k, 'run', change, '--plan', '0')
  abort "reused probe slot did not pass: #{probe}" unless probe['probe'] == 'passed' &&
    probe['candidate'] == git(worktree, 'rev-parse', 'HEAD').strip
  probe_reports = Dir.glob(File.join(nmk_dir, 'evidence', change, '*', 'meta.json')).map { |f| JSON.parse(File.read(f)) }
  statuses = probe_reports.select { |item| item['purpose'] == 'probe' }.map { |item| item.dig('assessment', 'verdict') }
  abort "unexpected probe attempts: #{statuses}" unless statuses.sort == %w[cancelled passed passed]
  abort 'probe completion woke K again' if digests(worker).any? { |digest| digest.include?("Suite probe #{change}") }
  puts 'PASS streamed probe progress, queue cancellation, lease handoff and evidence'
  abort 'the second run slot was unused' if Dir.glob(File.join(nmk_dir, 'runs', 'workspace-*', 'r2', '.git')).empty?
  abort 'the lease was not released' if File.exist?(File.join(nmk_dir, 'fixture-desktop-lease'))
  # The gate is in the ledger before it runs: hold it before its lease, then check the
  # record, a repeat (duplicate) and another text (refused while the gate is in flight).
  hold = File.join(nmk_dir, 'hold-catalog')
  File.write(hold, '')
  begin
    result = cli(k, 'result', change, 'Shortcuts done', '--plan', '0')
    abort "gate was not queued: #{result}" unless result['gate'] == 'queued'
    run = until_true('the gate was not recorded before it ran') do
      suite = registry.dig('changes', change, 'suite')
      suite if suite && suite['state'] == 'running'
    end
    abort "gate record #{run}" unless run['purpose'] == 'gate' && run['worker'] == worker && run['text'] == 'Shortcuts done' &&
                                   run['head'] == git(worktree, 'rev-parse', 'HEAD').strip
    repeat = cli(k, 'result', change, 'Shortcuts done', '--plan', '0')
    abort "a repeated result was not a duplicate: #{repeat}" unless repeat['duplicate']
    rejected(k, 'still running', 'result', change, 'Shortcuts done differently', '--plan', '0')
  ensure
    FileUtils.rm_f(hold)
  end
  delivery = received(keyboard, "delivery #{change} round 1")
  abort "missing Suite evidence: #{delivery}" unless delivery.include?('aaaaaa/k3f9: Passed')
  runs = Dir.glob(File.join(nmk_dir, 'evidence', change, '*', 'meta.json')).to_h { |f| [File.dirname(f), JSON.parse(File.read(f))] }
  evidence = runs.values
  abort "missing gate and probe evidence: #{evidence}" unless evidence.count { |item| item['purpose'] == 'gate' } == 11 && evidence.count { |item| item.dig('assessment', 'verdict') == 'invalid' } == 4 && evidence.count { |item| item['purpose'] == 'probe' } == 3
  # The passed gate's evidence: each Suite's stdout and the project's files in its NMK_OUTPUT_DIR.
  gate_dir, = runs.find { |_, item| item['purpose'] == 'gate' && item.dig('assessment', 'verdict') == 'passed' }
  abort "no passed gate evidence: #{runs.keys}" unless gate_dir
  { 'keyboard' => 'aaaaaa/k3f9', 'keyboard-benchmark' => 'aaaaaa/b7q0' }.each do |suite, case_name|
    stdout = JSON.parse(File.read(File.join(gate_dir, "#{suite}.stdout.json")))
    abort "#{suite} stdout #{stdout}" unless stdout.dig('cases', case_name, 'status') == 'passed'
    report = File.read(File.join(gate_dir, 'output', suite, 'report.txt'))
    abort "#{suite} wrote no evidence into NMK_OUTPUT_DIR: #{report}" unless report == "#{suite} passed\n"
  end
  abort 'the delivery reached the project N' if digests(project_n).any? { |d| d.include?("delivery #{change}") }
  user_submit_turn('navigation', task_n)
  smoke = cli(tn, 'submit', 'smoke', 'Walk the navigation flow')
  abort "task smoke #{smoke}" unless smoke['source_n'] == task_n
  # Smoke is still dispatched by gsdv itself, without an M turn or a portrait.
  abort "smoke was not dispatched directly: #{smoke}" unless smoke['worker_id']
  abort 'smoke reached M' if digests('m1').any? { |d| d.include?("submit #{smoke['change_id']}") }
  until_true('task smoke not saved') { registry.dig('changes', smoke.fetch('change_id'), 'source_n') == task_n }
  puts 'PASS round 7: development only from a step N and its delivery returns there; --node is refused'

  # Round 8: while working on the keyboard change, M finds a defect in the mouse step. It
  # reports it to the mouse step's N (not running yet) instead of fixing it inside the change.
  rows = journal.size
  defect = 'Wheel scrolls twice per notch; repro: scroll the list once; impact: keyboard e2e flakes'
  rejected(kb, 'only a manager may report', 'report', change, 'bbbbbb', defect)
  rejected(m1, 'is the step of', 'report', change, 'aaaaaa', defect)
  rejected(m1, 'no node p001', 'report', change, 'p001', defect)
  # A task N is a valid report target now (a companion change for its N to turn into a step).
  reported = cli(m1, 'report', change, 'bbbbbb', defect)
  report_id = reported.fetch('decision_id')
  abort "report #{reported}" unless reported['source_n'] == mouse && reported['running'] == false
  again = cli(m1, 'report', change, mouse, defect)
  abort "repeated report #{again}" unless again['duplicate'] && again['decision_id'] == report_id
  saved = until_true('report not saved') { registry.dig('decisions', report_id) }
  abort "saved report #{saved}" unless saved['kind'] == 'report' && saved['source_n'] == mouse &&
                                        saved['change_id'] == change && saved['manager'] == 'm1' && saved['answer'].nil?
  abort "the change took on the fix: #{registry.dig('changes', change, 'workers')}" unless registry.dig('changes', change, 'workers') == [worker]
  row = until_true('report not journaled') { journal.drop(rows).find { |r| r['ev'] == 'report' } }
  abort "report row #{row}" unless row['agent'] == 'm1' && row['node'] == mouse && row['decision'] == report_id && row['change'] == change
  sleep 1
  abort 'the report reached the keyboard N' if digests(keyboard).any? { |d| d.include?("report #{report_id}") }
  puts 'PASS round 8: M reports a defect to another step N by step ID; duplicates and wrong targets are refused'

  # The mouse N was not running: the report started it to prepare. The user stops it, so it is
  # not running for the notify below.
  until_true('the report did not prepare the mouse N') do
    journal.any? { |r| r['ev'] == 'prepare' && r['agent'] == mouse && r['state'] == 'started' }
  end
  prepared_token = identity(mouse).fetch('GSDV_NMK_TOKEN')
  node_menu('Mouse', 'Stop agent')
  until_true('mouse N not stopped') { registry.dig('agent_configs', mouse, 'stopped') }
  # notify reaches the running descendants only (task N, keyboard N), not the stopped mouse
  # N nor the running repo and server Ns; a step N cannot notify.
  # The user talks to the project N first (opening it is not presence), so its notify goes out.
  user_submit_turn('desktop', project_n, prompt: '看看')
  rows = journal.size
  note = 'Project root: shortcuts move to the settings page'
  reply = cli(pn, 'notify', note)
  abort "notified #{reply}" unless reply['notified'].sort == [keyboard, task_n].sort
  [task_n, keyboard].each { |id| received(id, "[文档变更 from #{project_n}] #{note}") }
  sleep 1.5
  [repo_n, server_n, project_n].each do |id|
    abort "#{id} heard the notify" if digests(id).any? { |d| d.include?('文档变更') }
  end
  row = until_true('notify not journaled') { journal.drop(rows).find { |r| r['ev'] == 'notify' } }
  abort "notify row #{row}" unless row['agent'] == project_n && row['not_running'] == [mouse]
  rejected(kb, 'notify is for repo, project and task Ns', 'notify', 'Step text')
  node_menu('Mouse', 'Start agent')
  mn = until_true('mouse N did not start again') { identity(mouse).then { |id| id if id['GSDV_NMK_TOKEN'] != prepared_token } }
  sleep 2
  abort 'the stopped N got the notify later' if digests(mouse).any? { |d| d.include?('文档变更') }
  puts 'PASS round 7: notify reaches running descendants only; a step N cannot notify'

  # Round 8: the mouse N gets the report once on opening, decides on a fix of its own and
  # answers; the answer returns to M, and the fix is the mouse step's change.
  first = received(mouse, "report #{report_id} from m1")
  abort "report digest #{first}" unless first.include?(defect) && first.include?("while working on #{change}") &&
                                         first.include?("#{change} will not carry the fix")
  abort "pending report #{cli(mn, 'show')['pending_decisions']}" unless cli(mn, 'show').dig('pending_decisions', report_id, 'kind') == 'report'
  user_submit_turn('Mouse', mouse, reply_tab: true)
  fix = cli(mn, 'submit', 'development', 'Fix the double wheel scroll').fetch('change_id')
  fixes = [fix] + 6.times.map { |i| cli(mn, 'submit', 'development', "Mouse fix #{i + 2}").fetch('change_id') }
  drafted = cli(mn, 'answer', report_id, "Fix submitted as #{fix}")
  abort 'answer skipped draft confirmation' unless drafted['pending']
  abort 'draft already sent the answer' if registry.dig('decisions', report_id, 'answer')
  focus_reply_tab('Mouse')
  shown('[×]')
  frame = screen('nmk:0.0')
  discard_row = frame.lines.index { |line| line.include?('[×]') }
  tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;159;#{discard_row + 1}M\e[<0;159;#{discard_row + 1}m")
  until_true('the draft discard control did not remove the draft') { registry.dig('drafts', mouse).to_a.empty? }
  abort 'discard applied the draft' if registry.dig('decisions', report_id, 'answer')
  cli(mn, 'answer', report_id, "Fix submitted as #{fix}")
  confirm_drafts('Mouse', mouse)
  answer = received('m1', "answer #{report_id} about #{change} from #{mouse}")
  abort "answer to M #{answer}" unless answer.include?("Report: #{defect}") && answer.include?("Fix submitted as #{fix}")
  abort "fix source #{registry.dig('changes', fix)}" unless registry.dig('changes', fix, 'source_n') == mouse
  sleep 1
  abort 'the report was delivered twice' unless count(mouse, "report #{report_id}") == 1
  puts 'PASS round 8: the step N gets the report once, submits its own fix and the answer reaches M'

  # O-56 (orbit round 7, 00:48:12: the project N's notify about one step's interface table woke
  # the unrelated, running tags task N): `--to` names the affected node; it and the Ns on the
  # way down (the task) hear it, the running keyboard N does not.
  narrow = 'Project root: the wheel moves three lines per notch'
  reply = cli(pn, 'notify', narrow, '--to', 'bbbbbb')
  abort "narrowed notify #{reply}" unless reply['notified'].sort == [mouse, task_n].sort
  [task_n, mouse].each { |id| received(id, "[文档变更 from #{project_n}] #{narrow}") }
  sleep 1.5
  abort 'the keyboard N heard a notify meant for the mouse step' if digests(keyboard).any? { |d| d.include?(narrow) }
  rejected(pn, 'neither below you', 'notify', narrow, '--to', server_n)
  puts 'PASS O-56: notify --to reaches the named step and the task above it, not the other running step N'

  # Round 9: the K portrait. The keyboard step body names src/keys/; seven new Ks work on the
  # mouse fix, k2 touching keys.txt (the keyboard change's file) and k3 a file under src/keys/.
  # A second keyboard submit reaches M with a portrait: k1 (did this step) first, then k2 and
  # k3 by overlap, at most six K rows plus a count, both in-flight overlaps listed, context
  # and case status unknown until batches 3 and 2.
  FileUtils.mkdir_p(File.join(@workspace, 'src', 'keys'))
  File.write(File.join(@workspace, 'src', 'keys', 'map.rs'), "// keys\n")
  File.write(desktop + '/t001.task-navigation.md',
             "# Navigation\n\n## [ ]aaaaaa Keyboard\n\nKey handling lives in `src/keys/`.\n\n### 需要验证如下\n#### Shortcut opens case {#k3f9}\n#### benchmark Shortcut case 需要达到 p95 ≤ 300ms {#b7q0}\n\n### [ ]dddddd Nested heading\n\n## [ ]bbbbbb Mouse\n")
  fix_workers = fixes.map { |id| cli(m1, 'dispatch', id, "Implement #{id}", '--plan', '0', '--new').fetch('worker_id') }
  abort "new Ks #{fix_workers}" unless fix_workers == %w[k2 k3 k4 k5 k6 k7 k8]
  tree_of = lambda do |id|
    assigned = fixes.fetch(fix_workers.index(id))
    until_true("#{id} tree not on #{assigned}") { registry.dig('worktrees', id).then { |t| t['path'] if t && t['change'] == assigned } }
  end
  File.write(File.join(tree_of.('k2'), 'keys.txt'), "k2 keys\n")
  FileUtils.mkdir_p(File.join(tree_of.('k3'), 'src', 'keys'))
  File.write(File.join(tree_of.('k3'), 'src', 'keys', 'wheel.rs'), "// wheel\n")
  # The portrait reads k2's context from its rollout through the session gsdv registered; both
  # come after k2 starts, so the submit waits until gsdv has the session and the rollout the usage.
  until_true('k2 context not recorded') do
    thread = registry.dig('sessions', 'k2', 'codex')
    rollout = File.join(@home, '.codex', 'sessions', 'fixture', "rollout-#{thread}.jsonl")
    thread && File.file?(rollout) && File.read(rollout).include?('token_count')
  end
  user_submit_turn('Keyboard', keyboard, reply_tab: true)
  followup = cli(kb, 'submit', 'development', 'Keyboard follow-up').fetch('change_id')
  digest = received('m1', "submit #{followup} development plan 0")
  portrait = digest[digest.index("K 画像（#{followup}")..]
  rows = portrait.lines.select { |line| line.start_with?('- k') }
  abort "portrait rows not bounded: #{portrait}" unless rows.size == 6 && portrait.include?('- 另有 2 个 K 未列出')
  abort "k1 (this step) not first: #{portrait}" unless rows[0].start_with?('- k1 ') && rows[0].include?("本 step：#{change}")
  abort "overlap order: #{portrait}" unless rows[1].start_with?('- k2 ') && rows[1].include?('相关：keys.txt 1') &&
                                            rows[2].start_with?('- k3 ') && rows[2].include?('相关：src/keys/ 1')
  abort "k2 lacks the same-task change: #{rows[1]}" unless rows[1].include?("同 task：#{fix}")
  abort "context/worktree columns: #{rows[1]}" unless rows[1].include?('上下文：10%') && rows[1].include?('worktree：. 落后')
  conflicts = portrait[portrait.index('在途冲突：')..]
  # Each overlap names its lane (repository `.`, branch main).
  abort "in-flight overlaps: #{conflicts}" unless conflicts.include?("- #{fix} · . · main · k2：keys.txt 1") &&
                                                  conflicts.include?("- #{fixes[1]} · . · main · k3：src/keys/ 1") &&
                                                  conflicts.include?("- #{change} · . · main · k1：keys.txt 1")
  abort "case status / hint: #{portrait}" unless portrait.include?('case 状态：2/2 已实现') && portrait.include?('（仅供参考）')
  row = until_true('profile not journaled') { journal.find { |r| r['ev'] == 'profile' && r['change'] == followup } }
  abort "profile row #{row}" unless row['rows'] == 6 && row['ms'].is_a?(Integer)
  # show --workers rebuilds the same portrait for the change's M only, and counts as a show.
  rebuilt = cli(m1, 'show', '--workers', followup)
  abort "show --workers #{rebuilt}" unless rebuilt['text'].start_with?("K 画像（#{followup}") &&
                                         rebuilt.dig('profile', 'rows').map { |r| r['id'] }.first(3) == %w[k1 k2 k3] &&
                                         rebuilt.dig('profile', 'hidden') == 2
  rejected(kb, "#{followup} belongs to m1", 'show', '--workers', followup)
  cli(m1, 'dispatch', followup, 'Follow-up on the keyboard work', '--plan', '0', '--to', 'k1')
  fix_branch = registry.dig('changes', fix, 'branches').to_h.values.first
  reassigned = cli(m1, 'dispatch', fix, 'Continue the mouse fix', '--plan', '0', '--to', 'k1')
  abort "reassignment lost its branch: #{reassigned}" unless fix_branch && reassigned['branch'] == fix_branch
  until_true('the old K still owns the change') { registry.dig('changes', fix, 'workers') == ['k1'] }
  puts 'PASS round 9: development submit carries a bounded K portrait; show --workers; dispatch names --to or --new'

  abort 'an unaccepted change reached trunk' if File.exist?(File.join(@workspace, 'keys.txt'))
  File.write(File.join(@workspace, 'invalid-suite'), "invalid on landing")
  git(@workspace, 'add', '--', 'gsdv-spec', 'src', 'invalid-suite')
  git(@workspace, 'commit', '-m', 'Advance trunk after gate')
  File.write(File.join(@workspace, 'notes.txt'), "staged user notes\n")
  git(@workspace, 'add', '--', 'notes.txt')
  drafted = cli(kb, 'accept', change, '1')
  abort 'accept skipped draft confirmation' unless drafted['pending']
  abort 'draft landed before user confirmation' if File.exist?(File.join(@workspace, 'keys.txt'))
  confirm_drafts('Keyboard', keyboard)
  until_true('invalid landing did not hold the change') do
    registry.dig('changes', change, 'blocks')&.any? { |block| block['action'] == 'suite' } &&
      registry.dig('changes', change, 'suite', 'purpose') == 'land'
  end
  abort 'invalid landing advanced the worktree' if File.exist?(File.join(@workspace, 'keys.txt'))
  # `run` is the K's self-check only; it no longer resumes a held landing.
  rejected(m1, 'Worker is not assigned this change', 'run', change, '--plan', '0')
  git(@workspace, 'rm', '--', 'invalid-suite')
  git(@workspace, 'commit', '--only', '-m', 'Restore Suite environment', '--', 'invalid-suite')
  before = git(@workspace, 'rev-parse', 'HEAD').strip
  File.write(pause, '')
  advances = journal.count { |row| row['ev'] == 'trunk_advance' && row['change'] == change }
  focus_reply_tab('Keyboard')
  click_on('[Continue]')
  begin
    # Show the Step column in the running terminal while the landing recipe holds its lease.
    tmux('send-keys', '-t', 'nmk:0.0', 'Home', 'Right', 'Right', 'Right')
    until_true('Step landing badge') { screen('nmk:0.0').lines.any? { |row| row.include?('Keyb') && row.match?(/Merge recheck|⟳/) } }
  ensure
    FileUtils.rm_f(pause)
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
  abort "the landed change kept its block item: #{registry.dig('changes', change, 'blocks')}" if registry.dig('changes', change, 'blocks')&.any?
  abort 'the landing reset nothing' unless registry.dig('changes', change, 'suite_failures').to_a.empty?
  abort 'accepted step was not checked' unless File.read(doc).include?('## [x]aaaaaa Keyboard')
  abort 'squash used the wrong git identity' unless git(@workspace, 'log', '-1', '--format=%ae').strip == 'nmk@example.test'
  abort 'an unrelated staged file was lost' unless git(@workspace, 'diff', '--cached', '--name-only').split == ['notes.txt']
  abort 'the delivered file did not land' unless File.read(File.join(@workspace, 'keys.txt')) == "keys\n"
  until_true('landing badge did not clear') { screen('nmk:0.0').lines.none? { |row| row.include?('Keyb') && row.match?(/Merge recheck|⟳/) } }
  git(@workspace, 'restore', '--staged', '--', 'notes.txt')
  File.delete(File.join(@workspace, 'notes.txt'))
  evidence = Dir.glob(File.join(nmk_dir, 'evidence', change, '*', 'meta.json')).map { |f| JSON.parse(File.read(f)) }
  abort 'moving trunk bypassed the landing Suite' unless evidence.any? { |item| item['purpose'] == 'land' }

  old_fragment = File.join(root, 'old.md')
  new_fragment = File.join(root, 'new.md')
  File.write(old_fragment, 'Shortcut opens case')
  # A plain `## ` heading is step text now; a step heading is a node boundary and stays refused.
  File.write(new_fragment, "Shortcut opens case\n## [ ]eeeeee Background")
  rejected(kb, 'node boundary', 'spec', 'edit', 'aaaaaa', '--old-file', old_fragment, '--new-file', new_fragment)
  File.write(new_fragment, "Shortcut opens case (see #{change}.)")
  rejected(kb, 'ledger ID', 'spec', 'edit', 'aaaaaa', '--old-file', old_fragment, '--new-file', new_fragment)
  File.write(new_fragment, 'Shortcut and menu open case')
  rejected(mn, 'outside your requirement scope', 'spec', 'edit', 'aaaaaa', '--old-file', old_fragment, '--new-file', new_fragment)
  edited = cli(kb, 'spec', 'edit', 'aaaaaa', '--old-file', old_fragment, '--new-file', new_fragment)
  abort "spec edit did not uncheck an affected case: #{edited}" unless edited['unticked'] &&
    File.read(doc).include?('## [ ]aaaaaa Keyboard') && File.read(doc).include?('Shortcut and menu open case {#k3f9}')
  former = '#### Shortcut and menu open case {#k3f9}'
  latest = '#### Direct unapproved case {#k3f9}'
  edit = prefix(keyboard) + '.audit-edit'
  # N's documents live in its repository's spec checkout (G1=a); the audit looks there.
  spec_doc = until_true('spec checkout of the task missing') do
    Dir.glob(File.join(nmk_dir, 'spec', '*', 'gsdv-spec', 'ps', 'p001.desktop', 't001.task-navigation.md')).first
  end
  until_true('spec checkout did not follow the spec edit') { File.read(spec_doc).include?(former) }
  rows = journal.size
  publish_trigger(edit, {path: spec_doc, old: former, new: latest}.to_json)
  until_true('an attributed direct spec edit was not restored') do
    journal.drop(rows).any? { |row| row['ev'] == 'audit' && row['agent'] == keyboard && row['restored']&.any? }
  end
  abort 'the required text was not restored' unless File.read(spec_doc).include?(former)
  rows = journal.size
  File.write(edit, {path: spec_doc, old: former, new: latest, external: "\nUser changed the same document\n"}.to_json)
  until_true('an ambiguous edit was not reported') do
    journal.drop(rows).any? { |row| row['ev'] == 'audit' && row['agent'] == keyboard && row['observed']&.any? }
  end
  abort 'the user edit was reverted' unless File.read(spec_doc).include?('User changed the same document')
  File.write(spec_doc, git(@workspace, 'show', 'HEAD:gsdv-spec/ps/p001.desktop/t001.task-navigation.md'))
  puts 'PASS git-native dispatch, commit-required delivery, squash and staged edit preservation'

  # No migration: an old-style `--node` change added to the store stays with its N.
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
  # The project N's reply count includes c90 once the restarted gsdv projected the workflow.
  until_true('restarted gsdv did not load the workflow') do
    screen('nmk:0.0').lines.any? { |line| line.match?(%r{(?:\A|[\s/])desktop\s+2│}) }
  end
  sleep 1
  abort "an old --node change moved: #{registry.dig('changes', 'c90')}" unless registry.dig('changes', 'c90', 'source_n') == project_n
  until_true('expired evidence was not pruned') { !File.exist?(expired_dir) }
  abort 'evidence for an open change was pruned' unless File.exist?(live_dir)
  puts 'PASS round 7: an old --node change stays with its N; expired evidence is pruned'
  tmux('kill-session', '-t', 'nmk')
end

# Round blocks: a separate gsdv whose ledger starts with accepted changes in the land queue,
# a gate recorded as running and an M hold from an older store. The landing Suite of the
# queue head is held before its lease, so the next change waits (strict FIFO); without
# valid evidence it becomes a block item and the changes behind it land: a smoke change, a
# development change whose candidate changed in code (its landing Suite runs, squash and
# check-off in one advance), one whose candidate changed only in another step's document
# (no Suite), one refused by an uncommitted edit (a block item) and one whose step document
# is edited (lands without its check-off). The gate runs again after the restart and records
# its result. No timer looks at the shared checkout: a user commit stays unseen until a
# continue. [Continue] redoes an action once (still held: same item, new reason), `done` in
# the N continues its items, M's hold is released and its K told; the rail counts the items.
# Example: round_blocks(tmp, binary) in the tmux session "blocks".
def round_blocks(tmp, binary)
  root = File.join(tmp, 'b')
  @workspace = File.join(root, 'ws')
  other = File.join(root, 'other')
  @log = File.join(root, 'providers')
  @store = File.join(root, 'store', 'store.json')
  @home = File.join(root, 'home')
  @binary = File.join(root, 'gsdv')
  hold = File.join(root, 'hold-catalog')
  bin = File.join(root, 'bin')
  desktop = File.join(@workspace, 'gsdv-spec', 'ps', 'p001.desktop')
  FileUtils.mkdir_p([desktop, other, @log, File.dirname(@store), @home, bin], mode: 0o700)
  abort 'could not clone binary' unless system('cp', '-c', binary, @binary)
  system('codesign', '--force', '--sign', '-', @binary, out: File::NULL, err: File::NULL) if RUBY_PLATFORM.include?('darwin')
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  step = ->(id, title) { "## [ ]#{id} #{title}\n\n### 需要验证如下\n#### #{title} works case {##{id[0, 1]}001}\n\n" }
  File.write(File.join(@workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n\n目标分支：main\n意图：e2e\n")
  File.write(File.join(desktop, 'root.md'), "# Desktop\n")
  t001 = File.join(desktop, 't001.task-first.md')
  t002 = File.join(desktop, 't002.task-second.md')
  t003 = File.join(desktop, 't003.task-third.md')
  File.write(t001, "# First\n\n" + step.('aaaaaa', 'Alpha') + step.('bbbbbb', 'Beta') + "## [ ]cccccc Gamma\n\n" +
                   step.('gggggg', 'Gate') + step.('hhhhhh', 'Hotel'))
  File.write(t002, "# Second\n\n" + step.('dddddd', 'Delta') + step.('eeeeee', 'Echo'))
  File.write(t003, "# Third\n\n" + step.('ffffff', 'Foxtrot'))
  File.write(File.join(@workspace, 'Makefile'), ".PHONY: nmk-catalog nmk-run\nnmk-catalog:\n\t@exec ruby suite.rb catalog\nnmk-run:\n\t@test -n \"$$NMK_SUITE\" && test -d \"$$NMK_OUTPUT_DIR\" || { echo 'nmk-run: NMK_SUITE and NMK_OUTPUT_DIR are required' >&2; exit 2; }\n\t@exec ruby suite.rb run\n")
  # One Suite per step; a candidate holding `invalid-suite` gives no valid evidence, and a
  # catalog waits while the hold file exists (before any lease or run).
  File.write(File.join(@workspace, 'suite.rb'), <<~'SUITE')
    require 'json'
    steps = %w[aaaaaa bbbbbb dddddd eeeeee ffffff gggggg hhhhhh]
    if ARGV.first == 'catalog'
      hold = ENV.fetch('FIXTURE_HOLD')
      require 'timeout'
      Timeout.timeout(60) { sleep 0.05 while File.exist?(hold) }
      puts JSON.generate(suites: steps.map { |id| {name: "s#{id}", cases: ["#{id}/#{id[0]}001"]} })
      exit
    end
    if File.exist?('invalid-suite')
      warn 'simulated unavailable Suite runner'
      exit 3
    end
    id = ENV.fetch('NMK_SUITE').delete_prefix('s')
    puts JSON.generate(cases: {"#{id}/#{id[0]}001" => {status: 'passed'}})
  SUITE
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
    'c1' => {'a.txt' => "alpha\n", 'invalid-suite' => "invalid\n"},
    'c2' => {'b.txt' => "beta\n"},
    'c3' => {'c.txt' => "gamma\n"},
    'c4' => {'d.txt' => "delta\n"},
    'c5' => {'e.txt' => "echo\n", 'e2.txt' => "echo two\n"},
    'c6' => {'f.txt' => "foxtrot\n"},
    'c7' => {'g.txt' => "gate\n"},
  }
  heads = files.to_h { |id, paths| [id, branch.("nmk/#{id}", paths)] }
  # c4 passed its gate on a trunk that had c2 and c3 but not c3's check-off: at landing the
  # candidate differs only in t001 (another step's document), so its Suite is skipped.
  tested = branch.('scratch', files['c2'].merge(files['c3'], files['c4']))
  tested_tree = git(@workspace, 'rev-parse', "#{tested}^{tree}").strip
  git(@workspace, 'branch', '-D', 'scratch')
  task = 'n-root-r001-p001-t001'
  second = 'n-root-r001-p001-t002'
  third = 'n-root-r001-p001-t003'
  accepted = lambda do |id, source, kind, tree = nil|
    {source_n: source, manager: 'm1', kind: kind, text: "#{id} work", workers: ['k1'],
     dispatch_rounds: {k1: 0}, results: {k1: 'done'}, branches: {k1: "nmk/#{id}"},
     merges: {k1: {integrated: {files: files.fetch(id).keys}}},
     deliveries: {k1: {plan: 0, branch: "nmk/#{id}", head: heads.fetch(id), tested_tree: tree}.compact},
     reviews: [{round: 1, summary: 'done', results: {k1: 'done'}, status: 'accepted'}]}
  end
  changes = {
    c1: accepted.('c1', "#{task}-aaaaaa", 'development'),
    c2: accepted.('c2', "#{task}-cccccc", 'smoke'),
    c3: accepted.('c3', "#{task}-bbbbbb", 'development').merge(suite_failures: ['an older failure']),
    c4: accepted.('c4', "#{second}-dddddd", 'development', tested_tree),
    c5: accepted.('c5', "#{second}-eeeeee", 'development'),
    c6: accepted.('c6', "#{third}-ffffff", 'development'),
    # A gate recorded as running when gsdv stopped: it runs again from the start.
    c7: {source_n: "#{task}-gggggg", manager: 'm1', kind: 'development', text: 'c7 work', workers: ['k2'],
         dispatch_rounds: {k2: 0}, dispatch_seq: {k2: 1}, results: {}, branches: {k2: 'nmk/c7'},
         suite_failures: ['an earlier gate failure'],
         suite: {purpose: 'gate', worker: 'k2', plan: 0, head: heads.fetch('c7'), branch: 'nmk/c7',
                 text: 'Gate ready', state: 'running', attempt: 7}},
    # M's hold on k3's work until c1 lands: a block item only the user releases.
    c8: {source_n: "#{task}-hhhhhh", manager: 'm1', kind: 'development', text: 'c8 work', workers: ['k3'],
         dispatch_rounds: {k3: 0}, dispatch_seq: {k3: 2}, results: {},
         blocks: [{id: 8, action: {work: {agent: 'k3'}}, reason: 'waits for c1', since: 0}]},
  }
  # Every change was cut from the root repository's main lane.
  main_lane = {repo: '', branch: 'main'}
  changes.each_value { |change| change[:base] = main_lane }
  nmk = {enabled: true, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'},
         workers: {k1: {manager: 'm1', label: 'K1'}, k2: {manager: 'm1', label: 'K2'}, k3: {manager: 'm1', label: 'K3'}},
         changes: changes, lanes: [{key: main_lane, head: base}], land_queue: %w[c1 c2 c3 c4 c5 c6]}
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
         'GSDV_NMK_PARK_AFTER_SECS=600', "FIXTURE_HOLD=#{hold}"]
  command = Shellwords.join([*env, @binary, 'tui', '--fps', '30', '--agent=codex'])
  tmux('new-session', '-d', '-x', '200', '-y', '50', '-c', @workspace, '-s', 'nmk', "exec #{command}")
  @nmk_dir = until_true('journal folder missing') do
    Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).map { |f| File.dirname(f) }.first
  end
  landed = ->(id) { registry.dig('changes', id, 'landed_at') }

  # Open a reply tab by its node name (the rail shifts the list), e.g. open_tab.('Echo').
  open_tab = lambda do |tab|
    frame = until_true("reply tab #{tab}") { text = screen('nmk:0.0'); text if text.lines.any? { |line| reply_tab?(line, tab) } }
    row = frame.lines.index { |line| reply_tab?(line, tab) }
    x = column(frame.lines[row], tab) + 2
    tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
  end
  # Click the [Continue] of the reply tab led by a block item, e.g. continue_tab.('Alpha').
  continue_tab = lambda do |tab|
    frame = until_true("[Continue] for #{tab}") do
      text = screen('nmk:0.0')
      row = text.lines.index { |line| reply_tab?(line, tab) }
      text if row && text.lines[row + 1].to_s.include?('[Continue]')
    end
    row = frame.lines.index { |line| reply_tab?(line, tab) } + 1
    x = column(frame.lines[row], '[Continue]') + 2
    tmux('send-keys', '-l', '-t', 'nmk:0.0', "\e[<0;#{x};#{row + 1}M\e[<0;#{x};#{row + 1}m")
  end
  suite_rows = ->(id) { journal.select { |row| row['ev'] == 'suite' && row['change'] == id } }

  # The recorded gate starts again (a new attempt); the queue head's landing Suite runs and
  # the change behind it waits for it.
  until_true('the recorded gate did not run again') { suite_rows.('c7').any? { |row| row['state'] == 'running' && row['attempt'] != 7 } }
  until_true('the queue head landing Suite did not start') { suite_rows.('c1').any? { |row| row['state'] == 'running' && row['purpose'] == 'land' } }
  # While the gate is in flight, the same result is a duplicate and another text waits (G7).
  k2 = identity('k2')
  repeat = cli(k2, 'result', 'c7', 'Gate ready', '--plan', '0')
  abort "a repeated result was not a duplicate: #{repeat}" unless repeat['duplicate']
  rejected(k2, 'still running', 'result', 'c7', 'Gate ready, said differently', '--plan', '0')
  abort 'a repeated result started another gate' unless suite_rows.('c7').count { |row| row['state'] == 'running' } == 1
  sleep 1.5
  abort 'c2 landed while the queue head was in its Suite' if landed.('c2') || File.exist?(File.join(@workspace, 'b.txt'))
  File.delete(hold)

  # c1 has no valid evidence: a block item; the rest of the queue lands behind it.
  until_true('the invalid landing Suite was not held') { registry.dig('changes', 'c1', 'blocks')&.any? { |b| b['action'] == 'suite' } }
  until_true('changes behind the held head did not land') { %w[c2 c3 c4 c6].all? { |id| landed.(id) } }
  abort 'the held change landed' if landed.('c1') || File.exist?(File.join(@workspace, 'a.txt'))
  abort 'c2 did not land' unless File.read(File.join(@workspace, 'b.txt')) == "beta\n"
  t001_head = git(@workspace, 'show', "HEAD:gsdv-spec/ps/p001.desktop/t001.task-first.md")
  abort 'c3 was not checked off' unless t001_head.include?('## [x]bbbbbb Beta')
  land_runs = Dir.glob(File.join(nmk_dir, 'evidence', '*', '*', 'meta.json')).map { |f| JSON.parse(File.read(f)) }.select { |m| m['purpose'] == 'land' }
  abort "c3's candidate changed in code but skipped its Suite" unless land_runs.any? { |m| m['change'] == 'c3' }
  abort "c4's candidate changed only in another step's document but ran its Suite" if land_runs.any? { |m| m['change'] == 'c4' }
  %w[c3 c4].each do |id|
    advances = journal.select { |row| row['ev'] == 'trunk_advance' && row['change'] == id }
    abort "#{id} moved the trunk #{advances.size} times" unless advances.size == 1
  end
  abort 'c3 kept its failure count after landing' unless registry.dig('changes', 'c3', 'suite_failures').to_a.empty?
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
  until_true('the resumed gate did not record the result') { registry.dig('changes', 'c7', 'results', 'k2').to_s.start_with?("Gate ready\n\nSuite gate:\n") }
  abort 'the gate kept its ledger record' if registry.dig('changes', 'c7', 'suite')
  abort 'a passing gate cleared the failure count' unless registry.dig('changes', 'c7', 'suite_failures') == ['an earlier gate failure']
  # c7's delivery awaits a verdict: the lane rebuilt its trial worktree at the new path.
  trial = until_true('the lane did not rebuild its trial worktree') do
    lane['trial'] if lane.dig('trial', 'entries').to_a.any? { |entry| entry['change_id'] == 'c7' }
  end
  abort "trial path #{trial['path']}" unless File.fnmatch(File.join(nmk_dir, 'trial', 'ws-*', 'main-*'), trial['path']) &&
                                             File.exist?(File.join(trial['path'], 'g.txt'))
  puts 'PASS round blocks: gate record resumed; strict FIFO; held changes skipped; code-only vs document-only Suite; one advance per landing; deferred check-off'

  # The canvas and the rail show the held work: the steps, their task, the workspace entry.
  until_true('the rail does not count the block items') do
    screen('nmk:0.0').lines.any? { |line| line.include?('b/ws Blocked 3') }
  end
  tmux('send-keys', '-t', 'nmk:0.0', 'Home', 'Right', 'Right')
  until_true('the task does not show its held changes') do
    screen('nmk:0.0').lines.any? { |line| line.include?('first >_') && line.match?(/(Blocked |×)c1, c8/) }
  end
  tmux('send-keys', '-t', 'nmk:0.0', 'Right')
  until_true('the held steps are not marked') do
    frame = screen('nmk:0.0')
    frame.lines.any? { |line| line.include?('Alpha') && line.include?('Blocked c1') } &&
      frame.lines.any? { |line| line.include?('Hotel') && line.include?('Blocked c8') }
  end
  until_true('the pending list lacks the block item') do
    frame = screen('nmk:0.0')
    frame.lines.any? { |line| reply_tab?(line, 'Alpha') } && frame.include?('Blocked  c1 Suite 被挡') && frame.include?('[Continue]')
  end
  puts 'PASS round blocks: steps, task, pending list and rail show the block items'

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

  # [Continue] on c1: its Suite runs once more, still without valid evidence: same item,
  # new reason. The continue also looks at the shared checkout (the user commit) and lets the
  # deferred check-off of c6 go in now that its document is committed.
  first = registry.dig('changes', 'c1', 'blocks').find { |b| b['action'] == 'suite' }
  rows = journal.size
  continue_tab.('Alpha')
  until_true('continue did not redo the Suite once') do
    now = registry.dig('changes', 'c1', 'blocks')&.find { |b| b['action'] == 'suite' }
    now && now['id'] == first['id'] && now['reason'] != first['reason'] &&
      journal.drop(rows).any? { |row| row['ev'] == 'block' && row['change'] == 'c1' && row['new'] == false }
  end
  abort 'continue ran more than one Suite' unless journal.drop(rows).count { |row| row['ev'] == 'suite' && row['change'] == 'c1' && row['state'] == 'running' } == 1
  until_true('the continue did not look at the shared checkout') { lane['head'] != seen }

  # c5: the user reverts e.txt but edits e2.txt; continue -> still refused, reason updated.
  git(@workspace, 'checkout', '--', 'e.txt')
  File.write(File.join(@workspace, 'e2.txt'), "another user edit\n")
  open_tab.('Echo')
  continue_tab.('Echo')
  until_true('the still-refused landing kept its old reason') do
    now = registry.dig('changes', 'c5', 'blocks')&.find { |b| b['action'] == 'land' }
    now && now['id'] == c5['id'] && now['reason'].include?('e2.txt') && now['reason'] != c5['reason']
  end
  until_true('the deferred check-off did not go in') { !registry.dig('changes', 'c6', 'tick_pending') }
  abort 'c6 was not checked off' unless git(@workspace, 'show', 'HEAD:gsdv-spec/ps/p001.desktop/t003.task-third.md').include?('## [x]ffffff Foxtrot')

  # `done` in the Echo N continues its block items with its drafts. The user has meanwhile
  # switched the repository directory to a branch of their own: the directory no longer holds
  # main, so the landing only moves main (one CAS) and leaves the directory as it is.
  git(@workspace, 'checkout', '--', 'e2.txt')
  git(@workspace, 'switch', '-q', '-c', 'user-topic')
  echo = "#{second}-eeeeee"
  identity(echo)
  receipts = count(echo, '[NMK done]')
  input = prefix(echo) + '.stdin'
  prior = File.size?(input).to_i
  tmux('send-keys', '-l', '-t', 'nmk:0.0', 'done')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true('the Echo N did not see done typed and erased') { File.size?(input).to_i > prior && File.binread(input).byteslice(prior..).include?("done\x7f\x7f\x7f\x7f") }
  until_true('done did not continue the landing') { landed.('c5') }
  until_true('done did not report the continue') { count(echo, '[NMK done]') > receipts }
  abort 'c5 did not land on main' unless git(@workspace, 'show', 'main:e.txt') == "echo\n"
  abort 'c5 was not checked off on main' unless git(@workspace, 'show', 'main:gsdv-spec/ps/p001.desktop/t002.task-second.md').include?('## [x]eeeeee Echo')
  abort 'the landing moved the directory off its branch' unless git(@workspace, 'branch', '--show-current').strip == 'user-topic'
  abort 'the landing wrote into the directory on another branch' unless File.read(File.join(@workspace, 'e.txt')) == "base\n" &&
                                                                       git(@workspace, 'status', '--porcelain').empty?
  abort 'the landing was not a single ref move' unless lane['head'] == git(@workspace, 'rev-parse', 'main').strip
  abort "c5 kept its item: #{registry.dig('changes', 'c5', 'blocks')}" if registry.dig('changes', 'c5', 'blocks')&.any?
  git(@workspace, 'switch', '-q', 'main')
  abort 'c5 did not land' unless File.read(File.join(@workspace, 'e.txt')) == "echo\n"
  done = journal.reverse.find { |row| row['ev'] == 'done' && row['agent'] == echo }
  abort "done row #{done}" unless done && done['items'].any? { |item| item.include?('已继续') }
  tmux('send-keys', '-t', 'nmk:0.0', 'F7')

  # M's hold on c8: [Continue] releases it (gsdv cannot tell what it waited for).
  continue_tab.('Hotel')
  until_true('the hold on c8 was not released') { registry.dig('changes', 'c8', 'blocks').to_a.empty? }
  # The held K was not resumed at the start; it starts now and hears why.
  received('k3', 'The user released the hold on c8')
  until_true('the rail does not count the remaining item') do
    screen('nmk:0.0').lines.any? { |line| line.include?('b/ws Blocked 1') }
  end
  puts 'PASS round blocks: no polling; [Continue] redoes once and refreshes the reason; done continues (only moving main while the directory is on another branch); a hold is released'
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
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n意图：e2e\n")
  File.write(project + '/root.md', "# Desktop\n")
  File.write(project + '/t001.task-navigation.md', "# Navigation\n\n## [ ]aaaaaa Keyboard\n\n### 需要验证如下\n#### Keyboard flow case {#k3f9}\n")
  File.write(File.join(@workspace, 'Makefile'), ".PHONY: nmk-catalog nmk-run\nnmk-catalog:\n\t@exec ruby suite.rb catalog\nnmk-run:\n\t@exec ruby suite.rb run\n")
  File.write(File.join(@workspace, 'suite.rb'), <<~'SUITE')
    require 'json'
    if ARGV.first == 'catalog'
      puts JSON.generate(suites: [{name: 'keyboard', cases: ['aaaaaa/k3f9']}])
    else
      puts JSON.generate(cases: {'aaaaaa/k3f9' => {status: 'passed'}})
    end
  SUITE
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  leaf = 'n-root-r001-p001-t001-aaaaaa'
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: {enabled: false, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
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
  n = identity(leaf)
  user_submit_turn('Keyboard', leaf)
  fix = cli(n, 'submit', 'development', 'Shared fix').fetch('change_id')
  works = (1..3).map { |i| cli(n, 'submit', 'development', "Feature #{i}").fetch('change_id') }
  m1 = identity('m1')
  @nmk_dir = until_true('journal folder missing') do
    Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).map { |f| File.dirname(f) }.first
  end
  held = works.map { |change| cli(m1, 'dispatch', change, "Work on #{change}", '--plan', '0', '--new').fetch('worker_id') }
  abort "dispatch did not create k1..k3: #{held}" unless held == %w[k1 k2 k3]
  # Each K leaves uncommitted work and runs `depend FIX` in a turn of its own, then idles.
  held.zip(works).each do |k, change|
    identity(k)
    received(k, "Work on #{change}")
    tree = until_true("#{k} worktree") { registry.dig('worktrees', k, 'path') }
    File.write(File.join(tree, "#{k}-wip.txt"), "#{k} half done\n")
    publish_trigger(prefix(k) + '.run', ['depend', fix, '--change', change, '--plan', '0'].to_json)
    ran = until_true("#{k} depend did not run") { JSON.parse(File.read(prefix(k) + '.ran')) if File.exist?(prefix(k) + '.ran') }
    abort "#{k} depend: #{ran}" unless ran['status'].zero?
    sleep 0.3
  end
  abort "trees before the fix: #{registry['worktrees'].keys}" unless registry['worktrees'].keys.sort == held
  sleep 1.5
  # The fix's K needs a slot: k1, held and idle longest, yields its tree instead of k4 waiting for
  # a free K. k4 is in the queue at most while gsdv looks for lease holds among the running Ks.
  rows = journal.size
  abort 'dispatch of the fix' unless cli(m1, 'dispatch', fix, 'Make the shared fix', '--plan', '0', '--new').fetch('worker_id') == 'k4'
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

  # The user accepts the fix with `done`, which also continues the three holds of this N (the
  # release a landing of the fix would do by itself). The released Ks resume together: k2 and k3
  # keep their trees (no K released in the same batch takes another's), k1 waits for a slot and
  # gets the fix K's once that K is free, rebuilt from its branch with its wip, then reads the
  # release note and the deferred tell.
  k4_tree = k4.fetch('cwd')
  File.write(File.join(k4_tree, 'fix.txt'), "fix\n")
  git(k4_tree, 'add', '--', 'fix.txt')
  git(k4_tree, 'commit', '-qm', 'Shared fix')
  cli(k4, 'result', fix, 'Fix done', '--plan', '0')
  received(leaf, "delivery #{fix} round 1", 60)
  rows = journal.size
  starts = journal.count { |row| row['ev'] == 'start' && row['agent'] == 'k1' }
  verdict(n, 'accept', fix, 1)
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
  puts 'PASS O-47: done releases the holds; the released Ks resume together (no churn); k1 gets the free slot, rebuilt from its branch with its wip, then the deferred tell'
  tmux('kill-session', '-t', 'nmk')
end

# Round decisions (O-53 / O-54, orbit round 6 21:41–21:59): a separate gsdv. O-53 replays d24: the
# step N `request`s its task N (d1); k1 and k2 `depend d1` instead of idling after a progress; a
# quiet turn of a K that waits for d1 is not 「未交付」 and its card and the overview read 「等 d1」;
# M's `block … 等 d2` registers a decision as well, and withdrawing d2 releases k3 with 「d2 已撤回」;
# the task N answers d1 and the user types done: in that same step k1 and k2 are released with
# the answer and m1 is told. O-54: each plan's first dispatch records the spec commit; the step N
# edits the step while k1 works on plan 0 and is told the edit does not reach K; k1's show still
# gives the plan 0 snapshot (without the new text); the amend's plan 1 carries the new commit.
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
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n意图：e2e\n")
  File.write(project + '/root.md', "# Desktop\n")
  File.write(File.join(@workspace, doc), "# Navigation\n\n导航任务。\n\n## [ ]aaaaaa Keyboard\n\n按天统计完成数。\n\n### 需要验证如下\n#### Keyboard flow case {#k3f9}\n")
  File.write(File.join(@workspace, 'Makefile'), ".PHONY: nmk-catalog nmk-run\nnmk-catalog:\n\t@exec ruby suite.rb catalog\nnmk-run:\n\t@exec ruby suite.rb run\n")
  File.write(File.join(@workspace, 'suite.rb'), <<~'SUITE')
    require 'json'
    if ARGV.first == 'catalog'
      puts JSON.generate(suites: [{name: 'keyboard', cases: ['aaaaaa/k3f9']}])
    else
      puts JSON.generate(cases: {'aaaaaa/k3f9' => {status: 'passed'}})
    end
  SUITE
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  git(@workspace, 'commit', '-q', '-m', 'base')
  leaf = 'n-root-r001-p001-t001-aaaaaa'
  task = 'n-root-r001-p001-t001'
  File.write(@store, {active: 0, language: 'english', runtime_settings: {remote_server_enabled: false},
                      workspaces: [{path: @workspace, agent_kind: 'codex', nmk: {enabled: false, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}}}]}.to_json)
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
  n = identity(leaf)
  user_submit_turn('Keyboard', leaf)
  works = %w[A B C].map { |name| cli(n, 'submit', 'development', "统计 #{name}").fetch('change_id') }
  m1 = identity('m1')
  @nmk_dir = until_true('journal folder missing') do
    Dir.glob(File.join(File.dirname(@store), '**', 'events.jsonl')).map { |f| File.dirname(f) }.first
  end
  # 21:41:15 ogbyv0 `request d24`: the step N asks its task N to fix the day boundary's time zone.
  d1 = cli(n, 'request', task, '日界时区写进契约：按哪个时区归日？').fetch('decision_id')
  plan0 = git(@workspace, 'rev-parse', 'main').strip
  ks = works.map { |change| cli(m1, 'dispatch', change, "实现 #{change}；日界时区等 #{d1}", '--plan', '0', '--new').fetch('worker_id') }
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
    publish_trigger(prefix(k) + '.run', ['depend', d1, '--change', works[i], '--plan', '0'].to_json)
    ran = until_true("#{k} depend did not run") { JSON.parse(File.read(prefix(k) + '.ran')) if File.exist?(prefix(k) + '.ran') }
    abort "#{k} depend: #{ran}" unless ran['status'].zero? && ran['out'].include?("the user sends the answer to #{d1}")
    File.delete(prefix(k) + '.ran')
    until_true("#{k} hold does not wait for #{d1}") do
      registry.dig('changes', works[i], 'blocks').to_a.any? { |block| block['waits_for'] == [{'decision' => d1}] }
    end
    # O-60: a `depend` hold has no reason text; its label leads with what it waits for (below).
    reason = registry.dig('changes', works[i], 'blocks').to_a.find { |block| block['waits_for'] }['reason']
    abort "#{k} hold reason #{reason.inspect}" unless reason == ''
  end
  # O-61 (orbit 00:24:33: 「…click [Continue] there or type done here」 for k3's wait on d29): the
  # step N is told where d1 is answered (the task N it was requested from), not to continue it.
  hold_note = received(leaf, "#{works[0]} k1 等 #{d1} 答复")
  abort "hold note #{hold_note}" unless hold_note.include?("等 #{d1}：去 ") && hold_note.include?('t001') &&
                                       hold_note.include?('的 N 答复') && !hold_note.include?('tries it once more') &&
                                       hold_note.include?('`done` here does not touch it')
  puts "PASS O-61: the N of a change whose K waits for #{d1} is told to answer it at the task N, not [Continue] / done"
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
  d2 = cli(n, 'request', task, '统计口径要不要含已归档的任务？').fetch('decision_id')
  received('k3', "assignment #{works[2]} plan 0")
  blocked = cli(m1, 'block', works[2], '口径没定', '--worker', 'k3', '--wait', d2)
  abort "block reply #{blocked}" unless blocked['waits_for'] == [{'decision' => d2}]
  cli(n, 'withdraw', d2, '口径已在 step 里写明')
  released = received('k3', "released the hold on #{works[2]}")
  abort "k3 release lacks the withdrawal: #{released}" unless released.include?("#{d2} 已撤回：口径已在 step 里写明")
  received('m1', "#{d2} 已撤回")
  abort 'k1 was released by the withdrawal of another decision' if count('k1', 'released the hold') > 0
  puts "PASS O-53: m1's block --wait #{d2} waits for the decision; withdrawing #{d2} releases k3 with 「#{d2} 已撤回」 and tells m1"

  # Orbit round 7 addendum: `done` in the step N sends its other pending item (an amend of the third
  # change) but passes over the holds that wait for d1 (their release is gsdv's, on d1's answer).
  rows = journal.size
  drafted = cli(n, 'amend', works[2], '口径不含已归档的任务')
  abort "amend did not draft: #{drafted}" unless drafted['pending']
  # Both holds wait for d1: they are not items awaiting the user, so the N view lists no holds
  # (no 「Continue or type done to retry」); their K cards still read 等 d1.
  confirm_drafts('Keyboard', leaf, absent: 'Blocked ·')
  receipt = digests(leaf).select { |digest| digest.include?('[NMK done]') }.last
  abort "done receipt #{receipt}" unless receipt.include?('已发出') && !receipt.include?('已继续')
  abort 'done continued a hold that waits for d1' if journal.drop(rows).any? { |row| row['ev'] == 'continue' }
  abort 'k1 or k2 was released by done' if count('k1', 'released the hold') + count('k2', 'released the hold') > 0
  works[0, 2].each do |change|
    held = registry.dig('changes', change, 'blocks').to_a.any? { |block| block['waits_for'] == [{'decision' => d1}] }
    abort "#{change} lost its wait for #{d1} on done" unless held
  end
  puts "PASS done: the step N's done sends the amend of #{works[2]} and leaves the holds that wait for #{d1} alone"

  # 21:55:46 wj47 `answer d24` -> 21:55:57 the user's done: k1 and k2 go on with the answer.
  node_menu('navigati', 'Start agent') # the task column truncates its title
  tn = identity(task)
  received(task, "request #{d1}")
  # Opening is not presence: the user talks to the task N, so its request, withdraw and spec
  # edit below take effect at once.
  user_submit_turn('navigati', task, prompt: '看看')
  # O-57 (orbit 00:22:45: the api step N asked d29/d30 again while d28 to the task above it was
  # open; k3 then depended on d29): the step N's show lists what is already asked around it, its
  # own request and the open decisions of the nodes above; a K's show CHANGE lists them too.
  d3 = cli(tn, 'request', 'n-root-r001-p001', '统计口径要写进项目契约吗？').fetch('decision_id')
  around = cli(n, 'show').fetch('decisions_in_flight')
  abort "step N decisions_in_flight #{around}" unless around.dig(d1, 'scope') == 'own' && around.dig(d3, 'scope') == 'upper' &&
                                                     around.dig(d3, 'to') == 'n-root-r001-p001'
  seen = cli(identity('k1'), 'show', works[0]).fetch('node_decisions')
  abort "k1 node_decisions #{seen}" unless seen.dig(d1, 'scope') == 'own' && seen.dig(d3, 'scope') == 'upper'
  cli(tn, 'withdraw', d3, '口径留在 task 里')
  puts "PASS O-57: the step N and its K see #{d1} (own request) and #{d3} (the task N's request upward) before asking again"
  # O-58 (orbit 00:28:49: bftc wrote the contract while k3 waited for d28 and was told 「这次改动不会
  # 到 K」): the task N edits its contract while k1 and k2 wait for d1. The note lists both changes,
  # says d1's answer comes with the release and only the rest of the document needs the step N's amend.
  task_old = File.join(root, 'task-old.md')
  task_new = File.join(root, 'task-new.md')
  File.write(task_old, '导航任务。')
  File.write(task_new, '导航任务。日界按 Asia/Shanghai 的 00:00。')
  edited = cli(tn, 'spec', 'edit', task, '--old-file', task_old, '--new-file', task_new)
  works[0, 2].each_with_index do |change, i|
    line = edited['note'].to_s.lines.find { |l| l.start_with?("#{change}（") }
    abort "task N's note for #{change}: #{edited}" unless line&.include?("正由 k#{i + 1} 按 plan 0 的规格快照开发") &&
                                                        line.include?("#{d1} 的答复将随放行到 K") &&
                                                        line.include?('文档里除这些答复之外的改动不会到 K') &&
                                                        line.include?("告诉 #{change} 的 N")
  end
  puts "PASS O-58: the task N's contract edit while k1 / k2 wait for #{d1} says the answer comes with the release, the rest needs the step N's amend"
  drafted = cli(tn, 'answer', d1, 'Asia/Shanghai：日界按 Asia/Shanghai 的 00:00')
  abort "answer did not draft: #{drafted}" unless drafted['pending']
  rows = journal.size
  tab = until_true('task N reply tab') do
    # The reply tab, not the tree row (which reads 「navigation >_ …」 now that a title keeps 10 cells, O-56).
    screen('nmk:0.0').lines.find { |line| !line.include?('>_') && line.match?(/\A\S+ \/ [Nn]avigation\b|\A[Nn]avigation\b/) }
  end
  confirm_drafts(tab[/\A\S+(?: \/ [Nn]avigation)?/], task)
  %w[k1 k2].each_with_index do |k, i|
    note = received(k, "released the hold on #{works[i]}")
    abort "#{k} release lacks the answer: #{note}" unless note.include?("#{d1} 已答复") && note.include?('Asia/Shanghai')
    received('m1', "released the hold on #{works[i]}")
  end
  received(leaf, "answer #{d1}")
  released = journal.drop(rows).select { |row| row['ev'] == 'auto_continue' && row['why'].to_s.include?(d1) }.map { |row| row['change'] }
  abort "auto_continue rows for #{d1}: #{released}" unless released.sort == works[0, 2].sort
  until_true('the cards still read 等 d1') { card_waits.call.zero? }
  puts "PASS O-53: done on #{d1}'s answer releases k1 and k2 in the same step with 「Asia/Shanghai」, tells m1, and the requester gets the answer"
  # O-58: the release records d1's answer on the plan each K was on; it is part of that plan's basis
  # (show's spec.decisions, the release note says so). The withdrawn d2 recorded nothing.
  works[0, 2].each_with_index do |change, i|
    answers = until_true("#{change} plan 0 answers") { registry.dig('changes', change, 'plan_answers', '0') }
    abort "#{change} plan answers #{answers}" unless answers.size == 1 && answers[0]['decision'] == d1 &&
                                                    answers[0]['worker'] == "k#{i + 1}" && answers[0]['from'] == task &&
                                                    answers[0]['answer'].include?('Asia/Shanghai')
  end
  abort "withdrawn #{d2} recorded on #{works[2]}" if registry.dig('changes', works[2], 'plan_answers')
  abort 'k1 release note lacks the plan basis' unless received('k1', "released the hold on #{works[0]}").include?('本 plan 的规格依据')
  basis = cli(identity('k1'), 'show', works[0]).dig('spec', 'decisions')
  abort "k1 show spec.decisions #{basis}" unless basis.size == 1 && basis[0]['decision'] == d1 && basis[0]['plan'].zero?
  puts "PASS O-58: releasing k1 / k2 records #{d1}'s answer on plan 0 of #{works[0]} / #{works[1]}; k1's show lists it under spec.decisions"

  # O-54 (21:50:01 24edf0 `spec edit` before the amend): the step N changes the step while k1
  # develops plan 0. The reply says the edit does not reach K; k1's show keeps the plan 0 spec.
  old_frag = File.join(root, 'old.md')
  new_frag = File.join(root, 'new.md')
  File.write(old_frag, '按天统计完成数。')
  File.write(new_frag, '按天统计完成数，并返回 daily_window_end（数组末项日期）。')
  edited = cli(n, 'spec', 'edit', leaf, '--old-file', old_frag, '--new-file', new_frag)
  plan1 = git(@workspace, 'rev-parse', 'main').strip
  abort "spec edit did not commit: #{edited}" unless edited['commit'] == plan1 && plan1 != plan0
  line = edited['note'].to_s.lines.find { |l| l.start_with?("#{works[0]}（") }
  abort "spec edit lacks the in-development note: #{edited}" unless line&.include?('正由 k1 按 plan 0 的规格快照开发') &&
                                                                  line.include?("#{d1} 的答复已经到 K（plan 0 的规格依据）") &&
                                                                  line.include?("和用户确认后发 `gsdv nmk amend #{works[0]} TEXT`")
  shown_c1 = cli(identity('k1'), 'show', works[0])
  abort "k1 show is not the plan 0 snapshot: #{shown_c1['spec']}" unless shown_c1.dig('spec', 'plan') == 0 && shown_c1.dig('spec', 'commit') == plan0
  abort "k1 show still gives the latest document: #{shown_c1['node']}" if shown_c1['node'].key?('document')
  read = Open3.capture2(*Shellwords.split(shown_c1.dig('spec', 'read'))).first
  abort "plan 0 snapshot read: #{read}" unless read.include?('按天统计完成数。') && !read.include?('daily_window_end')
  mine = cli(identity('k1'), 'show').dig('assignments', works[0], 'spec', 'commit')
  abort "k1's own show: #{mine}" unless mine == plan0
  puts "PASS O-54: the step N's edit during development is told it does not reach k1 (amend); k1's show keeps the plan 0 snapshot without daily_window_end"

  # The user sends the amend: plan 1 starts, and its first dispatch carries the new commit.
  drafted = cli(n, 'amend', works[0], '加 daily_window_end：数组末项日期')
  abort "amend did not draft: #{drafted}" unless drafted['pending']
  confirm_drafts('Keyboard', leaf)
  until_true("#{works[0]} not on plan 1") { registry.dig('changes', works[0], 'amendments').to_a.size == 1 }
  # k1 still works on plan 0 and M has not redispatched: no --plan value works, and the refusal
  # says to stop and wait for the new assignment instead of retrying a plan number.
  k1_scope = identity('k1')
  stale = "#{works[0]} is now on plan 1 and M has not given you that assignment yet: stop work on #{works[0]} and end this turn"
  rejected(k1_scope, stale, 'progress', works[0], '仍按 plan 0 在做', '--plan', '0')
  rejected(k1_scope, stale, 'progress', works[0], '改报 plan 1', '--plan', '1')
  rejected(k1_scope, stale, 'ask', works[0], '日界按哪个时区？', '--plan', '0')
  puts "PASS stale plan: after the amend and before M's redispatch, k1's progress / ask on #{works[0]} are told to stop and wait for the new assignment"
  cli(m1, 'dispatch', works[0], '按 plan 1 加 daily_window_end', '--plan', '1', '--to', 'k1')
  specs = until_true('plan 1 snapshot not saved') { s = registry.dig('changes', works[0], 'plan_specs'); s if s&.key?('1') }
  abort "plan specs after the amend: #{specs}" unless specs.dig('0', 'commit') == plan0 && specs.dig('1', 'commit') == plan1
  received('k1', "Spec of plan 1: the step as of spec commit #{plan1}")
  rejected(k1_scope, "#{works[0]} is on plan 1 for you; use --plan 1", 'progress', works[0], '旧的计划号', '--plan', '0')
  puts "PASS stale plan: once k1 holds plan 1 of #{works[0]}, --plan 0 is told the plan number to use"
  shown_c1 = cli(identity('k1'), 'show', works[0])
  read = Open3.capture2(*Shellwords.split(shown_c1.dig('spec', 'read'))).first
  abort "plan 1 snapshot read: #{read}" unless shown_c1.dig('spec', 'plan') == 1 && read.include?('daily_window_end')
  puts "PASS O-54: after the user sends the amend, plan 1's dispatch records the new commit; k1 reads daily_window_end only from plan 1"
  abort "plan 1 basis lost #{d1}" unless shown_c1.dig('spec', 'decisions').to_a.map { |d| d['decision'] } == [d1]

  # O-58 (orbit 00:29: the api N offered to amend c34 for what k3 already had from d28): k2 delivers
  # its plan 0; the delivery note says the plan basis includes d1's answer and no amend is needed.
  k2 = identity('k2')
  k2_tree = k2.fetch('cwd')
  File.write(File.join(k2_tree, 'stats-b.txt'), "Asia/Shanghai\n")
  git(k2_tree, 'add', '--', 'stats-b.txt')
  git(k2_tree, 'commit', '-qm', 'Stats B')
  cli(k2, 'result', works[1], '按 d1 的日界统计', '--plan', '0')
  delivery = received(leaf, "delivery #{works[1]} round 1", 60)
  abort "delivery note lacks the plan basis: #{delivery}" unless delivery.include?("plan 依据包含放行时 K 收到的决策答复：#{d1}（#{task}）") &&
                                                                 delivery.include?('不要为 K 已收到的答复再发 amend')
  reviewed = cli(n, 'show', works[1]).dig('spec', 'decisions').to_a
  abort "the N's show of #{works[1]}: #{reviewed}" unless reviewed.map { |d| d['decision'] } == [d1]
  puts "PASS O-58: #{works[1]}'s delivery tells the step N its plan 0 basis includes #{d1}'s answer (no amend); the N's show lists it"
  tmux('kill-session', '-t', 'nmk')
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@socket = "gsdv-nmk-protocol-#{Process.pid}"
# Detached runners this test made agents start; killed in `ensure` if gsdv missed one.
@children = []
dir = Dir.mktmpdir('nmk-protocol', '/tmp')
begin
  tmp = File.realpath(dir)
  # NMK_PROTOCOL_ONLY=main skips the separate rounds (round 7, blocks) and runs the main gsdv.
  unless ENV['NMK_PROTOCOL_ONLY'] == 'main'
    round_decisions(tmp, binary) if [nil, 'decisions'].include?(ENV['NMK_PROTOCOL_ONLY'])
    exit if ENV['NMK_PROTOCOL_ONLY'] == 'decisions'
    round_yield(tmp, binary) if [nil, 'yield'].include?(ENV['NMK_PROTOCOL_ONLY'])
    exit if ENV['NMK_PROTOCOL_ONLY'] == 'yield'
    round7(tmp, binary) unless ENV['NMK_PROTOCOL_ONLY'] == 'blocks'
    exit if %w[round7 step-starts].include?(ENV['NMK_PROTOCOL_ONLY'])
    round_blocks(tmp, binary)
    exit if ENV['NMK_PROTOCOL_ONLY'] == 'blocks'
  end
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
  File.write(@workspace + '/gsdv-spec/r001.root.md', "# Requirements\n\n目标分支：main\n意图：e2e\n")
  File.write(project + '/root.md', "# Desktop\n")
  File.write(project + '/t001.task-navigation.md', "# Navigation\n\n## [ ]aaaaaa Keyboard\n\n### 需要验证如下\n#### Keyboard flow case {#k3f9}\n")
  File.write(File.join(@workspace, 'Makefile'), ".PHONY: nmk-catalog nmk-run\nnmk-catalog:\n\t@exec ruby suite.rb catalog\nnmk-run:\n\t@test \"$$NMK_SUITE\" = keyboard && test -d \"$$NMK_OUTPUT_DIR\" || { echo 'nmk-run: NMK_SUITE must be keyboard and NMK_OUTPUT_DIR a directory' >&2; exit 2; }\n\t@exec ruby suite.rb run\n")
  File.write(File.join(@workspace, 'suite.rb'), <<~'SUITE')
    require 'json'
    case_name = 'aaaaaa/k3f9'
    abort 'the Suite lost the project build environment' unless ENV['CARGO_TARGET_DIR'] == 'project-defined'
    if ARGV.first == 'catalog'
      puts JSON.generate(suites: [{name: 'keyboard', cases: [case_name]}])
    else
      puts JSON.generate(cases: {case_name => {status: 'passed'}})
    end
  SUITE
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
  # An ignored project output stays in the shared checkout.
  File.write(@workspace + '/.gitignore', "target/\n")
  FileUtils.mkdir_p(@workspace + '/target/debug')
  File.write(@workspace + '/target/debug/project-output', 'local')
  git(@workspace, 'init', '-q', '-b', 'main')
  git(@workspace, 'config', 'user.name', 'NMK Fixture')
  git(@workspace, 'config', 'user.email', 'nmk@example.test')
  git(@workspace, 'add', '-A')
  # Model a trunk committed with exact bytes, then let hostile user configuration
  # try to rewrite those bytes while NMK checks out the worker.
  stage_exact(@workspace, *@exact.keys)
  git(@workspace, 'commit', '-q', '-m', 'base')
  leaf = 'n-root-r001-p001-t001-aaaaaa'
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
  nmk = {enabled: false, managers: {m1: 'M1'}, intents: {'e2e' => 'm1'}, workers: {k1: {manager: 'm1', label: 'Legacy', active: {change: 'c1', seq: 0}}},
         changes: {c0: accepted,
                   c1: {source_n: leaf, manager: 'm1', kind: 'development', text: 'Legacy work',
                        workers: ['k1'], instructions: {k1: 'Finish the legacy work'}, results: {}}},
         resources: {desktop: [{id: 'grant1', change_id: 'c1', worker: 'k1', plan: 0}]},
         sessions: {m1: {codex: m1_thread}, k1: {codex: k1_thread}}}
  # The workspace's own Agent runs on a named Codex provider; NMK sessions inherit it.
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
  received('k1', 'Finish the legacy work')
  sleep 1
  abort "m1 got more than the summary: #{digests('m1')}" unless digests('m1').size == 1
  abort "k1 got more than the summary: #{digests('k1')}" unless digests('k1').size == 1
  # Only open changes, no ledger dump of accepted work, and each closing tail exactly once.
  # The stored sessions predate the recorded role rules (an older gsdv): the same digest first
  # gives each resumed session the current rules once (O-31), then its recovery summary.
  %w[m1 k1].each do |id|
    abort "#{id} resumed without the rules update" unless digests(id).first.start_with?('[NMK digest') &&
                                                           digests(id).first.scan('[NMK 规则已更新]').size == 1
  end
  summary = digests('m1').first
  summary = summary[summary.index('[NMK recovery for m1]')..]
  abort "m1 summary lists accepted c0 or a full ledger: #{summary}" if summary.include?('c0 ') || summary.include?('Ledger delta')
  abort 'm1 tail repeated' unless summary.scan('gsdv already handled the mechanical routing').size == 1
  abort 'k1 tail repeated' unless digests('k1').first.scan('Act on the current plan only').size == 1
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
  n = identity(leaf)
  tmux('send-keys', '-l', '-t', 'nmk:0.0', 'Submit the changes')
  tmux('send-keys', '-t', 'nmk:0.0', 'Enter')
  until_true('the source N did not receive user input') do
    path = prefix(leaf) + '.stdin'
    File.file?(path) && File.binread(path).include?("Submit the changes\r")
  end

  # 2. Batch digest: a K question and an N submit inside one coalescing window -> one M turn.
  before = digests('m1').size
  # M is in a turn while both arrive, so they wait in one mailbox whatever the machine load
  # (the 300 ms window alone raced the background submit check under load).
  long_turn('m1', 2)
  # Sent concurrently: two sequential CLI launches of a debug binary can exceed the 300 ms window.
  ask = Thread.new { cli(k1, 'ask', 'c1', 'Keep the legacy flag?', '--plan', '0') }
  c2 = cli(n, 'submit', 'development', 'Feature A').fetch('change_id')
  ask.value
  digest = received('m1', 'Feature A')
  abort "not one batched digest: #{digests('m1').drop(before)}" unless digests('m1').size == before + 1 &&
    digest.include?('· 2 events') && digest.include?('Keep the legacy flag?')
  rejected(n, '--node', 'submit', 'smoke', 'x', '--node', 'n-root-r001-p001-t001')
  puts 'PASS batch: K question and N submit arrive as one M digest'

  # 3. No in-turn polling: the 4th show in one turn is refused.
  errors = 4.times.map do
    env = m1.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
    Open3.capture3(env, @binary, 'nmk', 'show')[1]
  end
  abort "show was not limited: #{errors}" unless errors.last.include?('Stop polling')
  cli(m1, 'answer', 'q1', 'Keep it')
  received('k1', 'Keep it')

  # 4. Dispatch creates k2 (k1 is busy) in its own worktree; await turns a gated result
  # into an M wake instead of the automatic review.
  dispatched = cli(m1, 'dispatch', c2, 'Implement feature A', '--plan', '0', '--new')
  abort "dispatch reused a busy K: #{dispatched}" unless dispatched.fetch('worker_id') == 'k2'
  k2 = identity('k2')
  tree = until_true('k2 worktree not saved') { registry.dig('worktrees', 'k2', 'path') }
  abort "k2 did not start in its worktree: #{k2['cwd']} vs #{tree}" unless tree && k2.fetch('cwd') == tree
  abort 'K lost the project build environment' unless k2['CARGO_TARGET_DIR'] == 'project-defined'
  abort 'NMK created a worker build directory' if File.exist?(File.join(nmk_dir, 'build', 'k2'))
  until_true('k2 session provider not recorded') { registry.dig('session_providers', 'k2', 'codex') == 'fixtureprov' }
  received('k2', 'Implement feature A')
  abort 'await did not register' unless cli(m1, 'await', c2).fetch('awaiting')
  same_bytes!(tree, @workspace, @exact.keys, 'k2 worktree')
  File.write(File.join(tree, 'feature.txt'), "feature A\n")
  File.binwrite(File.join(tree, 'win.bat'), @exact['win.bat'] + "echo k2\r\n")
  File.binwrite(File.join(tree, 'k2.bin'), "\x00\r\n\xff".b)
  stage_exact(tree, 'feature.txt', 'win.bat', 'k2.bin')
  git(tree, 'commit', '-qm', 'Feature A')
  cli(k2, 'result', c2, 'Feature A done', '--plan', '0')
  received('m1', "result #{c2} plan 0")
  # The result goes to the integration worktree, not to the shared checkout.
  until_true('integrated status missing') { integrated.(c2, 'k2') }
  @integration = lane.dig('trial', 'cwd')
  abort "integration worktree at #{@integration}" unless File.fnmatch(File.join(nmk_dir, 'trial', 'workspace-*', 'main-*'), @integration)
  abort 'feature.txt missing from the integration worktree' unless File.exist?(File.join(@integration, 'feature.txt'))
  abort 'feature.txt reached the shared checkout before acceptance' if File.exist?(File.join(@workspace, 'feature.txt'))
  same_bytes!(@integration, tree, %w[win.bat k2.bin feature.txt], 'integration worktree')
  same_bytes!(@integration, @workspace, @exact.keys - ['win.bat'], 'integration worktree')
  abort 'trial checkout copied ignored output' if File.exist?(File.join(@integration, 'target'))
  abort 'NMK created a Suite build directory' unless Dir.glob(File.join(nmk_dir, 'runs', '**', 'target-r*')).empty?
  abort 'awaited change went to review' if registry.dig('changes', c2, 'reviews')
  # The desktop queue is gone: `--needs` is an unknown flag now.
  rejected(m1, 'unexpected arguments', 'dispatch', c2, 'x', '--plan', '0', '--needs', 'desktop')
  puts 'PASS show limit, await wake, per-K worktree with project-owned build settings, result in the integration worktree only'
  # NMK_PROTOCOL_ONLY=worktree stops after the worktree cases (restart and batch run first as setup).
  exit if ENV['NMK_PROTOCOL_ONLY'] == 'worktree'

  # 5. k1 resumes its open c1 from trunk with the previously accepted c0 already there.
  # A passing Suite and one K send the result straight to N.
  abort 'k1 resumed without the landed c0' unless File.read(File.join(k1_tree, 'legacy.txt')) == "legacy\n"
  quiet('m1') do
    cli(k1, 'result', 'c1', 'Legacy done', '--plan', '0')
    received(leaf, 'delivery c1 round 1')
  end
  until_true('legacy work was sent again') { registry.dig('changes', 'c1', 'merges', 'k1') == 'empty' }
  # 6. Return goes back to the same K with the user's words; M is not woken.
  quiet('m1') do
    verdict(n, 'return', 'c1', 1, 'Please also handle the empty state.')
    received('k1', "Their feedback, verbatim:\nPlease also handle the empty state.")
  end
  # O-67: gsdv re-dispatched the return itself, so the assignment is signed by gsdv, not m1, and
  # the journal says so (M's own dispatches are its `dispatch` command rows).
  received('k1', 'assignment c1 plan 1 from gsdv')
  abort 'the return re-dispatch is signed by m1' if digests('k1').any? { |digest| digest.include?('assignment c1 plan 1 from m1') }
  until_true('no redispatch row by gsdv') do
    journal.any? { |row| row['ev'] == 'redispatch' && row['change'] == 'c1' && row['by'] == 'gsdv' && row['agent'] == 'k1' }
  end
  until_true('return did not open plan 1 on k1') { registry.dig('changes', 'c1', 'dispatch_rounds', 'k1') == 1 }
  # The redispatch reset k1's tree to the latest shared state in place; k1 keeps running there.
  until_true('k1 left its worktree') { identity('k1')['cwd'] == k1_tree }
  k1 = identity('k1')
  # 7. Smoke goes to the K that last delivered on this leaf and is free (k2), without M.
  user_submit_turn('Keyboard', leaf)
  quiet('m1') do
    c3 = cli(n, 'submit', 'smoke', 'Smoke the keyboard leaf').fetch('change_id')
    until_true('smoke not routed to k2') { registry.dig('changes', c3, 'workers') == ['k2'] }
    received('k2', 'Smoke the keyboard leaf')
    # 8. K<->K note: delivered to the peer, copied to the ledger, M not woken.
    cli(k1, 'tell', 'k2', 'The empty-state API is empty_view()', '--change', 'c1')
    received('k2', 'note from k1 about c1')
  end
  rejected(k1, 'tell goes from M', 'tell', 'm1', 'freeform to M')
  until_true('note missing from ledger') { registry.fetch('log', []).any? { |note| note['from'] == 'k1' && note['to'] == 'k2' } }
  # The next M digest carries the CC and the ledger delta.
  cli(k1, 'ask', 'c1', 'Which empty-state copy?', '--plan', '1')
  digest = received('m1', 'Which empty-state copy?')
  abort "digest lacks CC/delta: #{digest}" unless digest.include?('k1 -> k2: The empty-state API') && digest.include?('Ledger delta')
  puts 'PASS deterministic review, return redispatch, smoke routing and K<->K CC without waking M'

  # 9. A result that conflicts with trunk leaves conflict markers in the K's tree.
  # The merge brings in the user's commit without feature A of another change.
  File.write(File.join(@workspace, 'shared.txt'), "line one from the shared checkout\n")
  git(@workspace, 'commit', '-qm', 'Edit on trunk', '--', 'shared.txt')
  File.write(File.join(k1_tree, 'shared.txt'), "line one from k1\n")
  git(k1_tree, 'commit', '-qam', 'Edit on c1')
  rejected(k1, 'conflicts with the trunk', 'result', 'c1', 'Empty state handled', '--plan', '1')
  abort 'conflict markers missing' unless File.read(File.join(k1_tree, 'shared.txt')).include?('<<<<<<<')
  abort 'conflict reached the shared checkout' unless File.read(File.join(@workspace, 'shared.txt')).include?('shared checkout')
  abort "k1's tree got pending feature A of #{c2} merged in" if File.exist?(File.join(k1_tree, 'feature.txt'))
  File.write(File.join(k1_tree, 'shared.txt'), "line one from the shared checkout\nline two from k1\n")
  File.binwrite(File.join(k1_tree, 'mixed.md'), "one\r\ntwo\nthree\r\n")
  File.binwrite(File.join(k1_tree, 'eol.cfg'), "a=1\nb=2\n")
  stage_exact(k1_tree, 'shared.txt', 'mixed.md', 'eol.cfg')
  git(k1_tree, 'commit', '-qm', 'Resolve the trunk conflict')
  cli(k1, 'result', 'c1', 'Empty state handled after merge', '--plan', '1')
  until_true('resolved result not in the integration worktree') { File.read(File.join(@integration, 'shared.txt')).include?('line two from k1') }
  c1_files = until_true('resolved c1 not recorded as integrated') { integrated.('c1', 'k1') }['files']
  abort "c1's patch carries other changes' files: #{c1_files}" unless c1_files.sort == %w[eol.cfg mixed.md shared.txt]
  abort 'resolved result reached the shared checkout before acceptance' if File.read(File.join(@workspace, 'shared.txt')).include?('line two')
  delivery = received(leaf, 'delivery c1 round 2')
  abort "delivery lacks the trial path: #{delivery}" unless delivery.include?("Try it in the trial worktree #{@integration}")
  # 9b. Accepting lands only c1 in the shared checkout; pending feature A stays in integration.
  verdict(n, 'accept', 'c1', 2)
  until_true('accepted c1 did not reach the shared checkout') { File.read(File.join(@workspace, 'shared.txt')).include?('line two from k1') }
  until_true('c1 not recorded in the shared checkout') do
    registry.dig('changes', 'c1', 'merges', 'k1', 'landed', 'files')&.sort == %w[eol.cfg mixed.md shared.txt]
  end
  abort 'pending feature A reached the shared checkout with c1' if File.exist?(File.join(@workspace, 'feature.txt'))
  # Landed byte for byte: CRLF and mixed lines kept, the eol=crlf attribute ignored, and the
  # files c1 did not touch (including k2's pending win.bat edit) unchanged.
  { 'mixed.md' => "one\r\ntwo\nthree\r\n", 'eol.cfg' => "a=1\nb=2\n", 'win.bat' => @exact['win.bat'],
    'logo.bin' => @exact['logo.bin'] }.each do |name, bytes|
    got = File.binread(File.join(@workspace, name))
    abort "landing changed #{name}: #{got.inspect}" unless got == bytes
  end
  until_true("integration should hold only feature A: #{entries.()}") { entries.() == ["#{c2}/k2"] }
  abort 'integration lost the landed c1 content' unless File.read(File.join(@integration, 'shared.txt')).include?('line two from k1')
  until_true('landing not journaled') { journal.any? { |row| row['ev'] == 'land' && row['change'] == 'c1' && row['outcome'] == 'landed' } }
  puts 'PASS a conflict merges only trunk into the K branch; acceptance lands only the selected change'

  # 9c. Overlap with another pending delivery: k1 delivers cA (wait.txt, a-only.txt), then cB
  # also writing wait.txt. cB applies on the shared checkout but not next to cA, so it waits
  # (no review, no conflict markers, nothing of cA in k1's tree for cB). The user returns cA:
  # cB enters the integration worktree and goes to review holding only wait.txt; accepting it
  # lands wait.txt alone, never cA's file.
  user_submit_turn('Keyboard', leaf)
  ca = cli(n, 'submit', 'development', 'Feature W1').fetch('change_id')
  cb = cli(n, 'submit', 'development', 'Feature W2').fetch('change_id')
  cli(m1, 'dispatch', ca, 'Write wait.txt as A', '--plan', '0', '--to', 'k1')
  received('k1', 'Write wait.txt as A')
  until_true('k1 tree not on cA') { registry.dig('worktrees', 'k1', 'change') == ca }
  File.write(File.join(k1_tree, 'wait.txt'), "A\n")
  File.write(File.join(k1_tree, 'a-only.txt'), "only A\n")
  git(k1_tree, 'add', '--', 'wait.txt', 'a-only.txt')
  git(k1_tree, 'commit', '-qm', 'Feature W1')
  cli(k1, 'result', ca, 'wait.txt A', '--plan', '0')
  received(leaf, "delivery #{ca} round 1")
  cli(m1, 'dispatch', cb, 'Write wait.txt as B', '--plan', '0', '--to', 'k1')
  received('k1', 'Write wait.txt as B')
  until_true('k1 tree not on cB') { registry.dig('worktrees', 'k1', 'change') == cb }
  abort "k1's tree for #{cb} holds #{ca}'s files" if File.exist?(File.join(k1_tree, 'a-only.txt')) || File.exist?(File.join(k1_tree, 'wait.txt'))
  File.write(File.join(k1_tree, 'wait.txt'), "B\n")
  git(k1_tree, 'add', '--', 'wait.txt')
  git(k1_tree, 'commit', '-qm', 'Feature W2')
  quiet(leaf) do
    cli(k1, 'result', cb, 'wait.txt B', '--plan', '0')
    received('k1', "result #{cb} plan 0 by k1 is checked")
  end
  waiting = until_true("#{cb} not recorded as waiting") { registry.dig('changes', cb, 'merges', 'k1').then { |st| st if st.is_a?(Hash) && st.key?('waiting') } }
  abort "#{cb} is not waiting behind #{ca}: #{waiting}" unless waiting.is_a?(Hash) && waiting.dig('waiting', 'behind') == [ca]
  abort "waiting #{cb} entered the integration worktree" if entries.().include?("#{cb}/k1")
  abort "#{cb} went to review while waiting" if registry.dig('changes', cb, 'reviews')
  abort "k1's tree got conflict markers for a pending overlap" if File.read(File.join(k1_tree, 'wait.txt')).include?('<<<<<<<')
  verdict(n, 'return', ca, 1, 'Not now')
  received(leaf, "delivery #{cb} round 1")
  cb_files = until_true("#{cb} not integrated after #{ca} was returned") { integrated.(cb, 'k1') }['files']
  abort "#{cb}'s patch carries other files: #{cb_files}" unless cb_files == ['wait.txt']
  abort "integration still holds returned #{ca}" if File.exist?(File.join(@integration, 'a-only.txt'))
  verdict(n, 'accept', cb, 1)
  until_true("#{cb} did not land") { File.exist?(File.join(@workspace, 'wait.txt')) && File.read(File.join(@workspace, 'wait.txt')) == "B\n" }
  abort "returned #{ca} landed with #{cb}" if File.exist?(File.join(@workspace, 'a-only.txt'))
  puts 'PASS an overlap with a pending delivery waits for its verdict; returned work never lands with the waiting change'

  # 9d. The returned cA is k1's active change again. Amending cA and redispatching
  # merges the latest trunk into the same worktree and keeps its own work.
  until_true('k1 tree not back on cA') { registry.dig('worktrees', 'k1', 'change') == ca && File.exist?(File.join(k1_tree, 'a-only.txt')) }
  File.write(File.join(@workspace, 'trunk.txt'), "trunk update\n")
  git(@workspace, 'add', '--', 'trunk.txt')
  git(@workspace, 'commit', '-qm', 'Advance trunk after return')
  amended = cli(n, 'amend', ca, 'Also keep A short')
  abort "amend was not drafted: #{amended}" unless amended['pending']
  confirm_drafts('Keyboard', leaf)
  until_true('amend was not applied') { registry.dig('changes', ca, 'amendments') == ['Also keep A short'] }
  cli(m1, 'dispatch', ca, 'Plan 2 of W1', '--plan', '2', '--to', 'k1')
  received('k1', 'Plan 2 of W1')
  until_true('k1 tree not refreshed for plan 2') { registry.dig('worktrees', 'k1', 'plan') == 2 && File.exist?(File.join(k1_tree, 'trunk.txt')) }
  abort 'redispatch did not merge current trunk' unless git(k1_tree, 'rev-parse', 'MERGE_HEAD') == git(@workspace, 'rev-parse', 'HEAD')
  abort "k1 lost its #{ca} work on the refresh" unless File.read(File.join(k1_tree, 'a-only.txt')) == "only A\n"
  abort 'k1 was moved by the refresh' unless identity('k1')['cwd'] == k1_tree
  puts 'PASS a new plan of the same change refreshes the K tree from the shared checkout and keeps its work'
  puts 'PASS worktrees, integration and landing keep bytes under a global core.autocrlf=true and .gitattributes'
  exit if ENV['NMK_PROTOCOL_ONLY'] == 'landing'

  # 10. Dedupe and breaker: one delivery, then the 3rd repeat stops the sending K.
  3.times { cli(k2, 'tell', 'k1', 'Same note again') }
  received('k1', 'Same note again')
  sleep 2.5
  abort 'duplicate note delivered twice' unless digests('k1').count { |d| d.include?('Same note again') } == 1
  # k2 leaves a detached runner behind (nohup, own process group, PPID 1); the breaker stops it.
  k2_child = detached_child('k2')
  cli(k2, 'tell', 'k1', 'Same note again')
  until_true('breaker did not trip on k2') { registry.dig('unhealthy', 'k2') }
  until_true("k2's detached runner #{k2_child} survived the breaker", 10) { !alive?(k2_child) }
  received('m1', 'breaker tripped on k2')
  rejected(m1, 'repeat breaker', 'dispatch', 'c1', 'x', '--plan', '1', '--to', 'k2')
  # Provider replay storm: k1 starts 4 turns with no new input -> stopped.
  publish_trigger(File.join(@log, Digest::SHA256.hexdigest('k1') + '.storm'), '5')
  until_true('turn-loop breaker did not trip on k1', 20) { registry.dig('unhealthy', 'k1') }
  puts 'PASS dedupe delivers once; repeated sends and replayed turns trip the breaker; detached runners stopped'

  # 11. Each v2 change has one K. Four assignments hit the cap and wait in order.
  user_submit_turn('Keyboard', leaf)
  c5 = cli(n, 'submit', 'development', 'Feature B').fetch('change_id')
  c6 = cli(n, 'submit', 'development', 'Feature C').fetch('change_id')
  queued_changes = [c5] + %w[k4 k5 k6].map do |worker|
    cli(n, 'submit', 'development', "Feature for #{worker}").fetch('change_id')
  end
  workers = queued_changes.map { |change| cli(m1, 'dispatch', change, "Work on #{change}", '--plan', '0', '--new').fetch('worker_id') }
  abort "batch did not create new Ks: #{workers}" unless workers == %w[k3 k4 k5 k6]
  k3 = identity('k3')
  k3_tree = until_true('k3 worktree not saved') { registry.dig('worktrees', 'k3', 'path') }
  abort "k3 not in its worktree: #{k3['cwd']}" unless k3.fetch('cwd') == k3_tree
  15.times do
    abort "cap exceeded: #{tree_dirs} / #{registry['worktrees'].keys}" if tree_dirs.size > 3 || registry['worktrees'].size > 3
    %w[k4 k5 k6].each { |id| abort "#{id} started before a slot freed" if File.exist?(File.join(@log, Digest::SHA256.hexdigest(id) + '.json')) }
    sleep 0.1
  end
  puts 'PASS a batch over the worktree cap queues the extra Ks instead of creating trees'

  # 12. One active change per K: c6 queues behind k3's c5 and reaches k3 only after c5 is
  # delivered; k3's tree then holds c6 alone, so c6's patch carries none of c5's work (I-13).
  queued = cli(m1, 'dispatch', c6, 'Feature C on the same K', '--plan', '0', '--to', 'k3')
  abort "c6 did not queue behind c5: #{queued}" unless queued['queued_behind'] == c5
  rejected(k3, 'waits in your queue', 'result', c6, 'too early', '--plan', '0')
  File.write(File.join(k3_tree, 'b.txt'), "b\n")
  git(k3_tree, 'add', '--', 'b.txt')
  git(k3_tree, 'commit', '-qm', 'Feature B')
  sleep 0.5
  abort 'k3 got c6 before delivering c5' if digests('k3').any? { |d| d.include?('Feature C on the same K') }
  k3_child = detached_child('k3')
  cli(k3, 'result', c5, 'Feature B done', '--plan', '0')
  received(leaf, "delivery #{c5} round 1")
  received('k3', 'Feature C on the same K')
  until_true('k3 tree still holds c5') { registry.dig('worktrees', 'k3', 'change') == c6 && !File.exist?(File.join(k3_tree, 'b.txt')) }
  File.write(File.join(k3_tree, 'c.txt'), "c\n")
  git(k3_tree, 'add', '--', 'c.txt')
  git(k3_tree, 'commit', '-qm', 'Feature C')
  cli(k3, 'result', c6, 'Feature C done', '--plan', '0')
  second = until_true("k3's c6 not integrated") { integrated.(c6, 'k3') }
  abort "c6 carried c5's work: #{second}" unless second['files'] == ['c.txt']
  received(leaf, "delivery #{c6} round 1")
  %w[b.txt c.txt].each { |f| abort "#{f} reached the shared checkout before acceptance" if File.exist?(File.join(@workspace, f)) }
  %w[b.txt c.txt feature.txt].each { |f| abort "#{f} missing from the integration worktree" unless File.exist?(File.join(@integration, f)) }
  puts "PASS a second change queues behind the K's active one and starts on a clean tree"

  # 12b. k3's c6 result waits for the user's verdict: its tree stays although k4 is queued and
  # k3 idles past GSDV_NMK_EVICT_IDLE_SECS. A return goes back to k3 in place (no queue, no
  # restart) and takes only c6 out of the integration worktree; accepting round 2 lands c6 alone.
  sleep 2.5
  abort 'k3 tree evicted while its review is pending' unless File.directory?(k3_tree)
  abort 'k4 started before the verdict on c6' if File.exist?(prefix('k4') + '.json')
  k3_token = identity('k3').fetch('GSDV_NMK_TOKEN')
  verdict(n, 'return', c6, 1, 'Also add d.txt')
  received('k3', "Their feedback, verbatim:\nAlso add d.txt")
  abort 'k3 was restarted or moved by the return' unless identity('k3')['GSDV_NMK_TOKEN'] == k3_token &&
    registry.dig('worktrees', 'k3', 'path') == k3_tree
  until_true('the return did not take c6 out of the integration worktree') { !File.exist?(File.join(@integration, 'c.txt')) }
  %w[b.txt feature.txt].each { |f| abort "the return removed #{f} of another pending change" unless File.exist?(File.join(@integration, f)) }
  abort 'k3 lost its c6 work on the return' unless File.exist?(File.join(k3_tree, 'c.txt'))
  abort 'k4 took the slot of the returned K' if File.exist?(prefix('k4') + '.json')
  File.write(File.join(k3_tree, 'd.txt'), "d\n")
  git(k3_tree, 'add', '--', 'd.txt')
  git(k3_tree, 'commit', '-qm', 'Address return of Feature C')
  cli(k3, 'result', c6, 'd.txt added', '--plan', '1')
  received(leaf, "delivery #{c6} round 2")
  # The ledger file is written behind the digest; wait for it.
  round2 = until_true("c6 round 2 not recorded as integrated") { integrated.(c6, 'k3') }
  abort "c6 round 2 patch: #{round2}" unless round2 && round2['files'].sort == %w[c.txt d.txt]
  verdict(n, 'accept', c6, 2)
  until_true('accepted c6 not in the shared checkout') { %w[c.txt d.txt].all? { |f| File.exist?(File.join(@workspace, f)) } }
  abort 'pending c5 reached the shared checkout with c6' if File.exist?(File.join(@workspace, 'b.txt'))
  verdict(n, 'accept', c5, 1)
  puts 'PASS a K keeps its tree while its result is ruled on; a return reuses it in place and removes only that change'

  # 13. k3 is free now: its tree, TMPDIR and detached runner go, and the oldest queued K (k4)
  # starts in the freed slot; k5 and k6 follow one by one, each adding its own file.
  k4 = identity('k4')
  abort "k4 not in its worktree: #{k4['cwd']}" unless k4.fetch('cwd') == File.join(nmk_dir, 'worktrees', 'k4')
  until_true("k3's detached runner survived its eviction", 10) { !alive?(k3_child) }
  until_true('k3 tree or TMPDIR left behind') { !File.exist?(k3_tree) && !File.exist?(File.join(nmk_dir, 'tmp', 'k3')) }
  abort "cap exceeded: #{tree_dirs}" if tree_dirs.size > 3
  abort 'k5 started before k4 delivered' if File.exist?(File.join(@log, Digest::SHA256.hexdigest('k5') + '.json'))
  %w[k4 k5 k6].each_cons(2).with_index(1) do |(current, following), index|
    worktree = identity(current).fetch('cwd')
    file = "#{current}.txt"
    File.write(File.join(worktree, file), "#{current} work\n")
    git(worktree, 'add', '--', file)
    git(worktree, 'commit', '-qm', "Feature for #{current}")
    change = queued_changes.fetch(index)
    cli(identity(current), 'result', change, "#{current} done", '--plan', '0')
    received(leaf, "delivery #{change} round 1")
    verdict(n, 'accept', change, 1)
    abort "#{following} not in its worktree" unless identity(following).fetch('cwd') == File.join(nmk_dir, 'worktrees', following)
    abort "cap exceeded: #{tree_dirs}" if tree_dirs.size > 3
  end
  c5d = queued_changes.last
  k6_tree = identity('k6').fetch('cwd')
  File.write(tree_file.('k6', 'k6.txt'), "k6 work\n")
  git(k6_tree, 'add', '--', 'k6.txt')
  git(k6_tree, 'commit', '-qm', 'Feature for k6')
  cli(identity('k6'), 'result', c5d, 'k6 done', '--plan', '0')
  received(leaf, "delivery #{c5d} round 1")
  puts 'PASS queued Ks start in order as slots free; evicted K loses its tree, TMPDIR and runners'

  # 13b. A new trunk commit makes a pending delivery conflict. The next trial rebuild
  # returns that delivery to k6 and keeps the unrelated entries.
  File.write(File.join(@workspace, 'k6.txt'), "user version
")
  git(@workspace, 'add', '--', 'k6.txt')
  git(@workspace, 'commit', '-qm', 'Add k6.txt on trunk')
  user_submit_turn('Keyboard', leaf)
  c8 = cli(n, 'submit', 'development', 'Feature E').fetch('change_id')
  cli(m1, 'dispatch', c8, 'Feature E work', '--plan', '0', '--to', 'k6')
  received('k6', 'Feature E work')
  until_true('k6 tree not switched to c8') { registry.dig('worktrees', 'k6', 'change') == c8 }
  File.write(tree_file.('k6', 'e.txt'), "e
")
  git(k6_tree, 'add', '--', 'e.txt')
  git(k6_tree, 'commit', '-qm', 'Feature E')
  cli(identity('k6'), 'result', c8, 'Feature E done', '--plan', '0')
  received(leaf, "delivery #{c8} round 1")
  received(leaf, "delivery #{c5d} round 1 withdrawn")
  until_true("k6's tree not back on #{c5d} with conflict markers") do
    registry.dig('worktrees', 'k6', 'change') == c5d && File.read(tree_file.('k6', 'k6.txt')).include?('<<<<<<<')
  end
  held = entries.()
  abort "bounced delivery still in trial worktree: #{held}" if held.include?("#{c5d}/k6")
  abort "other deliveries dropped by the rebuild: #{held}" unless (["#{c2}/k2", "#{c8}/k6"] - held).empty?
  File.write(tree_file.('k6', 'k6.txt'), "user version
k6 work
")
  git(k6_tree, 'add', '--', 'k6.txt')
  git(k6_tree, 'commit', '-qm', 'Resolve k6.txt conflict')
  cli(identity('k6'), 'result', c5d, 'k6.txt conflict resolved', '--plan', '1')
  received(leaf, "delivery #{c5d} round 2")
  until_true('rebased k6 delivery not integrated') { integrated.(c5d, 'k6') && entries.().include?("#{c5d}/k6") }
  abort 'trial worktree lacks the resolved k6 delivery' unless File.read(File.join(@integration, 'k6.txt')) == "user version
k6 work
"
  abort 'the shared checkout changed before acceptance' unless File.read(File.join(@workspace, 'k6.txt')) == "user version
"
  until_true('bounce not journaled') { journal.any? { |row| row['ev'] == 'bounce' && row['change'] == c5d && row['agent'] == 'k6' } }
  puts 'PASS a conflicting trunk commit returns one pending delivery and preserves the others'

  # 14. The user pauses and resumes the workspace from a node's menu; pausing also stops
  # processes an agent detached (M here). k6 holds open work: every resume restarts it, and
  # M's summary names it as resumed.
  user_submit_turn('Keyboard', leaf)
  c7 = cli(n, 'submit', 'development', 'Feature D').fetch('change_id')
  cli(m1, 'dispatch', c7, 'Feature D work', '--plan', '0', '--to', 'k6')
  received('k6', 'Feature D work')
  m1_child = detached_child('m1')
  old_token = m1.fetch('GSDV_NMK_TOKEN')
  k6_token = identity('k6').fetch('GSDV_NMK_TOKEN')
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
  abort "m1 summary does not name k6 as resumed: #{summary}" unless summary.match?(/gsdv resumes these workers[^\n]*k6/)
  k6 = until_true('k6 did not restart after the first resume') { identity('k6').then { |id| id if id['GSDV_NMK_TOKEN'] != k6_token } }
  received('k6', '[NMK recovery for k6]')
  puts 'PASS user pause and resume from the node menu; pause stops detached runners; open work resumes'

  # 14b. M halts from inside its own turn: the command result reaches it, the others stop now,
  # M stops when its turn ends. After the user resumes (second resume in this process), M is
  # told the pause is over and not to halt again, and k6 restarts once more.
  k6_token = k6.fetch('GSDV_NMK_TOKEN')
  # N is in the middle of a long turn (writing a document for the user) when M halts.
  pause_reason = 'by m1 (reason: Simulated disk full)'
  pause_notes = -> { digests(leaf).select { |d| d.include?('[NMK workspace paused]') && d.include?(pause_reason) } }
  # The resume note itself: a digest that holds both the earlier user resume and this pause
  # must not count, or 14c stops N before the note reaches it.
  resume_notes = -> { digests(leaf).select { |d| d.include?('[NMK workspace resumed]') && d.include?("#{pause_reason} and resumed") } }
  n_token = n.fetch('GSDV_NMK_TOKEN')
  rows_before_halt = journal.size
  File.write(prefix(leaf) + '.hold-before-ready', '')
  long_turn(leaf, 3)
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
  until_true("N's turn was cut by the halt", 15) { File.exist?(prefix(leaf) + '.busy-done') }
  abort "N heard of M1's pause inside its turn: #{pause_notes.call.last}" unless pause_notes.call.empty?
  abort 'the halt stopped N' if journal.drop(rows_before_halt).any? { |row| row['ev'] == 'stop' && row['agent'] == leaf }
  abort 'N was restarted' unless identity(leaf)['GSDV_NMK_TOKEN'] == n_token
  File.delete(prefix(leaf) + '.hold-before-ready')
  until_true('N was not told about the pause') { pause_notes.call.size == 1 }
  note = digests(leaf).reverse.find { |d| d.include?('[NMK workspace paused]') }
  abort "pause note lacks who and why: #{note}" unless note.include?('by m1 (reason: Simulated disk full)')
  abort 'pause row does not list N as informed' unless journal.reverse.find { |row| row['ev'] == 'pause' }['informed'] == [leaf]
  cli(n, 'show')
  rejected(n, 'paused', 'submit', 'smoke', 'During the pause')
  old_token = m1.fetch('GSDV_NMK_TOKEN')
  node_menu('Keyboard', 'Resume workspace')
  m1 = until_true('m1 did not restart after the second resume') { identity('m1').then { |id| id if id['GSDV_NMK_TOKEN'] != old_token } }
  summary = received('m1', 'by m1 (reason: Simulated disk full)')
  abort "m1 summary lacks the do-not-halt note: #{summary}" unless summary.include?('do not run `halt` again')
  k6 = until_true('k6 did not restart after the second resume') { identity('k6').then { |id| id if id['GSDV_NMK_TOKEN'] != k6_token } }
  received('k6', 'by m1 (reason: Simulated disk full)')
  until_true('resume note kept after everyone was told') { registry['resume_note'].nil? }
  until_true('N was not told about the resume') { resume_notes.call.size == 1 }
  abort 'N got the halt advice' if digests(leaf).last.include?('do not run `halt`')
  puts 'PASS halt returns to its caller before it stops; every resume restarts open work with the pause explained'
  puts 'PASS a halt neither stops nor cuts N; N hears of the pause after its turn and of the resume'

  # 14c. N is offline (the user stopped it) when M escalates a question and k6 delivers:
  # opening N gives one digest with both, and opening it again later repeats nothing.
  node_menu('Keyboard', 'Stop agent')
  until_true('N did not stop') do
    Open3.capture3(n.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN'), @binary, 'nmk', 'show')[1].include?('Unknown live agent')
  end
  ask = cli(m1, 'escalate', c7, 'Which accent color?')
  cli(k6, 'result', c7, 'Feature D done', '--plan', '0')
  until_true('c7 did not reach review') { registry.dig('changes', c7, 'reviews', 0, 'status') == 'pending' }
  node_menu('Keyboard', 'Start agent')
  n = identity(leaf)
  digest = received(leaf, "delivery #{c7} round 1")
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
  n = until_true('N did not restart') { identity(leaf).then { |id| id if id['GSDV_NMK_TOKEN'] != old_n } }
  sleep 2.5
  abort 'catch-up digest repeated' unless digests(leaf).count { |d| d.include?("delivery #{c7} round 1") } == 1
  puts 'PASS an N opened after missing a delivery and a question gets them once'

  # 14c2. M asks N something and withdraws it while N is in a turn: N never sees either.
  long_turn(leaf, 2)
  asked = cli(m1, 'escalate', c7, 'Short-lived question?').fetch('decision_id')
  cli(m1, 'withdraw', asked, 'Settled with k6')
  until_true("N's turn did not end", 15) { File.exist?(prefix(leaf) + '.busy-done') }
  until_true('cancellation not journaled') do
    journal.any? { |row| row['ev'] == 'cancelled' && row['agent'] == leaf && row['decisions'] == [asked] }
  end
  sleep 1
  abort "N received the withdrawn question: #{digests(leaf).last}" if digests(leaf).any? { |d| d.include?("decision #{asked}") }
  puts 'PASS a question withdrawn in the same batch reaches N neither as a question nor as a withdrawal'

  # 14d. Pending branches survive a restart. Agents wait for Git startup to finish.
  before = entries.()
  abort "nothing pending before the restart: #{before}" unless before.include?("#{c8}/k6")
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
  %w[e.txt k6.txt feature.txt].each { |f| abort "#{f} lost from the trial worktree" unless File.exist?(File.join(@integration, f)) }
  tmux('send-keys', '-t', 'nmk:0.0', 'Home')
  %w[Right Right Right].each { |key| tmux('send-keys', '-t', 'nmk:0.0', key) }
  node_menu('Keyboard', 'Start agent')
  fresh = ->(id) { until_true("#{id} did not start after the restart") { identity(id).then { |x| x if x['GSDV_HOOK_ENDPOINT'] == m1['GSDV_HOOK_ENDPOINT'] } } }
  n = fresh.(leaf)
  # A conflicting trunk commit after the trial is prepared returns the accepted round.
  File.write(File.join(@workspace, 'e.txt'), "user e
")
  git(@workspace, 'add', '--', 'e.txt')
  git(@workspace, 'commit', '-qm', 'Add e.txt on trunk while delivery is under review')
  verdict(n, 'accept', c8, 1)
  received(leaf, "accepted #{c8} round 1 could not be squashed into main")
  until_true('the failed landing did not return the round') { registry.dig('changes', c8, 'reviews', -1, 'status').then { |s| s.is_a?(Hash) && s.key?('returned') } }
  abort 'the failed landing changed the shared checkout' unless File.read(File.join(@workspace, 'e.txt')) == "user e
"
  received('k6', 'Accepted, but gsdv could not squash it into main')
  until_true("k6's tree not back on c8 with conflict markers") do
    registry.dig('worktrees', 'k6', 'change') == c8 && File.read(tree_file.('k6', 'e.txt')).include?('<<<<<<<')
  end
  File.write(tree_file.('k6', 'e.txt'), "user e
e
")
  git(k6_tree, 'add', '--', 'e.txt')
  git(k6_tree, 'commit', '-qm', 'Resolve e.txt conflict')
  cli(fresh.('k6'), 'result', c8, 'Feature E on top of the user edit', '--plan', '1')
  received(leaf, "delivery #{c8} round 2")
  verdict(n, 'accept', c8, 2)
  until_true('c8 did not land after the restart') { File.read(File.join(@workspace, 'e.txt')) == "user e
e
" }
  until_true('c8 still in the trial worktree') { !entries.().include?("#{c8}/k6") }
  abort 'pending c2 landed with c8' if File.exist?(File.join(@workspace, 'feature.txt'))
  puts 'PASS startup holds agents; pending deliveries survive restart; a conflicting landing returns and redelivers'

  # 15. Disk guard: free space under the floor pauses the workspace and refuses commands.
  File.write(@free, '10')
  until_true('disk guard did not pause') { registry.dig('environment_pause', 'reported_by') == 'disk guard' }
  # Pausing stops every live agent of the workspace, so their capabilities are revoked.
  rejected(m1, 'Unknown live agent', 'dispatch', c2, 'x', '--plan', '0')
  puts 'PASS disk floor pauses the workspace and stops its agents'

  # 16. Timestamped journal and the log file next to the store.
  journal = File.join(nmk_dir, 'events.jsonl')
  wanted = %w[start stop mail digest delivered busy idle cmd worktree_prepare worktree_ready worktree_queued
              worktree_removed merge integration bounce landing land reaped breaker pause resume session_provider
              cancelled]
  events = until_true("journal incomplete: #{journal}") do
    rows = File.file?(journal) ? File.readlines(journal).map { |line| JSON.parse(line) } : []
    rows if (wanted - rows.map { |row| row['ev'] }).empty?
  end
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
