#!/bin/sh
# Verify the spotlight theme switch in the native macOS GUI (real frames, pixels and Vision OCR):
# a light workspace enters spotlight mode from the rail and the window turns dark (core forces
# Dark through its theme effect); the sidebar back button exits and the light theme returns.
# Example: sh tests/e2e/third_party/gui_spotlight_theme.sh target/debug/gsdv /tmp/gsdv-gui-spotlight
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

# Poll a condition that crosses the app event loop. Example: the dark frame is painted.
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
  out, err, status = Open3.capture3(@ocr, 'ocr', file)
  abort err unless status.success?
  rows = JSON.parse(out)
  @last_text = rows.map(&:first)
  rows
end

# Luminance 0..255 of the pixel at window point (x, y). Example: luma(frame, 800, 1250).
def luma(file, x, y)
  out, err, status = Open3.capture3(@ocr, 'luma', file, x.to_s, y.to_s)
  abort err unless status.success?
  out.to_f
end

# Click a window point and let the next frame paint. Example: click(120, 40).
def click(x, y)
  request("click:#{x},#{y}")
  request('pointer:900,600')
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(@images) if @images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gsdv-gui-spot', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  workspace = File.join(tmp, 'spotws')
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
    // `ocr FILE` prints OCR rows; `luma FILE X Y` prints the luminance at a window point.
    // Window points: screenshots are 1560-point-wide windows at the display scale.
    let args = CommandLine.arguments
    let url = URL(fileURLWithPath: args[2])
    let image = CGImageSourceCreateImageAtIndex(CGImageSourceCreateWithURL(url as CFURL, nil)!, 0, nil)!
    let ratio = CGFloat(image.width) / 1560
    if args[1] == "luma" {
      let x = Int(CGFloat(Double(args[3])!) * ratio), y = Int(CGFloat(Double(args[4])!) * ratio)
      var pixel = [UInt8](repeating: 0, count: 4)
      let context = CGContext(data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                              space: CGColorSpaceCreateDeviceRGB(),
                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      context.draw(image, in: CGRect(x: -x, y: y - image.height + 1, width: image.width, height: image.height))
      print(0.299 * Double(pixel[0]) + 0.587 * Double(pixel[1]) + 0.114 * Double(pixel[2]))
      exit(0)
    }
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
  File.write(File.join(workspace, 'README.md'), "# Spot\n")
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: workspace, agent_kind: 'codex'}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'NMK_FIXTURE_DIR' => peers, 'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store,
         'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(tmp, 'gui.log')
  gui = Process.spawn(env, binary, chdir: tmp, out: log, err: [:child, :out], unsetenv_others: true)
  begin
    request('focus:on')
    # The bottom bar follows the theme in both layouts: sample its middle.
    light = wait_for('light workspace with the Spotlight mode entry') do
      frame = shot('01-light')
      entry = texts(frame).find { |text, _, _| text.match?(/Spotli.ht mode/) }
      [frame, entry] if entry
    end
    frame, entry = light
    height = `sips -g pixelHeight #{frame}`[/pixelHeight: (\d+)/, 1].to_i
    width = `sips -g pixelWidth #{frame}`[/pixelWidth: (\d+)/, 1].to_i
    bottom_y = (height * 1560.0 / width).to_i - 6
    before = luma(frame, 900, bottom_y)
    abort "light bottom bar expected, luma #{before}" unless before > 200
    click(entry[1], entry[2])
    wait_for('dark spotlight frame') do
      dark = shot('02-spotlight')
      dark if luma(dark, 900, bottom_y) < 80
    end
    puts 'PASS spotlight mode turns the light workspace dark'
    # The back arrow is the first header button of the expanded spotlight sidebar.
    click(16, 16)
    wait_for('light theme restored') do
      back = shot('03-light-again')
      back if luma(back, 900, bottom_y) > 200 && texts(back).any? { |text, _, _| text.match?(/Spotli.ht mode/) }
    end
    puts 'PASS leaving spotlight mode restores the light theme'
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
