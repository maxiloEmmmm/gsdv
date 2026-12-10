#!/bin/sh
# Verify the multi-repo NMK roles in the native macOS GUI (real GPU frames read back with Vision
# OCR): the workspace node row above the Repo scope, the coordination badge and the 「交接」
# (Handoff) mark on a task, the workspace aggregate in the work pane, and one M tab only (an
# older store's M2 is merged into m1).
# Example: sh tests/e2e/third_party/gui_nmk_workspace.sh target/debug/gsdv /tmp/gsdv-gui-ws
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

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

# OCR rows [text, x, y] in window points (Vision, accurate).
def texts(file)
  @ocr_cache ||= {}
  @ocr_cache[file] ||= begin
    out, err, status = Open3.capture3(@ocr, file)
    abort err unless status.success?
    JSON.parse(out)
  end
  @last_text = @ocr_cache[file].map(&:first)
  @ocr_cache[file]
end

# First OCR row matching `pattern`. Example: row(frame, /Workspace orbitws/) -> [text, x, y].
def row(file, pattern)
  texts(file).find { |text, _, _| text.match?(pattern) }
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
  task_n = 'n-root-r001-p001-t001'
  change = {source_n: 'n-root-r001-p001-t002-dddddd', manager: 'm2', kind: 'development', text: 'Delete button',
            workers: [], results: {}, reviews: [],
            blocks: [{id: 7, action: {work: {agent: 'm2'}}, reason: 'Wait for svc-b', since: 0}]}
  nmk = {enabled: true, git_native: true, managers: {m1: 'M1', m2: 'M2'}, changes: {c1: change},
         handoffs: {task_n => [{from: 'n-ws', text: 'Backend done in svc-b; agree the UI acceptance next', at: 1}]}}
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: workspace, agent_kind: 'codex', nmk: nmk}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'NMK_FIXTURE_DIR' => peers, 'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store,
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
    abort "default branch column missing: #{labels}" unless labels.any? { |text| text.match?(/De[ft]ault branch/i) && !text.match?(/\ANo de/i) }
    abort "no-default-branch mark missing: #{labels}" unless labels.any? { |text| text.match?(/No de[ft]ault branch/i) }
    puts 'PASS the workspace aggregate lists repositories, default branches, steps, open work and coordination nodes'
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
