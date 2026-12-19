#!/bin/sh
# Drive the terminal NMK UI on a private tmux PTY. Example: tui_nmk.sh target/debug/gsdv /tmp/tui-screens.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them), one gsdv scene each, run
# one after the other: native-ptys (the default scene), reply-panel (the scene the old
# GSDV_TUI_E2E_SCENE=replies selects; that variable still works as an alias).
set -eu
. "$(dirname "$0")/../fixtures/e2e_cases.sh"
if [ -z "${E2E_ONLY:-}" ] && [ "${GSDV_TUI_E2E_SCENE:-}" = replies ]; then
  E2E_ONLY=reply-panel
fi
e2e_cases \
  native-ptys 'graph and node menus, Codex and Claude native PTYs in the canvas, slash menus, right-click, local replies, draft restore, provider settings' \
  reply-panel 'lower-left question list (only the N questions), full-height native terminal, typed-text restore, manager restoration'
# The parent runs each selected scene in its own process (each scene ends with exit).
if [ -z "${TUI_NMK_SCENE:-}" ]; then
  failed=
  for case in native-ptys reply-panel; do
    e2e_case "$case" || continue
    echo "== $case"
    TUI_NMK_SCENE=$case sh "$0" "$@" || failed="$failed $case"
  done
  [ -z "$failed" ] || { echo "FAIL tui_nmk:$failed"; exit 1; }
  exit 0
fi
[ "$TUI_NMK_SCENE" = reply-panel ] && GSDV_TUI_E2E_SCENE=replies || GSDV_TUI_E2E_SCENE=
export GSDV_TUI_E2E_SCENE
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'json'
require 'open3'
require File.expand_path('tests/e2e/fixtures/nmk_why.rb')
require 'shellwords'
require 'timeout'
require File.expand_path('tests/e2e/fixtures/tmux_capture.rb')
require File.expand_path('tests/e2e/fixtures/e2e_cleanup.rb')
require 'digest'

# Run only against the isolated tmux server. Example: capture-pane -> visible terminal cells.
def tmux(*args)
  out, err, status=Open3.capture3('tmux', *@server, *args)
  raise "tmux #{args.first}: #{err}" unless status.success?
  out
end

# Match visible PTY content. Example: a completed provider turn -> a visible assistant reply.
def until_true(label, seconds = 30)
  Timeout.timeout(seconds) { loop { result=yield; return result if result; sleep 0.08 } }
rescue Timeout::Error
  abort "#{label}\n#{screen}"
end

# Verify rendered content after a key or delivery, e.g. Right -> the child's name.
def shown(text)
  until_true("missing #{text}") { frame=screen; frame if frame.include?(text) }
end

# Send a keyboard event through the terminal, e.g. F8 switches between agents and NMK.
def key(name)
  tmux('send-keys','-t',@pane,name)
end

# Read the active fixture store without exposing its terminal capabilities.
def registry
  JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
end

# Record a decision or review under the real source terminal's identity; it takes effect at once.
# Example: accept c1 round 1 -> the review is accepted in the ledger.
# The scope file holds the last launched generation's token: while a relaunch of the N is in
# flight it still names the ended one, which gsdv refuses; read it again until the new one lands.
def reply(*args)
  err = nil
  until_true("#{args.join(' ')}: #{err}") do
    scope = until_true('source N did not start') do
      path = File.join(@tmp, 'reply-scope')
      lines = File.readlines(path, chomp:true) if File.exist?(path)
      lines if lines&.size == 3
    end
    endpoint, workspace, token = scope
    env = {'GSDV_HOOK_ENDPOINT'=>endpoint, 'GSDV_WORKSPACE_DIR'=>workspace,
      'GSDV_AGENT_ID'=>@reply_node, 'GSDV_NMK_TOKEN'=>token}
    out, err, status = Open3.capture3(env, @binary, 'nmk', *NmkWhy.args(args))
    abort "#{args.join(' ')}: #{err}" unless status.success? || err.include?('Invalid agent capability')
    JSON.parse(out) if status.success?
  end
end

# The reply tab of the only N with questions for the user: its title is the intent's N, then
# the count.
# Example: "N · search        5│…".
REPLY_TAB = /(?:\A|[\s│])N · search\s+\d+│/

# Wait for the reply tab and click its title. Example: click_reply -> opens the source N.
def click_reply
  frame = until_true('missing the N · search reply tab') { text = screen; text if text.lines.any? { |row| row.match?(REPLY_TAB) } }
  line, y = frame.lines.each_with_index.find { |row, _| row.match?(REPLY_TAB) }
  x = line.index('N · search') + 3
  tmux('send-keys','-l','-t',@pane,"\e[<0;#{x};#{y+1}M\e[<0;#{x};#{y+1}m")
end

# Drive the lower panel and verify questions stay attached to the same native session.
def verify_reply_panel
  first = until_true('missing the N · search reply tab') { text = screen; text if text.lines.any? { |row| row.match?(REPLY_TAB) } }
  split = first.lines.index { |row| row.match?(/─{20,}│/) }
  tab = first.lines.index { |row| row.match?(REPLY_TAB) }
  abort 'reply list must occupy the lower left half' unless split && tab > split && (split - first.lines.length / 2).abs <= 2 && first.lines[split].count('─') < 70
  abort 'reply source started before the tab was opened' if registry.dig('sessions', @reply_node)
  until_true('fixture managers did not initialize their provider store') do
    path = File.join(@tmp, 'manager-recoveries')
    File.file?(path) && (%w[m1] - File.readlines(path,chomp:true)).empty?
  end
  # O-27: the reply area takes only the rows it needs; the M tab and K cards stay reachable below it.
  until_true('pending list must keep the managers reachable') { screen.include?('K1 Verify 1') }
  # Both edges of the five-cell document button must open the root Markdown.
  scope = '[ ▤ ] >_'
  line, y = shown(scope).lines.each_with_index.find { |row, _| row.include?(scope) }
  [0, 4].each do |offset|
    click('desktop')
    shown('Desktop')
    x = line.index(scope) + offset + 1
    tmux('send-keys','-l','-t',@pane,"\e[<0;#{x};#{y+1}M\e[<0;#{x};#{y+1}m")
    shown('Requirements')
  end
  click_reply
  shown('Question Keep the search order?')
  shown('N · search  ·  codex')
  n_session = until_true('source N did not register') { registry.dig('sessions', @reply_node, 'codex') }
  abort 'reply opened a second viewer' if screen.include?('M1  ·  codex')
  capture('tui-replies-open')
  bottom = tmux('display-message','-p','-t',@pane,'#{pane_height}').to_i
  tmux('send-keys','-l','-t',@pane,"\e[<2;2;#{bottom}M\e[<2;2;#{bottom}m")
  palette = shown('Quick actions')
  abort 'single-workspace NMK offered the hidden rail' if palette.match?(/(?:Collapse|Expand) sidebar/)
  abort 'the active NMK terminal has no close action' unless palette.lines.any? { |row| row.match?(/\bClose\b/) && !row.include?('F7') }
  key('Escape')
  until_true('return to the NMK reply terminal') { !screen.include?('Quick actions') }

  tmux('send-keys','-l','-t',@pane,'Check local workspace before deciding')
  shown('Check local workspace before deciding')
  sleep 0.5
  key('Enter')
  shown('Workspace verified locally.')
  abort 'discussion advanced the question' unless screen.include?('Question Keep the search order?')
  abort 'discussion wrote an answer' if registry.dig('decisions','d9','answer')

  tmux('send-keys','-l','-t',@pane,'Draft survives closing the reply')
  shown('Draft survives closing the reply')
  key('F7')
  until_true('closing the terminal must keep the reply tab') do
    frame = screen
    frame.lines.any? { |row| row.match?(REPLY_TAB) } && !frame.include?('Draft survives closing the reply')
  end
  click_reply
  shown('Draft survives closing the reply')
  key('C-u')
  reply('answer','d9','Keep the original sort order.')
  second = shown('Question Remember the query?')
  abort 'first reply did not decrement the tab' unless second.lines.any? { |row| row.match?(/(?:\A|[\s│])N · search\s+2│/) }
  abort 'source N was restarted between decisions' unless registry.dig('sessions',@reply_node,'codex') == n_session
  reply('answer','d10','Remember the last query.')
  shown('Question Use a shortcut?')
  capture('tui-replies-next')
  reply('answer','d11','Use the existing shortcut.')
  # Deliveries are the N's, not the user's: they never show in the reply list; the N accepts
  # and returns them by itself, at once.
  abort 'a delivery reached the reply list' if screen.lines.any? { |row| row.split('│').first.to_s.include?('Search is ready') }
  reply('accept','c1','1')
  abort 'source N was restarted before review' unless registry.dig('sessions',@reply_node,'codex') == n_session
  reply('return','c3','1','Keep focus after returning.')
  # O-41: the last answer only empties the question list; the answered N keeps its terminal until F7.
  until_true('the last answer should empty the question list and keep the N terminal') do
    frame = screen
    frame.include?('No questions for you') && !frame.lines.any? { |row| row.match?(REPLY_TAB) } &&
      frame.include?('K1 Verify 1') && frame.include?('N · search  ·  codex')
  end
  abort 'typing paused after the last item was answered' if screen.include?('Typing is paused')
  # The store writer persists the ledger after the screen updates; wait for the written outcomes.
  until_true('decisions and review outcomes were not recorded') do
    ledger = registry
    returned = ledger.dig('changes','c3','reviews',0,'status')
    %w[d9 d10 d11].all? { |id| ledger.dig('decisions',id,'answer') } &&
      ledger.dig('changes','c1','reviews',0,'status') == 'accepted' &&
      returned.is_a?(Hash) && returned.dig('returned','feedback') == 'Keep focus after returning.'
  end
  key('F7')
  until_true('F7 should close the answered N and restore the full-height workspace') do
    frame = screen
    frame.include?('K1 Verify 1') && !frame.include?('N · search  ·  codex')
  end
end

# Open role defaults from the visible settings entry.
def open_models
  click('NMK Settings')
  shown('Shared Codex provider')
end

# Focus the global provider value, e.g. "next" also occurs in the settings heading.
def click_global_provider(value)
  line, y = shown('Agent / Provider').lines.each_with_index.find { |row, _| row.include?('Agent / Provider') }
  x = line.index(value, line.index('Agent / Provider') + 'Agent / Provider'.length) + 1
  tmux('send-keys','-l','-t',@pane,"\e[<0;#{x};#{y+1}M\e[<0;#{x};#{y+1}m")
end

# Click the effort cell under its column heading, e.g. M selects the second role row.
def click_role_effort(role)
  lines = shown('Shared Codex provider').lines
  header = lines.index { |line| line.match?(/Agent\s+Model\s+Effort\s+Provider/) }
  x = lines.fetch(header).index('Effort') + 1
  y = header + %w[N M K].index(role) + 2
  tmux('send-keys', '-l', '-t', @pane, "\e[<0;#{x};#{y}M\e[<0;#{x};#{y}m")
end

# Type one Agent's provider through its right-click menu: Set model provider -> Other... (free text).
def open_model_provider(label)
  line, y = shown(label).lines.each_with_index.find { |row, _| row.include?(label) }
  x = line.index(label) + 2
  tmux('send-keys','-l','-t',@pane,"\e[<2;#{x};#{y+1}M\e[<2;#{x};#{y+1}m")
  shown('Set model provider')
  click('Set model provider')
  shown('Other...')
  click('Other...')
  shown('Value')
end

# Read the native CLI descendants of the test pane without including the shared daemon.
def codex_children
  root=tmux('display-message','-p','-t',@pane,'#{pane_pid}').to_i
  rows=IO.popen(%w[ps -axww -o pid=,ppid=,command=], &:read).lines.map { |line| line.strip.split(/\s+/,3) }
  descendants=[root]
  loop do
    children=rows.filter_map { |pid,parent,_| pid.to_i if descendants.include?(parent.to_i) } - descendants
    break if children.empty?
    descendants.concat(children)
  end
  rows.filter_map do |pid,_,command|
    pid.to_i if descendants.include?(pid.to_i) && File.basename(command.split.first) == 'codex' &&
      command.include?('--no-daemon') && command.include?(@workspace)
  end
end

# Click the center of a visible English action, using terminal columns and SGR mouse coordinates.
def click(label)
  line,y=shown(label).lines.each_with_index.find { |row,_| row.include?(label) }
  x=line.index(label)+label.length/2+1
  tmux('send-keys','-l','-t',@pane,"\e[<0;#{x};#{y+1}M\e[<0;#{x};#{y+1}m")
end

# Pair each visible character with its foreground SGR. Example: "\e[38;2;1;2;3mKe" -> [["38;2;1;2;3","K"],["38;2;1;2;3","e"]].
def styled_cells(line)
  fg = nil
  line.scan(/\e\[([0-9;]*)m|([^\e])/).filter_map do |code, char|
    next [fg, char] if char
    color = code[/(?:^|;)(38;(?:2;\d+;\d+;\d+|5;\d+))/, 1]
    reset = code.empty? || code.split(';').any? { |part| part == '0' || part == '39' }
    fg = color || (reset ? nil : fg)
    nil
  end
end

# Time a busy N's animations while its terminal is open: the first letter of the tree title
# `title` (shimmer phase) and the spinner glyph in the header of the N `agent`. Returns seconds
# per step. Example: busy_animation_periods('Keyboard', 1.6, 'N · nav') -> [0.1, 0.25].
def busy_animation_periods(title, seconds, agent = title)
  header = /([◐◓◑◒]) #{Regexp.escape(agent)}  ·/
  until_true("the busy #{agent} header never showed a spinner") { screen[header] }
  steps = { shimmer: [], spinner: [] }
  clock = -> { Process.clock_gettime(Process::CLOCK_MONOTONIC) }
  deadline = clock.call + seconds
  while (now = clock.call) < deadline
    rows = screen(@pane, '-e').lines
    plain = rows.map { |row| row.gsub(/\e\[[0-9;]*m/, '') }
    glyph = plain.join[header, 1]
    # The tree column is left of the first divider; the header repeats the name to its right.
    index = plain.index { |row| row.split('│').first.to_s.include?(title) }
    color = if index
      cells = styled_cells(rows[index])
      cells[cells.map(&:last).join.index(title)]&.first
    end
    { shimmer: color, spinner: glyph }.each do |name, value|
      steps[name] << [now, value] if value && steps[name].last&.last != value
    end
  end
  # Average the gaps between observed changes; the first sample is a start, not a change.
  steps.values_at(:shimmer, :spinner).map do |list|
    list.size > 2 ? (list.last[0] - list[1][0]) / (list.size - 2) : Float::INFINITY
  end
end

# Use raw colored terminal cells for a gallery capture. Example: a review card -> a PNG of the PTY.
def capture(name)
  return unless @images
  FileUtils.mkdir_p(@images)
  ansi=screen(@pane, '-e').lines.map(&:chomp).join("\r\n")
  cast=File.join(@tmp,name+'.cast')
  gif=File.join(@tmp,name+'.gif')
  width,height=tmux('display-message','-p','-t',@pane,'#{pane_width} #{pane_height}').split.map(&:to_i)
  File.write(cast,[{version:2,width:width,height:height}.to_json,[0.1,'o',ansi].to_json].join("\n")+"\n")
  font_dir = ENV['GSDV_TUI_CAPTURE_FONT_DIR']
  fonts = font_dir ? ['--font-dir',font_dir] : []
  raise 'terminal frame render failed' unless system('agg','-q',*fonts,'--font-family','DejaVuSansM Nerd Font Mono,DejaVu Sans Mono,Menlo,Hiragino Sans GB','--font-size','14','--last-frame-duration','0.1',cast,gif) &&
    system('magick',gif+'[-1]',File.join(@images,name+'.png'))
end

# Start with an allowlist so the local provider fixture and isolated store are the only data sources.
def start_tui
  env=['env','-i',"HOME=#{@tmp}/home","PATH=#{@tmp}/bin:#{ENV.fetch('PATH')}","TMPDIR=#{@tmp}",
       "GSDV_STORE_PATH=#{@store}","CODEX_HOME=#{@tmp}/codex","CLAUDE_CONFIG_DIR=#{@tmp}/claude",
       "ANTHROPIC_BASE_URL=#{@url}",'ANTHROPIC_API_KEY=local-test-only',
       'CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1','DISABLE_AUTOUPDATER=1','LANG=en_US.UTF-8','TERM=xterm-256color']
  command=Shellwords.join([*env,@binary,'tui','--fps','60','--agent=codex','--coder-arg=-c',
    '--coder-arg=model_provider="fixture"'])
  if @external
    tmux('respawn-pane','-k','-t',@pane,'-c',@workspace,"exec #{command}")
  else
    tmux('new-session','-d','-x','160','-y','52','-c',@workspace,'-s','nmk',"exec #{command}")
  end
end

binary=File.realpath(ARGV.fetch(0) { IO.popen(['tests/e2e/fixtures/gsdv_binary.sh'], &:read).strip })
@images=File.expand_path(ARGV[1]) if ARGV[1]
@external=ENV['GSDV_TUI_E2E_PANE']
@socket=@external ? nil : "gsdv-nmk-#{Process.pid}"
@server=@external ? [] : ['-L',@socket]
@pane=@external || 'nmk:0.0'
abort 'external target must be an explicitly allocated %pane id' if @external && !@pane.match?(/\A%\d+\z/)
dir=Dir.mktmpdir('tui-nmk','/tmp')
begin
  @tmp=File.realpath(dir)
  @workspace=File.join(@tmp,'workspace')
  project=File.join(@workspace,'gsdv-spec','ps','p001.desktop')
  @log=File.join(@tmp,'providers')
  @store=File.join(@tmp,'store.json')
  @binary=File.join(@tmp,'gsdv')
  FileUtils.mkdir_p([project,@log,@tmp+'/home',@tmp+'/bin'],mode:0700)
  codex, _, found = Open3.capture3('which', 'codex')
  abort 'Codex CLI is required' unless found.success?
  slow_resume = Shellwords.escape(File.join(@tmp, 'delay-manager-resume'))
  # One N per intent: the search task's `意图：search` makes n-i-search the N of its step.
  @reply_node = 'n-i-search'
  @failed = []
  reply_scope = Shellwords.escape(File.join(@tmp, 'reply-scope'))
  # The node named in this file runs its startup `nmk connect` turn through a shim that keeps
  # that turn running until the test deletes the file (startup-turn-running marks the wait).
  @startup_hold = File.join(@tmp, 'hold-startup-turn')
  startup_hold = Shellwords.escape(@startup_hold)
  File.write(@tmp+'/bin/codex', <<~SH)
    #!/bin/sh
    if [ "${GSDV_AGENT_ID:-}" = #{@reply_node} ] && [ -n "${GSDV_NMK_TOKEN:-}" ]; then
      umask 077
      printf '%s\\n' "$GSDV_HOOK_ENDPOINT" "$GSDV_WORKSPACE_DIR" "$GSDV_NMK_TOKEN" > #{reply_scope}
    fi
    if [ "${GSDV_AGENT_ID:-}" = m1 ] && [ -f #{slow_resume} ]; then
      for argument do
        if [ "$argument" = resume ]; then
          rm #{slow_resume}
          sleep 17
          break
        fi
      done
    fi
    if [ -f #{startup_hold} ] && [ "${GSDV_AGENT_ID:-}" = "$(cat #{startup_hold})" ]; then
      GSDV_REAL_BIN=$GSDV_BIN GSDV_BIN=#{Shellwords.escape(@tmp+'/bin/hold-startup-turn')}
      export GSDV_REAL_BIN GSDV_BIN
    fi
    exec #{Shellwords.escape(codex.strip)} "$@"
  SH
  File.chmod(0700, @tmp+'/bin/codex')
  File.write(@tmp+'/bin/hold-startup-turn', <<~SH)
    #!/bin/sh
    "$GSDV_REAL_BIN" "$@" || exit
    if [ "$1 $2" = 'nmk connect' ]; then
      : > #{Shellwords.escape(@tmp+'/startup-turn-running')}
      while [ -f #{startup_hold} ]; do sleep 0.05; done
      rm #{Shellwords.escape(@tmp+'/startup-turn-running')}
    fi
  SH
  File.chmod(0700, @tmp+'/bin/hold-startup-turn')
  FileUtils.cp(binary,@binary)
  if RUBY_PLATFORM.include?('darwin')
    abort 'cannot sign private executable' unless system('codesign','--force','--sign','-',@binary)
  end
  FileUtils.mkdir_p([@tmp+'/codex',@tmp+'/claude'])
  ruby=ENV.fetch('RUBY','/usr/bin/ruby')
  api=Process.spawn(ruby,File.expand_path('tests/e2e/fixtures/nmk_loopback.rb'),@tmp,
    out:@tmp+'/api.log',err:[:child,:out],pgroup:true)
  @url="http://127.0.0.1:#{Timeout.timeout(12) { sleep 0.05 until File.size?(@tmp+'/port'); File.read(@tmp+'/port') }}"
  # The native TUI otherwise fetches the latest release and, once a newer one exists, opens a
  # blocking "Update available" prompt on its next launch, so the node never starts its session.
  File.write(@tmp+'/codex/config.toml',<<~TOML)
    check_for_update_on_startup = false
    model = "gpt-5.4"
    model_provider = "fixture"
    [projects.#{@workspace.to_json}]
    trust_level = "trusted"
    [model_providers.fixture]
    name = "fixture"
    base_url = "#{@url}/v1"
    wire_api = "responses"
    supports_websockets = false
    [model_providers.next]
    name = "next"
    base_url = "#{@url}/next/v1"
    wire_api = "responses"
    supports_websockets = false
  TOML
  # Initialize the private provider store before several native processes open it concurrently.
  provider_env = {'HOME'=>@tmp+'/home', 'CODEX_HOME'=>@tmp+'/codex'}
  _, warm_error, warmed = Open3.capture3(provider_env, codex.strip, 'exec', '--skip-git-repo-check',
    'Initialize the isolated fixture session.', chdir:@workspace)
  abort "failed to initialize the isolated Codex store: #{warm_error}" unless warmed.success?
  File.write(@tmp+'/claude/.claude.json',{hasCompletedOnboarding:true,theme:'dark',
    customApiKeyResponses:{approved:['local-test-only']},
    projects:{@workspace=>{hasTrustDialogAccepted:true}}}.to_json)
  reply_panel = ENV['GSDV_TUI_E2E_SCENE'] == 'replies'
  # The replies scene assigns K5 to c2. Without an origin, root.md must name the default branch
  # (2d318b9f), otherwise K5's work is blocked and that block joins the N's reply tab. The default
  # scene declares none: without a spec branch the workflow is read from the repository directory,
  # so its uncommitted "Live step" edit shows (with one it is read from the branch's commits).
  root_md = reply_panel ? "# Requirements\n\n目标分支：main\n" : "# Requirements\n"
  File.write(@workspace+'/gsdv-spec/r001.root.md',root_md)
  File.write(project+'/root.md',"# Desktop\n")
  File.write(project+'/t001.task-navigation.md',"# Navigation\n\n意图：nav\n\n## [x]aaaaaa Keyboard\n")
  File.write(project+'/t002.task-search.md',"# Search\n\n意图：search\n\n## [ ]bbbbbb Search project\n")
  # A runnable NMK workspace needs a committed branch and a local commit identity.
  [%w[init -q -b main], %w[config user.name NMK-Fixture], %w[config user.email nmk@example.test],
   %w[add -A], %w[commit -qm base]].each do |args|
    abort "fixture git #{args.first} failed" unless system('git', '-C', @workspace, *args)
  end
  workers=(1..5).to_h { |number| ["k#{number}", {manager:'m1', label:"Verify #{number}"}] }
  changes={c1:{source_n:'n-root-r001-p001-t002-bbbbbb',manager:'m1',kind:'development',
    text:'Verify project search',workers:[],results:{},
    reviews:[{round:1,summary:'Search is ready for acceptance',results:{},status:'pending'}]}}
  decisions={}
  if reply_panel
    changes[:c2]={source_n:@reply_node,node:'n-root-r001-p001-t002-bbbbbb',manager:'m1',kind:'development',text:'Search settings',workers:['k5'],results:{},reviews:[]}
    changes[:c3]={source_n:@reply_node,node:'n-root-r001-p001-t002-bbbbbb',manager:'m1',kind:'development',text:'Search keyboard navigation',workers:[],results:{},
      reviews:[{round:1,summary:'Search keyboard navigation',results:{},status:'pending'}]}
    decisions={d9:'Keep the search order?',d10:'Remember the query?',d11:'Use a shortcut?'}.transform_values do |question|
      # Questions the N asks the user (`ask-user`): the only items of the reply list.
    {source_n:@reply_node,manager:'',change_id:'',kind:'user',question:question}
    end
  else
    # M starts on demand (dfc16a9): c1 only waits for its N, so M1 needs a change of its own.
    changes[:c4]={source_n:'n-root-r001-p001-t002-bbbbbb',manager:'m1',kind:'development',
      text:'Search filters',workers:[],results:{},reviews:[]}
  end
  File.write(@store,{active:0,language:'english',runtime_settings:{remote_server_enabled:false},workspaces:[{path:@workspace,agent_kind:'codex',nmk:{managers:{m1:'M1'},workers:workers,changes:changes,decisions:decisions}}]}.to_json)
  begin
    start_tui
    shown('[Ctrl+Q]')
    key('F8')
    graph=shown('Task')
    abort 'the worker name renders twice' if graph.scan('Verify 1').size > 1
    abort 'management shortcuts still in graph header' if graph.include?('[m] New scheduler') || graph.include?('[a] Assign')
    if reply_panel
      verify_reply_panel
      puts 'PASS lower-left questions, full-height native terminal, typed-text restore and manager restoration'
      exit
    end
    click('[…]')
    menu = shown('NMK Settings')
    abort 'one M per workspace: the canvas still offers New scheduler' if menu.include?('New scheduler')
    capture('tui-graph-menu')
    key('Escape')
    root_line,root_y=shown('[ ▤ ]').lines.each_with_index.find { |line,_| line.include?('[ ▤ ]') }
    root_x=root_line.index('[ ▤ ]')+3
    tmux('send-keys','-l','-t',@pane,"\e[<2;#{root_x};#{root_y+1}M\e[<2;#{root_x};#{root_y+1}m")
    node_menu = shown('Quick actions')
    abort 'one M per workspace: the node still offers Assign scheduler' if node_menu.include?('Assign scheduler')
    capture('tui-node-menu')
    key('Escape')

    key('Home')
    key('Right')
    shown('desktop')
    key('Right')
    shown('navigation')
    # A pending delivery is the N's inbox: no review badge on the closed search task.
    sleep 0.5
    abort 'the closed search task shows a review badge' if screen.lines.any? { |row| row.split('│').first&.match?(/search.*↺/) }
    key('Right')
    shown('Keyboard')
    # A step saved outside gsdv (an editor in another window) while NMK stays open. gsdv does not
    # watch or poll files: it looks at the next explicit moment, here the terminal regaining
    # focus (FocusIn, CSI I) when the user comes back.
    navigation = project+'/t001.task-navigation.md'
    File.write(navigation+'.new', "# Navigation\n\n意图：nav\n\n## [x]aaaaaa Keyboard\n\n## [ ]cccccc Live step\n")
    File.rename(navigation+'.new', navigation)
    tmux('send-keys','-l','-t',@pane,"\e[I")
    shown('Live step')
    if !@external
      # The tree and reply list take 3/10 of the width, 28 to 45 cells; the Agent gets the rest.
      { 139 => 41, 220 => 45, 90 => 28 }.each do |columns, tree|
        tmux('resize-window','-t',@pane,'-x',columns.to_s,'-y','40')
        until_true("#{columns} columns must give the tree #{tree} cells") do
          screen.lines.any? { |row| row.start_with?('Task') && row.index('│') == tree }
        end
        capture("tui-columns-#{columns}")
      end
      tmux('resize-window','-t',@pane,'-x','139','-y','40')
    end
    capture('tui-graph')
    key('Enter')
    shown('Ask Codex to do anything')
    frame=shown('[F7 Back]')
    # O-27: the M tab and K cards stay in the lower-left column; the native terminal keeps every
    # row right of the column divider (title row to the footer) and no K card enters it.
    rows=frame.lines[0...-1]
    divider=rows.first.index('│')
    # The reply area's header 「Awaiting reply │ Progress │ Document changes」 (「│」 alone and 「Docs」
    # when narrow, 「Replies│Prog│Docs」 narrower still) holds separators of its own.
    columns=rows.map { |row| row.match?(/\A(Awaiting reply|Replies)/) ? row.sub(/(Awaiting reply|Replies)( \d+)?( │ |│)(Progress|Prog)(( │ |│)(Document changes|Docs)( \d+)?)?/) { |m| m.tr('│', ' ') } : row }
    abort "worker grid reduces native terminal space\n#{frame}" unless divider &&
      columns.all? { |row| row.index('│') == divider } &&
      rows.none? { |row| (card = row.index(/K\d+ Verify/)) && card > divider }
    capture('tui-columns-agent')
    # Three Codex sessions start together here (M1, the opened n-i-nav, n-i-search prepared for
    # its delivery): registration takes longer than one N alone.
    until_true('node startup did not register the manager and the idle requirement', 90) do
      sessions = JSON.parse(File.read(@store)).fetch('workspaces').first.dig('nmk','sessions') || {}
      managers = %w[m1].map { |node| sessions.dig(node,'codex') }
      requirement = sessions.find { |node,providers| node.start_with?('n-') && providers['codex'] }
      managers.all? && requirement && (managers + [requirement.last.fetch('codex')]).uniq.size == 2
    end
    until_true('startup recovery did not reach the native manager session') do
      path = File.join(@tmp, 'manager-recoveries')
      File.file?(path) && (%w[m1] - File.readlines(path,chomp:true)).empty?
    end
    tmux('send-keys','-l','-t',@pane,'Check local workspace animation')
    shown('Check local workspace animation')
    sleep 0.5
    key('Enter')
    # The title shimmer has its own 100 ms clock; the header spinner keeps its 250 ms pace. The
    # Keyboard row opened n-i-nav (one N per intent): its header names that N.
    shimmer, spinner = busy_animation_periods('Keyboard', 1.6, 'N · nav')
    unless (0.07..0.14).cover?(shimmer)
      @failed << 'title shimmer'
      seen = shimmer.finite? ? "every #{(shimmer*1000).round} ms" : 'never'
      puts "FAIL title shimmer steps #{seen}, want ~100 ms (the busy N's Keyboard row does not animate)"
    end
    abort "spinner steps every #{(spinner*1000).round} ms, want ~250" unless (0.2..0.32).cover?(spinner)
    puts "busy N: title shimmer #{shimmer.finite? ? (shimmer*1000).round : '-'} ms/phase, spinner #{(spinner*1000).round} ms/glyph"
    key('F7')
    # A busy node's title cycles its colors; read the Keyboard row with its SGR sequences.
    styled_row = lambda do
      screen(@pane, '-e').lines.find { |line| line.include?('K') && line.gsub(/\e\[[0-9;]*m/, '').include?('Keyboard') }
    end
    frames=[]
    animated = begin
      Timeout.timeout(30) { loop { row=styled_row.call; frames << row if row; break true if frames.uniq.size >= 2; sleep 0.08 } }
    rescue Timeout::Error
      false
    end
    unless animated
      @failed << 'graph animation'
      puts 'FAIL the hidden Codex turn did not animate the Keyboard row in the graph'
    end
    stable=[]
    until_true('turn completion did not stop the graph animation') do
      stable = (stable + [styled_row.call]).last(8)
      sleep 0.1
      stable.size == 8 && stable.uniq.size == 1
    end
    sessions_before=JSON.parse(File.read(@store)).fetch('workspaces').first.dig('nmk','sessions')
    pids_before=codex_children
    abort 'no native Codex processes were observed' if pids_before.empty?
    open_models
    key('Enter')
    shown('Keyboard')
    abort 'saving identical settings restarted the nodes' unless (pids_before - codex_children).empty?
    open_models
    defaults=screen
    # Global defaults, one row per role: Codex model and effort, then Claude model and effort.
    %w[N M].each do |role|
      abort "wrong #{role} defaults" unless defaults.lines.any? { |l| l.match?(/\b#{role}\s+gpt-6\.2-astra\s+xhigh\b.*claude-opus-5-5\s+high\b/) }
    end
    abort 'wrong K defaults' unless defaults.lines.any? { |l| l.match?(/\bK\s+gpt-6\.2-sol\s+high\b.*claude-opus-5-5\s+high\b/) }
    click_role_effort('M')
    shown('medium')
    key('Down')
    key('Enter')
    key('Enter')
    until_true('Codex M effort override was not saved') { registry.dig('models','roles',1,'codex','effort') == 'medium' }
    shown('Keyboard')
    open_models
    click_role_effort('M')
    shown('medium')
    key('Up')
    key('Enter')
    key('Enter')
    until_true('Codex M effort did not return to the default') { registry.dig('models','roles',1,'codex','effort').nil? }
    shown('Keyboard')
    # The inherited name can already be the new backend while the old generation still runs.
    open_models
    click_global_provider('fixture')
    tmux('send-keys','-l','-t',@pane,'next')
    key('Enter')
    until_true('next-launch default was not saved') { JSON.parse(File.read(@store)).dig('nmk_defaults','provider') == 'next' }
    # c1's delivery is the search N's inbox, not the user's: gsdv started that N for it, and
    # the N's accept takes effect at once.
    abort 'a delivery reached the reply list' if screen.lines.any? { |row| row.match?(REPLY_TAB) }
    until_true('gsdv did not start the search N for its inbox', 60) { registry.dig('sessions', @reply_node, 'codex') }
    # The settings changes above may have ended that N's process: the user opens it from the
    # tree (search task, then its step's `>_`) so its command has a live sender.
    click('search')
    line, y = shown('Search project >_').lines.each_with_index.find { |row, _| row.include?('Search project >_') }
    x = line.index('>_', line.index('Search project')) + 1
    tmux('send-keys','-l','-t',@pane,"\e[<0;#{x};#{y+1}M\e[<0;#{x};#{y+1}m")
    shown('N · search  ·  codex')
    reply('accept','c1','1')
    until_true('the accept did not take effect') { registry.dig('changes','c1','reviews',0,'status') == 'accepted' }
    key('F7')
    # Back to the Keyboard step, as the graph cursor was before (Home, then Right three times).
    click('navigation')
    key('Home')
    key('Right')
    shown('desktop')
    key('Right')
    shown('navigation')
    key('Right')
    shown('Keyboard')
    running_before_pin = codex_children
    open_model_provider('M1')
    key('Enter')
    shown('Keyboard')
    abort 'unchanged empty override pinned a provider' if registry.dig('agent_configs','m1','model_provider')
    abort 'unchanged empty override restarted M1' unless (running_before_pin - codex_children).empty?
    open_model_provider('M1')
    tmux('send-keys','-l','-t',@pane,'next')
    key('Enter')
    until_true('M1 provider was not persisted') do
      JSON.parse(File.read(@store)).fetch('workspaces').first.dig('nmk','agent_configs','m1','model_provider') == 'next'
    end
    until_true('M1 did not recover with its chosen provider and model', 90) do
      requests=File.readlines(File.join(@tmp,'launch-requests')).map { |line| JSON.parse(line) }
      requests.any? { |req| req['path']=='/next/v1/responses' && req['model']=='gpt-6.2-astra' &&
        req['effort']=='xhigh' && req['service_tier']=='priority' }
    end
    sessions_after=JSON.parse(File.read(@store)).fetch('workspaces').first.dig('nmk','sessions')
    abort 'M1 reused a session across model providers' if sessions_before.dig('m1','codex') == sessions_after.dig('m1','codex')
    old_manager = sessions_before.fetch('m1').fetch('codex')
    recovery_log = File.join(@tmp, 'manager-recoveries')
    recoveries = File.readlines(recovery_log, chomp:true).count('m1')
    # Its earlier provider session is offline. The native queue keeps this message until resume.
    queue_env = {'HOME'=>@tmp+'/home', 'CODEX_HOME'=>@tmp+'/codex'}
    _, queue_error, queued = Open3.capture3(queue_env, 'codex', 'queue', '--thread', old_manager,
      '--message', "[NMK message from k2]\nOutdated manager queue sentinel", chdir:@workspace)
    abort "cannot seed the old manager queue: #{queue_error}" unless queued.success?
    open_models
    click_global_provider('next')
    4.times { key('BSpace') }
    key('Enter')
    until_true('global provider did not clear') { JSON.parse(File.read(@store)).dig('nmk_defaults','provider') == '' }
    File.write(File.join(@tmp, 'delay-manager-resume'), '')
    open_model_provider('M1')
    4.times { key('BSpace') }
    key('Enter')
    until_true('switching back did not restore the original M1 session ID') do
      state=JSON.parse(File.read(@store)).fetch('workspaces').first.fetch('nmk')
      # The search N opened since then adds its own session; the earlier ones must be unchanged.
      # The reply N gsdv started at launch to prepare (its delivery was unread) was reopened by
      # the user under the `next` provider, so its current session is a `next` one.
      kept = sessions_before.keys - [@reply_node]
      !state.dig('agent_configs','m1','model_provider') && state.fetch('sessions').slice(*kept) == sessions_before.slice(*kept)
    end
    until_true('manager did not audit after a slow resume of its saved session', 55) do
      File.readlines(recovery_log, chomp:true).count('m1') > recoveries
    end
    abort 'stale input reached the manager before the audit' if File.exist?(File.join(@tmp,'stale-manager-message'))
    key('Enter')
    shown('Ask Codex to do anything')
    probe='Check local workspace after resume'

    tmux('send-keys','-l','-t',@pane,probe)
    shown(probe)
    sleep 0.5 # The native paste detector finishes its burst before accepting Enter.
    key('Enter')
    shown('Resumed workspace verified.')
    tmux('send-keys','-l','-t',@pane,'/')
    shown('/model')
    capture('tui-codex')
    key('Escape')
    key('C-u')
    tmux('send-keys','-l','-t',@pane,'Keep my draft')
    shown('Keep my draft')
    key('F7')
    until_true('terminal hidden') { !screen.include?('Keep my draft') }
    key('Enter')
    shown('Keep my draft')
    width,height=tmux('display-message','-p','-t',@pane,'#{pane_width} #{pane_height}').split.map(&:to_i)
    x=width-12
    frame = screen
    divider = frame.lines.index { |line| line.start_with?('─' * 100) }
    y = divider ? divider / 2 : height / 2
    tmux('send-keys','-l','-t',@pane,"\e[<2;#{x};#{y}M\e[<2;#{x};#{y}m")
    shown('Restart')
    capture('tui-agent-menu')
    click('Restart agent')
    click('Resume session')
    shown('Restart this Agent and resume its session?')
    node_id = 'n-i-nav'
    session_id = registry.fetch('sessions').fetch(node_id).fetch('codex')
    before_resume = codex_children
    File.write(@startup_hold, node_id)
    key('Enter')
    until_true('Codex did not relaunch') { !(codex_children - before_resume).empty? }
    shown('Ask Codex to do anything')
    abort 'restart did not retain the selected session' unless registry.dig('sessions',node_id,'codex') == session_id
    # A line submitted while Codex runs its startup `nmk connect` turn (a shell turn, no model
    # call) can be folded into that turn and never answered: gsdv shows the typing but keeps the
    # Enter until the turn ends, then the line opens a turn of its own.
    startup_turn = File.join(@tmp, 'startup-turn-running')
    until_true('the resumed node did not start its startup turn', 60) { File.exist?(startup_turn) }
    startup_line = 'Check local workspace during startup'
    tmux('send-keys','-l','-t',@pane,startup_line)
    shown(startup_line)
    sleep 0.5 # The native paste detector finishes its burst before accepting Enter.
    key('Enter')
    deadline = Time.now + 1.5
    while Time.now < deadline
      frame = screen
      abort "the Enter reached Codex during its startup turn\n#{frame}" if frame.include?('Queued follow-up')
      sleep 0.1
    end
    abort 'the startup turn ended before the check' unless File.exist?(startup_turn)
    File.delete(@startup_hold)
    shown('Startup line answered.')
    # Switch while a Codex turn runs: gsdv cuts it off and hands the new Claude process the
    # settings-change note through its inbox. That note is gsdv's own message to its node: it
    # must reach Claude, never wait behind Claude's held-message prompt (a bypass session holds
    # a sender that attests no permission mode unless the node accepts its inbox).
    switch_line = 'Check local workspace before switching'
    tmux('send-keys','-l','-t',@pane,switch_line)
    shown(switch_line)
    sleep 0.5 # The native paste detector finishes its burst before accepting Enter.
    key('Enter')
    until_true('the turn before the switch did not start') { screen[/[◐◓◑◒] N · nav  ·/] }
    tmux('send-keys','-l','-t',@pane,"\e[<2;#{x};#{y}M\e[<2;#{x};#{y}m")
    shown('Restart')
    click('Switch agent')
    click('claude')
    shown('Switch agent and resume its previous session')
    key('Enter')
    until_true('Claude initialization') { frame=screen; frame if frame.include?('Yes, I accept') || frame.include?('Claude Code v') }
    if screen.include?('Yes, I accept')
      key('Down')
      key('Enter')
    end
    shown('Claude Code v')
    note = File.join(@tmp, 'claude-settings-note')
    until_true('the settings-change note did not reach Claude', 30) do
      abort "gsdv's note waits behind Claude's held-message prompt\n#{screen}" if screen.include?('Held peer message')
      File.exist?(note)
    end
    tmux('send-keys','-l','-t',@pane,probe)
    shown(probe)
    sleep 0.5 # The native paste detector finishes its burst before accepting Enter.
    key('Enter')
    shown('Workspace verified locally.')
    until_true('Claude session did not register alongside this node’s Codex session') do
      sessions = JSON.parse(File.read(@store)).fetch('workspaces').first.dig('nmk','sessions') || {}
      sessions.any? { |node,providers| node.start_with?('n-') && providers['codex'] && providers['claude'] }
    end
    tmux('send-keys','-l','-t',@pane,'/')
    shown('/add-dir')
    capture('tui-claude')
    abort "FAIL rows: #{@failed.join(', ')}" unless @failed.empty?
    puts "PASS installed Codex and Claude native PTYs, slash menus, right-click, local replies and draft restore in #{@pane}"
    puts "Interactive acceptance pane #{@pane} · #{@tmp}" if @external
  ensure
    unless @external
      # gsdv, every Codex it started and their children exit before the folder goes.
      E2eCleanup.stop_tmux(@socket)
      Process.kill('TERM',api) rescue nil
      Process.wait(api) rescue nil
      # The classic terminal can have started a private daemon before F8. Stop just
      # that fixture daemon before its subprocesses race the directory cleanup.
      system({'HOME'=>@tmp+'/home', 'CODEX_HOME'=>@tmp+'/codex'}, 'codex','app-server','daemon','stop',out:File::NULL,err:File::NULL)
      begin
        E2eCleanup.remove_dir(@tmp)
      rescue Errno::ENOTEMPTY
        # A detached daemon child still finishing a write: remove again once it is done.
        sleep 0.1
        retry
      end
    end
  end
end
RUBY
