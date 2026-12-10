#!/bin/sh
# gsdv never watches or polls the disk: the native macOS GUI stats what is visible at explicit
# moments only. Text is read back from real screenshots with Vision OCR:
#   1. an external edit (preview text, a new outline file) stays invisible until the window
#      regains focus, then both show;
#   2. a project added on disk shows in the Work-flow tab after focus returns;
#   3. the refresh icon in the panel header re-reads the workflow tree;
#   4. Claude's PostToolUse hook (real `gsdv agent-status-hook`, stub agent) reloads the preview;
#   5. a Codex turn end (Stop hook) reloads the preview;
#   6. a chart's `file=` spec changes when focus returns;
#   7. with nothing happening for several seconds no stat pass runs (GSDV_PERF_LOG notes).
# Example: sh tests/e2e/third_party/gui_file_checks.sh target/debug/gsdv ~/.cache/gsdv-work/file-checks
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

NOTES = '/tmp/gsdv-repaint-causes.log'
# Panel header controls in window points (the default 1560-point window draws the tabs as icons).
# Header row, left to right: Outline, Work-flow ... Add (outline only), Refresh, Collapse.
WORKFLOW_TAB = [190, 20].freeze
REFRESH_ICON = [296, 20].freeze
OUTLINE_TAB_LABEL = [180, 20].freeze

# Poll a condition that crosses the app event loop. Example: focus -> preview shows new text.
def wait_for(description, seconds = 40)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  loop do
    value = yield
    return value if value
    abort "timed out waiting for #{description}\n#{@last_text.inspect}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline
    sleep 0.2
  end
end

# Send a capture.request command and wait for the frame it produced. Example: 'preview' -> PNG path.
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
  out, err, status = Open3.capture3(@ocr, file)
  abort err unless status.success?
  @last_text = JSON.parse(out).map(&:first)
  JSON.parse(out)
end

def find(file, needle)
  row = texts(file).find { |t, _, _| t.include?(needle) }
  row && [row[1], row[2]]
end

def has?(file, needle)
  texts(file).any? { |t, _, _| t.include?(needle) }
end

# Wait until the screen shows every needle. Example: shows('01-focus', '2222').
def shows(name, *needles)
  wait_for(needles.join(', ')) do
    frame = shot(name)
    frame if needles.all? { |needle| has?(frame, needle) }
  end
end

# Frames for 1.5 s never show `needle`: nothing picks the disk change up on its own.
def stays_absent(name, needle)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + 1.5
  while Process.clock_gettime(Process::CLOCK_MONOTONIC) < deadline
    frame = shot(name)
    abort "#{needle} showed before a check moment" if has?(frame, needle)
  end
end

# The window loses and regains focus (debug channel; winit's Focused event takes the same path).
def refocus
  request('focus:off')
  request('focus:on')
end

# Run the installed agent hook exactly as Claude / Codex would. Example: hook('{"hook_event_name":"Stop"}').
def hook(payload)
  _, err, status = Open3.capture3(@agent_env, @binary, 'agent-status-hook', stdin_data: payload,
                                  unsetenv_others: true)
  abort "agent-status-hook failed: #{err}" unless status.success?
end

def now_ms
  (Time.now.to_f * 1000).to_i
end

# Stat passes this gsdv logged after `since` (ms). Example: stat_notes(0) -> ["... fs.check pid=42"].
def stat_notes(since)
  return [] unless File.exist?(NOTES)
  File.readlines(NOTES).select do |line|
    stamp, label, pid = line.split
    stamp.to_i > since && label.to_s.start_with?('fs.check') && pid == "pid=#{@gui}"
  end
end

def readme(text)
  File.write(File.join(@workspace, 'README.md'), "# Readme\n\n#{text}\n\n```chart file=charts/spec.json\n```\n")
end

@binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(@images) if @images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gsdv-file-checks-gui', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  @workspace = File.join(tmp, 'workspace')
  home = File.join(tmp, 'home')
  bin = File.join(tmp, 'bin')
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
  spec_dir = File.join(@workspace, 'gsdv-spec')
  FileUtils.mkdir_p([home, bin, @captures, File.join(spec_dir, 'ps', 'a111.first-project'),
                     File.join(@workspace, 'charts')], mode: 0o700)
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), "#!/bin/sh\nwhile :; do sleep 1; done\n")
    File.chmod(0o755, File.join(bin, name))
  end
  File.write(File.join(spec_dir, 'r001.root.md'), "# Checks\n")
  File.write(File.join(spec_dir, 'ps', 'a111.first-project', 'root.md'), "# Project\n")
  spec = File.join(@workspace, 'charts', 'spec.json')
  File.write(spec, JSON.generate(type: 'interval', title: 'Spec 5555', height: 240,
    data: [{k: 'a', v: 3}, {k: 'b', v: 5}], encode: {x: 'k', y: 'v'}))
  readme('rev 1111')
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: @workspace, agent_kind: 'codex', agent_id: 'files-gui', selected_file: 'README.md',
                  center_mode: 'preview'}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store, 'GSDV_PERF_LOG' => '1',
         'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(tmp, 'gui.log')
  @gui = Process.spawn(env, @binary, chdir: tmp, out: log, err: [:child, :out], unsetenv_others: true)
  begin
    endpoint = File.join(tmp, "gsdv-#{Process.uid}", "#{@gui}.sock")
    wait_for('hook endpoint') { File.socket?(endpoint) }
    # What gsdv puts into every agent terminal; the hook reads it.
    @agent_env = {'PATH' => ENV.fetch('PATH'), 'HOME' => home, 'GSDV_HOOK_ENDPOINT' => endpoint,
                  'GSDV_AGENT_ID' => 'files-gui', 'GSDV_WORKSPACE_DIR' => @workspace}
    request('focus:on')
    request('preview')
    shows('00-start', '1111', '5555', 'README.md')

    # 1. External editor: preview text and a new outline file wait for focus to return.
    readme('rev 2222')
    File.write(File.join(@workspace, 'late-note.md'), "# Late\n")
    stays_absent('01-before-focus', '2222')
    abort 'late-note.md showed before a check moment' if has?(shot('01-before-focus-outline'), 'late-note')
    refocus
    shows('01-after-focus', '2222', 'late-note')
    puts 'ok 1: preview and outline refresh when the window regains focus'

    # 2. Work-flow tab: a project added on disk shows after focus returns.
    shot('02-outline-header')
    request("click:#{WORKFLOW_TAB.join(',')}")
    # Park the pointer so the tab tooltip does not cover the tree.
    request('pointer:900,700')
    shows('02-workflow', 'first-project')
    FileUtils.mkdir_p(File.join(spec_dir, 'ps', 'b222.second-project'))
    File.write(File.join(spec_dir, 'ps', 'b222.second-project', 'root.md'), "# Project\n")
    stays_absent('02-before-focus', 'second-project')
    refocus
    shows('02-after-focus', 'second-project')
    puts 'ok 2: workflow tree refreshes when the window regains focus'

    # 3. Refresh icon (right of the panel header, left of the collapse button) forces a re-read.
    FileUtils.mkdir_p(File.join(spec_dir, 'ps', 'c333.refresh-project'))
    File.write(File.join(spec_dir, 'ps', 'c333.refresh-project', 'root.md'), "# Project\n")
    shot('03-workflow-header')
    stays_absent('03-before-refresh', 'refresh-pro')
    request("click:#{REFRESH_ICON.join(',')}")
    request('pointer:900,700')
    shows('03-after-refresh', 'refresh-pro')
    puts 'ok 3: refresh icon re-reads the workflow tree'

    # Back to the outline tab (drawn with labels while Work-flow is active) and the preview.
    request("click:#{OUTLINE_TAB_LABEL.join(',')}")
    request('pointer:900,700')
    request('preview')
    shows('04-preview', '2222', '5555')

    # 4. Claude Write hook names the file: the open preview reloads.
    readme('rev 3333')
    stays_absent('04-before-hook', '3333')
    hook(JSON.generate(hook_event_name: 'PostToolUse', tool_name: 'Write',
                       tool_input: {file_path: File.join(@workspace, 'README.md')}))
    shows('04-after-hook', '3333')
    puts 'ok 4: Claude PostToolUse hook reloads the written file'

    # 5. Codex has no per-file hook: its turn end (Stop) checks the visible files once.
    readme('rev 4444')
    stays_absent('05-before-stop', '4444')
    hook(JSON.generate(hook_event_name: 'Stop'))
    shows('05-after-stop', '4444')
    puts 'ok 5: agent turn end (Stop hook) reloads the visible file'

    # 6. A chart's `file=` spec is checked at the same moments.
    File.write(spec, File.read(spec).sub('Spec 5555', 'Spec 6666'))
    stays_absent('06-before-focus', '6666')
    refocus
    shows('06-after-focus', '6666')
    puts 'ok 6: file= chart spec reloads when focus returns'

    # 7. Idle: no stat pass while nothing happens; a focus change runs one right away.
    sleep 1
    idle_from = now_ms
    sleep 6
    idle = stat_notes(idle_from)
    abort "stat passes while idle:\n#{idle.join}" unless idle.empty?
    abort 'stat passes are not logged at all' if stat_notes(0).empty?
    refocus
    wait_for('stat pass after focus', 10) { !stat_notes(idle_from).empty? }
    puts 'ok 7: no stat pass in 6 s of idle; regaining focus runs one'
    puts 'gui_file_checks: ok'
  ensure
    Process.kill('TERM', @gui) rescue nil
    Process.wait(@gui) rescue nil
    FileUtils.cp(log, File.join(@images, 'gui.log')) if @images && File.exist?(log)
  end
end
RUBY
