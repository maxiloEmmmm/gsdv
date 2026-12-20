# The test-machine lease gate of an NMK fixture workspace (docs/nmk-workflow.md 「测试环境」):
# without a recorded choice gsdv asks the user in 待确认 and starts no M or K. Fixtures that
# are not about the gate record 「只在本机测试」 in the workspace's AGENTS.md `## gsdv`, kept out
# of git status (`.git/info/exclude`) so probes of uncommitted paths see nothing new.
# workspace_lease.sh sets up its own workspaces and does not use this.
# Example: require File.expand_path('tests/e2e/fixtures/lease_gate.rb'); LeaseGate.local(ws)
require 'fileutils'

module LeaseGate
  module_function

  # The recorded choice for local-only testing.
  LINE = '测试机租约：只在本机测试'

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
