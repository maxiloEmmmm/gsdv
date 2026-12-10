#!/bin/sh
# Verify the desktop font settings side effect in the native macOS GUI (real frames read back
# with Vision OCR): raising a font size in Settings runs the desktop font branch of the
# settings pass, which persists the font settings to the store.
# Example: sh tests/e2e/third_party/gui_settings_fonts.sh target/debug/gsdv /tmp/gsdv-gui-settings
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

# Poll a condition that crosses the app event loop. Example: the store holds the new size.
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
def shot(name)
  frame = request('capture')
  FileUtils.cp(frame, File.join(@images, "#{name}.png")) if @images
  frame
end

# OCR rows [text, x, y] in window points. Example: texts(frame).
def texts(file)
  out, err, status = Open3.capture3(@ocr, file)
  abort err unless status.success?
  rows = JSON.parse(out)
  @last_text = rows.map(&:first)
  rows
end

# Click a window point and let the next frame paint. Example: click(120, 40).
def click(x, y)
  request("click:#{x},#{y}")
  request('pointer:900,600')
end

# Saved store. Example: store['font_settings'].
def store
  JSON.parse(File.read(@store))
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(@images) if @images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gsdv-gui-settings', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  workspace = File.join(tmp, 'setws')
  home = File.join(tmp, 'home')
  bin = File.join(tmp, 'bin')
  @store = File.join(tmp, 'store.json')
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
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), "#!/bin/sh\nwhile :; do sleep 1; done\n")
    File.chmod(0o755, File.join(bin, name))
  end
  File.write(File.join(workspace, 'README.md'), "# Settings\n")
  File.write(@store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false, pomodoro_enabled: false},
    workspaces: [{path: workspace, agent_kind: 'codex'}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => @store,
         'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(tmp, 'gui.log')
  gui = Process.spawn(env, binary, chdir: tmp, out: log, err: [:child, :out], unsetenv_others: true)
  begin
    request('focus:on')
    # The rail's Settings entry is the last rail row, 36 pt above the window bottom (OCR often
    # misses the small rail labels, so click its fixed place).
    frame = request('capture')
    height = `sips -g pixelHeight #{frame}`[/pixelHeight: (\d+)/, 1].to_i
    width = `sips -g pixelWidth #{frame}`[/pixelWidth: (\d+)/, 1].to_i
    click(85, (height * 1560.0 / width).to_i - 36)
    # The font sections sit below the fold of the Settings body: scroll until a size field
    # ("14.00" beside "px") shows, then raise that one.
    size = wait_for('a font size field') do
      request('wheel:780,600,0,-120')
      texts(shot('02-settings')).select { |text, x, _| text.match?(/\A\d+\.\d\d\z/) && x > 300 }
                                .min_by { |row| row[2] }
    end
    original = size[0].to_f
    click(size[1], size[2])
    8.times { request('key:ArrowUp') }
    request('key:Enter')
    sizes = ->(fonts) { fonts.values.filter_map { |surface| surface['size'] if surface.is_a?(Hash) } }
    saved = wait_for('font settings in the store') do
      fonts = store['font_settings']
      fonts && sizes.(fonts).find { |value| value.to_f > original }
    end
    shot('03-settings-after')
    puts "PASS font size #{original} -> #{saved} px: the desktop font branch of the settings pass saved it"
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
