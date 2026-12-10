#!/bin/sh
# Verifies diagram motion in the native macOS GUI (real GPU frames, read back from screenshots):
# (a) g6 `ant-line` and mermaid `e1@{ animate: true }` edges flow: two moments differ in pixels;
# (b) breathing / ripple nodes pulse; (c) rewriting a g6 block on disk tweens from the old figure:
# a frame mid-way differs from both ends (and the same for a Live Panel block updated by `gsdv panel`);
# (d) folding a tree tweens the same way; dragging a node leaves it at the drop point (no snap back);
# (e) once the figures scroll out of view or the window loses focus, frames stop (frame counter from
# GSDV_PERF_LOG) and a focused-out figure stays still between two captures.
# Window focus comes from the debug channel (`focus:on|off`, written into egui's RawInput like winit's
# Focused event) so unattended runs work. Tweens are checked with the animation clock pinned half-way
# through the same channel (`anim:pin 0.5`, then `anim:unpin`), so the mid-way frame does not depend on
# how fast the debug build captures (a few seconds per frame, more on a loaded machine).
# Example: sh tests/e2e/third_party/gui_diagram_anim.sh target/debug/gsdv ~/.cache/gsdv-work/anim/e2e-gui
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

# Poll a condition that crosses the app event loop. Example: rewrite -> new label on screen.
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

# Capture a frame and keep a named copy in the artifact directory. Example: shot('a1') -> PNG path.
def shot(name, verb = 'capture')
  frame = request(verb)
  copy = File.join(@images, "#{name}.png")
  FileUtils.cp(frame, copy)
  copy
end

# OCR rows [text, x, y] in window points (Vision, accurate).
def texts(file)
  out, err, status = Open3.capture3(@ocr, file)
  abort err unless status.success?
  rows = JSON.parse(out)
  @last_text = rows.map(&:first)
  rows
end

# Point of the OCR row that is exactly `word` (ignoring a node glyph in front). Example: 'alpha' -> [x, y].
def find_word(file, word)
  row = texts(file).find { |t, _, _| t.strip.sub(/\A[^A-Za-z0-9]?[O0Оo•]?\s*/, '').sub(/[^A-Za-z0-9-]+\z/, '') == word }
  row && [row[1], row[2]]
end

# Center of the node drawn left of a right-placed label (`radius` pt). OCR sometimes reads the node as an
# `O` glyph in front of the word, so start from the box's left edge. Example: 'trunk' -> [814, 655].
def node_left_of(file, word, radius)
  row = texts(file).find { |t, _, _| t.strip.sub(/\A[^A-Za-z0-9]?[O0Оo•]?\s*/, '').sub(/[^A-Za-z0-9-]+\z/, '') == word }
  return nil unless row
  glyph = row[0].strip.match?(/\A[^A-Za-z0-9]?[O0Оo•]\s*#{Regexp.escape(word)}/)
  [glyph ? row[3] + radius : row[3] - 2 - radius, row[2]]
end

def has?(file, needle)
  texts(file).any? { |t, _, _| t.include?(needle) }
end

# Region (x, y, w, h in window points) around the labels' OCR points, `pad` around them and `up`
# extra above (nodes sit above their labels). Example: region(f, %w[alpha charlie]) -> [x, y, w, h].
def region(file, words, pad: 40, up: 40)
  points = words.map { |w| find_word(file, w) || abort("#{w} not found: #{@last_text.inspect}") }
  xs = points.map(&:first)
  ys = points.map(&:last)
  [xs.min - pad, ys.min - pad - up, xs.max - xs.min + 2 * pad, ys.max - ys.min + 2 * pad + up]
end

# Union of two regions. Example: union([0,0,10,10],[5,5,10,10]) -> [0,0,15,15].
def union(a, b)
  x0 = [a[0], b[0]].min
  y0 = [a[1], b[1]].min
  [x0, y0, [a[0] + a[2], b[0] + b[2]].max - x0, [a[1] + a[3], b[1] + b[3]].max - y0]
end

# Share of pixels in `rect` whose channels differ by more than 32 levels. Example: same file -> 0.0.
def diff(a, b, rect)
  out, err, status = Open3.capture3(@diff, a, b, *rect.map { |v| v.round.to_s })
  abort err unless status.success?
  out.to_f
end

# Frames painted per second while nothing else asks for frames (`app.paint_frame` in the perf log).
# Example: flowing edges on screen -> ~30; nothing moving -> ~0-4 (the screenshot poll).
def frame_rate(seconds)
  start = File.exist?(@perf) ? File.size(@perf) : 0
  sleep seconds
  lines = File.exist?(@perf) ? File.binread(@perf)[start..].to_s.lines : []
  rows = lines.map { |l| [l.split.first.to_i, l[/app\.paint_frame=(\d+)/, 1].to_i] }.select { |t, _| t.positive? }
  return 0.0 if rows.size < 2
  # Each line counts the window that ended at its timestamp: skip the first (it started before `start`).
  span = (rows.last[0] - rows.first[0]) / 1000.0
  rows[1..].sum { |_, n| n } / [span, 0.5].max
end

# Capture frames for `seconds`, keep them as `name-NN`. Example: frames('drag', 3) -> [paths].
def frames(name, seconds)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  out = []
  while Process.clock_gettime(Process::CLOCK_MONOTONIC) < deadline
    out << shot(format('%s-%02d', name, out.size))
  end
  out
end

# Capture `name-NN` frames until two in a row agree in `rect` (a pinned tween holds still, a free one
# ends) and the block accepts the frame, up to `seconds`. Example: settle('c-mid', area) { true } -> PNG.
def settle(name, rect, seconds = 90)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  previous = nil
  index = 0
  loop do
    abort "#{name}: did not settle within #{seconds}s" if Process.clock_gettime(Process::CLOCK_MONOTONIC) > deadline
    frame = shot(format('%s-%02d', name, index))
    index += 1
    return frame if previous && diff(previous, frame, rect) < 0.0002 && yield(frame)
    previous = frame
  end
end

# A tween with the clock pinned half-way: pin, make the change (block), wait for the pinned frame (the
# figure in `rect` changed from `start`), unpin and wait for the end. The pinned frame differs from both
# ends. Returns the end frame. Example: rewrite on disk -> c-rewrite-mid (0.02 / 0.03) -> c-rewrite-end.
def pinned_tween(name, start, rect)
  request("anim:pin #{MID}")
  yield
  mid = settle("#{name}-mid", rect) { |f| diff(f, start, rect) > 0.0005 }
  request('anim:unpin')
  finish = settle("#{name}-end", rect) { |f| diff(f, mid, rect) > 0.0005 }
  ends = diff(start, finish, rect)
  from_start = diff(mid, start, rect)
  from_end = diff(mid, finish, rect)
  puts "#{name}: start/end #{ends.round(4)}; pinned at #{MID}: #{from_start.round(4)} from start, #{from_end.round(4)} from end"
  abort "#{name}: start and end look the same (#{ends})" if ends < 0.002
  abort "#{name}: pinned frame is not between start and end" unless [from_start, from_end].min > [0.15 * ends, 0.001].max
  FileUtils.cp(mid, File.join(@images, "#{name}-midway.png"))
  finish
end

# Progress the clock is pinned at to catch a tween mid-way (debug command `anim:pin`).
MID = 0.5

# Wheel over the preview's text column (no figure there) far enough to reach the top.
TOP = 'wheel:600,700,0,100000'

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images = File.expand_path(ARGV[1] || File.join(Dir.home, '.cache/gsdv-work/anim/e2e-gui'))
FileUtils.rm_rf(@images)
FileUtils.mkdir_p(@images)
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
@perf = '/tmp/gsdv-perf.log'
Dir.mktmpdir('gsdv-anim-gui', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  workspace = File.join(tmp, 'workspace')
  home = File.join(tmp, 'home')
  bin = File.join(tmp, 'bin')
  store = File.join(tmp, 'store.json')
  @captures = File.join(tmp, 'target', 'gsdv-screenshots')
  @request = File.join(@captures, 'capture.request')
  @ocr = File.join(tmp, 'ocr')
  @diff = File.join(tmp, 'pixdiff')
  File.write(File.join(tmp, 'ocr.swift'), <<~'SWIFT')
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
                   Int((1 - box.midY) * CGFloat(image.height) / ratio),
                   Int(box.minX * CGFloat(image.width) / ratio)])
    }
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: rows))
  SWIFT
  File.write(File.join(tmp, 'pixdiff.swift'), <<~'SWIFT')
    import Foundation
    import CoreGraphics
    import ImageIO
    // pixdiff A B x y w h (window points) -> share of pixels whose RGB differ by more than 32 levels.
    func rgba(_ path: String) -> (CGImage, [UInt8]) {
      let url = URL(fileURLWithPath: path)
      let image = CGImageSourceCreateImageAtIndex(CGImageSourceCreateWithURL(url as CFURL, nil)!, 0, nil)!
      var bytes = [UInt8](repeating: 0, count: image.width * image.height * 4)
      let ctx = CGContext(data: &bytes, width: image.width, height: image.height, bitsPerComponent: 8,
                          bytesPerRow: image.width * 4, space: CGColorSpaceCreateDeviceRGB(),
                          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
      return (image, bytes)
    }
    let args = CommandLine.arguments
    let (a, pa) = rgba(args[1])
    let (b, pb) = rgba(args[2])
    precondition(a.width == b.width && a.height == b.height, "size mismatch")
    let ratio = Double(a.width) / 1560
    let v = args[3...6].map { Double($0)! * ratio }
    let x0 = max(0, Int(v[0])), y0 = max(0, Int(v[1]))
    let x1 = min(a.width, Int(v[0] + v[2])), y1 = min(a.height, Int(v[1] + v[3]))
    var changed = 0, total = 0
    if x1 > x0 && y1 > y0 {
      for y in y0..<y1 {
        for x in x0..<x1 {
          let i = (y * a.width + x) * 4
          total += 1
          if (0..<3).contains(where: { abs(Int(pa[i + $0]) - Int(pb[i + $0])) > 32 }) { changed += 1 }
        }
      }
    }
    print(total == 0 ? 0 : Double(changed) / Double(total))
  SWIFT
  abort 'unable to compile OCR helper' unless system('swiftc', File.join(tmp, 'ocr.swift'), '-o', @ocr)
  abort 'unable to compile diff helper' unless system('swiftc', File.join(tmp, 'pixdiff.swift'), '-o', @diff)
  FileUtils.mkdir_p([workspace, home, bin, @captures], mode: 0o700)
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), "#!/bin/sh\nwhile :; do sleep 1; done\n")
    File.chmod(0o755, File.join(bin, name))
  end
  fence = '```'
  slow = '"animation": {"duration": 2000, "easing": "linear"}'
  label = '"node": {"style": {"labelText": {"expr": "d.id"}, "size": 24}}'
  rewrite = lambda do |nodes, edges|
    <<~G6
      #{fence}g6
      {"data": {"nodes": [#{nodes.map { |n| %({"id": "#{n}"}) }.join(', ')}],
                "edges": [#{edges.map { |s, t| %({"source": "#{s}", "target": "#{t}"}) }.join(', ')}]},
       #{label}, "layout": {"type": "dagre", "rankdir": "LR", "ranksep": 90, "nodesep": 30},
       "behaviors": ["drag-element"], #{slow}}
      #{fence}
    G6
  end
  doc = lambda do |rewritten|
    block = rewritten ? rewrite.call(%w[delta echo foxtrot golf], [%w[delta echo], %w[delta foxtrot], %w[echo golf], %w[foxtrot golf]]) :
                        rewrite.call(%w[delta echo foxtrot], [%w[delta echo], %w[delta foxtrot]])
    <<~MD
      # Diagram motion

      #{fence}g6
      {"data": {"nodes": [{"id": "alpha"}, {"id": "bravo"}, {"id": "charlie"}],
                "edges": [{"source": "alpha", "target": "bravo"}, {"source": "bravo", "target": "charlie"}]},
       #{label}, "edge": {"type": "ant-line", "style": {"lineWidth": 3}},
       "layout": {"type": "dagre", "rankdir": "LR", "ranksep": 120}}
      #{fence}

      #{fence}mermaid
      flowchart LR
        Producer e1@--> Consumer
        e1@{ animate: true }
      #{fence}

      #{fence}g6
      {"data": {"nodes": [{"id": "breathing", "type": "breathing-circle"}, {"id": "rippling", "type": "ripple-circle"}],
                "edges": [{"source": "breathing", "target": "rippling"}]},
       #{label}, "layout": {"type": "dagre", "rankdir": "LR", "ranksep": 160}}
      #{fence}

      #{block}
      #{fence}g6
      {"data": {"id": "trunk", "children": [{"id": "limbs", "children": [{"id": "twig"}, {"id": "leaf"}]},
                                            {"id": "roots", "children": [{"id": "soil"}]}]},
       "node": {"style": {"labelText": {"expr": "d.id"}, "labelPlacement": "right", "size": 18}},
       "edge": {"type": "polyline", "style": {"router": {"type": "orth"}}},
       "layout": {"type": "compact-box", "direction": "LR", "getHGap": {"expr": "50"}, "getVGap": {"expr": "8"}},
       #{slow}}
      #{fence}

      #{(1..80).map { |i| "Filler paragraph #{i} keeps the document scrollable." }.join("\n\n")}
    MD
  end
  md = File.join(workspace, 'anim.md')
  File.write(md, doc.call(false))
  panel_md = lambda do |nodes|
    <<~MD
      #{fence}g6
      {"data": {"nodes": [#{nodes.map { |n| %({"id": "#{n}"}) }.join(', ')}],
                "edges": [{"source": "#{nodes[0]}", "target": "#{nodes[1]}"}]},
       "node": {"style": {"labelText": {"expr": "d.id"}, "size": 24, "labelFontSize": 16}}, "layout": {"type": "dagre", "rankdir": "TB", "ranksep": 60}, #{slow}}
      #{fence}
    MD
  end
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: workspace, agent_kind: 'codex', agent_id: 'anim-gui', selected_file: 'anim.md', center_mode: 'preview'}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store, 'GSDV_PERF_LOG' => '1',
         'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(tmp, 'gui.log')
  gui = Process.spawn(env, binary, chdir: tmp, out: log, err: [:child, :out], unsetenv_others: true)
  begin
    # Animation only runs while the window has focus. An unattended run (locked screen, another app in
    # front) has none, so the debug channel sets egui's window focus the way winit's Focused event does.
    request('focus:on')
    first = wait_for('all figures in the preview') do
      frame = shot('00-preview', 'preview')
      frame if %w[bravo charlie Producer breathing delta trunk].all? { |w| has?(frame, w) }
    end
    # OCR reads `alpha` together with the dashes next to it: mirror `bravo -> charlie` to the left.
    bx, by = find_word(first, 'bravo') || abort("bravo not found: #{@last_text.inspect}")
    cx, = find_word(first, 'charlie') || abort("charlie not found: #{@last_text.inspect}")
    flow = [bx - (cx - bx) - 40, by - 60, 2 * (cx - bx) + 80, 80]
    # Only the gap between the two boxes, where the flowing edge is.
    px, py = find_word(first, 'Producer') || abort("Producer not found: #{@last_text.inspect}")
    qx, = find_word(first, 'Consumer') || abort("Consumer not found: #{@last_text.inspect}")
    mermaid = [(px + qx) / 2 - 30, py - 12, 60, 24]
    # The ripple rings cover `rippling` for OCR: the ripple node is one rank (≈ 184 pt) right of `breathing`.
    rx, ry = find_word(first, 'breathing') || abort("breathing not found: #{@last_text.inspect}")
    pulse = [rx - 60, ry - 75, 184 + 120, 110]
    still = union(region(first, %w[delta echo foxtrot]), region(first, %w[delta], up: 10))
    tree = region(first, %w[trunk soil leaf], pad: 30)
    # g6 plays its enter (2 s for the slow blocks) on first display: let it finish.
    sleep 3

    # (a) flowing edges and (b) pulsing nodes move between two moments; a still figure does not.
    # Three moments at uneven gaps: a loop period (ant-line: 20 px dash cycle at 40 px/s = 0.5 s) can
    # line up with one gap, not with both.
    # Real input (someone using the machine) may scroll the window: pin the preview to the top.
    request(TOP)
    a1 = shot('a1-loops')
    sleep 0.37
    a3 = shot('a3-loops')
    sleep 0.6
    a2 = shot('a2-loops')
    moved = { 'g6 ant-line' => flow, 'mermaid animate' => mermaid, 'breathing / ripple' => pulse }
            .transform_values { |r| [diff(a1, a3, r), diff(a3, a2, r)].max }
    calm = [diff(a1, a3, still), diff(a3, a2, still)].max
    puts "loops: #{moved.map { |k, v| "#{k} #{v.round(4)}" }.join(', ')}; still figure #{calm.round(5)}"
    moved.each { |k, v| abort "#{k} did not move (#{v})" unless v > 0.0005 }
    abort "still figure changed (#{calm})" unless calm < 0.0002

    # (c) Rewrite the block on disk (adds `golf`): the figure tweens from the old layout.
    # The area spans the block from its top to the tree below it (the new node goes right / down).
    area = [still[0] - 120, still[1] - 10, still[2] + 240, tree[1] - still[1]]
    rewritten = pinned_tween('c-rewrite', a2, area) do
      File.write(md, doc.call(true))
      # Nothing watches the disk: regaining window focus is the moment gsdv checks the open file.
      request('focus:on')
    end
    abort "rewrite did not land: #{@last_text.inspect}" unless has?(rewritten, 'golf')

    # (3) Drag `delta` down 60 pt: after release it stays at the drop point (no snap back) until the
    # background relayout tweens the edges to it.
    dx, dy = find_word(rewritten, 'delta')
    request("drag:#{dx},#{dy - 22},#{dx},#{dy + 38}")
    drag_frames = frames('drag', 3)
    drag_frames.each do |f|
      at = find_word(f, 'delta') || abort("delta lost after drag in #{f}: #{@last_text.inspect}")
      abort "delta snapped back in #{File.basename(f)}: #{at.inspect} (dropped at #{[dx, dy + 60].inspect})" if (at[1] - (dy + 60)).abs > 15 || (at[0] - dx).abs > 15
    end
    puts "drag: delta stays at the drop point in #{drag_frames.size} frames"

    # (d) Double-click the tree root: the fold tweens (children shrink into it).
    request(TOP)
    t0 = shot('d-tree-open')
    tree = region(t0, %w[trunk soil twig], pad: 30)
    tx, ty = node_left_of(t0, 'trunk', 9) || abort("trunk not found: #{@last_text.inspect}")
    t1 = pinned_tween('d-fold', t0, tree) { request("double-click:#{tx},#{ty}") }
    abort "tree did not fold: #{@last_text.inspect}" if has?(t1, 'soil') || has?(t1, 'twig') || !has?(t1, 'runk') # OCR may read the node glyph into the T

    # (c, Live Panel) The agent updates the panel's md block: its figure tweens too.
    endpoint = File.join(tmp, "gsdv-#{Process.uid}", "#{gui}.sock")
    wait_for('hook endpoint') { File.socket?(endpoint) }
    client = env.merge('GSDV_HOOK_ENDPOINT' => endpoint)
    open_panel = lambda do |nodes|
      _, err, status = Open3.capture3(client, binary, 'panel', 'open', '--id', 'motion', '--title', 'Motion',
                                      '--layout', 'right', '--md', panel_md.call(nodes), chdir: workspace, unsetenv_others: true)
      abort "panel open failed: #{err}" unless status.success?
    end
    open_panel.call(%w[Inventory Shipping])
    request('agent')
    # The right-hand panel's body (window points). Vision reads the panel's small labels unreliably, so the
    # panel is checked by pixels; the figure's enter (2 s) has to finish first.
    panel_area = [1050, 80, 490, 420]
    p0 = wait_for('panel figure at rest', 60) do
      sleep 2
      a = shot('p-panel-start')
      sleep 1
      b = shot('p-panel-rest')
      b if diff(a, b, panel_area) < 0.0002 && diff(b, first, panel_area).positive?
    end
    pinned_tween('p-panel', p0, panel_area) { open_panel.call(%w[Inventory Shipping Billing Returns]) }

    # (e) Frames stop when the figures leave the screen or the window loses focus.
    request('preview')
    request(TOP)
    sleep 1
    on = frame_rate(4)
    request('wheel:600,700,0,-100000')
    off_screen = shot('e-scrolled-out')
    abort 'figures still on screen after scrolling' if has?(off_screen, 'charlie') || has?(off_screen, 'Producer')
    sleep 1
    scrolled = frame_rate(4)
    request(TOP)
    request('focus:off')
    sleep 1.5
    unfocused = frame_rate(4)
    u1 = shot('e-unfocused-1')
    sleep 0.6
    u2 = shot('e-unfocused-2')
    frozen = diff(u1, u2, flow)
    puts format('frames/s: flowing on screen %.1f, scrolled out %.1f, unfocused %.1f; unfocused flow change %.5f',
                on, scrolled, unfocused, frozen)
    # The screenshot request poll (every 250 ms) paints on its own (~8 passes/s in this harness): the
    # unfocused window, whose figures the pixels prove frozen, is that idle floor.
    abort "unfocused flow kept moving (#{frozen})" unless frozen < 0.0005
    abort "animation did not drive frames (#{on}/s vs idle #{unfocused}/s)" unless on >= unfocused + 10
    abort "unfocused window still animates (#{unfocused}/s)" unless unfocused <= on / 2
    abort "scrolled-out figures still drive frames (#{scrolled}/s vs idle #{unfocused}/s)" unless scrolled <= unfocused + 2
    puts 'gui_diagram_anim: ok'
  ensure
    Process.kill('TERM', gui) rescue nil
    Process.wait(gui) rescue nil
    FileUtils.cp(log, File.join(@images, 'gui.log')) if File.exist?(log)
  end
end
RUBY
