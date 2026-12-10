#!/bin/sh
# The native macOS GUI shows local images through core pixels plus its own egui textures:
#   1. a Markdown preview renders a relative `![](magenta.png)` image;
#   2. `image.show` over the hook socket opens the Image Gallery with that picture;
#   3. closing the gallery removes it while the preview image stays;
#   4. 64 more pictures overflow the cache: the evicted one decodes and paints again when shown;
#   5. deleting the open file from the outline clears its preview text and image.
# Pixels are counted in real app screenshots; text is read back with Vision OCR.
# Example: sh tests/e2e/third_party/gui_local_images.sh target/debug/gsdv ~/.cache/gsdv-work/gui-images
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

# Left edge of the center view in window points; the outline tree and rail are left of it.
CENTER_X = 420
# Solid fill of the Markdown image and of the gallery image (RGB hex).
MAGENTA = 'FF00FF'
GREEN = '00FF00'
BLUE = '0000FF'

# Poll a condition that crosses the app event loop. Example: hook -> gallery visible.
def wait_for(description, seconds = 40)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  loop do
    value = yield
    return value if value
    abort "timed out waiting for #{description}\n#{@last_text.inspect} #{@last_count.inspect}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline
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

# OCR row containing `needle`, topmost. Example: find(f, 'Close') -> [1100, 140].
def find(file, needle, xs = 0..)
  row = texts(file).select { |t, x, _| t.include?(needle) && xs.cover?(x) }.min_by { |row| row[2] }
  row && [row[1], row[2]]
end

# Screenshot pixels within 40 of `hex` right of the outline. Example: count(f, MAGENTA) -> 38400.
def count(file, hex)
  out, err, status = Open3.capture3(@pix, 'count', file, hex, CENTER_X.to_s)
  abort err unless status.success?
  @last_count = out.to_i
end

# Start the GUI and wait for its hook endpoint. Example: launch -> endpoint path.
def launch
  log = File.join(@tmp, 'gui.log')
  @gui = Process.spawn(@env, @binary, chdir: @tmp, out: [log, 'a'], err: [:child, :out], unsetenv_others: true)
  @endpoint = File.join(@tmp, "gsdv-#{Process.uid}", "#{@gui}.sock")
  wait_for('hook endpoint') { File.socket?(@endpoint) }
  request('focus:on')
end

# Stop the GUI started by `launch`.
def stop
  return unless @gui
  Process.kill('TERM', @gui) rescue nil
  Process.wait(@gui) rescue nil
  @gui = nil
end

@binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(@images) if @images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gsdv-gui-images', '/tmp') do |tmp|
  @tmp = File.realpath(tmp)
  alpha = File.join(@tmp, 'alpha-ws')
  home = File.join(@tmp, 'home')
  bin = File.join(@tmp, 'bin')
  store = File.join(@tmp, 'store.json')
  @captures = File.join(@tmp, 'target', 'gsdv-screenshots')
  @request = File.join(@captures, 'capture.request')
  @ocr = File.join(@tmp, 'ocr')
  @pix = File.join(@tmp, 'pix')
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
    for observation in request.results ?? [] {
      guard let candidate = observation.topCandidates(1).first else { continue }
      let box = observation.boundingBox
      rows.append([candidate.string,
                   Int(box.midX * CGFloat(image.width) / ratio),
                   Int((1 - box.midY) * CGFloat(image.height) / ratio)])
    }
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: rows))
  SWIFT
  # `pix make out.png w h RRGGBB` writes a solid PNG; `pix count shot.png RRGGBB minX` counts
  # pixels within 40 per channel right of window point minX.
  File.write(File.join(@tmp, 'pix.swift'), <<~'SWIFT')
    import Foundation
    import ImageIO
    import CoreGraphics
    let args = CommandLine.arguments
    func rgb(_ hex: String) -> [Int] {
      let v = Int(hex, radix: 16)!
      return [(v >> 16) & 255, (v >> 8) & 255, v & 255]
    }
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let info = CGImageAlphaInfo.premultipliedLast.rawValue
    if args[1] == "make" {
      let (w, h, c) = (Int(args[3])!, Int(args[4])!, rgb(args[5]))
      let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                          space: space, bitmapInfo: info)!
      ctx.setFillColor(CGColor(srgbRed: CGFloat(c[0]) / 255, green: CGFloat(c[1]) / 255,
                               blue: CGFloat(c[2]) / 255, alpha: 1))
      ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
      let dest = CGImageDestinationCreateWithURL(URL(fileURLWithPath: args[2]) as CFURL,
                                                 "public.png" as CFString, 1, nil)!
      CGImageDestinationAddImage(dest, ctx.makeImage()!, nil)
      guard CGImageDestinationFinalize(dest) else { exit(1) }
    } else {
      let url = URL(fileURLWithPath: args[2])
      let image = CGImageSourceCreateImageAtIndex(CGImageSourceCreateWithURL(url as CFURL, nil)!, 0, nil)!
      let (w, h, c) = (image.width, image.height, rgb(args[3]))
      let minX = Int(Double(args[4])! * Double(w) / 1560)
      var pixels = [UInt8](repeating: 0, count: w * h * 4)
      let ctx = CGContext(data: &pixels, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                          space: space, bitmapInfo: info)!
      ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
      var n = 0
      for y in 0..<h {
        for x in minX..<w {
          let i = (y * w + x) * 4
          if abs(Int(pixels[i]) - c[0]) <= 40 && abs(Int(pixels[i + 1]) - c[1]) <= 40
            && abs(Int(pixels[i + 2]) - c[2]) <= 40 { n += 1 }
        }
      }
      print(n)
    }
  SWIFT
  abort 'unable to compile OCR helper' unless system('swiftc', File.join(@tmp, 'ocr.swift'), '-o', @ocr)
  abort 'unable to compile pixel helper' unless system('swiftc', File.join(@tmp, 'pix.swift'), '-o', @pix)
  FileUtils.mkdir_p([home, bin, @captures, alpha], mode: 0o700)
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), "#!/bin/sh\nwhile :; do sleep 1; done\n")
    File.chmod(0o755, File.join(bin, name))
  end
  abort 'unable to write magenta.png' unless system(@pix, 'make', File.join(alpha, 'magenta.png'), '240', '160', MAGENTA)
  green = File.join(@tmp, 'green.png')
  abort 'unable to write green.png' unless system(@pix, 'make', green, '300', '200', GREEN)
  File.write(File.join(alpha, 'README.md'), "# Pics 7777\n\n![dot](magenta.png)\n\nafter 8888\n")
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: alpha, agent_kind: 'codex', agent_id: 'img-alpha', selected_file: 'README.md',
                  center_mode: 'preview'}]))
  @env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => @tmp,
          'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store,
          'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  begin
    launch
    request('preview')

    # 1. The preview decodes the relative image off the UI thread and paints its texture.
    wait_for('preview image') do
      frame = shot('01-preview')
      find(frame, 'Pics 7777', CENTER_X..) && count(frame, MAGENTA) > 5_000
    end
    puts "ok 1: Markdown preview paints the local image (#{@last_count} px)"

    # 2. image.show opens the gallery with the decoded picture.
    _, err, status = Open3.capture3(@env, @binary, 'hook-client', '--endpoint', @endpoint, '--key', 'image.show',
                                    '--data', green, unsetenv_others: true)
    abort "hook-client failed: #{err}" unless status.success?
    close = wait_for('gallery image') do
      frame = shot('02-gallery')
      row = find(frame, 'Image Gallery')
      row && count(frame, GREEN) > 5_000 && find(frame, 'Close', CENTER_X..)
    end
    puts "ok 2: image.show opens the gallery with its picture (#{@last_count} px)"

    # 3. Close the gallery: its picture leaves, the preview image stays.
    request("click:#{close.join(',')}")
    request('pointer:900,700')
    wait_for('gallery closed') do
      frame = shot('03-closed')
      !find(frame, 'Image Gallery') && count(frame, GREEN) < 200 && count(frame, MAGENTA) > 5_000
    end
    puts 'ok 3: closing the gallery keeps the preview image'

    # 4. 64 more pictures overflow the 64-image cache: the least recently used one (green, unseen
    #    since the gallery closed) is evicted with its texture; showing it again decodes and paints it.
    blues = (1..64).map do |i|
      path = File.join(@tmp, format('blue-%02d.png', i))
      abort 'unable to write a blue image' unless system(@pix, 'make', path, '40', '40', BLUE)
      path
    end
    blues.each do |path|
      _, err, status = Open3.capture3(@env, @binary, 'hook-client', '--endpoint', @endpoint, '--key', 'image.show',
                                      '--data', path, unsetenv_others: true)
      abort "hook-client failed: #{err}" unless status.success?
    end
    close = wait_for('gallery of 64 blue images') do
      frame = shot('04-blue-gallery')
      find(frame, '1/64') && count(frame, BLUE) > 500 && find(frame, 'Close', CENTER_X..)
    end
    request("click:#{close.join(',')}")
    request('pointer:900,700')
    wait_for('blue gallery closed') { !find(shot('05-blue-closed'), 'Image Gallery') }
    _, err, status = Open3.capture3(@env, @binary, 'hook-client', '--endpoint', @endpoint, '--key', 'image.show',
                                    '--data', green, unsetenv_others: true)
    abort "hook-client failed: #{err}" unless status.success?
    close = wait_for('evicted green image shown again') do
      frame = shot('06-green-again')
      find(frame, 'Image Gallery') && count(frame, GREEN) > 5_000 && find(frame, 'Close', CENTER_X..)
    end
    puts "ok 4: past the cache cap the evicted image decodes and paints again (#{@last_count} px)"
    request("click:#{close.join(',')}")
    request('pointer:900,700')
    wait_for('green gallery closed') { !find(shot('07-green-closed'), 'Image Gallery') }

    # 5. Deleting the open file drops its document: the preview text and image go away.
    readme = wait_for('README.md in the outline') { find(shot('08-outline'), 'README.md', 0...CENTER_X) }
    request("right-click:#{readme.join(',')}")
    request('pointer:900,700')
    item = wait_for('Delete markdown menu item') { find(shot('09-menu'), 'Delete markdown') }
    request("click:#{item.join(',')}")
    request('pointer:900,700')
    confirm = wait_for('delete confirmation') do
      frame = shot('10-confirm')
      find(frame, 'Delete markdown file') &&
        texts(frame).select { |t, x, _| t.strip == 'Delete' && x >= CENTER_X }.max_by { |row| row[2] }
    end
    request("click:#{confirm[1]},#{confirm[2]}")
    request('pointer:900,700')
    wait_for('deleted document gone from the preview') do
      frame = shot('11-deleted')
      !File.exist?(File.join(alpha, 'README.md')) && !find(frame, 'Pics 7777', CENTER_X..) &&
        count(frame, MAGENTA) < 200
    end
    puts 'ok 5: deleting the open file clears its preview text and image'
    puts 'gui_local_images: ok'
  ensure
    stop
    log = File.join(@tmp, 'gui.log')
    FileUtils.cp(log, File.join(@images, 'gui.log')) if @images && File.exist?(log)
  end
end
RUBY
