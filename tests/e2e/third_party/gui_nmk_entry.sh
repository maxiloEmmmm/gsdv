#!/bin/sh
# Verify the desktop NMK entry surfaces in the native macOS GUI (real frames read back with
# Vision OCR): a too-old Git turns the N:M:K click into an "NMK" modal that names the version
# and keeps the Agents view; after Escape and a supported Git the canvas opens, and its
# "NMK Settings" button opens the model settings dialog of that workspace.
# Example: sh tests/e2e/third_party/gui_nmk_entry.sh target/debug/gsdv /tmp/gsdv-gui-entry
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

# Poll a condition that crosses the app event loop. Example: the modal is painted.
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

# OCR rows [text, x, y] in window points (Vision, accurate). Example: texts(frame).
def texts(file)
  out, err, status = Open3.capture3(@ocr, file)
  abort err unless status.success?
  @last_text = JSON.parse(out).map(&:first)
  JSON.parse(out)
end

# First OCR row matching `pattern`. Example: row(frame, /N:M:K/) -> [text, x, y].
def row(file, pattern)
  texts(file).find { |text, _, _| text.match?(pattern) }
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
real_git = ENV.fetch('PATH').split(File::PATH_SEPARATOR).map { |dir| File.join(dir, 'git') }
              .find { |path| File.file?(path) && File.executable?(path) } || abort('git missing')
Dir.mktmpdir('gsdv-gui-entry', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  workspace = File.join(tmp, 'entryws')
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
  FileUtils.mkdir_p([workspace, home, bin, peers, @captures], mode: 0o700)
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin, name)) }
  # A repository with an identity, one commit and a spec, so a supported Git opens the canvas.
  File.write(File.join(home, '.gitconfig'), "[user]\n\tname = Entry Fixture\n\temail = entry@example.test\n")
  FileUtils.mkdir_p(File.join(workspace, 'gsdv-spec'))
  File.write(File.join(workspace, 'gsdv-spec', 'r001.root.md'), "# Requirements\n\n目标分支：main\n")
  [%w[init -q -b main], %w[add -A], %w[commit -qm base]].each do |args|
    _, err, ok = Open3.capture3({'HOME' => home}, real_git, '-C', workspace, *args)
    abort "fixture git #{args.first}: #{err}" unless ok.success?
  end
  # A Git that reports a version older than NMK needs; replaced by the real one later.
  fake_git = File.join(bin, 'git')
  File.write(fake_git, "#!/bin/sh\necho 'git version 2.39.5'\n")
  File.chmod(0o755, fake_git)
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
    entry = wait_for('N:M:K rail entry') { row(shot("01-agents"), /N:M:K\s*\z/) }
    # 1. Old Git: the click leaves an "NMK" modal naming the version; the view stays Agents.
    click(entry[1], entry[2])
    modal = wait_for('NMK entry modal') do
      frame = shot('02-entry-error')
      frame if row(frame, /2\.39\.5/) && row(frame, /\ANMK\z/)
    end
    abort 'the rail switched to Agents although the Git check failed' if row(modal, /\AAgents\z/)
    puts 'PASS old Git: the N:M:K click shows an NMK modal naming 2.39.5 and the Agents view stays'
    request('key:Escape')
    wait_for('entry modal dismissed') do
      frame = shot('03-dismissed')
      frame unless row(frame, /2\.39\.5/)
    end
    # 2. Supported Git: the canvas opens and NMK Settings opens the model dialog.
    File.unlink(fake_git)
    File.symlink(real_git, fake_git)
    # The rail entry stays where it was (OCR may misread the small label after the modal closes).
    click(entry[1], entry[2])
    settings = wait_for('NMK Settings button on the canvas') { row(shot('05-canvas'), /\ANMK Settings\z/) }
    click(settings[1], settings[2])
    wait_for('NMK model settings dialog') do
      frame = shot('06-models')
      frame if row(frame, /restart this project/)
    end
    puts 'PASS supported Git: the canvas opens and NMK Settings opens the model settings dialog'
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
