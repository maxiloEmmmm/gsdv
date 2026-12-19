#!/bin/sh
# Prove the copy-on-write clone gsdv seeds a new tree's ignored build state with
# (crates/gsdv-core/src/nmk_seed.rs): on macOS clonefile(2) with CLONE_NOFOLLOW (APFS), on
# Linux `cp -a --reflink=always` (btrfs, XFS). A clone of a 512 MB file plus a directory of
# 3000 small files is near-instant, takes almost no disk space (df delta), keeps the mtime of
# every file and symlink and the content, and writes to the clone leave the source alone.
# Where the filesystem cannot clone (another volume, a filesystem without CoW) the clone fails
# instead of copying bytes, which is what lets gsdv skip it; a control run shows macOS `cp -c`
# silently copies on such a volume.
# macOS builds that case from an HFS+ disk image it attaches and detaches itself; Linux runs
# it when COW_PLAIN_DIR names a writable directory on another, non-CoW filesystem, else on
# btrfs it clones into a nodatacow (chattr +C) directory of the work directory.
# COW_DIR is the work directory to create the fixture in (default: a new temp dir); it must
# be on the filesystem gsdv's trees live on.
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them): clone-fidelity,
# non-cow-refused (each builds its own fixture).
# Example: tests/e2e/third_party/cow_clone.sh
#          COW_DIR=/home/u/gsdv-verify/cow-x tests/e2e/third_party/cow_clone.sh
set -eu
. "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  clone-fidelity 'a 512 MB + 3000-file clone is near-instant, shares blocks (df delta), keeps mtimes / content / symlinks, writes stay in the clone' \
  non-cow-refused 'where the filesystem cannot clone (another volume, HFS+ image, btrfs nodatacow) the clone fails and copies nothing; control: macOS cp -c silently copies'

fail() { echo "FAIL: $*" >&2; exit 1; }

os=$(uname -s)
work=${COW_DIR:-$(mktemp -d "${TMPDIR:-/tmp}/cow-clone.XXXXXX")}
mkdir -p "$work"
work=$(cd "$work" && pwd -P)
image=""
mounted=""
cleanup() {
  if [ -n "$mounted" ]; then hdiutil detach -quiet -force "$mounted" >/dev/null 2>&1 || true; fi
  if [ -n "$image" ]; then rm -f "$image"; fi
  rm -rf "$work"
}
trap cleanup EXIT INT TERM

# Clone $1 to $2 the way gsdv does; exit status 0 only when the filesystem cloned it.
# Example: clone /w/src/target /w/dst/target -> 0 on APFS.
clone() {
  case $os in
    Darwin)
      python3 -I -c '
import ctypes, os, sys
libc = ctypes.CDLL(None, use_errno=True)
CLONE_NOFOLLOW = 0x0001
if libc.clonefile(os.fsencode(sys.argv[1]), os.fsencode(sys.argv[2]), CLONE_NOFOLLOW) != 0:
    err = ctypes.get_errno()
    sys.exit("clonefile: " + os.strerror(err))
' "$1" "$2"
      ;;
    Linux) cp -a --reflink=always -- "$1" "$2" ;;
    *) fail "no copy-on-write clone on $os" ;;
  esac
}

# Milliseconds since the epoch. Example: now_ms -> 1765000000123.
now_ms() {
  case $os in
    Darwin) python3 -I -c 'import time; print(int(time.time() * 1000))' ;;
    *) date +%s%3N ;;
  esac
}

# Free KiB on the filesystem of $1. Example: free_kb /w -> 81234567.
free_kb() { df -Pk "$1" | awk 'NR == 2 { print $4 }'; }

# "<mtime with fraction> <size> <path>" of every file and symlink below $1, sorted, paths
# relative. Directories are left out: clonefile(2) gives cloned directories the clone time
# (build tools compare file mtimes). Example: listing /w/src -> "946684800.000000000 9 ./a.d".
listing() {
  (cd "$1" && find . ! -type d -print | sort | while IFS= read -r path; do
    case $os in
      Darwin) stat -f '%Fm %z %N' "$path" ;;
      *) stat -c '%.9Y %s %n' "$path" ;;
    esac
  done)
}

if e2e_case clone-fidelity; then
# Fixture: target/ with one large file and many small ones, every mtime in the past.
src="$work/src"
mkdir -p "$src/target/debug/deps"
dd if=/dev/urandom of="$src/target/debug/big.rlib" bs=1048576 count=512 2>/dev/null
i=0
while [ $i -lt 3000 ]; do
  printf 'artifact %s\n' $i >"$src/target/debug/deps/a$i.d"
  i=$((i + 1))
done
ln -s debug/big.rlib "$src/target/link"
find "$src/target" -exec touch -h -t 200001020304.05 {} +
sync

before=$(free_kb "$work")
start=$(now_ms)
clone "$src/target" "$work/dst-target" || fail "clone on $(df -P "$work" | awk 'NR == 2 { print $1 }') failed"
elapsed=$(( $(now_ms) - start ))
sync
after=$(free_kb "$work")
used=$((before - after))
echo "clone of 512 MB + 3000 files: ${elapsed} ms, df delta ${used} KiB"
# Clone, not copy: under 5 s and under 1/8 of the 512 MB (other processes also write).
[ "$elapsed" -lt 5000 ] || fail "clone took ${elapsed} ms"
[ "$used" -lt 65536 ] || fail "clone used ${used} KiB of disk: the bytes were copied"
listing "$src/target" >"$work/src.list"
listing "$work/dst-target" >"$work/dst.list"
cmp -s "$work/src.list" "$work/dst.list" || { diff "$work/src.list" "$work/dst.list" | head >&2; fail "mtimes or sizes differ"; }
cmp -s "$src/target/debug/big.rlib" "$work/dst-target/debug/big.rlib" || fail "content differs"
[ -L "$work/dst-target/link" ] || fail "symlink was followed"
printf 'changed' >"$work/dst-target/debug/deps/a1.d"
[ "$(cat "$src/target/debug/deps/a1.d")" = "artifact 1" ] || fail "writing the clone changed the source"
echo "PASS clone is near-instant, shares blocks, keeps mtimes, content and symlinks, and is independent"
fi

# Non-CoW filesystem: the clone fails and leaves no copied bytes behind.
if e2e_case non-cow-refused; then
plain=""
case $os in
  Darwin)
    image="$work.dmg"
    hdiutil create -quiet -size 64m -fs HFS+ -volname gsdv-cow-plain "$image"
    mkdir -p "$work/plain"
    hdiutil attach -quiet -nobrowse -mountpoint "$work/plain" "$image"
    mounted="$work/plain"
    plain="$work/plain"
    ;;
  *) plain=${COW_PLAIN_DIR:-} ;;
esac
nocow=""
if [ -z "$plain" ] && [ "$(stat -f -c %T "$work")" = btrfs ]; then
  # btrfs refuses to clone into a nodatacow (chattr +C) file: the same failure, same volume.
  mkdir "$work/nocow"
  chattr +C "$work/nocow"
  plain="$work/nocow"
  nocow=1
fi
if [ -z "$plain" ]; then
  echo "SKIP non-CoW case: set COW_PLAIN_DIR to a directory on another, non-CoW filesystem"
  exit 0
fi
plain=$(cd "$plain" && pwd -P)
small="$work/src/small"
mkdir -p "$small"
dd if=/dev/urandom of="$small/blob" bs=1048576 count=8 2>/dev/null
# Across filesystems (APFS -> HFS+, btrfs -> other) or into a btrfs nodatacow directory.
if clone "$small" "$plain/across" 2>/dev/null; then fail "clone across filesystems succeeded"; fi
copied=$(find "$plain/across" -type f -size +0 2>/dev/null | wc -l | tr -d ' ')
[ "$copied" = 0 ] || fail "a failed clone across filesystems left $copied copied files"
rm -rf "$plain/across"
if [ -n "$nocow" ]; then
  echo "PASS a clone btrfs cannot make (into nodatacow) fails and copies nothing"
  exit 0
fi
# Within the non-CoW filesystem.
mkdir -p "$plain/inside"
dd if=/dev/urandom of="$plain/inside/blob" bs=1048576 count=8 2>/dev/null
if clone "$plain/inside" "$plain/inside-clone" 2>/dev/null; then fail "clone on a non-CoW filesystem succeeded"; fi
copied=$(find "$plain/inside-clone" -type f -size +0 2>/dev/null | wc -l | tr -d ' ')
[ "$copied" = 0 ] || fail "a failed clone on a non-CoW filesystem left $copied copied files"
rm -rf "$plain/inside-clone"
echo "PASS where the filesystem cannot clone, the clone fails and copies nothing"
if [ "$os" = Darwin ]; then
  # Control: on a volume without clones `cp -c` silently falls back to a byte copy (across
  # volumes it fails), so gsdv calls clonefile(2) itself.
  cp -c -R -p "$plain/inside" "$plain/cp-c" 2>/dev/null || fail "control: cp -c did not fall back"
  cmp -s "$plain/inside/blob" "$plain/cp-c/blob" || fail "control: cp -c did not copy"
  echo "PASS control: macOS cp -c silently copies on a volume without clones"
fi
fi
