#!/bin/sh
# Exercise the NMK graph and agent socket in a native macOS window.
# Example: nmk_workspace.sh target/debug/gsdv /tmp/gsdv-nmk-images
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require 'digest'

# Poll a condition that crosses the application event loop. Example: provider handshake -> scope file.
def wait_for(description, seconds = 30)
  deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + seconds
  loop do
    value = yield
    return value if value
    abort "timed out waiting for #{description}" if Process.clock_gettime(Process::CLOCK_MONOTONIC) >= deadline
    sleep 0.1
  end
end

# Send an input request and wait for its actual GPU image. Example: click -> a new frame path.
def request(verb)
  latest = File.join(@captures, 'latest.txt')
  previous = File.exist?(latest) && File.read(latest)
  File.write(@request + '.new', verb)
  File.rename(@request + '.new', @request)
  frame = wait_for(verb) do
    if File.exist?(latest)
      name = File.read(latest).strip
      name if name != previous.to_s.strip && File.file?(name) && File.size(name).positive?
    end
  end
  # Each poll writes another PNG. Keep the last frame so a slow assertion cannot fill the test disk.
  if previous && File.dirname(previous.strip) == @captures && File.extname(previous.strip) == '.png'
    FileUtils.rm_f(previous.strip)
  end
  frame
end

# Wait for the reducer and asynchronous paint after clicking. Example: click on a manager -> open drawer.
def click(x, y)
  request("click:#{x},#{y}")
  request('pointer:500,325')
end

# Read visible text and position from the actual rendered GPU frame.
def rendered_text(file)
  @ocr_cache ||= {}
  @ocr_cache[file] ||= begin
    output, error, status = Open3.capture3(@ocr, file, *@ocr_flags)
    abort error unless status.success?
    JSON.parse(output)
  end
end

# Locate requirement labels, manager tabs, worker cards and decisions on the new surface.
def nodes(file, kind)
  rendered_text(file).filter_map do |row|
    text, left, _, x, y = row
    text = text.sub(/\A[^[:alnum:]]+/, '')
    match = case kind
      when 'n' then left.between?(153, 350) && text.match?(/^(root\.md|desktop|navigation|inspect navigation|review)\b/i)
      when 'm' then y < 36 && left.between?(390, 720) && text.match?(/\AM[12]\z/i)
      when 'k' then left > 394 && text.match?(/\AK[0-9]+\z/i)
      when 'question' then left.between?(153, 399) && text.match?(/\bDecision\b/i)
      end
    [x, y] if match
  end.sort_by { |x, y| kind == 'n' ? [y, x] : [x, y] }
end

# Hit the caret using the same 12-point indentation and small-row geometry as the Workflow tree.
def fold(x, y, depth = 0)
  click(181 + depth * 12, y)
end

# Isolate the CLI in the exact scope issued to the child, e.g. submit -> a workspace-local change id.
def cli(scope, *args)
  out, err, status = Open3.capture3(scope, @binary, 'nmk', *args)
  abort "nmk #{args.first}: #{err}" unless status.success?
  JSON.parse(out)
end

# Read fixture scopes only from the private temporary directory. Example: m1 -> its hook identity.
def identity(id)
  path = File.join(@log, Digest::SHA256.hexdigest(id) + '.json')
  wait_for("provider #{id}") { JSON.parse(File.read(path)) if File.size?(path) }
end

# Verify delivery at the receiving process. Example: a submitted change -> provider stdin.
def received(id, text)
  path = File.join(@log, Digest::SHA256.hexdigest(id) + '.messages')
  wait_for(text) { File.file?(path) && File.read(path).include?(text) }
end

# Verify the reducer rejected the requested operation for the expected reason.
def rejected(scope, reason, *args)
  _, error, status = Open3.capture3(scope, @binary, 'nmk', *args)
  abort "#{args.first}: expected #{reason.inspect}, got #{error.inspect}" unless !status.success? && error.include?(reason)
end

# Read a durable review snapshot through the caller's actual Unix socket.
def review_rounds(scope, change)
  cli(scope,'list').fetch('changes').fetch(change).fetch('reviews')
end

# Track actual child launches and protocol deliveries. Example: resume-work twice -> one new worker turn.
def provider_events(id, extension)
  path = File.join(@log, Digest::SHA256.hexdigest(id) + '.' + extension)
  File.file?(path) ? File.readlines(path) : []
end

# Sample colored ink inside a title from the actual window, e.g. a neutral label -> [].
def title_ink(shot, row)
  left, y = row[1] + 3, row[4] - 7
  pixels, status = Open3.capture2('magick', shot, '-resize', '1560x980!', '-crop',
    "22x14+#{left}+#{y}", '+repage', '-depth', '8', 'rgb:-', binmode: true)
  abort 'could not sample title' unless status.success?
  pixels.bytes.each_slice(3).select { |rgb| rgb.max - rgb.min > 30 }
end

original = File.realpath(ARGV.fetch(0))
images = ARGV[1] && File.expand_path(ARGV[1])
git_entry = ARGV[2] == 'git-entry'
agent_menu = ARGV[2] == 'agent-menu'
step_editor = ARGV[2] == 'step-editor'
step_starts = ARGV[2] == 'step-starts'
compact = ARGV[2] == 'compact'
attention = ARGV[2] == 'attention'
activity = ARGV[2] == 'activity'
recheck = ARGV[2] == 'land-recheck'
focused = %w[tabs cards].include?(ARGV[2])
FileUtils.mkdir_p(images) if images
abort 'requires a macOS GUI session and ImageMagick' unless RUBY_PLATFORM.include?('darwin') && system('magick -version >/dev/null')
Dir.mktmpdir('gsdv-nmk-e2e', '/tmp') do |tmp|
  tmp = File.realpath(tmp)
  workspace = File.join(tmp, 'workspace')
  project = File.join(workspace,'gsdv-spec','ps','p001.desktop')
  @log = File.join(tmp,'peers')
  store = File.join(tmp,'store.json')
  @binary = File.join(tmp,'gsdv')
  home = File.join(tmp,'home')
  bin = File.join(tmp,'bin')
  @captures = File.join(tmp,'target','gsdv-screenshots')
  @request = File.join(@captures,'capture.request')
  @ocr = File.join(tmp,'ocr')
  swift = File.join(tmp,'ocr.swift')
  File.write(swift, <<~'SWIFT')
    import Foundation
    import ImageIO
    import Vision
    let url = URL(fileURLWithPath: CommandLine.arguments[1])
    let image = CGImageSourceCreateImageAtIndex(CGImageSourceCreateWithURL(url as CFURL, nil)!, 0, nil)!
    let ratio = CGFloat(image.width) / 1560
    var rows: [[Any]] = []
    let agentID = try NSRegularExpression(pattern: "[MK][0-9]+")
    let menuLeft = CommandLine.arguments.dropFirst(2).first.flatMap(Int.init)
    var regions = menuLeft.map { [($0, 0, 290, 240)] } ?? [(153, 0, 177, 180), (330, 0, 67, 180), (0, 0, 1560, 980)]
    if CommandLine.arguments.dropFirst(2).first == "compact" {
      regions.insert((153, 480, 360, 150), at: 0)
    }
    for (left, top, width, height) in regions {
      let inset = CGRect(x: CGFloat(left) * ratio, y: CGFloat(top) * ratio, width: CGFloat(width) * ratio, height: CGFloat(height) * ratio).integral
      let request = VNRecognizeTextRequest()
      request.recognitionLevel = .accurate
      request.usesLanguageCorrection = false
      try VNImageRequestHandler(cgImage: image.cropping(to: inset)!).perform([request])
      func item(_ string: String, _ rect: CGRect) -> [Any] {
          [string, left + Int(rect.minX * CGFloat(width)), left + Int(rect.maxX * CGFloat(width)),
           left + Int(rect.midX * CGFloat(width)), top + Int((1 - rect.midY) * CGFloat(height))]
      }
      for observation in request.results ?? [] {
        guard let candidate = observation.topCandidates(1).first else { continue }
        let string = candidate.string
        let matches = agentID.matches(in: string, range: NSRange(string.startIndex..., in: string))
        if matches.count != 1 || matches[0].range.length != string.utf16.count {
            for match in matches {
                guard let range = Range(match.range, in: string),
                      let rect = try candidate.boundingBox(for: range)?.boundingBox else { continue }
                rows.append(item(String(string[range]), rect))
            }
        }
        rows.append(item(string, observation.boundingBox))
      }
    }
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: rows))
  SWIFT
  abort 'unable to compile screenshot text locator' unless system('swiftc', swift, '-o', @ocr)
  FileUtils.mkdir_p([project,@log,home,bin,@captures],mode:0700)
  # Cloning preserves the caller's binary and avoids a full copy on the same APFS volume.
  abort 'could not copy private GUI binary' unless system('cp','-c',original,@binary)
  unless system('codesign','--verify',@binary,err:File::NULL)
    abort 'could not sign private GUI binary' unless system('codesign','--force','--sign','-',@binary)
  end
  fixture = File.expand_path('tests/e2e/fixtures/nmk_provider.rb')
  %w[codex claude].each { |name| File.symlink(fixture, File.join(bin,name)) }
  File.write(File.join(workspace,'gsdv-spec','r001.root.md'), "# Requirements\n")
  File.write(File.join(project,'root.md'), "# Desktop\n")
  if compact
    mobile = File.join(workspace,'gsdv-spec','ps','p002.mobile')
    FileUtils.mkdir_p(mobile)
    File.write(File.join(mobile,'root.md'), "# Mobile workspace\n")
  end
  File.write(File.join(project,'t001.task-navigation.md'), "# Navigation\n\n## [ ]aaaaaa Review\n\n### [x]bbbbbb Inspect navigation\n")
  if compact || step_editor || step_starts || attention || activity || recheck
    task_file = File.join(project, 't001.task-navigation.md')
    original_task = "# Navigation\n\n## [ ]aaaaaa Review\nEditable body\n\n## [ ]cccccc Sibling\nKeep this text\n"
    File.write(task_file, original_task)
  end
  if recheck
    File.write(task_file, original_task.sub('Editable body', "### 需要验证如下\n#### Visible case {#abcd}"))
    # Hold the real landing Suite at catalog lookup until the visible state has been sampled.
    latch = File.join(tmp, 'hold-recheck')
    File.write(latch, '')
    File.write(File.join(workspace, 'Makefile'), "qa-catalog:\n\t@touch '#{latch}.started'\n\t@while test -f '#{latch}'; do sleep 0.1; done\n\t@false\n")
  end
  unless git_entry
    [%w[init -q -b main], %w[config user.name Fixture], %w[config user.email fixture@example.invalid],
      %w[add -A], %w[commit -qm base]].each do |args|
      abort "fixture git #{args.first} failed" unless system('git','-C',workspace,*args)
    end
  end
  other_workspace = File.join(tmp,'other-workspace')
  FileUtils.mkdir_p(other_workspace)
  nmk = {enabled:!git_entry, managers:{m1:'M1',m2:'M2'}}
  if recheck
    rev = -> { Open3.capture2('git','-C',workspace,'rev-parse','HEAD').first.strip }
    verified = rev.call
    abort 'trunk did not advance' unless system('git','-C',workspace,'commit','-q','--allow-empty','-m','Advance after delivery')
    result = {k1:'Delivered'}
    nmk.merge!(git_native:true, trunk:{branch:'main',head:rev.call}, land_queue:['c1'],
      changes:{c1:{source_n:'n-root-r001-p001-t001-aaaaaa',manager:'m1',kind:'development',text:'Work',
        workers:['k1'],results:result, reviews:[{round:1,summary:'Done',results:result,status:'accepted'}],
        merges:{k1:{integrated:{files:[]}}}, deliveries:{k1:{plan:0,head:verified}},
        # An earlier landing Suite had no valid evidence: the run waits for the user's continue.
        suite:{purpose:'land',worker:'k1',plan:0,head:verified,state:'queued',attempt:1},
        blocks:[{id:11,action:'suite',reason:'land Suite produced no valid evidence',since:1}]}})
  end
  if attention || activity || compact
    source = 'n-root-r001-p001-t001-aaaaaa'
    change = {manager:'m1', kind:'development', text:'Work', workers:[], results:{}}
    nmk[:changes] = {c4:change.merge(source_n:source), c1:change.merge(source_n:'n-root-r001-p001-t001-cccccc')}
    nmk[:decisions] = {d1:{kind:'local_question', source_n:source, manager:'m1', change_id:'c4', question:'Keep local edits?'}} if attention || compact
  end
  if agent_menu
    # Existing installations can have both a pinned backend and a thread from another backend.
    old_thread = '00000000-0000-4000-8000-000000000001'
    nmk.merge!(agent_configs:{m1:{work_dir:other_workspace, model_provider:'chosen'}},
      sessions:{m1:{codex:old_thread}}, session_providers:{m1:{codex:''}})
  end
  File.write(store, JSON.generate(active:0,rail_collapsed:false,theme_mode:'light',language:'english',
    workspaces:[{path:workspace,agent_kind:'codex',nmk:nmk},
                {path:other_workspace,agent_kind:'codex'}]))
  env = {'PATH'=>bin + File::PATH_SEPARATOR + ENV.fetch('PATH'),'HOME'=>home,'TMPDIR'=>tmp,
         'NMK_FIXTURE_DIR'=>@log,'GSDV_SCREENSHOT_REQUEST_POLL'=>'1','GSDV_STORE_PATH'=>store,
         'LANG'=>'en_US.UTF-8','TERM'=>'xterm-256color'}
  env['PATH'] = bin if git_entry
  gui_log = File.join(tmp,'gui.log')
  gui = Process.spawn(env,@binary,chdir:tmp,out:gui_log,err:[:child,:out],unsetenv_others:true)
  begin
    if git_entry
      fake = File.join(bin, 'git')
      %w[missing old supported].each do |version|
        if version == 'old'
          File.write(fake, "#!/bin/sh\necho 'git version 2.39.5'\n")
          File.chmod(0755, fake)
        elsif version == 'supported'
          system_git = ENV.fetch('PATH').split(File::PATH_SEPARATOR)
            .map { |dir| File.join(dir, 'git') }
            .find { |path| File.file?(path) && File.executable?(path) }
          File.symlink(system_git || raise('supported-version case requires git'), fake)
        end
        # The expanded rail places the mode button above the workspace actions.
        click(82, 844)
        if version == 'supported'
          wait_for('active NMK graph') { rendered_text(request('capture')).any? { |row| row.first.match?(/NMK Settings/i) || row.first == 'M1' } }
        else
          hint = version == 'old' ? '2.39.5' : 'Install Git'
          wait_for("entry notice #{hint}") do
            rows = rendered_text(request('capture'))
            rows if rows.any? { |row| row.first.include?(hint) }
          end
          abort 'persisted invalid NMK mode' if JSON.parse(File.read(store)).dig('workspaces',0,'nmk','enabled')
          click(952, 584)
          File.unlink(fake) if File.exist?(fake)
        end
      end
      puts 'PASS GUI NMK Git entry'
      next
    end
    if compact
      @ocr_flags = ['compact']
      find_text = lambda { |pattern, lower|
        wait_for(pattern.inspect) do
          image = request('capture')
          row = rendered_text(image).find { |label, left, _, _, y| label.match?(pattern) && left < 540 && (lower ? y > 430 : y < 300) }
          [image,row] if row
        end
      }
      image, item = find_text.call(/Keep local edits/i, true)
      FileUtils.cp(image,File.join(images,'compact-pending.png')) if images
      abort 'M visible during pending confirmation' if rendered_text(image).any? { |r| r.first == 'M1' }
      # Open the actual arrow, select the other project and confirm its document in the right pane.
      click(313,24)
      menu, mobile = find_text.call(/^mobile$/i,false)
      FileUtils.cp(menu,File.join(images,'compact-project-menu.png')) if images
      click(mobile[3],mobile[4])
      wait_for('selected Mobile project Markdown') do
        rendered_text(request('capture')).any? { |r| r[1] > 510 && r.first.match?(/Mobile workspace/i) }
      end
      _, mobile = find_text.call(/^mobile\b/i,false)
      arrow_x = mobile[3] + 32
      click(arrow_x,mobile[4])
      click(arrow_x + 8,mobile[4] + 34)
      find_text.call(/navigation/i,false)
      _,item = find_text.call(/Keep local edits/i,true)
      click(item[3],item[4])
      n = identity(source)
      cli(n,'answer','d1','Keep the changes.')
      image,_ = find_text.call(/M1/i,true)
      FileUtils.cp(image,File.join(images,'compact-managers.png')) if images
      _,row = find_text.call(/navigation/i,false)
      click(row[3],row[4])
      _,row = find_text.call(/^Review(?:$|\s)/i,false)
      click(row[1]+4,row[4])
      @ocr_flags = ['520']
      wait_for('Step Markdown in the right viewer') do
        shot = request('capture')
        FileUtils.cp(shot,File.join(images,'compact-step.png')) if images
        rendered_text(shot).any? { |r| r[1]>480 && r.first.downcase.include?('editable body') }
      end
      puts 'PASS GUI left-side question, native N, manager restoration, workflow Markdown'
      next
    end
    initial = wait_for('NMK graph') do
      shot = request('capture')
      shot if nodes(shot,'n').size.positive? && nodes(shot,'m').size == 2
    end
    if ARGV[2] == 'suite-limit'
      # Deliver down/up together so slow debug frames do not turn clicks into long presses.
      settings = rendered_text(initial).find { |r| r.first.include?('NMK Settings') } or abort 'missing settings entry'
      request("double-click:#{settings[3]},#{settings[4]}")
      shot, label = wait_for('GUI global Suite concurrency') do
        image = request('capture')
        row = rendered_text(image).find { |r| r.first.include?('Suite concurrency') }
        [image, row] if row
      end
      FileUtils.cp(shot, File.join(images, 'suite-concurrency.png')) if images
      request("double-click:#{label[2] + 30},#{label[4]}")
      2.times { request('key:ArrowUp') }
      save = rendered_text(request('capture')).find { |r| r.first == 'Save' } or abort 'missing Save'
      request("double-click:#{save[3]},#{save[4]}")
      wait_for('GUI persisted the new Suite concurrency') { JSON.parse(File.read(store)).dig('nmk_defaults','suite_concurrency') == 2 }
      puts 'PASS GUI global Suite concurrency edit and save'
      next
    end
    if step_editor || step_starts || attention || activity || recheck
      @ocr_flags = ['153'] if recheck
      # Open the visible tree through its actual caret hit areas.
      %w[desktop navigation Review].each_with_index do |title, depth|
        previous = %w[root.md desktop navigation][depth]
        wait_for("visible #{title} row", recheck ? 90 : 30) do
          rows = rendered_text(request('capture'))
          next true if rows.any? { |row| row[1] < 350 && row.first.downcase.include?(title.downcase) }
          parent = rows.find { |row| row[1] < 350 && row.first.downcase.include?(previous) }
          if parent
            request("double-click:#{181 + depth * 12},#{parent[4]}")
            request('pointer:500,325')
          end
          false
        end
      end
      review = wait_for('Step row') { rendered_text(request('capture')).find { |row| row[1] < 350 && row.first.match?(/Review/i) } }
      if recheck
        labels = rendered_text(request('capture'))
        rows = %w[desktop navigation Review Sibling].map { |title| labels.find { |r| r[1] < 340 && r.first.match?(/\b#{title}\b/i) } || abort("missing #{title}") }
        # A Task N has its own busy signal even with both children idle.
        task_n = 'n-root-r001-p001-t001'
        request("double-click:#{rows[1][3]},#{rows[1][4]}")
        identity(task_n)
        prefix = File.join(@log, Digest::SHA256.hexdigest(task_n))
        File.write(prefix + '.hold-before-ready','')
        File.write(prefix + '.busy','0.1')
        wait_for('active Task N lights its Task and Project only', 90) do
          image = request('capture')
          rows.map { |r| title_ink(image,r).size >= 5 } == [true,true,false,false]
        end
        FileUtils.rm_f(prefix + '.hold-before-ready')
        # The user continues the held landing from the pending list (no `run` any more); the
        # list sits below the canvas region read so far.
        @ocr_flags = []
        button = wait_for('[Continue] on the held landing') do
          rendered_text(request('capture')).find { |r| r.first.strip == 'Continue' }
        end
        click(button[3], button[4])
        @ocr_flags = ['153']
        wait_for('landing Suite entered the catalog') do
          meta = Dir[File.join(tmp,'**','evidence','c1','*','meta.json')].first
          abort File.read(meta) if meta && !File.exist?(latch + '.started')
          File.exist?(latch + '.started')
        end
        shot = wait_for('Step, Task and Project rechecking while sibling is idle') do
          image = request('capture')
          image if rows.map { |row| title_ink(image, row).size >= 5 } == [true,true,true,false]
        end
        FileUtils.cp(shot, File.join(images,'land-recheck.png')) if images
        # Read the entire trailing badge in a single OCR region.
        abort 'missing recheck badge on Step' unless rendered_text(request('capture')).any? { |r| r.first.match?(/recheck/i) && (r[4]-review[4]).abs < 6 }
        File.delete(latch)
        wait_for('invalid landing clears its title activity and badge') do
          image = request('capture')
          rows.all? { |row| title_ink(image,row).size < 5 } && rendered_text(image).none? { |r| r.first.match?(/recheck/i) }
        end
        puts 'PASS real landing Suite activity, Step badge, ancestors and cleanup'
        next
      end
      if activity
        labels = rendered_text(request('capture'))
        rows = %w[desktop navigation Review Sibling].map do |title|
          labels.find { |r| r[1] < 340 && r[0].match?(/\b#{title}\b/i) } or abort "missing #{title}"
        end
        manager = identity('m1')
        controls = %w[c4 c1].map do |change|
          worker = cli(manager, 'dispatch', change, 'Work on this step', '--plan', '0', '--new').fetch('worker_id')
          identity(worker)
          File.join(@log, Digest::SHA256.hexdigest(worker))
        end
        # Hold actual provider turns open independently, so the two Ks can go idle in either order.
        start = lambda do |prefix|
          File.write(prefix + '.hold-before-ready', '')
          File.write(prefix + '.busy', '0.1')
          wait_for('worker inside its turn') { File.exist?(prefix + '.busy-done') }
        end
        check = lambda do |name, expected|
          wait_for(name) do
            shot = request('capture')
            samples = expected.map.with_index { |_, i| title_ink(shot, rows[i]) }
            next unless samples.map { |ink| ink.size >= 5 } == expected
            FileUtils.cp(shot, File.join(images, name + '.png')) if images
            samples
          end
        end
        check.call('idle', [false, false, false, false])
        start.call(controls[0])
        ink = check.call('one-worker', [true, true, true, false])
        wait_for('title colors move between frames') { title_ink(request('capture'), rows[2]) != ink[2] }
        start.call(controls[1])
        check.call('two-workers', [true, true, true, true])
        File.unlink(controls[0] + '.hold-before-ready')
        check.call('one-worker-left', [true, true, false, true])
        request("double-click:#{181 + 2 * 12},#{rows[1][4]}")
        wait_for('collapsed Task hides both Steps') do
          rendered_text(request('capture')).none? { |r| r[1] < 340 && r[0].match?(/Review|Sibling/) }
        end
        check.call('folded-task', [true, true])
        request("double-click:#{181 + 12},#{rows[0][4]}")
        wait_for('collapsed Project hides Task') do
          rendered_text(request('capture')).none? { |r| r[1] < 340 && r[0].match?(/navigation/i) }
        end
        check.call('folded-project', [true])
        File.unlink(controls[1] + '.hold-before-ready')
        check.call('idle-project', [false])
        puts 'PASS GUI moving Step titles, sibling isolation and folded Task/Project activity'
        next
      end
      if attention
        cli(identity('m1'),'block','c1','Wait for c4 to land')
        icon_x, icon_y = wait_for('decision and compact blocker on their own Step rows') do
          shot = request('capture')
          rows = rendered_text(shot)
          sibling = rows.find { |text, left, *_| left < 350 && text.include?('Sibling') }
          decision = rows.any? { |text, _, _, _, y| text.include?('Decision') && (y-review[4]).abs < 5 }
          next unless decision && sibling
          line = rows.select { |_, left, _, _, y| left < 395 && (y-sibling[4]).abs < 5 }.map(&:first).join(' ')
          next unless line.match?(/c1/i) && !line.include?('Blocked')
          # Locate the amber glyph beside the prerequisite ID in the actual frame.
          left, top = sibling[1], sibling[4]-9
          mask, ok = Open3.capture2('magick',shot,'-resize','1560x980!','-crop',"180x18+#{left}+#{top}",'+repage',
            '-fx','r>0.8 && g>0.35 && b<0.35 ? 1 : 0','-format','%@','info:')
          bounds = mask.match(/\A(\d+)x(\d+)\+(\d+)\+(\d+)\z/) if ok.success?
          next unless bounds && bounds[1].to_i >= 18 && bounds[2].to_i >= 10
          FileUtils.cp(shot, File.join(images,'attention.png')) if images
          [left+bounds[3].to_i+6, top+bounds[4].to_i+6]
        end
        request("pointer:#{icon_x},#{icon_y}")
        wait_for('blocked icon tooltip names the held change and its reason') do
          shot = request('capture')
          texts = rendered_text(shot).map(&:first)
          if texts.any? { |text| text.match?(/Blocked.*c1/i) } && texts.any? { |text| text.include?('Wait for c4') }
            FileUtils.cp(shot,File.join(images,'attention-hover.png')) if images
            true
          end
        end
        request('pointer:500,325')
        wait_for('task row, pending list and rail show the block item') do
          rows = rendered_text(request('capture'))
          task = rows.find { |text, left, *_| left < 350 && text.match?(/navigation/i) }
          task_line = task && rows.select { |_, left, _, _, y| left < 395 && (y-task[4]).abs < 5 }.map(&:first).join(' ')
          task_line&.match?(/c1/) && rows.any? { |text, *_| text.match?(/Blocked\s+c1/) } &&
            rows.any? { |text, *_| text.strip == 'Continue' } && rows.any? { |text, *_| text.match?(/Blocked 1/) }
        end
        FileUtils.cp(request('capture'),File.join(images,'attention-blocks.png')) if images
        button = rendered_text(request('capture')).find { |r| r.first.strip == 'Continue' }
        click(button[3], button[4])
        wait_for('[Continue] released the hold') { JSON.parse(File.read(store)).dig('workspaces',0,'nmk','changes','c1','blocks').to_a.empty? }
        wait_for('the rail no longer counts it') { rendered_text(request('capture')).none? { |text, *_| text.match?(/Blocked 1/) } }
        puts 'PASS GUI block item on its step, task, pending list and rail; Continue releases it'
        next
      end
      if step_starts
        task = rendered_text(request('capture')).find { |row| row[1] < 350 && row.first.match?(/navigation/i) } or abort 'missing Task'
        %w[step task].each do |kind|
          row = kind == 'step' ? review : task
          @ocr_flags = [row[3].to_s]
          request("right-click:#{row[3]},#{row[4]}")
          label = kind == 'step' ? 'Start scheduling' : 'Schedule all unfinished steps'
          action = wait_for("#{kind} menu: #{label}") do
            labels = rendered_text(request('capture'))
            next if kind == 'task' && labels.none? { |entry| entry.first.include?('Stop completed Step agents') }
            labels.find { |entry| entry.first.include?(label) }
          end
          click(action[3], action[4])
          id = 'n-root-r001-p001-t001-' + (kind == 'step' ? 'aaaaaa' : 'cccccc')
          received(id, '用户指令：提交开发')
        end
        puts 'PASS GUI Step and Task context menus deliver development requests'
        next
      end
      click(review[3], review[4])
      body = wait_for('editable Step body') { rendered_text(request('capture')).find { |row| row[1] > 390 && row.first.include?('Editable body') } }
      edit = rendered_text(request('capture')).find { |row| row[1] > 390 && row.first == 'Edit' }
      click(edit[3],edit[4]) if edit
      click(body[3],body[4])
      request('key:Home')
      request('key:Delete')
      save = rendered_text(request('capture')).find { |row| row[1] > 390 && row.first.include?('Save') } or abort 'missing Save'
      click(save[3],save[4])
      updated = wait_for('edited Step on disk') { text = File.read(task_file); text if text != original_task }
      prefix, _, remaining = original_task.partition('Editable body')
      sibling = remaining[remaining.index('## [ ]cccccc')..]
      abort "unexpected saved fragment: #{updated.inspect}" unless updated.start_with?(prefix + 'ditable body' + "\n") && updated.end_with?(sibling)
      puts 'PASS GUI Step fragment edit and save'
      next
    end
    managers = %w[m1 m2]
    managers.each { |id| wait_for("initial manager reconciliation #{id}") { provider_events(id,'messages').size == 1 } }
    abort 'browsing the graph started an N or K' unless Dir[File.join(@log,'*.pids')].size == managers.size
    if agent_menu
      launched = identity('m1')
      abort 'NMK used the obsolete process directory' unless File.realpath(launched.fetch('cwd')) == File.realpath(workspace)
      args = JSON.parse(launched.fetch('argv'))
      abort 'restored a thread from another backend' if args.include?(old_thread)
      abort 'node provider did not reach the Codex CLI' unless args.include?('model_provider="chosen"')
      x,y = nodes(initial,'m').first
      request("right-click:#{x},#{y}")
      frame = wait_for('rendered NMK agent context menu') do
        shot = request('capture')
        labels = rendered_text(shot).map(&:first)
        shot if labels.any? { |label| label.match?(/set code work-dir/i) } && labels.any? { |label| label.match?(/model provider/i) }
      end
      labels = rendered_text(frame).map(&:first)
      abort 'NMK process work-dir still editable' if labels.any? { |label| label.match?(/set work-dir/i) }
      FileUtils.cp(frame,File.join(images,'agent-menu.png')) if images
      puts 'PASS native agent menu, NMK directory ownership and right-click provider precedence after restore'
      next
    end
    if focused
      m1, m2 = managers.map { |id| identity(id) }
      first = cli(m1,'create-k','--label','Keyboard smoke').fetch('worker_id')
      second = cli(m2,'create-k','--label','Routing smoke').fetch('worker_id')
      frame = wait_for('M1 displays its own worker') do
        image = request('capture')
        labels = rendered_text(image).map(&:first)
        image if labels.include?(first.upcase) && !labels.include?(second.upcase)
      end
      abort 'worker name is duplicated' unless rendered_text(frame).map(&:first).join(' ').scan('Keyboard smoke').size == 1
      FileUtils.cp(frame,File.join(images,'actual-gui-tabs.png')) if images
      if ARGV[2] == 'cards'
        puts 'PASS worker card title appears once in the native GUI'
        next
      end
      x2, y2 = nodes(frame,'m').last
      frame = wait_for('M2 displays the off-tab requirement badge') do
        request("click:#{x2},#{y2}")
        image = request('capture')
        titles = rendered_text(image)
        badge = titles.any? { |label, left, *_| left.between?(330, 393) && label.include?('M1') }
        first_label = titles.any? { |label, left, _, _, y| label == first.upcase && left > 394 && y > 38 }
        image if badge && !first_label
      end
      FileUtils.cp(frame,File.join(images,'actual-gui-m2.png')) if images
      abort 'selecting manager tab started a K' if [first,second].any? { |id| !provider_events(id,'pids').empty? }
      nx, ny = nodes(frame,'n').first
      project_position = wait_for('project appears below the opened Workflow root') do
        nodes(request('capture'),'n')[1] || begin
          request('click:181,19')
          nodes(request('capture'),'n')[1]
        end
      end
      click(nx, ny)
      root = identity('n-root-r001')
      click(*project_position)
      project_identity = cli(root, 'list').fetch('requirements').find { |item| item['parent'] == 'n-root-r001' }.fetch('id')
      project_scope = identity(project_identity)
      change = cli(root,'submit','research','Verify navigation outcome').fetch('change_id')
      blocker = cli(project_scope,'submit','research','Specify lifecycle acceptance').fetch('change_id')
      cli(m1,'dispatch',change,first,'Work until lifecycle decision')
      identity(first)
      cli(m1,'wait-for-change',change,blocker,first)
      blocked = cli(m1,'resume-work',change,first)
      abort 'blocked worker resumed early' unless !blocked.fetch('resumed') && blocked.fetch('blocked_by') == blocker
      review = cli(m1,'ready-for-review',blocker,'Lifecycle decision recorded in its own document')
      cli(project_scope,'accept',blocker,review.fetch('round').to_s)
      received('m1',"[NMK prerequisite #{blocker} accepted]")
      abort 'worker did not resume after its prerequisite' unless cli(m1,'resume-work',change,first).fetch('resumed')
      # With the N terminal drawer open, this button is left of the pane split.
      frame = wait_for('visible GUI role defaults') do
        image = request('capture')
        labels = rendered_text(image).map(&:first).join(' ')
        if labels.include?('Shared Codex provider') && labels.include?('Codex') && labels.include?('Claude')
          image
        elsif !labels.include?('Shared Codex provider')
          request('click:1012,23')
          nil
        end
      end
      FileUtils.cp(frame,File.join(images,'actual-gui-settings.png')) if images
      puts 'PASS native GUI tabs, conditional manager badges, role settings and cross-N continuation'
      next
    end

    initial_nodes = nodes(initial,'n')
    nx, ny = initial_nodes.first
    expanded = fold(nx, ny)
    if nodes(expanded,'n').size <= initial_nodes.size
      wait_for('expanded requirements') do
        shot = request('capture')
        shot if nodes(shot,'n').size > initial_nodes.size
      end
    end
    collapsed = fold(nx, ny)
    if nodes(collapsed,'n').size != initial_nodes.size
      collapsed = wait_for('collapsed requirements') do
        shot=request('capture')
        shot if nodes(shot,'n').size == initial_nodes.size
      end
    end
    abort 'expanding/collapsing started N or K' unless Dir[File.join(@log,'*.pids')].size == managers.size
    nx,ny = nodes(collapsed,'n').first
    click(nx,ny)
    scope = wait_for('first selected provider') do
      Dir[File.join(@log,'*.json')].select { |f| File.size?(f) }.map { |f| JSON.parse(File.read(f)) }.find { |row| row.fetch('GSDV_AGENT_ID').start_with?('n-') }
    end
    n = scope.fetch('GSDV_AGENT_ID')
    list = cli(scope,'list')
    abort 'clicked node missing from registry' unless list.fetch('requirements').any? { |req| req['id'] == n }
    manager = list.fetch('managers').keys.first
    change = cli(scope,'submit','smoke','VerifyNavigation').fetch('change_id')
    m = identity(manager)
    received(manager,'VerifyNavigation')
    worker = cli(m,'create-k','--label','Review','--provider','claude').fetch('worker_id')
    abort 'creating worker eagerly started it' if File.exist?(File.join(@log,Digest::SHA256.hexdigest(worker)+'.pids'))
    cli(m,'dispatch',change,worker,'Verify navigation in smoke mode')
    k = identity(worker)
    received(worker,'Verify navigation in smoke mode')
    manager_turns = provider_events(manager,'messages').size
    progress = cli(k,'progress',change,'Keyboard verified, pointer still pending','--plan','0')
    abort 'first progress was not recorded' unless progress.fetch('updated')
    snapshot = cli(m,'list').fetch('changes').fetch(change)
    abort 'progress counted as a result' unless snapshot.fetch('results').empty? &&
      snapshot.fetch('progress').fetch(worker) == 'Keyboard verified, pointer still pending'
    abort 'progress started a turn for M' unless provider_events(manager,'messages').size == manager_turns
    rejected(m,'workers dispatched','ready-for-review',change,'Only a checkpoint')
    worker_question = cli(k,'ask',change,'Test host needs a keyboard fixture')
    abort 'worker escalated directly to the user' unless worker_question.fetch('escalated') == false
    received(manager, 'Test host needs a keyboard fixture')
    abort 'execution question became a user decision' unless cli(scope,'list').fetch('decisions').empty?
    cli(m,'send',worker,'Use the existing keyboard fixture')
    received(worker,'Use the existing keyboard fixture')
    obsolete = cli(m,'ask',change,'Which host captures the keyboard evidence?').fetch('decision_id')
    wait_for('pending decision badge') { nodes(request('capture'),'question').any? }
    rejected(scope, 'may withdraw', 'withdraw', obsolete, 'Use the fixture')
    rejected(identity('m2'), 'may withdraw', 'withdraw', obsolete, 'Use the fixture')
    cli(m,'withdraw',obsolete,'Use the existing fixture')
    received(n,"decision #{obsolete} withdrawn")
    cli(m,'withdraw',obsolete,'Use the existing fixture')
    rejected(scope, 'was withdrawn', 'answer', obsolete, 'Use a different host')
    wait_for('withdrawn decision badge disappears') { nodes(request('capture'),'question').empty? }
    decision = cli(m,'ask',change,'Use compact navigation?').fetch('decision_id')
    received(n, 'Use compact navigation?')
    cli(scope,'answer',decision,'Keep compact navigation')
    received(manager,'Keep compact navigation')
    rejected(m, 'no longer pending', 'withdraw', decision, 'Discard user verdict')
    before_clarification = provider_events(manager,'messages').size
    rejected(k, 'direct N–M or M–K', 'send', n, 'Arbitrary direct message')
    rejected(identity('m2'), 'assigned to this change', 'ask-n', change, 'Unassigned question?', '--plan','0')
    direct = cli(k,'ask-n',change,'Keep the last filter on return?', '--plan','0').fetch('decision_id')
    received(n,'Keep the last filter on return?')
    duplicate_ask = cli(k,'ask-n',change,'Keep the last filter on return?', '--plan','0')
    abort 'duplicate clarification created a new question' unless duplicate_ask.fetch('decision_id') == direct
    direct_snapshot = cli(m,'list')
    abort 'M cannot see the direct question' unless direct_snapshot.fetch('pending_decisions').include?(direct) &&
      direct_snapshot.fetch('decisions').fetch(direct).fetch('worker') == worker
    cli(scope,'answer',direct,'Keep this N’s last filter')
    received(worker,'Keep this N’s last filter')
    abort 'direct clarification opened a turn for M' unless provider_events(manager,'messages').size == before_clarification
    cli(k,'result',change,'Navigation verified')
    received(manager,"[NMK result #{change} from #{worker}; source_n=#{n}; plan=0]")
    received(manager,'Navigation verified')
    chat = request('capture')
    FileUtils.cp(chat,File.join(images,'chat.png')) if images
    # A worker reports results, but only the owning manager can send a change for review.
    [scope,k].each do |invalid|
      _,_,status=Open3.capture3(invalid,@binary,'nmk','ready-for-review',change,'Invalid submit')
      abort 'invalid role issued a review' if status.success?
    end
    cli(m,'ready-for-review',change,'Navigation and keyboard verified')
    second = cli(scope,'submit','smoke','Verify focus restoration').fetch('change_id')
    cli(m,'dispatch',second,worker,'Verify focus after reopening')
    stale_question = cli(k,'ask-n',second,'Keep the cursor?', '--plan','0').fetch('decision_id')
    cli(k,'result',second,'Focus restores to the editor')
    received(manager,'Focus restores to the editor')
    cli(m,'ready-for-review',second,'Focus workflow verified')
    rejected(k, 'Only the originating requirement', 'amend', second, 'Invalid amendment')
    amendment = cli(scope,'amend',second,'Document updated: restore focus to the selected row')
    plan = amendment.fetch('plan').to_s
    received(manager,'Document updated: restore focus to the selected row')
    rejected(scope, 'current assignment', 'answer', stale_question, 'Keep it')
    rejected(k, 'current assignment', 'ask-n', second, 'Old plan question', '--plan','0')
    abort 'outdated question remains pending' if cli(scope,'list').fetch('pending_decisions').include?(stale_question)
    abort 'amendment failed to retire the old review' unless review_rounds(scope,second).last.fetch('status') == 'superseded'
    rejected(scope,'no longer pending','accept',second,'1')
    rejected(k,'current assignment','result',second,'Old report','--plan','0')
    rejected(m,'current document','ready-for-review',second,'Old delivery','--plan','0')
    duplicate = cli(scope,'amend',second,'Document updated: restore focus to the selected row')
    abort 'same amendment advanced the plan again' if duplicate.fetch('amended') || duplicate.fetch('plan').to_s != plan
    rejected(m,'current document','dispatch',second,worker,'Old dispatch','--plan','0')
    cli(m,'dispatch',second,worker,'Verify row focus after reopening','--plan',plan)
    received(worker,'Verify row focus after reopening')
    rejected(k,'current assignment','result',second,'Late old report','--plan','0')
    rejected(m,'workers dispatched','ready-for-review',second,'Premature delivery','--plan',plan)
    cli(k,'result',second,'Focus restores to the selected row','--plan',plan)
    received(manager,'Focus restores to the selected row')
    cli(m,'ready-for-review',second,'Row focus verified','--plan',plan)
    [change,second].each do |id|
      abort 'pending review missing' unless review_rounds(scope,id).last.fetch('status') == 'pending'
    end

    unfinished = cli(scope,'submit','research','Polish keyboard focus').fetch('change_id')
    idle_worker = cli(m,'create-k','--label','Implementation','--provider','codex').fetch('worker_id')
    cli(m,'dispatch',unfinished,idle_worker,'Retain focused row')
    received(idle_worker,'Retain focused row')
    cli(identity(idle_worker),'progress',unfinished,'Loaded fixture, pending native verification','--plan','0')
    before_nav = managers.map { |id| provider_events(id,'messages').size }
    wait_for('other workspace') { nodes(click(68, 92),'m').empty? }
    wait_for('original workspace') { nodes(click(68, 69),'m').size == 2 }
    click(74, 844)
    wait_for('legacy Agents mode') { nodes(request('capture'),'m').empty? }
    click(74, 844)
    wait_for('restored NMK mode') { nodes(request('capture'),'m').size == 2 }
    abort 'workspace/mode switch duplicated reconciliation' unless before_nav == managers.map { |id| provider_events(id,'messages').size }
    pids = Dir[File.join(@log,'*.pids')].map { |f| [f, File.read(f)] }.to_h
    abort 'mode switch restarted agents' unless pids.size == 5 && pids.values.all? { |v| v.lines.size == 1 }

    # Return to the graph, expand the visible requirement chain and show the newly dispatched K.
    4.times do |depth|
      frame = request('capture')
      visible = nodes(frame,'n')
      x,y = visible.last
      fold(x, y, depth)
      break if nodes(request('capture'),'n').size == visible.size
    end
    graph = wait_for('workers and nested requirements') do
      frame = request('capture')
      workers = cli(scope,'list').fetch('workers')
      frame if workers.size == 2 && nodes(frame,'k').any? && nodes(frame,'n').size >= 3
    end
    FileUtils.cp(graph,File.join(images,'graph.png')) if images
    # Every provider got its own native session. The provider, rather than the graph, owns its transcript.
    first_sessions = [*managers, n, worker, idle_worker].to_h do |id|
      session = JSON.parse(provider_events(id,'sessions').fetch(0))
      abort "unexpected resume for #{id}" if session.fetch('resumed')
      [id, session.fetch('thread')]
    end
    abort 'two nodes shared a native thread' unless first_sessions.values.uniq.size == first_sessions.size
    before_restart = managers.map { |id| provider_events(id,'messages').size }
    worker_starts = provider_events(idle_worker,'pids').size
    worker_turns = provider_events(idle_worker,'messages').size
    Process.kill('TERM',gui)
    Process.wait(gui)
    gui_log = File.join(tmp,'reopened.log')
    gui = Process.spawn(env,@binary,chdir:tmp,out:gui_log,err:[:child,:out],unsetenv_others:true)
    wait_for('reopened graph') do
      file=request('capture')
      file if nodes(file,'n').any? && nodes(file,'m').size == 2
    end
    managers.each_with_index do |id,index|
      wait_for("boot manager #{id}") { provider_events(id,'pids').size == 2 && provider_events(id,'messages').size == before_restart[index]+1 }
    end
    [n, worker, idle_worker].each { |id| abort "eager restart of #{id}" unless provider_events(id,'pids').size == 1 }
    m = identity(manager)
    _,_,unauthorized=Open3.capture3(identity('m2'),@binary,'nmk','resume-work',unfinished,idle_worker)
    abort 'wrong manager resumed an assignment' if unauthorized.success?
    finished = cli(m,'resume-work',change,worker)
    abort 'completed work resumed' unless finished.fetch('resumed') == false && provider_events(worker,'pids').size == 1
    cli(m,'resume-work',unfinished,idle_worker)
    wait_for('resumed incomplete worker') { provider_events(idle_worker,'pids').size == worker_starts+1 && provider_events(idle_worker,'messages').size == worker_turns+1 }
    cli(m,'resume-work',unfinished,idle_worker)
    frame = request('capture')
    abort 'resume-work replayed an assignment' unless provider_events(idle_worker,'messages').size == worker_turns+1
    abort 'resume-work restarted the worker twice' unless provider_events(idle_worker,'pids').size == worker_starts+1

    x,y = nodes(frame,'n').first || abort('requirement missing after worker resumed')
    scope = wait_for('new provider scope') do
      request("click:#{x},#{y}")
      updated = identity(n)
      updated if updated.fetch('GSDV_NMK_TOKEN') != scope.fetch('GSDV_NMK_TOKEN')
    end
    reopened_chat = request('capture')
    FileUtils.cp(reopened_chat,File.join(images,'reopened.png')) if images
    records = cli(scope,'list')
    abort 'lost checkpoint across restart' unless records.fetch('changes').fetch(unfinished).fetch('progress')
      .fetch(idle_worker) == 'Loaded fixture, pending native verification'
    abort 'lost decision while restarting' unless records.fetch('decisions').fetch(decision).fetch('answer') == 'Keep compact navigation'
    abort 'lost withdrawal while restarting' unless records.fetch('decisions').fetch(obsolete).fetch('withdrawal_reason') == 'Use the existing fixture'
    [change, second].each do |id|
      abort 'pending review lost on reopen' unless review_rounds(scope,id).last.fetch('status') == 'pending'
    end
    [*managers, n, idle_worker].each do |id|
      session = JSON.parse(provider_events(id,'sessions').last)
      abort "lost native session for #{id}" unless session.fetch('resumed') && session.fetch('thread') == first_sessions.fetch(id)
    end
    [identity(manager), identity(idle_worker)].each do |invalid|
      rejected(invalid, 'Only the originating requirement', 'accept', change, '1')
      rejected(invalid, 'Only the originating requirement', 'return', second, '1', 'untrusted feedback')
    end
    [change, second].each do |id|
      abort 'unauthorized action modified review' unless review_rounds(scope,id).last.fetch('status') == 'pending'
    end
    cli(scope,'accept',change,'1')
    received(manager,"[NMK human review #{change}, round 1")
    feedback = 'After reopening, focus must return to the previously selected row.'
    cli(scope,'return',second,'2',feedback)
    abort 'lost return feedback' unless review_rounds(scope,second).last.fetch('status') == {'returned'=>{'feedback'=>feedback}}
    received(manager,feedback)
    returned_plan = cli(m,'list').fetch('plans').fetch(second).to_s
    cli(m,'ready-for-review',second,'Reverified keyboard focus','--plan',returned_plan)
    rounds = review_rounds(scope,second)
    abort 'lost review history or new round' unless rounds.size == 3 && rounds.last.fetch('round') == 3 && rounds.last.fetch('status') == 'pending'
    rejected(scope, 'no longer pending','accept',second,'2')
    rejected(scope, 'no longer pending','return',second,'2','stale instruction')
    cli(scope,'accept',second,'3')
    abort 'both reviews were not accepted' unless [change,second].all? { |id| review_rounds(scope,id).last.fetch('status') == 'accepted' }
    received(manager,"[NMK human review #{second}, round 3")

    cli(identity(idle_worker),'result',unfinished,'Keyboard verification complete','--plan','0')
    cli(m,'park-k',idle_worker)
    thread = first_sessions.fetch(idle_worker)
    pending_path = File.join(@log, thread + '.pending')
    File.write(pending_path, [
      {id:'user-draft', input:[{type:'text', text:'Keep this native user input'}]},
      {id:'stale-nmk', input:[{type:'text', text:"[NMK assignment #{unfinished} from #{manager}; plan=0]\nFinished assignment"}]}
    ].to_json)
    reuse = cli(scope,'submit','smoke','Verify a new focus rule').fetch('change_id')
    cli(m,'dispatch',reuse,idle_worker,'Only verify the new focus rule')
    received(idle_worker,"[NMK assignment #{reuse} ")
    reopened_worker = wait_for('parked worker resumed') do
      sessions = provider_events(idle_worker,'sessions')
      JSON.parse(sessions.last) if sessions.size == worker_starts+2
    end
    abort 'parked worker lost its thread or native input, or replayed stale NMK input' unless
      reopened_worker.fetch('resumed') && reopened_worker.fetch('thread') == thread &&
      reopened_worker.fetch('pending_on_open') == ['user-draft']

    # Force multiple messages behind an in-flight manager delivery, then check all socket receipts.
    hold = Thread.new { cli(scope,'send',manager,'Hold manager delivery for the batch fixture') }
    gate = File.join(@log,'manager-batch-gate')
    wait_for('manager delivery gate', 8) { File.exist?(gate) }
    labels = ['Batch request for sidebar', 'Batch request for search', 'Batch request for keyboard']
    requests = labels.map { |label| Thread.new { cli(scope,'submit','smoke',label) } }
    begin
      wait_for('batch requests recorded before delivery', 8) do
        records = cli(m,'list').fetch('changes').values
        labels.all? { |label| records.any? { |record| record.fetch('text') == label } }
      end
    ensure
      FileUtils.rm_f(gate)
    end
    abort 'original delivery failed' unless hold.value.fetch('delivered')
    abort 'batch lost an individual receipt' unless requests.all? { |request| request.value.fetch('delivered') }
    inputs = provider_events(manager,'messages').map { |line| JSON.parse(line) }
    batched = inputs.select { |input| labels.any? { |label| input.include?(label) } }
    abort 'manager received multiple inputs or lost a request' unless batched.size == 1 &&
      labels.all? { |label| batched.first.include?(label) }

    # Use the exact provider input to exercise selective retirement after the worker acknowledges dispatch.
    notice = cli(scope,'submit','smoke','Verify retirement of one dispatched request').fetch('change_id')
    original_notice = provider_events(manager,'messages').map { |line| JSON.parse(line) }.find do |input|
      input.start_with?("[NMK change #{notice} from ")
    end
    abort 'missing delivered initial notice' unless original_notice
    pending_path = File.join(@log, first_sessions.fetch(manager) + '.pending')
    retained = [
      ['user-message','Keep my draft'],
      ['amendment',"[NMK amendment #{notice}]\nThe source has changed"],
      ['mixed-batch',"[NMK batch]\n#{original_notice}\n[NMK result c9]\nKeep this evidence"]
    ]
    File.write(pending_path, ([['handled-change',original_notice]] + retained).map do |id, text|
      {id:id, input:[{type:'text', text:text}]}
    end.to_json)
    assignment = cli(m,'dispatch',notice,worker,'Run the dedicated smoke')
    abort 'worker dispatch was not accepted' unless assignment.fetch('delivered')
    wait_for('manager queued input retired') do
      pending = JSON.parse(File.read(pending_path)).map { |entry| entry.fetch('id') }
      pending == retained.map(&:first)
    end

    puts 'PASS native NMK dispatch, manager batching, review and restart'

  ensure
    if $! && images && File.file?(File.join(@captures, 'latest.txt'))
      last_frame = File.read(File.join(@captures, 'latest.txt')).strip
      FileUtils.cp(last_frame,File.join(images,'failure.png')) if File.file?(last_frame)
    end
    Process.kill('TERM',gui) rescue nil
    Process.wait(gui) rescue nil
    warn File.readlines(gui_log).last(20).join if $! && File.file?(gui_log)
  end
end
RUBY
