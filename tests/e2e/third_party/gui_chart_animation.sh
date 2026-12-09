#!/bin/sh
# Verifies chart animation in the native macOS GUI, measured from real screenshots: the Markdown
# preview plays `animate.enter` and morphs a block whose file is rewritten; a Live Panel plays the
# enter animation, morphs a `chart` block on `panel set` and a ```chart inside an `md` block when its
# text is replaced, keeps a `timingKeyframe` loop running, and reveals bars one after another with
# per-element `enterDelay`. "Ink" = saturated pixels (chart marks) in the chart area of a frame;
# `EGUICHART_ANIM_SLOW=5` stretches the animations so the (slow) full-window captures land mid-way.
# Example: sh tests/e2e/third_party/gui_chart_animation.sh target/debug/gsdv ~/.cache/gsdv-work/anim/gui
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
    abort "timed out waiting for #{description}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline
    sleep 0.1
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

# Ink of one frame inside the chart area. Example: frame -> 18234.
def ink(frame)
  out, err, status = Open3.capture3(@ink, frame, *@area.map(&:to_s))
  abort err unless status.success?
  out.to_i
end

# Capture frames until the ink differs from `baseline` (up to 30 s), then for `seconds` more, and
# return the ink values from the last unchanged frame on; frames are kept under `name`.
# Example: series('enter', 4, 0) -> [0, 5120, ..., 20480, 20480, 20480].
def series(name, seconds, baseline, verb = 'capture')
  out = []
  index = 0
  started = nil
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + 30
  loop do
    now = Process.clock_gettime(Process::CLOCK_MONOTONIC)
    break if started && now - started > seconds
    abort "#{name}: nothing changed from #{baseline}" if !started && now > deadline
    frame = request(verb)
    index += 1
    FileUtils.cp(frame, File.join(@images, format('%s-%02d.png', name, index))) if @images
    value = ink(frame)
    if !started && value != baseline
      started = now
      out = [baseline]
    end
    out << value if started
    @times << (Process.clock_gettime(Process::CLOCK_MONOTONIC) - now).round(2)
  end
  puts "#{name}: #{out.join(' ')} (capture s: #{@times.last(4).join(' ')})"
  out
end

# A transition: the ink settles at `to`-side value, and at least `steps` intermediate values lie
# strictly between the value before the change and the settled value. Example: 0 -> ... -> 20480.
def assert_transition(name, values, steps = 2)
  before = values.first
  after = values.last
  abort "#{name}: did not settle (#{values.last(3)})" unless values.last(2).uniq.size == 1
  abort "#{name}: nothing changed (#{before})" if before == after
  low, high = [before, after].minmax
  between = values.select { |v| v > low && v < high }.uniq
  abort "#{name}: jumped without intermediate frames #{values}" if between.size < steps
end

# Run `gsdv panel ...` against the GUI. Example: ['send', '--id', 'p', '-'] with a layout on stdin.
def panel(*args, stdin: nil)
  out, err, status = Open3.capture3(@client, @binary, 'panel', *args, stdin_data: stdin.to_s,
                                    chdir: @workspace, unsetenv_others: true)
  abort "gsdv panel #{args.first} failed: #{err}" unless status.success?
  out
end

# A bar chart spec with entity keys and slow animations. Example: bars([3, 7]) -> spec with a, b.
def bars(values, extra = {})
  {type: 'interval', height: 224, axis: {y: false}, legend: false,
   data: values.each_with_index.map { |v, i| {k: (97 + i).chr, v: v} },
   encode: {x: 'k', y: 'v', key: 'k', color: 'k'}, scale: {y: {domain: [0, 10]}},
   animate: {enter: {type: 'growInY', duration: 2500}, update: {duration: 2500}}}.merge(extra)
end

# A Markdown ```chart fence. Example: fence(spec) -> "```chart\n{...}\n```\n".
def fence(spec)
  "```chart\n#{JSON.generate(spec)}\n```\n"
end

@times = []
@binary = File.realpath(ARGV.fetch(0))
@images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(@images) if @images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gsdv-anim-gui', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  @workspace = File.join(tmp, 'workspace')
  home = File.join(tmp, 'home')
  bin = File.join(tmp, 'bin')
  store = File.join(tmp, 'store.json')
  @captures = File.join(tmp, 'target', 'gsdv-screenshots')
  @request = File.join(@captures, 'capture.request')
  @ink = File.join(tmp, 'ink')
  swift = File.join(tmp, 'ink.swift')
  File.write(swift, <<~'SWIFT')
    import Foundation
    import ImageIO
    // Saturated pixels inside a rectangle in window points (1560-point-wide window).
    let a = CommandLine.arguments
    let url = URL(fileURLWithPath: a[1])
    let image = CGImageSourceCreateImageAtIndex(CGImageSourceCreateWithURL(url as CFURL, nil)!, 0, nil)!
    let ratio = Double(image.width) / 1560
    let x0 = Int(Double(a[2])! * ratio), y0 = Int(Double(a[3])! * ratio)
    let x1 = min(image.width, Int(Double(a[4])! * ratio)), y1 = min(image.height, Int(Double(a[5])! * ratio))
    let ctx = CGContext(data: nil, width: image.width, height: image.height, bitsPerComponent: 8,
                        bytesPerRow: image.width * 4, space: CGColorSpaceCreateDeviceRGB(),
                        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
    let px = ctx.data!.bindMemory(to: UInt8.self, capacity: image.width * image.height * 4)
    var count = 0
    for y in y0..<y1 {
      let row = image.height - 1 - y
      for x in x0..<x1 {
        let p = (row * image.width + x) * 4
        let r = Int(px[p]), g = Int(px[p + 1]), b = Int(px[p + 2])
        if max(r, g, b) - min(r, g, b) > 70 { count += 1 }
      }
    }
    print(count)
  SWIFT
  abort 'unable to compile ink helper' unless system('swiftc', '-O', swift, '-o', @ink)
  FileUtils.mkdir_p([@workspace, home, bin, @captures], mode: 0o700)
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), "#!/bin/sh\nwhile :; do sleep 1; done\n")
    File.chmod(0o755, File.join(bin, name))
  end
  doc = File.join(@workspace, 'anim.md')
  File.write(doc, "# Animation\n\nBars appear below.\n")
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: @workspace, agent_kind: 'codex', agent_id: 'anim-gui', selected_file: 'anim.md', center_mode: 'preview'}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store, 'EGUICHART_ANIM_SLOW' => '5',
         'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(tmp, 'gui.log')
  gui = Process.spawn(env, @binary, chdir: tmp, out: log, err: [:child, :out], unsetenv_others: true)
  begin
    endpoint = File.join(tmp, "gsdv-#{Process.uid}", "#{gui}.sock")
    wait_for('hook endpoint') { File.socket?(endpoint) }
    @client = env.merge('GSDV_HOOK_ENDPOINT' => endpoint)

    # 1. Markdown preview: a chart block added to the open file grows its bars from nothing.
    @area = [420, 100, 1560, 980]
    baseline = ink(request('preview'))
    File.write(doc, "# Animation\n\n#{fence(bars([3, 7, 5, 9]))}")
    # Nothing watches the disk: regaining window focus is the moment gsdv checks the open file.
    request('focus:on')
    enter = series('preview-enter', 30, baseline)
    assert_transition('preview enter', enter)
    # Rewriting the same block's data morphs the bars (same keys) instead of redrawing them.
    File.write(doc, "# Animation\n\n#{fence(bars([9, 2, 8, 1]))}")
    request('focus:on')
    morph = series('preview-morph', 30, enter.last)
    assert_transition('preview rewrite morph', morph)

    # 2. Live Panel beside the Agent view: enter, then `panel set` with new rows morphs.
    @area = [1000, 100, 1560, 980]
    baseline = ink(request('agent'))
    spec = bars([3, 7, 5, 9]).reject { |k, _| %i[data height].include?(k) }
    panel('send', '--id', 'anim', '-', stdin: JSON.generate(op: 'layout', title: 'Animation', layout: 'right',
      blocks: [{id: 'c', type: 'chart', height: 14, spec: spec, data: bars([3, 7, 5, 9])[:data]}]))
    enter = series('panel-enter', 30, baseline)
    assert_transition('panel enter', enter)
    panel('set', '--id', 'anim', '--block', 'c', '--json', JSON.generate(data: bars([9, 2, 8, 1])[:data]))
    morph = series('panel-set-morph', 30, enter.last)
    assert_transition('panel set morph', morph)

    # 3. A ```chart inside an md block morphs when the block's text is replaced.
    panel('send', '--id', 'anim', '-', stdin: JSON.generate(op: 'layout', title: 'Animation', layout: 'right',
      blocks: [{id: 'm', type: 'md', text: "### Queue\n\n#{fence(bars([3, 7, 5, 9]))}"}]))
    shown = series('panel-md-enter', 30, morph.last)
    panel('set', '--id', 'anim', '--block', 'm', '--md', "### Queue\n\n#{fence(bars([9, 2, 8, 1]))}")
    morph = series('panel-md-morph', 30, shown.last)
    assert_transition('panel md rewrite morph', morph)

    # 4. timingKeyframe with an infinite alternate loop keeps changing long after it started; the
    #    frames differ in bar count (3 <-> 4), so a mark enters and leaves between keyframes.
    frames = [[2, 8, 4], [9, 1, 6, 3]].map { |v| bars(v).reject { |k, _| %i[animate height].include?(k) } }
    panel('send', '--id', 'anim', '-', stdin: JSON.generate(op: 'layout', title: 'Animation', layout: 'right',
      blocks: [{id: 'kf', type: 'chart', height: 14, spec: {type: 'timingKeyframe', duration: 1200,
        iterationCount: 'infinite', direction: 'alternate', children: frames}}]))
    looping = series('panel-keyframe', 25, morph.last)
    abort "keyframe loop stopped: #{looping}" if looping.last(6).uniq.size < 3

    # 5. Per-element enterDelay reveals the bars one after another.
    stagger = bars([3, 7, 5, 9])
    stagger[:data] = stagger[:data].each_with_index.map { |row, i| row.merge(t: i * 3000) }
    stagger[:encode] = stagger[:encode].merge(enterDelay: 't', enterDuration: {type: 'constant', value: 500})
    stagger[:scale] = stagger[:scale].merge(enterDelay: {type: 'identity'}, enterDuration: {type: 'identity'})
    stagger[:animate] = {enter: {type: 'growInY'}}
    panel('send', '--id', 'anim', '-', stdin: JSON.generate(op: 'layout', title: 'Animation', layout: 'right',
      blocks: [{id: 's', type: 'md', text: "### One by one\n\n#{fence(stagger)}"}]))
    values = series('panel-stagger', 70, looping.last).drop(1)
    values.shift while values.size > 1 && values[0] > values[1]
    # Plateaus: the ink holds still between reveals, so several distinct levels each last > 1 frame.
    levels = values.chunk_while { |x, y| x == y }.select { |run| run.size >= 2 }.map(&:first).uniq
    abort "stagger did not reveal step by step: #{values}" if levels.size < 4 || values != values.sort
    puts 'gui_chart_animation: ok'
  ensure
    Process.kill('TERM', gui) rescue nil
    Process.wait(gui) rescue nil
    FileUtils.cp(log, File.join(@images, 'gui.log')) if @images && File.exist?(log)
  end
end
RUBY
