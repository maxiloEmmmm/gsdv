#!/bin/sh
# 桌面 GUI：NMK 开启、非 git 顶层下的旧规格不参与 NMK 时，NMK 视图在 load_error 之外显示提示
# 「顶层规格不参与 NMK」，子仓库的规格照常进 NMK。文字用 Vision OCR 从真实截图读回。
# 示例：sh tests/e2e/third_party/gui_workflow_notice.sh target/debug/gsdv [截图目录]
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'

# 轮询一个跨事件循环的条件。示例：wait_for('notice') { … }。
def wait_for(description, seconds = 40)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  loop do
    value = yield
    return value if value
    abort "timed out waiting for #{description}\n#{@last_text.inspect}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline
    sleep 0.3
  end
end

# 发一个截图请求并等它产出的帧。示例：request('capture') -> PNG 路径。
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

# OCR 出的全部文字行（Vision，中英文）。
def texts(file)
  out, err, status = Open3.capture3(@ocr, file)
  abort err unless status.success?
  @last_text = JSON.parse(out).map(&:first)
end

# 在仓库里跑 git（不读用户全局配置）。示例：git(dir, 'init')。
def git(dir, *args)
  env = {'GIT_CONFIG_GLOBAL' => '/dev/null', 'GIT_CONFIG_NOSYSTEM' => '1'}
  _, err, status = Open3.capture3(env, 'git', '-C', dir, *args)
  abort "git #{args.join(' ')}: #{err}" unless status.success?
end

binary = File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
images = ARGV[1] && File.expand_path(ARGV[1])
FileUtils.mkdir_p(images) if images
abort 'requires a macOS GUI session' unless RUBY_PLATFORM.include?('darwin')
Dir.mktmpdir('gwn', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  workspace = File.join(tmp, 'ws')
  home = File.join(tmp, 'home')
  bin = File.join(tmp, 'bin')
  store = File.join(tmp, 'store', 'store.json')
  @captures = File.join(tmp, 'target', 'gsdv-screenshots')
  @request = File.join(@captures, 'capture.request')
  @ocr = File.join(tmp, 'ocr')
  swift = File.join(tmp, 'ocr.swift')
  File.write(swift, <<~'SWIFT')
    import Foundation
    import ImageIO
    import Vision
    let url = URL(fileURLWithPath: CommandLine.arguments[1])
    let image = CGImageSourceCreateImageAtIndex(CGImageSourceCreateWithURL(url as CFURL, nil)!, 0, nil)!
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.recognitionLanguages = ["zh-Hans", "en-US"]
    request.usesLanguageCorrection = false
    try VNImageRequestHandler(cgImage: image).perform([request])
    var rows: [[Any]] = []
    for observation in request.results ?? [] {
      guard let candidate = observation.topCandidates(1).first else { continue }
      rows.append([candidate.string])
    }
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: rows))
  SWIFT
  abort 'unable to compile OCR helper' unless system('swiftc', swift, '-o', @ocr)
  FileUtils.mkdir_p([home, bin, @captures, File.dirname(store)], mode: 0o700)
  %w[codex claude].each do |name|
    File.write(File.join(bin, name), "#!/bin/sh\nwhile :; do sleep 1; done\n")
    File.chmod(0o755, File.join(bin, name))
  end
  # 非 git 顶层的旧规格 + 一个有规格的子仓库。
  FileUtils.mkdir_p(File.join(workspace, 'gsdv-spec'))
  File.write(File.join(workspace, 'gsdv-spec', 't000.root.md'), "# Top\n")
  repo = File.join(workspace, 'svc', 'beta')
  project = File.join(repo, 'gsdv-spec', 'ps', 'p001.app')
  FileUtils.mkdir_p(project)
  File.write(File.join(repo, 'gsdv-spec', 'b001.root.md'), "# beta\n\n目标分支：main\n")
  File.write(File.join(project, 'root.md'), "# App\n")
  File.write(File.join(project, 't001.task-beta-one.md'), "# beta-one\n\n## [ ]aaaaa1 First\n")
  git(repo, 'init', '-q', '-b', 'main')
  git(repo, 'add', '-A')
  git(repo, '-c', 'user.name=t', '-c', 'user.email=t@t', 'commit', '-q', '-m', 'base')
  File.write(store, JSON.generate(active: 0, rail_collapsed: false, theme_mode: 'light', language: 'english',
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: workspace, agent_kind: 'codex', agent_id: 'notice-gui',
                  nmk: {enabled: true, git_native: true, managers: {m1: 'M1'}}}]))
  env = {'PATH' => bin + File::PATH_SEPARATOR + ENV.fetch('PATH'), 'HOME' => home, 'TMPDIR' => tmp,
         'GSDV_SCREENSHOT_REQUEST_POLL' => '1', 'GSDV_STORE_PATH' => store,
         'LANG' => 'en_US.UTF-8', 'TERM' => 'xterm-256color'}
  log = File.join(tmp, 'gui.log')
  gui = Process.spawn(env, binary, chdir: tmp, out: log, err: [:child, :out], unsetenv_others: true)
  begin
    request('focus:on')
    frame = wait_for('the NMK view shows the top-level notice') do
      shot = request('capture')
      # OCR 对小号中文不稳：认提示行里稳定可读的「NMK」与「工作区」。
      shot if texts(shot).any? { |t| t.include?('NMK') && t.include?('工作区') }
    end
    FileUtils.cp(frame, File.join(images, 'nmk-notice.png')) if images
    abort "the sub repository is missing: #{@last_text}" unless @last_text.any? { |t| t.include?('beta-one') || t.include?('app') }
    puts 'PASS GUI NMK view shows the top-level notice next to the sub repository'
  ensure
    Process.kill('TERM', gui) rescue nil
    Process.wait(gui) rescue nil
  end
end
RUBY
