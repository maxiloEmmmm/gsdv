#!/bin/sh
# Verify in the native macOS GUI that the Escape which closes a dialog belongs to the dialog
# only: the Agent terminal underneath must not receive the ESC byte (`^[` under `cat -v`).
# A stub `codex` records every byte its PTY receives; the script types `a`, opens Help, closes
# it with Escape (several rounds, since the leak was a same-frame race), types `b`, and expects
# the recorded input to be exactly `a` and `b` characters with no ESC.
# Example: sh tests/e2e/third_party/gui_escape_dialog_terminal.sh target/debug/gsdv /tmp/gsdv-gui-esc
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

# Rounds of open Help -> Escape. Example: 5 -> five chances for the same-frame race.
ROUNDS = 5

# Poll a condition that crosses the app event loop. Example: the dialog is painted.
def wait_for(description, seconds = 40)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  loop do
    value = yield
    return value if value
    abort "timed out waiting for #{description}\n#{@last_text.inspect}\nkeylog=#{keylog.inspect}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline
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
def shot(name)
  frame = request('capture')
  FileUtils.cp(frame, File.join(@images, "#{name}.png")) if @images
  frame
end

# OCR rows [text, x, y] in window points (Vision, accurate). Example: texts(frame).
def texts(file)
  out, err, status = Open3.capture3(@ocr, file)
  abort err unless status.success?
  @last_text = JSON.parse(out).map(&:first)
  JSON.parse(out)
end

# First OCR row matching `pattern`. Example: row(frame, /\AHelp\z/) -> [text, x, y].
def row(file, pattern)
  texts(file).find { |text, _, _| text.match?(pattern) }
end

# Click a window point and let the next frame paint. Example: click(120, 40).
def click(x, y)
  request("click:#{x},#{y}")
  request('pointer:900,600')
end

# Bytes the stub agent received so far, `cat -v` style. Example: "a^[b".
def keylog
  File.exist?(@keylog) ? File.binread(@keylog).gsub("\e", '^[') : ''
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(@images) if @images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gsdv-gui-esc', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  workspace = File.join(tmp, 'escws')
  home = File.join(tmp, 'home')
  bin = File.join(tmp, 'bin')
  store = File.join(tmp, 'store.json')
  @keylog = File.join(tmp, 'agent-keys.bin')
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
  FileUtils.mkdir_p([workspace, home, bin, @captures], mode: 0o700)
  # Stub agent: raw PTY, every received byte appended to the key log at once (no buffering),
  # and echoed `cat -v` style so the frames show what arrived.
  stub = <<~SH
    #!/bin/sh
    stty raw -echo
    printf 'KEYLOG READY\\r\\n'
    exec perl -e 'open(my $f, ">>", $ARGV[0]) or die; binmode $f; $| = 1;
      while (sysread(STDIN, my $b, 1)) { syswrite($f, $b); my $v = $b eq "\\e" ? "^[" : $b; syswrite(STDOUT, $v); }' '#{@keylog}'
  SH
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), stub)
    File.chmod(0o755, File.join(bin, name))
  end
  File.write(File.join(workspace, 'README.md'), "# Escape\n")
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false, pomodoro_enabled: false},
    workspaces: [{path: workspace, agent_kind: 'codex'}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store,
         'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(tmp, 'gui.log')
  gui = Process.spawn(env, binary, chdir: tmp, out: log, err: [:child, :out], unsetenv_others: true)
  begin
    request('focus:on')
    wait_for('stub agent ready') { row(shot('01-agent'), /KEYLOG READY/) }
    # Sanity: the focused Agent terminal receives typed text.
    request('text:a')
    wait_for('the agent received a') { keylog == 'a' }
    # The header's Help button sits at the window's top-right corner (OCR often misses it).
    help = row(shot('02-agent-typed'), /Help\z/) || ['Help', 1529, 19]
    ROUNDS.times do |round|
      click(help[1], help[2])
      wait_for("Help dialog open (round #{round + 1})") do
        frame = shot("03-help-#{round + 1}")
        frame if row(frame, /Esc closes it/)
      end
      request('key:Escape')
      # Two more frames for the drain that closes the dialog and the paint after it.
      shot("04-closed-#{round + 1}")
      shot("04-closed-#{round + 1}b")
    end
    request('text:b')
    wait_for('the agent received b') { keylog.end_with?('b') }
    received = keylog
    abort "FAIL the Agent terminal received #{received.inspect} (expected \"ab\"): the dialog's Escape leaked as ^[" unless received == 'ab'
    puts "PASS #{ROUNDS} x (open Help -> Escape): the Agent terminal received only #{received.inspect}, no ^["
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
