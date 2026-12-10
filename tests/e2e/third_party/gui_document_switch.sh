#!/bin/sh
# The native macOS GUI keeps each workspace's editor and preview state apart and in step with the
# document it shows. Text is read back from real screenshots with Vision OCR:
#   1. clicking another file in the outline swaps the preview; clicking back restores the first;
#   2. switching workspaces shows each workspace's own document;
#   3. a reload of the open file (Claude PostToolUse hook) keeps the editor cursor: typed text lands
#      where the cursor was before the reload;
#   4. closing the left workspace keeps the right one's preview (index shift, same workspace);
#   5. reopening the closed workspace (relaunch from the store) shows its file again.
# Example: sh tests/e2e/third_party/gui_document_switch.sh target/debug/gsdv ~/.cache/gsdv-work/doc-switch
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

# Left edge of the center view in window points; the outline tree and rail are left of it.
CENTER_X = 420

# Poll a condition that crosses the app event loop. Example: click -> preview shows new text.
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

# OCR row containing `needle` within the x range, topmost (or lowest with `last`).
# Example: find(f, 'other.md', 0...CENTER_X) -> [180, 96].
def find(file, needle, xs = 0.., last: false)
  rows = texts(file).select { |t, x, _| t.include?(needle) && xs.cover?(x) }.sort_by { |row| row[2] }
  row = last ? rows.last : rows.first
  row && [row[1], row[2]]
end

# Whether the center view (right of the outline) shows `needle`.
def center_has?(file, needle)
  texts(file).any? { |t, x, _| t.include?(needle) && x >= CENTER_X }
end

# Wait until the center view shows every `needles` and none of `absent`. Example: shows('a', ['1111']).
def shows(name, needles, absent = [])
  wait_for("#{needles.join(', ')} without #{absent.join(', ')}") do
    frame = shot(name)
    frame if needles.all? { |n| center_has?(frame, n) } && absent.none? { |n| center_has?(frame, n) }
  end
end

# Click a visible row containing `needle` (x range limits it to the rail or outline).
# The real cursor can move over the window between the synthetic press and release, so a click
# is repeated until the block (polled briefly) sees its effect. Example: click_text(..) { shows_now? }.
#  `needle` may also be a fixed [x, y] position (a row OCR cannot read).
def click_text(name, needle, xs = 0.., last: false, tries: 4)
  tries.times do |attempt|
    at = if needle.is_a?(Array)
           shot("#{name}-#{attempt}")
           needle
         else
           wait_for("#{needle} on screen") { find(shot("#{name}-#{attempt}"), needle, xs, last: last) }
         end
    request("click:#{at.join(',')}")
    request('pointer:900,700')
    return at unless block_given?
    deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + 6
    while Process.clock_gettime(Process::CLOCK_MONOTONIC) < deadline
      return at if yield
      sleep 0.2
    end
  end
  abort "clicking #{needle} had no effect\n#{@last_text.inspect}"
end

# Whether the current frame's center view shows every needle and none of `absent`.
def center_now?(needles, absent = [], verb = 'capture')
  frame = request(verb)
  needles.all? { |n| center_has?(frame, n) } && absent.none? { |n| center_has?(frame, n) }
end

# Whether the current frame shows `needle` anywhere / within the x range.
def visible_now?(needle, xs = 0..)
  !find(request('capture'), needle, xs).nil?
end

# Run the installed agent hook exactly as Claude would. Example: hook('{"hook_event_name":"Stop"}').
def hook(payload)
  _, err, status = Open3.capture3(@agent_env, @binary, 'agent-status-hook', stdin_data: payload,
                                  unsetenv_others: true)
  abort "agent-status-hook failed: #{err}" unless status.success?
end

# Start the GUI on the shared store and wait for its hook endpoint. Example: launch -> pid.
def launch
  log = File.join(@tmp, 'gui.log')
  @gui = Process.spawn(@env, @binary, chdir: @tmp, out: [log, 'a'], err: [:child, :out], unsetenv_others: true)
  endpoint = File.join(@tmp, "gsdv-#{Process.uid}", "#{@gui}.sock")
  wait_for('hook endpoint') { File.socket?(endpoint) }
  @agent_env = {'PATH' => ENV.fetch('PATH'), 'HOME' => @home, 'GSDV_HOOK_ENDPOINT' => endpoint,
                'GSDV_AGENT_ID' => 'doc-alpha', 'GSDV_WORKSPACE_DIR' => @alpha}
  request('focus:on')
end

# Stop the GUI started by `launch`.
def stop
  return unless @gui
  Process.kill('TERM', @gui) rescue nil
  Process.wait(@gui) rescue nil
  @gui = nil
end

# One store workspace entry. Example: workspace(@alpha, 'doc-alpha', 'README.md').
def workspace(path, id, file)
  {path: path, agent_kind: 'codex', agent_id: id, selected_file: file, center_mode: 'preview'}
end

@binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(@images) if @images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gsdv-doc-switch-gui', '/tmp') do |tmp|
  @tmp = File.realpath(tmp)
  @alpha = File.join(@tmp, 'alpha-ws')
  beta = File.join(@tmp, 'beta-ws')
  @home = File.join(@tmp, 'home')
  bin = File.join(@tmp, 'bin')
  store = File.join(@tmp, 'store.json')
  @captures = File.join(@tmp, 'target', 'gsdv-screenshots')
  @request = File.join(@captures, 'capture.request')
  @ocr = File.join(@tmp, 'ocr')
  swift = File.join(@tmp, 'ocr.swift')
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
  FileUtils.mkdir_p([@home, bin, @captures, @alpha, beta], mode: 0o700)
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), "#!/bin/sh\nwhile :; do sleep 1; done\n")
    File.chmod(0o755, File.join(bin, name))
  end
  File.write(File.join(@alpha, 'README.md'), "# Alpha 1111\n")
  other = File.join(@alpha, 'other.md')
  File.write(other, "# Other 3333\n\nmark 5555\n")
  File.write(File.join(beta, 'README.md'), "# Beta 2222\n")
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false},
    workspaces: [workspace(@alpha, 'doc-alpha', 'README.md'), workspace(beta, 'doc-beta', 'README.md')]))
  @env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => @home, 'TMPDIR' => @tmp,
          'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store,
          'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  begin
    launch
    request('preview')
    shows('00-start', ['Alpha 1111'])

    # 1. Another file in the outline replaces the preview; the first comes back unchanged.
    click_text('01-outline', 'other.md', 0...CENTER_X) { center_now?(['Other 3333'], ['Alpha 1111'], 'preview') }
    shows('01-other', ['Other 3333'], ['Alpha 1111'])
    click_text('01-outline-back', 'README.md', 0...CENTER_X) { center_now?(['Alpha 1111'], ['Other 3333'], 'preview') }
    shows('01-back', ['Alpha 1111'], ['Other 3333'])
    puts 'ok 1: outline clicks switch the previewed document'

    # 2. Each workspace shows its own document.
    beta_row = click_text('02-rail', 'beta-ws', 0...CENTER_X) { center_now?(['Beta 2222'], ['Alpha 1111'], 'preview') }
    shows('02-beta', ['Beta 2222'], ['Alpha 1111'])
    # OCR cannot read the first rail row (its status dot merges with the name): it sits halfway
    # between the WORKSPACES header and the second row.
    header = find(request('capture'), 'WORKSPACES', 0...CENTER_X) or abort 'no WORKSPACES header'
    alpha_row = [beta_row[0], (header[1] + beta_row[1]) / 2]
    click_text('02-rail-back', alpha_row) { center_now?(['Alpha 1111'], ['Beta 2222'], 'preview') }
    shows('02-alpha', ['Alpha 1111'], ['Beta 2222'])
    puts 'ok 2: switching workspaces shows each workspace\'s document'

    # 3. Editor cursor survives a reload of the same file.
    click_text('03-outline', 'other.md', 0...CENTER_X) { center_now?(['5555'], ['1111'], 'editor') }
    line = wait_for('mark 5555 in the editor') { find(shot('03-editor'), '5555', CENTER_X..) }
    # Far right of the row: the cursor lands at the end of `mark 5555`.
    request("click:#{line[0] + 300},#{line[1]}")
    File.write(other, "# Other 4444\n\nmark 5555\n")
    hook(JSON.generate(hook_event_name: 'PostToolUse', tool_name: 'Write', tool_input: {file_path: other}))
    shows('03-reloaded', ['4444'], ['3333'])
    request('text:99')
    shows('03-typed', ['555599', '4444'])
    puts 'ok 3: reloading the open file keeps the editor cursor'

    # 4. Close the left workspace: the right one keeps its own document.
    # The active rail row reads badly in OCR; use the position seen while it was inactive.
    shot('04-rail')
    request("right-click:#{alpha_row.join(',')}")
    # Park the pointer so the rail row's path tooltip does not cover the menu.
    request('pointer:900,700')
    # OCR misses the red "Close workspace" item; it is two rows (57 points) below "Focus workspace".
    focus = wait_for('rail context menu') { find(shot('04-menu'), 'Focus workspace', 0...CENTER_X) }
    click_text('04-menu', [focus[0], focus[1] + 57]) { visible_now?('Close Workspace', CENTER_X..) }
    # The dialog title reads the same; the button is the lower row. Closed = beta-ws moved up a row.
    click_text('04-dialog', 'Close Workspace', CENTER_X.., last: true) do
      row = find(request('capture'), 'beta-ws', 0...CENTER_X)
      row && row[1] < beta_row[1] - 10
    end
    shot('04-closed')
    request('preview')
    shows('04-beta', ['Beta 2222'], ['Other'])
    puts 'ok 4: closing the left workspace keeps the right one\'s document'

    # 5. Reopen it (relaunch with the workspace back in the store): its file loads fresh.
    stop
    saved = JSON.parse(File.read(store))
    abort "closed workspace still in the store: #{saved['workspaces']}" if saved['workspaces'].any? { |w| w['path'] == @alpha }
    saved['workspaces'].unshift(workspace(@alpha, 'doc-alpha', 'other.md'))
    saved['active'] = 0
    File.write(store, JSON.generate(saved))
    launch
    request('preview')
    shows('05-reopened', ['Other 4444'], ['555599', 'Beta 2222'])
    puts 'ok 5: the reopened workspace shows its file from disk'
    puts 'gui_document_switch: ok'
  ensure
    stop
    log = File.join(@tmp, 'gui.log')
    FileUtils.cp(log, File.join(@images, 'gui.log')) if @images && File.exist?(log)
  end
end
RUBY
