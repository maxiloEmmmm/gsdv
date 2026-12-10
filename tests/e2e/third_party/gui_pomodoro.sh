#!/bin/sh
# The native macOS GUI runs the pomodoro clock in core and the Hajimi animation in egui:
#   1. the header Rest button starts the rest; once quiet, the resting cat floats "Resting mm:ss" text;
#   2. the header Work button ends the rest: the floating text and the rest overlay go away.
# Text is read back from real screenshots with Vision OCR.
# Example: sh tests/e2e/third_party/gui_pomodoro.sh target/debug/gsdv ~/.cache/gsdv-work/gui-pomodoro
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

# Left edge of the center view in window points; the header actions sit right of it.
CENTER_X = 420

# Poll a condition that crosses the app event loop. Example: click Rest -> meow text.
def wait_for(description, seconds = 40)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  loop do
    value = yield
    return value if value
    abort "timed out waiting for #{description}\n#{@last_text.inspect}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline
    sleep 0.2
  end
end

# Send a capture.request command and wait for the frame it produced. Example: 'capture' -> PNG path.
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
def shot(name)
  frame = request('capture')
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

# Topmost OCR row right of the outline whose text satisfies the block. Example: header 'Rest'.
def find(file)
  row = texts(file).select { |t, x, _| x >= CENTER_X && yield(t) }.min_by { |row| row[2] }
  row && [row[1], row[2]]
end

# Header button word. OCR may append a stray glyph ("Reseti"), so `Reset` matches by prefix;
# `Rest` and `Work` match exactly once trailing non-letters ("Work|") are dropped. Example: button(f, 'Rest') -> [1380, 52].
def button(file, word)
  find(file) { |t| word == 'Reset' ? t.start_with?(word) : t.sub(/[^A-Za-z]+\z/, '') == word }
end

@binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(@images) if @images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gsdv-gui-pomodoro', '/tmp') do |tmp|
  @tmp = File.realpath(tmp)
  alpha = File.join(@tmp, 'alpha-ws')
  home = File.join(@tmp, 'home')
  bin = File.join(@tmp, 'bin')
  store = File.join(@tmp, 'store.json')
  @captures = File.join(@tmp, 'target', 'gsdv-screenshots')
  @request = File.join(@captures, 'capture.request')
  @ocr = File.join(@tmp, 'ocr')
  File.write(File.join(@tmp, 'ocr.swift'), <<~'SWIFT')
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
    // One row per word: header buttons sit close enough that Vision reads them as one line.
    for observation in request.results ?? [] {
      guard let candidate = observation.topCandidates(1).first else { continue }
      let text = candidate.string
      var start = text.startIndex
      while start < text.endIndex {
        let end = text[start...].firstIndex(of: " ") ?? text.endIndex
        if start < end, let box = try? candidate.boundingBox(for: start..<end)?.boundingBox {
          rows.append([String(text[start..<end]),
                       Int(box.midX * CGFloat(image.width) / ratio),
                       Int((1 - box.midY) * CGFloat(image.height) / ratio)])
        }
        start = end < text.endIndex ? text.index(after: end) : end
      }
    }
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: rows))
  SWIFT
  abort 'unable to compile OCR helper' unless system('swiftc', File.join(@tmp, 'ocr.swift'), '-o', @ocr)
  FileUtils.mkdir_p([home, bin, @captures, alpha], mode: 0o700)
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), "#!/bin/sh\nwhile :; do sleep 1; done\n")
    File.chmod(0o755, File.join(bin, name))
  end
  File.write(File.join(alpha, 'README.md'), "# Focus 4242\n")
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false, pomodoro_enabled: true, pomodoro_rest_minutes: 5},
    workspaces: [{path: alpha, agent_kind: 'codex', agent_id: 'pomo-alpha', selected_file: 'README.md',
                  center_mode: 'preview'}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => @tmp,
         'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store,
         'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(@tmp, 'gui.log')
  gui = Process.spawn(env, @binary, chdir: @tmp, out: [log, 'a'], err: [:child, :out], unsetenv_others: true)
  begin
    endpoint = File.join(@tmp, "gsdv-#{Process.uid}", "#{gui}.sock")
    wait_for('hook endpoint') { File.socket?(endpoint) }
    request('focus:on')

    # 1. Working shows Reset + Rest. Rest starts the break; the click itself is input, so the
    #    clock waits ten quiet seconds before the resting cat floats its countdown text.
    rest = wait_for('Rest button') do
      frame = shot('01-working')
      button(frame, 'Reset') && button(frame, 'Rest')
    end
    request("click:#{rest.join(',')}")
    wait_for('resting cat text', 60) do
      frame = shot('01-resting')
      find(frame) { |t| t.include?('Resting') } && button(frame, 'Work')
    end
    puts 'ok 1: Rest starts the break and the resting cat floats its countdown'

    # 2. Work ends the break: no floating text, the header is back to Reset.
    work = button(request('capture'), 'Work') or abort "no Work button\n#{@last_text.inspect}"
    request("click:#{work.join(',')}")
    wait_for('working again') { button(shot('02-working'), 'Reset') }
    3.times do |i|
      frame = shot("02-quiet-#{i}")
      abort "rest text after Work\n#{@last_text.inspect}" if find(frame) { |t| t.include?('Resting') }
      sleep 0.5
    end
    puts 'ok 2: Work ends the break and clears the rest animation'
    puts 'gui_pomodoro: ok'
  ensure
    Process.kill('TERM', gui) rescue nil
    Process.wait(gui) rescue nil
    FileUtils.cp(log, File.join(@images, 'gui.log')) if @images && File.exist?(log)
  end
end
RUBY
