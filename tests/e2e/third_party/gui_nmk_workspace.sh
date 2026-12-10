#!/bin/sh
# Verify the multi-repo NMK roles in the native macOS GUI (real GPU frames read back with Vision
# OCR): the workspace node row above the Repo scope, the coordination badge and the 「交接」
# (Handoff) mark on a task, the workspace aggregate in the work pane, one M tab only (an
# older store's M2 is merged into m1), and a provider failure (429) of a K being retried: its
# card and its terminal banner name「provider 繁忙，N 秒后重试（第 n 次）：原因」(O-21); then a K turn
# that ends without any gsdv command while K1 holds c2 undelivered: its card shows「空闲 · 未交付」(O-29);
# with one worktree allowed, K2 waits for it and its card shows「等 worktree：前面 0 个」(O-47); and
# typing done in an N opened from the reply list keeps that N's terminal on screen (O-41).
# Example: sh tests/e2e/third_party/gui_nmk_workspace.sh target/debug/gsdv /tmp/gsdv-gui-ws
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require 'digest'

# Poll a condition that crosses the app event loop. Example: the workspace row is painted.
def wait_for(description, seconds = 40)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  loop do
    value = yield
    return value if value
    abort "timed out waiting for #{description}\n#{@last_text.inspect}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline
    sleep 0.2
  end
end

# Send a capture.request command and wait for the frame it produced. Example: 'capture' -> PNG.
def request(verb)
  latest = File.join(@captures, 'latest.txt')
  previous = File.exist?(latest) && File.read(latest).strip
  File.write(@request + '.new', verb)
  File.rename(@request + '.new', @request)
  wait_for(verb) do
    next unless File.exist?(latest)
    name = File.read(latest).strip
    name if name != previous.to_s && File.file?(name) && File.size(name).positive?
  end
end

# Capture a frame, keep a named copy in the artifact directory, return the PNG path.
def shot(name, verb = 'capture')
  frame = request(verb)
  FileUtils.cp(frame, File.join(@images, "#{name}.png")) if @images
  frame
end

# OCR rows [text, x, y] in window points (Vision, accurate); `zh` also reads Simplified Chinese
# (core status texts such as 「provider 繁忙」). Example: texts(frame, zh: true).
def texts(file, zh: false)
  @ocr_cache ||= {}
  @ocr_cache[[file, zh]] ||= begin
    out, err, status = Open3.capture3(@ocr, file, *(zh ? ['zh'] : []))
    abort err unless status.success?
    JSON.parse(out)
  end
  @last_text = @ocr_cache[[file, zh]].map(&:first)
  @ocr_cache[[file, zh]]
end

# First OCR row matching `pattern`. Example: row(frame, /Workspace orbitws/) -> [text, x, y].
def row(file, pattern, zh: false)
  texts(file, zh: zh).find { |text, _, _| text.match?(pattern) }
end

# Click a window point and let the next frame paint. Example: click(120, 40).
def click(x, y)
  request("click:#{x},#{y}")
  request('pointer:900,600')
end

# Commit everything in a fixture repository with a local identity. Example: commit('/w/svc-b').
def commit(dir)
  [%w[init -q -b main], %w[config user.name NMK-Fixture], %w[config user.email nmk@example.test],
   %w[add -A], %w[commit -qm base]].each do |args|
    _, err, ok = Open3.capture3('git', '-C', dir, *args)
    abort "fixture git #{args.first} in #{dir}: #{err}" unless ok.success?
  end
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(@images) if @images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gsdv-gui-ws', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  workspace = File.join(tmp, 'orbitws')
  home = File.join(tmp, 'home')
  bin = File.join(tmp, 'bin')
  peers = File.join(tmp, 'peers')
  store = File.join(tmp, 'store.json')
  @captures = File.join(tmp, 'target', 'gsdv-screenshots')
  @request = File.join(@captures, 'capture.request')
  @ocr = File.join(tmp, 'ocr')
  swift = File.join(tmp, 'ocr.swift')
  File.write(swift, <<~'SWIFT')
    import Foundation
    import ImageIO
    import Vision
    // Window points: screenshots are 1560-point-wide windows at the display scale.
    let url = URL(fileURLWithPath: CommandLine.arguments[1])
    let image = CGImageSourceCreateImageAtIndex(CGImageSourceCreateWithURL(url as CFURL, nil)!, 0, nil)!
    let ratio = CGFloat(image.width) / 1560
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = false
    // A second argument `zh` also reads Simplified Chinese (core status texts).
    if CommandLine.arguments.count > 2 && CommandLine.arguments[2] == "zh" {
      request.recognitionLanguages = ["zh-Hans", "en-US"]
    }
    try VNImageRequestHandler(cgImage: image).perform([request])
    var rows: [[Any]] = []
    for observation in request.results ?? [] {
      guard let candidate = observation.topCandidates(1).first else { continue }
      let box = observation.boundingBox
      rows.append([candidate.string,
                   Int(box.midX * CGFloat(image.width) / ratio),
                   Int((1 - box.midY) * CGFloat(image.height) / ratio)])
    }
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: rows))
  SWIFT
  abort 'unable to compile OCR helper' unless system('swiftc', swift, '-o', @ocr)
  FileUtils.mkdir_p([workspace, home, bin, peers, @captures], mode: 0o700)
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  # svc-b: a nested repository with a ticked and an open step; svc-c: a repository without spec.
  api = File.join(workspace, 'svc-b', 'gsdv-spec', 'ps', 'p002.api')
  FileUtils.mkdir_p(api)
  File.write(File.join(workspace, 'svc-b', 'gsdv-spec', 'r002.root.md'), "# Service B\n\n目标分支：main\n")
  File.write(File.join(api, 'root.md'), "# API\n")
  File.write(File.join(api, 't002.task-del.md'), "# Delete\n\n## [x]bbbbbb Delete API\nDone.\n\n## [ ]eeeeee Delete UI\nOpen.\n")
  commit(File.join(workspace, 'svc-b'))
  FileUtils.mkdir_p(File.join(workspace, 'svc-c'))
  File.write(File.join(workspace, 'svc-c', 'README.md'), "c\n")
  commit(File.join(workspace, 'svc-c'))
  project = File.join(workspace, 'gsdv-spec', 'ps', 'p001.coord')
  FileUtils.mkdir_p(project)
  File.write(File.join(workspace, '.gitignore'), "svc-b/\nsvc-c/\n")
  File.write(File.join(workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n\n目标分支：main\n")
  File.write(File.join(project, 'root.md'), "# Coord\n")
  File.write(File.join(project, 't001.task-fav.md'), <<~MD)
    # Fav

    意图：fav-delete

    删除收藏横跨两个仓库 [1] [2]。

    ## [ ]aaaaaa Local part
    Root side.

    ## References
    [1] svc-b#bbbbbb — 后端删除
    [2] orbitws#dddddd — 前端（前置：[1]）
  MD
  File.write(File.join(project, 't002.task-ui.md'), "# UI\n\n## [ ]dddddd Delete button\nOpen.\n")
  commit(workspace)
  # K1 already has its private worktree (a K starts only in one), so the stub K can be opened.
  k1_tree = File.join(tmp, 'k1-tree')
  _, err, ok = Open3.capture3('git', '-C', workspace, 'worktree', 'add', '-q', '-b', 'nmk/k1-probe', k1_tree)
  abort "fixture worktree: #{err}" unless ok.success?
  task_n = 'n-root-r001-p001-t001'
  change = {source_n: 'n-root-r001-p001-t002-dddddd', manager: 'm2', kind: 'development', text: 'Delete button',
            workers: [], results: {}, reviews: [],
            blocks: [{id: 7, action: {work: {agent: 'm2'}}, reason: 'Wait for svc-b', since: 0}]}
  # K1's own assignment (O-29): it holds c2 and has not delivered it.
  probe = {source_n: 'n-root-r001-p001-t002-dddddd', manager: 'm1', kind: 'development', text: 'Probe work',
           workers: ['k1'], dispatch_rounds: {k1: 0}, results: {}, reviews: [], blocks: []}
  nmk = {enabled: true, git_native: true, managers: {m1: 'M1', m2: 'M2'}, changes: {c1: change, c2: probe},
         workers: {k1: {manager: 'm1', label: 'Probe'}},
         worktrees: {k1: {path: k1_tree, cwd: k1_tree, change: 'c2', plan: 0}},
         handoffs: {task_n => [{from: 'n-ws', text: 'Backend done in svc-b; agree the UI acceptance next', at: 1}]}}
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'NMK_FIXTURE_DIR' => peers, 'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store,
         # The provider retry stays on screen while the frames are read (no re-delivery meanwhile).
         'GSDV_NMK_PROVIDER_RETRY_SECS' => '600',
         'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(tmp, 'gui.log')
  gui = Process.spawn(env, binary, chdir: tmp, out: log, err: [:child, :out], unsetenv_others: true)
  begin
    request('focus:on')
    # 1. The workspace row above the Repo scope; the coordination badge and the handoff mark.
    first = wait_for('workspace row, coordination badge and handoff mark') do
      frame = shot('01-workspace-row')
      ws = row(frame, /Workspace or.itws/)
      # Small muted badges: OCR reads them loosely (e.g. "Handorr").
      fav = row(frame, /\A.av\b/)
      coord = row(frame, /oordination/)
      handoff = row(frame, /Hand/)
      frame if ws && fav && coord && handoff && (coord[2] - fav[2]).abs < 8 && (handoff[2] - fav[2]).abs < 8
    end
    ws = row(first, /Workspace or.itws/)
    scope = texts(first).select { |text, _, _| text.match?(/\bcoord\b/) }.min_by { |_, _, y| y }
    abort "workspace row must sit above the Repo / Project scope: #{ws} #{scope}" unless scope && ws[2] < scope[2]
    puts 'PASS the workspace row sits above the Repo scope; the task shows Coordination and Handoff'
    # 2. One M: the older M2 is merged into m1 (the pending list sits above the M tab).
    ledger = wait_for('merged ledger') do
      nmk_now = JSON.parse(File.read(store)).dig('workspaces', 0, 'nmk')
      nmk_now if nmk_now['managers'].keys == ['m1'] && nmk_now.dig('changes', 'c1', 'manager') == 'm1'
    end
    abort 'the merged hold still names m2' unless ledger.dig('changes', 'c1', 'blocks', 0, 'action', 'work', 'agent') == 'm1'
    abort 'an M2 is still painted' if texts(request('capture')).any? { |text, _, _| text.match?(/\bM2\b/) }
    puts 'PASS one M: the older M2 is merged into m1'
    # O-27: the pending list (the held c1) and the M1 tab are painted together (OCR reads the small heading loosely; the [Continue] button belongs to the list).
    wait_for('pending list and the M1 tab together') do
      frame = shot('03-pending-and-m1')
      frame if row(frame, /Continue/) && row(frame, /M1/)
    end
    puts 'PASS O-27: pending items and the M1 tab are painted together'
    # 3. Opening the workspace row shows the aggregate in the work pane.
    click(ws[1], ws[2])
    summary = wait_for('workspace aggregate') do
      frame = shot('02-workspace-summary')
      frame if row(frame, /coordination nodes/i) && texts(frame).count { |text, _, _| text.match?(/\Asvc-/i) } >= 2
    end
    # Small text: OCR reads it loosely, so check what it reads reliably.
    labels = texts(summary).map(&:first)
    # OCR sometimes reads the slash of a lone "0/2" cell as 1, l or |.
    abort "repository progress missing: #{labels}" unless labels.any? { |text| text.match?(%r{\A0[/1Il|]2\z}) } &&
                                                          labels.any? { |text| text.start_with?('1/2') }
    abort "no-spec repository missing: #{labels}" unless labels.any? { |text| text.match?(/No ?spec/i) }
    abort "coordination line missing: #{labels}" unless labels.any? { |text| text.match?(/oordination.*Blocked/) }
    # The default branch column: orbitws / svc-b resolve main, svc-c (no spec, no origin) has none.
    # The small heading is read loosely, e.g. "Verault branch".
    abort "default branch column missing: #{labels}" unless labels.any? { |text| text.match?(/[DV]e[frt]ault branch/i) && !text.match?(/\ANo de/i) }
    abort "no-default-branch mark missing: #{labels}" unless labels.any? { |text| text.match?(/No de[ft]ault branch/i) }
    puts 'PASS the workspace aggregate lists repositories, default branches, steps, open work and coordination nodes'
    # 4. O-21: K1's turn ends with a provider 429 -> its card and its terminal banner name the retry.
    card = wait_for('K1 card') { row(shot('04-k1-card'), /K1 Probe/) }
    click(card[1], card[2])
    k1 = File.join(peers, Digest::SHA256.hexdigest('k1'))
    wait_for('K1 connected') { File.file?(k1 + '.json') }
    File.write(k1 + '.fail-turn', 'exceeded retry limit, last status: 429 Too Many Requests')
    wait_for('K1 failing turn') { File.file?(k1 + '.failed') }
    events = Dir.glob(File.join(tmp, 'nmk', '*', 'events.jsonl')).first
    wait_for('provider_retry journal row') do
      events ||= Dir.glob(File.join(tmp, 'nmk', '*', 'events.jsonl')).first
      events && File.readlines(events).map { |line| JSON.parse(line) }
                     .find { |row| row['ev'] == 'provider_retry' && row['agent'] == 'k1' }
    end
    wait_for('provider retry on the K card and the terminal banner') do
      frame = shot('05-provider-retry')
      rows = texts(frame, zh: true)
      title = rows.find { |text, _, _| text.match?(/\AK1 Probe\z/) }
      # Banner above K1's terminal: "K1 Probe · provider 繁忙，600 秒后重试（第 1 次）：…429…".
      banner = rows.find { |text, _, _| text.include?('429') && text.include?('繁忙') && text.include?('600') }
      # The card's second line (clipped): "provider 繁忙，600 秒…" right under its title.
      line = title && rows.find do |text, x, y|
        text.match?(/provider/) && !text.include?('429') && (y - title[2]).between?(8, 32) && (x - title[1]).abs < 120
      end
      frame if banner && line
    end
    puts 'PASS O-21: a K turn failed with 429 -> its card and its terminal banner show the provider retry'
    # 5. O-29: K1 ends a turn without any gsdv command while c2 is undelivered -> 「空闲 · 未交付」 on its card.
    File.write(k1 + '.busy', '0.5')
    wait_for('undelivered journal row') do
      File.readlines(events).map { |line| JSON.parse(line) }.find { |row| row['ev'] == 'undelivered' && row['agent'] == 'k1' }
    end
    wait_for('「空闲 · 未交付」 on the K1 card') do
      frame = shot('06-undelivered')
      rows = texts(frame, zh: true)
      title = rows.find { |text, _, _| text.match?(/\AK1 Probe\z/) }
      line = title && rows.find do |text, x, y|
        text.include?('未交付') && (y - title[2]).between?(8, 32) && (x - title[1]).abs < 120
      end
      frame if line
    end
    puts 'PASS O-29: a K turn without any gsdv command on an undelivered assignment -> its card shows 空闲 · 未交付'
    # Second launch for O-47 / O-41 (a separate layout, so the cards and rows above are read as
    # before): one worktree allowed, K1 holds it, K2 gets an assignment and queues; a question
    # for the Local part N.
    Process.kill('TERM', gui)
    Process.wait(gui)
    state = JSON.parse(File.read(store))
    nmk_now = state.dig('workspaces', 0, 'nmk')
    nmk_now['workers']['k2'] = {'manager' => 'm1', 'label' => 'Queue'}
    nmk_now['changes']['c3'] = {'source_n' => 'n-root-r001-p001-t002-dddddd', 'manager' => 'm1', 'kind' => 'development',
                                'text' => 'Queued work', 'workers' => ['k2'], 'dispatch_rounds' => {'k2' => 0},
                                'results' => {}, 'reviews' => [], 'blocks' => []}
    nmk_now['decisions'] = (nmk_now['decisions'] || {}).merge('d1' => {'source_n' => 'n-root-r001-p001-t001-aaaaaa',
      'manager' => 'm1', 'change_id' => 'c2', 'question' => 'Which key opens search?', 'answer' => nil})
    File.write(store, state.to_json)
    gui = Process.spawn(env.merge('GSDV_NMK_MAX_WORKTREES' => '1'), binary, chdir: tmp, out: log,
                        err: [:child, :out], unsetenv_others: true)
    request('focus:on')
    # 6. O-47: K2 waits for the only worktree -> 「等 worktree：前面 0 个」 on its card.
    wait_for('worktree_queued journal row') do
      File.readlines(events).map { |line| JSON.parse(line) }.find { |row| row['ev'] == 'worktree_queued' && row['agent'] == 'k2' }
    end
    wait_for('「等 worktree：前面 0 个」 on the K2 card') do
      frame = shot('07-worktree-wait')
      rows = texts(frame, zh: true)
      # Small mixed text: OCR reads the card loosely (e.g. "KY Oueue", "Worktree：即日0").
      title = rows.find { |text, _, _| text.match?(/\AK. .ueue\z/) }
      line = title && rows.find do |text, x, y|
        text.match?(/\A等? ?worktree/i) && (y - title[2]).between?(8, 32) && (x - title[1]).abs < 120
      end
      frame if line
    end
    puts 'PASS O-47: a K waiting for a free worktree -> its card shows 等 worktree：前面 0 个'
    # 7. O-41: open the Local part N from the reply list, answer d1, type done: its terminal stays.
    n_id = 'n-root-r001-p001-t001-aaaaaa'
    reply_row = wait_for('reply row of d1') { row(shot('08-reply-list'), /Which key opens search/) }
    click(reply_row[1], reply_row[2])
    n_file = File.join(peers, Digest::SHA256.hexdigest(n_id))
    scope = JSON.parse(wait_for('Local part N connected') { File.size?(n_file + '.json') && File.read(n_file + '.json') })
    scope = scope.slice('GSDV_HOOK_ENDPOINT', 'GSDV_WORKSPACE_DIR', 'GSDV_AGENT_ID', 'GSDV_NMK_TOKEN')
    _, err, status = Open3.capture3(scope, binary, 'nmk', 'answer', 'd1', 'Ctrl+K')
    abort "answer failed: #{err}" unless status.success?
    terminal = wait_for('the N terminal') { row(shot('09-n-terminal'), /codex native s/) }
    click(terminal[1], terminal[2])
    request('text:done')
    request('key:Enter')
    wait_for('d1 answered by done') { JSON.parse(File.read(store)).dig('workspaces', 0, 'nmk', 'decisions', 'd1', 'answer') }
    wait_for('the N terminal after done') do
      frame = shot('10-after-done')
      frame if row(frame, /codex native s/) && !row(frame, /Which key opens search/)
    end
    puts 'PASS O-41: after done the N opened from the reply list keeps its terminal on screen'
  ensure
    if $! && @images && File.file?(File.join(@captures, 'latest.txt'))
      last = File.read(File.join(@captures, 'latest.txt')).strip
      FileUtils.cp(last, File.join(@images, 'failure.png')) if File.file?(last)
    end
    Process.kill('TERM', gui) rescue nil
    Process.wait(gui) rescue nil
    warn File.readlines(log).last(20).join if $! && File.file?(log)
  end
end
RUBY
