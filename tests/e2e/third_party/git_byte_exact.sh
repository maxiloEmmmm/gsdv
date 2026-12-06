#!/bin/sh
# Prove the git mechanism NMK relies on to move bytes verbatim (I-29): with the global and
# system config ignored, attributes read from the empty tree and the listed `-c` overrides,
# snapshot (temp-index add), worktree add, checkout, merge, diff-tree patches and apply
# (index and working tree) keep every byte, whatever the user's ~/.gitconfig, the repo's
# own .git/config and its .gitattributes say. A control run without the prefix shows the
# same fixture does get rewritten, so the checks can fail.
# Example: tests/e2e/third_party/git_byte_exact.sh
set -eu
cd "$(dirname "$0")/../../.."
exec ruby - "$@" <<'RUBY'
require 'tmpdir'
require 'fileutils'
require 'open3'

# The empty tree of a SHA-1 repository; the fixture repo uses the default format.
EMPTY = '4b825dc642cb6eb9a060e54bf8d69288fbee4904'
# Same overrides as crates/gsdv-core/src/nmk_git.rs (CONFIG).
CONFIG = %w[core.autocrlf=false core.eol=lf core.safecrlf=false core.attributesFile=/dev/null
            core.hooksPath=/dev/null core.fsmonitor=false core.quotePath=false commit.gpgSign=false
            apply.whitespace=nowarn apply.ignoreWhitespace=no merge.renormalize=false merge.ff=true
            user.name=gsdv user.email=gsdv@localhost]

# Run git like NMK does (exact) or like a plain user shell would (exact = false).
# Example: git(repo, 'add', '-A', index: '/t/i') -> stdout.
def git(dir, *args, exact: true, index: nil)
  env = { 'HOME' => @home }
  env['GIT_INDEX_FILE'] = index if index
  prefix = []
  if exact
    env.merge!('GIT_CONFIG_GLOBAL' => '/dev/null', 'GIT_CONFIG_NOSYSTEM' => '1',
               'GIT_ATTR_NOSYSTEM' => '1', 'GIT_ATTR_SOURCE' => EMPTY)
    prefix = CONFIG.flat_map { |pair| ['-c', pair] }
  end
  out, err, status = Open3.capture3(env, 'git', *prefix, *args, chdir: dir)
  abort "git #{args.join(' ')}: #{status.inspect} #{err} #{out}" unless status.success?
  out
end

# Every regular file below dir with its bytes and executable bit, .git excluded.
# Example: {"a.txt" => ["a\r\n", false]}.
def tree(dir)
  Dir.glob('**/*', File::FNM_DOTMATCH, base: dir).reject { |p| p.split('/').include?('.git') || p.end_with?('.') }
     .select { |p| File.file?(File.join(dir, p)) && !File.symlink?(File.join(dir, p)) }
     .to_h { |p| [p, [File.binread(File.join(dir, p)), File.executable?(File.join(dir, p))]] }
end

# Fail with a byte-level diff of two trees. Example: same!(shared, k1, 'worktree add').
def same!(want, got, what)
  return if want == got
  bad = (want.keys | got.keys).reject { |p| want[p] == got[p] }
  abort "#{what} changed bytes: " + bad.map { |p| "#{p}: #{want[p].inspect} -> #{got[p].inspect}" }.join('; ')
end

dir = Dir.mktmpdir('git-byte-exact', '/tmp')
begin
  @home = File.join(dir, 'home')
  FileUtils.mkdir_p(@home)
  # The user's global config rewrites line endings, filters LFS-style and ignores *.local.
  File.write(File.join(@home, '.gitconfig'), <<~CFG)
    [core]
    \tautocrlf = true
    \tfileMode = false
    [apply]
    \twhitespace = fix
    [diff]
    \tnoprefix = true
    [color]
    \tui = always
    [user]
    \tname = u
    \temail = u@u
  CFG
  shared = File.join(dir, 'shared')
  FileUtils.mkdir_p(File.join(shared, 'sub'))
  git(shared, 'init', '-q', exact: false)
  # Repo-local settings and attributes that would also change bytes or run code.
  git(shared, 'config', 'core.autocrlf', 'true', exact: false)
  git(shared, 'config', 'filter.upper.clean', 'tr a-z A-Z', exact: false)
  git(shared, 'config', 'filter.upper.smudge', 'tr A-Z a-z', exact: false)
  File.write(File.join(shared, '.gitattributes'), "* text=auto\nlf.txt text eol=crlf\n*.up filter=upper\n")
  File.write(File.join(shared, 'sub', '.gitattributes'), "crlf.sh text eol=lf\n")
  File.binwrite(File.join(shared, 'lf.txt'), "a\nb\n")
  File.binwrite(File.join(shared, 'sub', 'crlf.sh'), "#!/bin/sh\r\necho hi\r\n")
  File.chmod(0o755, File.join(shared, 'sub', 'crlf.sh'))
  File.binwrite(File.join(shared, 'mixed.txt'), "one\r\ntwo\nthree\r\n")
  File.binwrite(File.join(shared, 'data.up'), "lower case\n")
  File.binwrite(File.join(shared, 'blob.bin'), "\x00\x01\r\n\xff\r\n".b)
  File.binwrite(File.join(shared, 'trail.txt'), "space at end   \n")
  hook = File.join(shared, '.git', 'hooks', 'post-checkout')
  File.write(hook, "#!/bin/sh\necho ran > \"$(git rev-parse --show-toplevel)/HOOK_RAN\"\n")
  File.chmod(0o755, hook)
  git(shared, 'add', '-A', exact: false)
  git(shared, 'commit', '-q', '-m', 'base', exact: false)
  # Untracked CRLF file and an edit after the commit, both in the snapshot.
  File.binwrite(File.join(shared, 'new.txt'), "fresh\r\nfile\r\n")
  File.binwrite(File.join(shared, 'lf.txt'), "a\nb\nc\n")
  want = tree(shared)

  # Control: the plain user configuration rewrites this fixture on the way through.
  control = File.join(dir, 'control')
  index = File.join(dir, 'control.index')
  git(shared, 'read-tree', 'HEAD', exact: false, index: index)
  git(shared, 'add', '-A', exact: false, index: index)
  snap = git(shared, 'commit-tree', git(shared, 'write-tree', exact: false, index: index).strip, '-m', 's', exact: false).strip
  git(shared, 'worktree', 'add', '-q', '--detach', control, snap, exact: false)
  got = tree(control).reject { |p, _| p == 'HOOK_RAN' }
  abort 'control run kept every byte: the fixture does not exercise conversions' if got == want
  git(shared, 'worktree', 'remove', '--force', control, exact: false)
  File.delete(File.join(control, 'HOOK_RAN')) if File.exist?(File.join(control, 'HOOK_RAN'))
  puts 'PASS control: the user configuration rewrites bytes without the prefix'

  # 1. Snapshot with a throwaway index, then a worktree of it: identical bytes and modes.
  index = File.join(dir, 'snap.index')
  git(shared, 'read-tree', 'HEAD', index: index)
  git(shared, 'add', '-A', index: index)
  snap = git(shared, 'commit-tree', git(shared, 'write-tree', index: index).strip, '-p', 'HEAD', '-m', 's').strip
  k1 = File.join(dir, 'k1')
  git(shared, 'worktree', 'add', '--detach', k1, snap)
  same!(want, tree(k1), 'snapshot + worktree add')
  abort 'post-checkout hook ran' if File.exist?(File.join(k1, 'HOOK_RAN'))
  puts 'PASS snapshot and worktree add keep bytes and modes; hooks do not run'

  # 2. The worker edits CRLF and LF files and adds a binary; commit, diff-tree patch, apply
  # to a scratch index and to the shared working tree.
  File.binwrite(File.join(k1, 'sub', 'crlf.sh'), "#!/bin/sh\r\necho hi\r\necho more\r\n")
  File.binwrite(File.join(k1, 'mixed.txt'), "one\r\ntwo\nthree\r\nfour\n")
  File.binwrite(File.join(k1, 'trail.txt'), "space at end   \nmore trailing \t\n")
  File.binwrite(File.join(k1, 'img.bin'), "\x89PNG\r\n\x1a\n\x00\r\n".b)
  git(k1, 'add', '-A')
  git(k1, 'commit', '-q', '--no-verify', '-m', 'work')
  head = git(k1, 'rev-parse', 'HEAD').strip
  expected = tree(k1)
  patch = File.join(dir, 'work.patch')
  File.binwrite(patch, git(shared, 'diff-tree', '-r', '-p', '--binary', '--full-index', '--no-textconv', '--no-ext-diff', snap, head))
  index = File.join(dir, 'apply.index')
  git(shared, 'read-tree', snap, index: index)
  git(shared, 'apply', '--cached', '--check', '--whitespace=nowarn', patch, index: index)
  git(shared, 'apply', '--cached', '--whitespace=nowarn', patch, index: index)
  applied = git(shared, 'write-tree', index: index).strip
  abort 'apply --cached produced another tree' unless applied == git(shared, 'rev-parse', "#{head}^{tree}").strip
  # The working tree is written by a two-tree read-tree on a throwaway index, not by
  # `git apply` (git 2.50 segfaults in a working-tree apply when GIT_ATTR_SOURCE is set).
  # The snapshot's own index carries the stat data of what it hashed, so a file the user
  # changed since the snapshot is refused instead of overwritten.
  land = File.join(dir, 'snap.index')
  git(shared, 'read-tree', '-m', '-u', snap, applied, index: land)
  same!(expected, tree(shared), 'read-tree -m -u into the shared working tree')
  File.binwrite(File.join(shared, 'lf.txt'), "user edit\n")
  env = { 'HOME' => @home, 'GIT_INDEX_FILE' => land, 'GIT_CONFIG_GLOBAL' => '/dev/null', 'GIT_CONFIG_NOSYSTEM' => '1',
          'GIT_ATTR_SOURCE' => EMPTY }
  _, err, status = Open3.capture3(env, 'git', *CONFIG.flat_map { |pair| ['-c', pair] }, 'read-tree', '-m', '-u', applied, git(shared, 'rev-parse', "#{snap}~1").strip, chdir: shared)
  abort "a user edit was overwritten: #{err}" if status.success? || File.binread(File.join(shared, 'lf.txt')) != "user edit\n"
  File.binwrite(File.join(shared, 'lf.txt'), expected['lf.txt'][0])
  puts 'PASS diff-tree patch applies verbatim to an index; read-tree -m -u writes the working tree and refuses user edits'

  # 3. checkout -f and merge in a second worktree reproduce the committed bytes.
  k2 = File.join(dir, 'k2')
  git(shared, 'worktree', 'add', '--detach', k2, 'HEAD')
  git(k2, 'checkout', '--detach', '-f', head)
  same!(expected, tree(k2), 'checkout -f')
  git(k2, 'checkout', '--detach', '-f', 'HEAD~0')
  git(k2, 'checkout', '--detach', '-q', '-f', snap)
  File.binwrite(File.join(k2, 'other.txt'), "other\r\n")
  git(k2, 'add', '-A')
  git(k2, 'commit', '-q', '--no-verify', '-m', 'other')
  git(k2, 'merge', '--no-edit', '-q', head)
  same!(expected.merge('other.txt' => ["other\r\n", false]), tree(k2), 'merge')
  abort 'post-checkout hook ran' if File.exist?(File.join(k2, 'HOOK_RAN'))
  puts 'PASS checkout -f and merge keep bytes'

  # 4. GIT_ATTR_SOURCE does not break commands outside a repository.
  outside = File.join(dir, 'plain')
  FileUtils.mkdir_p(outside)
  env = { 'HOME' => @home, 'GIT_CONFIG_GLOBAL' => '/dev/null', 'GIT_CONFIG_NOSYSTEM' => '1', 'GIT_ATTR_SOURCE' => EMPTY,
          'GIT_CEILING_DIRECTORIES' => dir }
  _, err, status = Open3.capture3(env, 'git', 'rev-parse', '--show-toplevel', chdir: outside)
  abort "outside a repo: #{err}" if status.success? || !err.include?('not a git repository')
  puts 'PASS the prefix is harmless outside a repository'
ensure
  FileUtils.remove_entry_secure(dir) if File.exist?(dir)
end
RUBY
