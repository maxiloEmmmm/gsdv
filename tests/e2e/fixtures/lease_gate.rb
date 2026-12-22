# The test-machine lease gate of an NMK fixture workspace (docs/nmk-workflow.md 「测试环境」):
# without a recorded choice gsdv asks the user in 待确认 and starts no M or K. Fixtures that
# are not about the gate record 「只在本机测试」 in the workspace's AGENTS.md `## gsdv`, kept out
# of git status (`.git/info/exclude`) so probes of uncommitted paths see nothing new.
# workspace_lease.sh sets up its own workspaces and uses only `hold` / `answer`.
# Example: require File.expand_path('tests/e2e/fixtures/lease_gate.rb'); LeaseGate.local(ws)
require 'fileutils'
require 'timeout'

module LeaseGate
  module_function

  # The recorded choice for local-only testing.
  LINE = '测试机租约：只在本机测试'

  # Keep gsdv's lease check of `workspace` unanswered: AGENTS.md becomes a pipe its read waits on.
  # Call it before gsdv starts; [`answer`] lets the check go on. Example: hold('/tmp/x/workspace').
  def hold(workspace)
    path = File.join(workspace, 'AGENTS.md')
    File.delete(path) if File.exist?(path)
    File.mkfifo(path)
  end

  # Let the held check read `text`, which AGENTS.md is a plain file with from now on.
  # Example: answer(ws, "## gsdv\n\n#{LINE}\n") -> the gate passes; answer(ws, '') -> not settled.
  def answer(workspace, text)
    path = File.join(workspace, 'AGENTS.md')
    Timeout.timeout(30) do
      File.open(path, 'w') do |pipe|
        File.write("#{path}.next", text)
        File.rename("#{path}.next", path)
        pipe.write(text)
      end
    end
  end

  # Record local-only testing in `workspace`'s AGENTS.md (created when missing; a recorded
  # choice is kept) and exclude the file from git when the workspace is a repository.
  # Example: local('/tmp/x/workspace') -> AGENTS.md "## gsdv\n\n测试机租约：只在本机测试\n".
  def local(workspace)
    path = File.join(workspace, 'AGENTS.md')
    text = File.file?(path) ? File.read(path) : ''
    unless text.include?('测试机租约：')
      text += "\n" unless text.empty? || text.end_with?("\n")
      text += "\n" unless text.empty?
      File.write(path, "#{text}## gsdv\n\n#{LINE}\n")
    end
    git = File.join(workspace, '.git')
    return unless File.directory?(git)
    exclude = File.join(git, 'info', 'exclude')
    FileUtils.mkdir_p(File.dirname(exclude))
    lines = File.file?(exclude) ? File.readlines(exclude, chomp: true) : []
    File.open(exclude, 'a') { |file| file.puts '/AGENTS.md' } unless lines.include?('/AGENTS.md')
  end
end
