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
    # The left pane (x 153-515) holds the project bar and Task/Step columns in its upper half,
    # the manager tabs with their worker cards (or the pending list) in its lower half.
    left_pane = left.between?(153, 515)
    match = case kind
      when 'n' then left_pane && y < 480 && text.match?(/^(root\.md|desktop|navigation|inspect navigation|review)\b/i)
      when 'm' then left_pane && y > 480 && text.match?(/\AM[12]\z/i)
      when 'k' then left_pane && y > 480 && text.match?(/\AK[0-9]+\z/i)
      when 'question' then left_pane && text.match?(/\bDecision\b/i)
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
    // A menu region is "LEFT" or "LEFT:TOP", e.g. "153" for the tree, "170:500" for a lower menu.
    let origin = CommandLine.arguments.dropFirst(2).first.map { $0.split(separator: ":").compactMap { Int($0) } }
    let menu = origin.flatMap { $0.isEmpty ? nil : ($0[0], $0.count > 1 ? $0[1] : 0) }
    var regions = menu.map { [($0.0, $0.1, 290, 240)] } ?? [(153, 0, 177, 180), (330, 0, 67, 180), (0, 0, 1560, 980)]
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
    File.write(File.join(workspace, 'Makefile'), "nmk-catalog:\n\t@touch '#{latch}.started'\n\t@while test -f '#{latch}'; do sleep 0.1; done\n\t@false\n")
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
  # Each manager tab lists only its own K.
  nmk[:workers] = {k1:{manager:'m1',label:'Keyboard smoke'}, k2:{manager:'m2',label:'Routing smoke'}} if focused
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
    if attention
      # The workflow shows Task and Step columns with the pending list below them. M holds c1
      # (the Sibling step) with a reason: a generic block item.
      wait_for('Review and Sibling steps') do
        rows = rendered_text(request('capture'))
        rows.any? { |r| r.first.match?(/\bSibling\b/) } && rows.any? { |r| r.first.match?(/\bReview\b/) }
      end
      cli(identity('m1'),'block','c1','Wait for c4 to land')
      same_row = ->(rows, anchor) { rows.select { |_, _, _, _, y| (y - anchor[4]).abs < 6 }.map(&:first).join(' ') }
      shot = wait_for('step, task, pending list and rail show the block item') do
        shot = request('capture')
        rows = rendered_text(shot)
        sibling = rows.find { |text, *_| text.match?(/\bSibling\b/) && !text.include?('/') }
        task = rows.find { |text, *_| text.match?(/\Anavigation\b/i) }
        next unless sibling && task
        # Vision reads the small amber id as c1 or cl.
        shot if same_row.(rows, sibling).match?(/c[1l]/i) && same_row.(rows, task).match?(/c[1l]/i) &&
                rows.any? { |text, *_| text.match?(/Blocked\s+c1/) } && rows.any? { |text, *_| text.strip == 'Continue' } &&
                rows.any? { |text, *_| text.match?(/Blocked 1/) }
      end
      FileUtils.cp(shot, File.join(images,'attention-blocks.png')) if images
      # Hovering the held step's marker names the item and its reason.
      rows = rendered_text(shot)
      sibling = rows.find { |text, *_| text.match?(/\bSibling\b/) && !text.include?('/') }
      right = rows.select { |_, _, _, _, y| (y - sibling[4]).abs < 6 }.map { |row| row[2] }.max
      request("pointer:#{right - 14},#{sibling[4]}")
      wait_for('the marker tooltip names the held change and its reason') do
        hover = request('capture')
        texts = rendered_text(hover).map(&:first)
        if texts.any? { |text| text.include?('Wait for c4') }
          FileUtils.cp(hover, File.join(images,'attention-hover.png')) if images
          true
        end
      end
      request('pointer:500,325')
      button = rendered_text(request('capture')).find { |r| r.first.strip == 'Continue' } or abort 'missing Continue'
      click(button[3], button[4])
      wait_for('[Continue] released the hold') { JSON.parse(File.read(store)).dig('workspaces',0,'nmk','changes','c1','blocks').to_a.empty? }
      wait_for('the rail no longer counts it') { rendered_text(request('capture')).none? { |text, *_| text.match?(/Blocked 1/) } }
      puts 'PASS GUI block item on its step, task, pending list and rail; Continue releases it'
      next
    end
    initial = wait_for('NMK graph') do
      shot = request('capture')
      # A pending list (e.g. a held landing) takes the manager tabs' place.
      lower = nodes(shot,'m').size == 2 || rendered_text(shot).any? { |r| r.first.match?(/Awaiting reply|\AContinue/) }
      shot if nodes(shot,'n').size.positive? && lower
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
      # The field is a text input left empty (placeholder: the inherited 3); type the new limit.
      request("double-click:#{label[2] + 30},#{label[4]}")
      request('text:2')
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
          next true if rows.any? { |row| row[1] < 515 && row.first.downcase.include?(title.downcase) }
          parent = rows.find { |row| row[1] < 515 && row.first.downcase.include?(previous) }
          if parent
            request("double-click:#{181 + depth * 12},#{parent[4]}")
            request('pointer:500,325')
          end
          false
        end
      end
      review = wait_for('Step row') { rendered_text(request('capture')).find { |row| row[1] < 515 && row.first.match?(/Review/i) } }
      if recheck
        labels = rendered_text(request('capture'))
        rows = %w[desktop navigation Review Sibling].map { |title| labels.find { |r| r[1] < 515 && r.first.match?(/\b#{title}\b/i) } || abort("missing #{title}") }
        # A Task N has its own busy signal even with both children idle.
        task_n = 'n-root-r001-p001-t001'
        click(rows[1][1] + 71, rows[1][4]) # the >_ after "navigation" opens the Task N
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
        # list sits in the lower-left region, below the canvas read so far.
        @ocr_flags = ['160:490']
        button = wait_for('[Continue] on the held landing') do
          rendered_text(request('capture')).find { |r| r.first.match?(/\AContinue/) }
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
        # Read the entire trailing badge (right of the Step title) in a single OCR region.
        @ocr_flags = ['300']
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
          labels.find { |r| r[1] < 515 && r[0].match?(/\b#{title}\b/i) } or abort "missing #{title}"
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
        File.unlink(controls[1] + '.hold-before-ready')
        check.call('idle-again', [false, false, false, false])
        puts 'PASS GUI moving Step titles, sibling isolation and Task/Project activity'
        next
      end
      if step_starts
        task = rendered_text(request('capture')).find { |row| row[1] < 515 && row.first.match?(/navigation/i) } or abort 'missing Task'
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
      # Read only the Markdown pane: full-window recognition misses its monospace body.
      @ocr_flags = ['520']
      body = wait_for('editable Step body') { rendered_text(request('capture')).find { |row| row[1] > 515 && row.first.include?('Editable body') } }
      edit = rendered_text(request('capture')).find { |row| row[1] > 515 && row.first == 'Edit' }
      click(edit[3],edit[4]) if edit
      click(body[3],body[4])
      request('key:Home')
      request('key:Delete')
      save = rendered_text(request('capture')).find { |row| row[1] > 515 && row.first.include?('Save') } or abort 'missing Save'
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
      # The menu opens below the manager tab; read only that region.
      @ocr_flags = ["#{x - 10}:#{y}"]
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
      # Read the manager tabs and worker cards in the lower-left region only.
      @ocr_flags = ['160:490']
      frame = wait_for('M1 displays its own worker') do
        image = request('capture')
        labels = rendered_text(image).map(&:first)
        image if labels.include?('K1') && !labels.include?('K2')
      end
      abort 'worker name is duplicated' unless rendered_text(frame).map(&:first).join(' ').scan('Keyboard smoke').size == 1
      FileUtils.cp(frame,File.join(images,'actual-gui-tabs.png')) if images
      if ARGV[2] == 'cards'
        puts 'PASS worker card title appears once in the native GUI'
        next
      end
      x2, y2 = nodes(frame,'m').last
      frame = wait_for('M2 displays its own worker') do
        request("click:#{x2},#{y2}")
        image = request('capture')
        labels = rendered_text(image).map(&:first)
        image if labels.include?('K2') && !labels.include?('K1')
      end
      FileUtils.cp(frame,File.join(images,'actual-gui-m2.png')) if images
      abort 'selecting a manager tab started a K' if %w[k1 k2].any? { |id| !provider_events(id,'pids').empty? }
      @ocr_flags = []
      settings = rendered_text(request('capture')).find { |r| r.first.include?('NMK Settings') } or abort 'missing settings entry'
      request("double-click:#{settings[3]},#{settings[4]}")
      frame = wait_for('visible GUI role defaults') do
        image = request('capture')
        labels = rendered_text(image).map(&:first).join(' ')
        image if labels.include?('Shared Codex provider') && labels.include?('Codex') && labels.match?(/claude/i)
      end
      FileUtils.cp(frame,File.join(images,'actual-gui-settings.png')) if images
      puts 'PASS native GUI manager tabs list their own workers; role settings render'
      next
    end

    # A Task N starts only when its row is opened; each node gets its own native session.
    task = 'n-root-r001-p001-t001'
    navigation = lambda do
      wait_for('navigation Task row') do
        rendered_text(request('capture')).find { |r| r[1].between?(153, 515) && r[4] < 480 && r.first.match?(/\Anavigation\b/i) }
      end
    end
    row = navigation.call
    click(row[1] + 71, row[4]) # the >_ after "navigation" opens the Task N
    identity(task)
    first_sessions = [*managers, task].to_h do |id|
      session = JSON.parse(wait_for("first session of #{id}") { provider_events(id,'sessions').first })
      abort "unexpected resume for #{id}" if session.fetch('resumed')
      [id, session.fetch('thread')]
    end
    abort 'two nodes shared a native thread' unless first_sessions.values.uniq.size == first_sessions.size
    # Switching workspace or mode neither repeats reconciliation nor restarts an agent.
    before_nav = managers.map { |id| provider_events(id,'messages').size }
    wait_for('other workspace') { nodes(click(68, 92),'m').empty? }
    wait_for('original workspace') { nodes(click(68, 69),'m').size == 2 }
    click(74, 844)
    wait_for('legacy Agents mode') { nodes(request('capture'),'m').empty? }
    click(74, 844)
    graph = wait_for('restored NMK mode') { shot = request('capture'); shot if nodes(shot,'m').size == 2 }
    FileUtils.cp(graph,File.join(images,'graph.png')) if images
    abort 'workspace/mode switch duplicated reconciliation' unless before_nav == managers.map { |id| provider_events(id,'messages').size }
    pids = Dir[File.join(@log,'*.pids')].map { |f| [f, File.read(f)] }.to_h
    abort 'mode switch restarted agents' unless pids.size == 3 && pids.values.all? { |v| v.lines.size == 1 }
    # A restart resumes the managers at once and the Task N only when it is opened again.
    before_restart = managers.map { |id| provider_events(id,'messages').size }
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
    abort 'eager restart of the Task N' unless provider_events(task,'pids').size == 1
    row = navigation.call
    click(row[1] + 71, row[4])
    wait_for('reopened Task N') { provider_events(task,'pids').size == 2 }
    reopened = request('capture')
    FileUtils.cp(reopened,File.join(images,'reopened.png')) if images
    [*managers, task].each do |id|
      session = JSON.parse(wait_for("resumed session of #{id}") { provider_events(id,'sessions')[1] })
      abort "lost native session for #{id}" unless session.fetch('resumed') && session.fetch('thread') == first_sessions.fetch(id)
    end

    puts 'PASS native NMK graph, lazy N start, workspace and mode switch, restart resumes sessions'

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
