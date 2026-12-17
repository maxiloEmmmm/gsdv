#!/bin/sh
# Argue the git behaviour NMK's `advance` relies on when the target branch is not checked out
# in the repository directory (design 2.4):
# 1. a branch no worktree holds moves with `update-ref <ref> new old` alone: a CAS that
#    refuses a stale old value, leaves the directory (on another branch) and its index alone;
# 2. `git worktree list --porcelain` names the worktree that holds a branch, and a two-tree
#    `read-tree -m -u old new` run in that worktree works on its own index like in the
#    repository directory: an edited or untracked path in the way is refused with nothing
#    written, otherwise only its differing files change and its other edits stay;
# 3. a prepared `update-ref --stdin` transaction locks the ref: a concurrent CAS fails while
#    it is held, and aborting leaves the ref unchanged.
# Example: sh tests/e2e/third_party/git_advance_unchecked.sh
set -eu
exec ruby - <<'RUBY'
require 'tmpdir'
require 'open3'

# Byte-exact like gsdv's own git: no user or system config (e.g. core.autocrlf) in play.
ENV['GIT_CONFIG_GLOBAL'] = File::NULL
ENV['GIT_CONFIG_NOSYSTEM'] = '1'

# Invoke Git in a directory, e.g. git(@repo, 'rev-parse', 'HEAD').
def git(dir, *args, ok: true)
  out, err, status = Open3.capture3('git', *args, chdir: dir)
  raise "git #{args.join(' ')}: #{err}" if status.success? != ok
  out.strip
end

Dir.mktmpdir('gsdv-git-unchecked') do |root|
  repo = File.join(root, 'repo')
  Dir.mkdir(repo)
  @repo = repo
  git(repo, 'init', '-q', '-b', 'main')
  git(repo, 'config', 'user.name', 'NMK E2E')
  git(repo, 'config', 'user.email', 'nmk@example.test')
  File.write(File.join(repo, 'a.txt'), "base\n")
  git(repo, 'add', '-A')
  git(repo, 'commit', '-qm', 'base')
  base = git(repo, 'rev-parse', 'HEAD')
  # The user parks the directory on a feature branch with staged and unstaged edits.
  git(repo, 'switch', '-qc', 'feature')
  File.write(File.join(repo, 'a.txt'), "feature staged\n")
  git(repo, 'add', 'a.txt')
  File.write(File.join(repo, 'a.txt'), "feature unstaged\n")
  # A squash commit for main made without any worktree (commit-tree on main's tree).
  tree = git(repo, 'rev-parse', "#{base}^{tree}")
  squash = git(repo, 'commit-tree', tree, '-p', base, '-m', 'c1 squash')

  # 1. Nobody holds main: CAS moves only the ref.
  holders = git(repo, 'worktree', 'list', '--porcelain').lines.map(&:strip)
  raise 'main should not be checked out anywhere' if holders.include?('branch refs/heads/main')
  git(repo, 'update-ref', 'refs/heads/main', squash, base)
  raise 'main did not move' unless git(repo, 'rev-parse', 'refs/heads/main') == squash
  raise 'the directory left its branch' unless git(repo, 'symbolic-ref', '--short', 'HEAD') == 'feature'
  raise 'staged edit lost' unless git(repo, 'show', ':a.txt') == 'feature staged'
  raise 'unstaged edit lost' unless File.read(File.join(repo, 'a.txt')) == "feature unstaged\n"
  # A stale old value is refused (the user committed meanwhile): nothing is written.
  git(repo, 'update-ref', 'refs/heads/main', base, base, ok: false)
  raise 'stale CAS wrote' unless git(repo, 'rev-parse', 'refs/heads/main') == squash

  # 2. Another worktree holds the branch: `worktree list` names it.
  other = File.join(root, 'other')
  git(repo, 'worktree', 'add', '-q', other, 'main')
  listed = git(repo, 'worktree', 'list', '--porcelain')
  holder = nil
  current = nil
  listed.each_line do |line|
    line = line.strip
    current = line.delete_prefix('worktree ') if line.start_with?('worktree ')
    holder = current if line == 'branch refs/heads/main'
  end
  raise "holder not found: #{listed}" unless holder && File.realpath(holder) == File.realpath(other)
  # The next commit on main (a.txt changed, b.txt added), made in a throwaway detached tree.
  scratch = File.join(root, 'scratch')
  git(repo, 'worktree', 'add', '-q', '--detach', scratch, squash)
  File.write(File.join(scratch, 'a.txt'), "landed\n")
  File.write(File.join(scratch, 'b.txt'), "new\n")
  git(scratch, 'add', '-A')
  git(scratch, 'commit', '-qm', 'c2 squash')
  landed = git(scratch, 'rev-parse', 'HEAD')
  git(repo, 'worktree', 'remove', '--force', scratch)
  # An edited tracked path or an untracked file in the way: read-tree in that worktree refuses
  # and writes nothing.
  File.write(File.join(other, 'a.txt'), "user edit\n")
  Open3.capture3('git', 'update-index', '-q', '--refresh', chdir: other)
  out, err, status = Open3.capture3('git', 'read-tree', '-m', '-u', squash, landed, chdir: other)
  raise "edited a.txt not refused: #{out}#{err}" if status.success? || !err.include?("Entry 'a.txt' not uptodate")
  git(other, 'checkout', '--', 'a.txt')
  File.write(File.join(other, 'b.txt'), "user draft\n")
  out, err, status = Open3.capture3('git', 'read-tree', '-m', '-u', squash, landed, chdir: other)
  raise "untracked b.txt not refused: #{out}#{err}" if status.success? || !err.include?("working tree file 'b.txt' would be overwritten")
  kept = [File.read(File.join(other, 'a.txt')), File.read(File.join(other, 'b.txt')), git(other, 'diff', '--cached', '--name-only')]
  raise "refused read-tree wrote: #{kept}" unless kept == ["base\n", "user draft\n", '']
  File.delete(File.join(other, 'b.txt'))
  # Edits elsewhere: read-tree in that worktree updates its own index and files only and keeps
  # the edits; the repository directory (on feature) is untouched.
  File.write(File.join(other, 'notes.txt'), "notes\n")
  git(other, 'update-index', '-q', '--refresh')
  git(other, 'read-tree', '-m', '-u', squash, landed)
  git(repo, 'update-ref', 'refs/heads/main', landed, squash)
  raise 'worktree files not updated' unless File.read(File.join(other, 'a.txt')) == "landed\n" &&
                                            File.read(File.join(other, 'b.txt')) == "new\n"
  raise 'worktree note lost' unless File.read(File.join(other, 'notes.txt')) == "notes\n"
  status = git(other, 'status', '--porcelain')
  raise "worktree not clean but for its note: #{status}" unless status == '?? notes.txt'
  raise 'the directory left its branch' unless git(repo, 'symbolic-ref', '--short', 'HEAD') == 'feature'
  raise 'directory staged edit lost' unless git(repo, 'show', ':a.txt') == 'feature staged'
  raise 'directory unstaged edit lost' unless File.read(File.join(repo, 'a.txt')) == "feature unstaged\n"
  git(repo, 'worktree', 'remove', '--force', other)
  squash = landed

  # 3. A prepared transaction locks main; a concurrent CAS fails; abort writes nothing.
  Open3.popen3('git', 'update-ref', '--stdin', chdir: repo) do |input, output, error, child|
    input.write("start\nupdate refs/heads/main #{base} #{squash}\nprepare\n")
    input.flush
    raise 'transaction did not start' unless output.gets&.chomp == 'start: ok'
    raise "could not prepare: #{error.read}" unless output.gets&.chomp == 'prepare: ok'
    git(repo, 'update-ref', 'refs/heads/main', base, squash, ok: false)
    input.write("abort\n")
    input.close
    child.value
  end
  raise 'abort changed main' unless git(repo, 'rev-parse', 'refs/heads/main') == squash
end
puts 'PASS unchecked-out branch CAS, holder detection and update in another worktree, and ref lock while prepared'
RUBY
