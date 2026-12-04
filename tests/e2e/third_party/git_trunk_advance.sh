#!/bin/sh
# Verify prepared ref transactions with fast-forward checkout updates.
# Example: sh tests/e2e/third_party/git_trunk_advance.sh
set -eu
exec ruby - <<'RUBY'
require 'tmpdir'
require 'open3'

# Invoke Git in the isolated working tree, e.g. git('rev-parse', 'HEAD').
def git(*args, ok: true)
  out, err, status = Open3.capture3('git', *args, chdir: @repo)
  raise "git #{args.join(' ')}: #{err}" if status.success? != ok
  out.strip
end

# Hold a branch's expected old value until the checkout update can commit.
def prepared(old, new)
  Open3.popen3('git', 'update-ref', '--stdin', chdir: @repo) do |input, output, error, child|
    input.write("start\nupdate refs/heads/main #{new} #{old}\nprepare\n")
    input.flush
    raise 'ref transaction did not start' unless output.gets&.chomp == 'start: ok'
    raise "could not prepare ref: #{error.read}" unless output.gets&.chomp == 'prepare: ok'
    yield input
    input.close
    raise "ref transaction failed: #{error.read}" unless child.value.success?
  end
end

Dir.mktmpdir('gsdv-git-trunk') do |repo|
  @repo = repo
  git('init', '-q', '-b', 'main')
  git('config', 'user.name', 'NMK E2E')
  git('config', 'user.email', 'nmk@example.test')
  git('config', 'core.autocrlf', 'false')
  Dir.chdir(repo) do
    File.write('landing', "old\n")
    File.write('notes', "old\n")
    git('add', '-A')
    git('commit', '-qm', 'base')
    old = git('rev-parse', 'HEAD')
    git('switch', '-qc', 'candidate')
    File.write('landing', "accepted\n")
    git('commit', '-qam', 'candidate')
    new = git('rev-parse', 'HEAD')
    git('switch', '-q', 'main')
    File.write('notes', "staged\n")
    git('add', 'notes')
    File.write('notes', "unstaged\n")
    File.write('landing', "overlap\n")
    prepared(old, new) do |input|
      git('read-tree', '-m', '-u', old, new, ok: false)
      input.write("abort\n")
    end
    raise 'overlap changed the branch' unless git('rev-parse', 'HEAD') == old
    raise 'overlap was overwritten' unless File.read('landing') == "overlap\n"
    git('restore', '--', 'landing')
    prepared(old, new) do |input|
      git('update-ref', 'refs/heads/main', new, old, ok: false)
      git('read-tree', '-m', '-u', old, new)
      input.write("commit\n")
    end
    raise 'trunk did not advance' unless git('rev-parse', 'HEAD') == new
    raise 'checkout failed to follow trunk' unless File.read('landing') == "accepted\n"
    raise 'staged notes were lost' unless git('show', ':notes') == 'staged'
    raise 'unstaged notes were lost' unless File.read('notes') == "unstaged\n"
    git('update-ref', 'refs/heads/main', old, old, ok: false)
  end
end
puts 'PASS Git ref lock, overlap refusal, and staged and unstaged edits'
RUBY
