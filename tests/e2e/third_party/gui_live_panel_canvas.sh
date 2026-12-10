#!/bin/sh
# Verifies the Live Panel canvas in the native macOS GUI: `gsdv panel` reports the visible viewport,
# blocks with a declared `width` extend the panel body to the right, a horizontal wheel scrolls the
# canvas sideways, short blocks without `width` fit the visible width, and blocks whose content
# needs more than the visible width (a row of table + chart + passage, a wide table, a long code
# line) keep their natural width: the rest waits off-screen, and a wider panel shows more of it.
# Text is read back from real screenshots with Vision OCR.
# Example: sh tests/e2e/third_party/gui_live_panel_canvas.sh target/debug/gsdv ~/.cache/gsdv-work/eli5/gui
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

# Poll a condition that crosses the app event loop. Example: a panel event -> a frame showing it.
def wait_for(description, seconds = 40)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  loop do
    value = yield
    return value if value
    abort "timed out waiting for #{description}\n#{@last_text.inspect}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline
    sleep 0.2
  end
end

# Send a capture.request command and wait for the frame it produced. Example: 'agent' -> PNG path.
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

# Capture a frame and keep a named copy in the artifact directory. Example: '01-left' -> PNG path.
def shot(name, verb = 'capture')
  frame = request(verb)
  FileUtils.cp(frame, File.join(@images, "#{name}.png")) if @images
  frame
end

# OCR rows [text, x, y] in window points. Example: frame -> [["Lemon field", 1100, 180]].
def texts(file)
  out, err, status = Open3.capture3(@ocr, file)
  abort err unless status.success?
  @last_text = JSON.parse(out).map(&:first)
  JSON.parse(out)
end

# OCR text contains `needle`, allowing one misread character per 8 (Vision reads the light UI
# font's `t` / `f` / `h` as `c` / `r` / `n`). Example: 'Snara Nine' contains 'Shard Nine'.
def contains?(text, needle)
  return true if text.include?(needle)
  limit = needle.length / 8
  return false if limit.zero? || text.length < needle.length
  (0..text.length - needle.length).any? do |start|
    text[start, needle.length].chars.zip(needle.chars).count { |a, b| a.downcase != b.downcase } <= limit
  end
end

# Point of the first OCR row containing `needle`. Example: 'Lemon' -> [x, y].
def find(file, needle)
  row = texts(file).find { |t, _, _| contains?(t, needle) }
  row && [row[1], row[2]]
end

def has?(file, needle)
  texts(file).any? { |t, _, _| contains?(t, needle) }
end

# Run `gsdv panel ...` against the GUI and return stdout. Example: ['viewport', '--id', 'wide'].
def panel(*args, stdin: nil)
  out, err, status = Open3.capture3(@client, @binary, 'panel', *args, stdin_data: stdin.to_s,
                                    chdir: @workspace, unsetenv_others: true)
  abort "gsdv panel #{args.first} failed: #{err}" unless status.success?
  out
end

# Viewport [width, height] from a `gsdv panel` stdout line. Example: "panel wide viewport: 560x700 px".
def viewport(out, id = 'wide')
  match = out.match(/^panel #{id} viewport: (\d+)x(\d+) px$/) || abort("no viewport line in #{out.inspect}")
  [match[1].to_i, match[2].to_i]
end

@binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(@images) if @images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gsdv-canvas-gui', '/tmp') do |tmp|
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
    // Keep several readings: 1x and a 2x upscale without language correction (code and ids stay
    // literal), plus the upscale with correction for words in the light UI font, whose `t` and `f`
    // Vision otherwise reads as `c` and `r`.
    let scaled = CGContext(data: nil, width: image.width * 2, height: image.height * 2, bitsPerComponent: 8,
                           bytesPerRow: image.width * 8, space: CGColorSpaceCreateDeviceRGB(),
                           bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    scaled.interpolationQuality = .high
    scaled.draw(image, in: CGRect(x: 0, y: 0, width: image.width * 2, height: image.height * 2))
    let upscaled = scaled.makeImage()!
    var rows: [[Any]] = []
    for (source, correct) in [(image, false), (upscaled, false), (upscaled, true)] {
      let request = VNRecognizeTextRequest()
      request.recognitionLevel = .accurate
      request.usesLanguageCorrection = correct
      try VNImageRequestHandler(cgImage: source).perform([request])
      for observation in request.results ?? [] {
        guard let candidate = observation.topCandidates(1).first else { continue }
        let box = observation.boundingBox
        rows.append([candidate.string,
                     Int(box.midX * CGFloat(image.width) / ratio),
                     Int((1 - box.midY) * CGFloat(image.height) / ratio)])
      }
    }
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: rows))
  SWIFT
  abort 'unable to compile OCR helper' unless system('swiftc', swift, '-o', @ocr)
  FileUtils.mkdir_p([@workspace, home, bin, @captures], mode: 0o700)
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), "#!/bin/sh\nwhile :; do sleep 1; done\n")
    File.chmod(0o755, File.join(bin, name))
  end
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: @workspace, agent_kind: 'codex', agent_id: 'canvas-gui', center_mode: 'agent'}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store,
         'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(tmp, 'gui.log')
  gui = Process.spawn(env, @binary, chdir: tmp, out: log, err: [:child, :out], unsetenv_others: true)
  begin
    endpoint = File.join(tmp, "gsdv-#{Process.uid}", "#{gui}.sock")
    wait_for('hook endpoint') { File.socket?(endpoint) }
    @client = env.merge('GSDV_HOOK_ENDPOINT' => endpoint)
    shot('00-start', 'agent')
    # Before any panel exists the query reports the size a new panel would get.
    planned = wait_for('first viewport report') do
      out = panel('viewport', '--id', 'wide')
      out.include?('viewport:') && viewport(out)
    end
    abort "implausible planned viewport #{planned}" unless planned[0].between?(300, 1200) && planned[1] > 300
    layout = {op: 'layout', title: 'Wide canvas', layout: 'right', blocks: [
      {id: 'lead', type: 'md', text: 'Leadline fits the viewport'},
      {type: 'row', children: [
        {id: 'west', type: 'md', width: 560, text: 'Lemon field on the left'},
        {id: 'east', type: 'md', width: 400, text: 'Walnut field on the right'}]}]}
    out = panel('send', '--id', 'wide', '-', stdin: JSON.generate(layout))
    sent = viewport(out)
    left = wait_for('west block') do
      frame = shot('01-canvas-left', 'agent')
      frame if has?(frame, 'Lemon') && has?(frame, 'Leadline')
    end
    abort "east block visible before scrolling: #{@last_text.inspect}" if has?(left, 'alnut')
    # After a rendered frame the reported viewport is measured from the panel body.
    measured = viewport(panel('viewport', '--id', 'wide'))
    abort "viewport drifted: sent #{sent}, measured #{measured}" unless (sent[0] - measured[0]).abs <= 40
    # A horizontal wheel over the panel moves the content left: the east block comes into view.
    x, y = find(left, 'Lemon')
    request("wheel:#{x},#{y},-1200,0")
    right = wait_for('east block') do
      frame = shot('02-canvas-right')
      frame if has?(frame, 'alnut')
    end
    abort "west heading still visible after scrolling: #{@last_text.inspect}" if has?(right, 'Lemon')
    # Dropping the widths makes the row of two short passages fit the visible width again.
    panel('set', '--id', 'wide', '--block', 'west', '--json', '{"width":null}')
    panel('set', '--id', 'wide', '--block', 'east', '--json', '{"width":null}')
    wait_for('fitted row') do
      frame = shot('03-canvas-fit')
      # Scrolled right, the full-width lead line was out of view: both together means the row fits.
      frame if has?(frame, 'alnut') && has?(frame, 'Leadline')
    end
    # Natural widths: a table, a 480 px chart and a passage in one row need more than the docked
    # panel. Nothing is squeezed: the longest cell stays whole and the passage waits off-screen.
    natural = {op: 'layout', title: 'Natural widths', layout: 'right', blocks: [
      {type: 'row', children: [
        {id: 'tbl', type: 'table', columns: %w[service region p99],
         rows: [['Main Order Queue Shard Nine', 'us-east-1', '182 ms'], ['beta-cache', 'eu-west-2', '9 ms']]},
        {id: 'fig', type: 'chart', height: 160, spec: {type: 'interval', width: 480,
          data: [{zone: 'ohio', ms: 12}, {zone: 'iowa', ms: 30}], encode: {x: 'zone', y: 'ms'}}},
        {id: 'txt', type: 'md', text: 'Passage words remain legible beside the table and the chart, ' \
                                      'wrapping at forty columns instead of a few characters.'}]}]}
    narrow = viewport(panel('send', '--id', 'natural', '-', stdin: JSON.generate(natural)), 'natural')
    left = wait_for('natural row') do
      frame = shot('04-natural-left', 'agent')
      frame if has?(frame, 'Main Order Queue Shard Nine')
    end
    abort "passage visible before scrolling: #{@last_text.inspect}" if has?(left, 'Passage words')
    abort "chart's axis title visible in the narrow panel: #{@last_text.inspect}" if has?(left, 'zone')
    x, y = find(left, 'Main Order Queue Shard Nine')
    request("wheel:#{x},#{y},-3000,0")
    wait_for('passage after scrolling') do
      frame = shot('05-natural-right')
      # The passage keeps a readable line length instead of a few characters per line.
      frame if has?(frame, 'Passage words remain legible') && !has?(frame, 'Main Order')
    end
    request("wheel:#{x},#{y},3000,0")
    # Dragging the splitter left widens the panel: the table and the whole chart fit side by side.
    splitter = 1560 - (narrow[0] + 20) - 3
    request("drag:#{splitter},600,#{splitter - 520},600")
    wide = wait_for('wider panel') do
      size = viewport(panel('viewport', '--id', 'natural'), 'natural')
      size if size[0] > narrow[0] + 300
    end
    wait_for('table and chart together') do
      frame = shot('06-natural-wide')
      frame if has?(frame, 'Main Order Queue Shard Nine') && has?(frame, 'zone')
    end
    # A single wide table and a long code line keep their width in a new, default-width panel.
    # (Needles avoid `t` / `f`: Vision misreads them in the light UI font.)
    single = {op: 'layout', title: 'Single wide', layout: 'right', blocks: [
      {id: 'cfg', type: 'table', columns: %w[key value note],
       rows: [['bind_address', '0.0.0.0:8443', 'shared ingress in each region zone'],
              ['pool_size', '64', 'connections per worker']]},
      {id: 'code', type: 'md', text: "```sh\ncargo test -p gsdv-core --lib panel::canvas -- --nocapture " \
                                     "--test-threads=1   # end-marker-zz\n```"}]}
    panel('send', '--id', 'single', '-', stdin: JSON.generate(single))
    head = nil
    left = wait_for('single wide blocks') do
      frame = shot('07-single-left', 'agent')
      head = find(frame, 'cargo')
      frame if head && has?(frame, 'bind_address')
    end
    abort "code line end visible before scrolling: #{@last_text.inspect}" if has?(left, 'marker-zz')
    x, y = find(left, 'bind_address')
    request("wheel:#{x},#{y},-3000,0")
    wait_for('end of the code line') do
      frame = shot('08-single-right')
      tail = find(frame, 'marker-zz')
      # Same screen row as the start of the line: it scrolled into view instead of wrapping.
      frame if tail && (tail[1] - head[1]).abs <= 6 && has?(frame, 'region zone')
    end
    puts "gui_live_panel_canvas: ok (viewport #{measured.join('x')} px, natural #{narrow[0]} -> #{wide[0]} px)"
  ensure
    Process.kill('TERM', gui) rescue nil
    Process.wait(gui) rescue nil
    FileUtils.cp(log, File.join(@images, 'gui.log')) if @images && File.exist?(log)
  end
end
RUBY
