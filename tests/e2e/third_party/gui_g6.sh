#!/bin/sh
# Verifies ```g6 and ```mermaid blocks in the native macOS GUI (GPU painters, CPU fallback only
# until a scene compiles): the Markdown preview draws a mermaid flowchart, a g6 service map with
# its title / legend / hull drawn into the figure, a g6 tree that folds on double-click (background
# relayout), the inline g6 error box; hover and click on a g6 node; and a Live Panel md block with
# a g6 graph next to the Agent chat. Text is read back from real screenshots with Vision OCR.
# Example: sh tests/e2e/third_party/gui_g6.sh target/debug/gsdv ~/.cache/gsdv-work/g6-p5/gui
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

# Poll a condition that crosses the app event loop. Example: relayout -> new frame without a label.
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

# Point of the first OCR row containing `needle`. Example: 'orders' -> [x, y].
def find(file, needle)
  row = texts(file).find { |t, _, _| t.include?(needle) }
  row && [row[1], row[2]]
end

# Point of the OCR row that is exactly `word` (ignoring the node glyph OCR puts in front).
# Example: 'ui' matches "Oui" / "ui" but not "gsdv-g6-gui".
def find_word(file, word)
  row = texts(file).find { |t, _, _| t.strip.sub(/\A[^A-Za-z0-9]?[O0Оo•]?\s*/, '').sub(/[^A-Za-z0-9]+\z/, '') == word }
  row && [row[1], row[2]]
end

def has?(file, needle)
  texts(file).any? { |t, _, _| t.include?(needle) }
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(@images) if @images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gsdv-g6-gui', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  workspace = File.join(tmp, 'workspace')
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
  FileUtils.mkdir_p([workspace, home, bin, @captures], mode: 0o700)
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), "#!/bin/sh\nwhile :; do sleep 1; done\n")
    File.chmod(0o755, File.join(bin, name))
  end
  fence = '```'
  File.write(File.join(workspace, 'graphs.md'), <<~MD)
    # Graph blocks

    #{fence}g6
    {
      "data": {
        "nodes": [
          {"id": "gateway", "data": {"team": "edge"}},
          {"id": "auth", "data": {"team": "core"}},
          {"id": "orders", "data": {"team": "core"}},
          {"id": "billing", "data": {"team": "payments"}},
          {"id": "ledger", "data": {"team": "payments"}}
        ],
        "edges": [
          {"source": "gateway", "target": "auth"},
          {"source": "gateway", "target": "orders"},
          {"source": "orders", "target": "billing"},
          {"source": "billing", "target": "ledger"}
        ]
      },
      "node": {"style": {"labelText": {"expr": "d.id"}, "size": 28}, "palette": {"field": "team"}},
      "edge": {"style": {"endArrow": true}},
      "layout": {"type": "dagre", "rankdir": "LR", "nodesep": 24, "ranksep": 60},
      "plugins": [
        {"type": "title", "title": "Service map", "subtitle": "owners by team"},
        {"type": "legend"},
        {"type": "hull", "members": ["billing", "ledger"], "labelText": "money path", "fill": "#F08F56", "stroke": "#F08F56"}
      ]
    }
    #{fence}

    #{fence}g6
    {
      "data": {
        "id": "app",
        "children": [
          {"id": "ui", "children": [{"id": "panels"}, {"id": "editor"}]},
          {"id": "core", "children": [{"id": "store"}, {"id": "events"}]}
        ]
      },
      "node": {"style": {"labelText": {"expr": "d.id"}, "labelPlacement": "right", "size": 20}},
      "edge": {"type": "polyline", "style": {"router": {"type": "orth"}}},
      "layout": {"type": "compact-box", "direction": "LR", "getHGap": {"expr": "60"}, "getVGap": {"expr": "12"}}
    }
    #{fence}

    #{fence}mermaid
    flowchart LR
      client([Client]) --> gw[API gateway] --> q[[Upload queue]]
    #{fence}

    #{fence}g6
    {
      "data": {"nodes": [{"id": "a"}]},
      "layout": {"type": "grid",}
    }
    #{fence}
  MD
  File.write(File.join(workspace, 'panel.md'), <<~MD)
    # Ownership

    #{fence}g6
    {"data": {"nodes": [{"id": "panel-api", "data": {"t": "a"}}, {"id": "panel-ui", "data": {"t": "b"}}],
     "edges": [{"source": "panel-api", "target": "panel-ui"}]},
     "node": {"style": {"labelText": {"expr": "d.id"}}, "palette": {"field": "t"}},
     "layout": {"type": "dagre", "rankdir": "LR"}}
    #{fence}
  MD
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: workspace, agent_kind: 'codex', agent_id: 'g6-gui', selected_file: 'graphs.md', center_mode: 'preview'}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store,
         'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(tmp, 'gui.log')
  gui = Process.spawn(env, binary, chdir: tmp, out: log, err: [:child, :out], unsetenv_others: true)
  begin
    # Keyboard steps (Tab + C) need egui to see a focused window; an unattended run (locked screen,
    # another app in front) has none, so the debug channel sets it the way winit's Focused event does.
    request('focus:on')
    # Preview: service map with title, subtitle, legend, hull label; the tree; the error box.
    first = wait_for('service map in the preview') do
      frame = shot('01-preview', 'preview')
      frame if has?(frame, 'Service map') && has?(frame, 'gateway')
    end
    # OCR reads small labels loosely: check words it reads reliably (subtitle, legend, hull label, tree).
    %w[owners gateway orders billing edge payments path panels editor store].each do |label|
      abort "preview is missing #{label}: #{@last_text.inspect}" unless has?(first, label)
    end
    abort 'g6 block shows its source' if has?(first, 'labelText') || has?(first, '"data"')
    # Hover a node, then click it (selection outline), each frame kept for review.
    x, y = find(first, 'orders')
    request("pointer:#{x},#{y - 22}")
    shot('02-hover')
    request("click:#{x},#{y - 22}")
    shot('03-selected')
    # Double-click the tree root (its node is left of the label): the subtree folds in a background
    # relayout (the `+6` marker is too small for OCR; the screenshot shows it). The focused graph then
    # unfolds from the keyboard: Tab puts the cursor on the root, C toggles it.
    tx, ty = find_word(first, 'app') || abort("tree root not found: #{@last_text.inspect}")
    request("double-click:#{tx - 20},#{ty}")
    folded = wait_for('folded subtree') do
      frame = shot('04-tree-folded')
      frame if !has?(frame, 'panels') && !has?(frame, 'store') && has?(frame, 'Upload queue')
    end
    request('key:Tab')
    request('key:C')
    wait_for('unfolded subtree') do
      frame = shot('05-tree-unfolded')
      frame if has?(frame, 'panels') && has?(frame, 'store')
    end
    # The mermaid flowchart (GPU painter) and the g6 error box with its block position (line:col).
    wait_for('mermaid and error box') do
      frame = shot('06-lower', 'preview')
      frame if has?(frame, 'Upload queue') && has?(frame, '3:29')
    end
    # Live Panel: the md block's graph next to the Agent chat.
    endpoint = File.join(tmp, "gsdv-#{Process.uid}", "#{gui}.sock")
    wait_for('hook endpoint') { File.socket?(endpoint) }
    client = env.merge('GSDV_HOOK_ENDPOINT' => endpoint)
    _, err, status = Open3.capture3(client, binary, 'panel', 'open', '--id', 'owners', '--title', 'Owners',
                                    '--layout', 'right', '--md-file', 'panel.md', chdir: workspace, unsetenv_others: true)
    abort "panel open failed: #{err}" unless status.success?
    panel = wait_for('panel graph') do
      frame = shot('07-panel', 'agent')
      frame if has?(frame, 'panel-api') && has?(frame, 'panel-ui')
    end
    px, py = find(panel, 'panel-ui')
    request("click:#{px},#{py - 22}")
    shot('08-panel-selected')
    puts 'gui_g6: ok'
  ensure
    Process.kill('TERM', gui) rescue nil
    Process.wait(gui) rescue nil
    FileUtils.cp(log, File.join(@images, 'gui.log')) if @images && File.exist?(log)
  end
end
RUBY
