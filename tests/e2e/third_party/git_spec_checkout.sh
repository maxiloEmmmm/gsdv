#!/bin/sh
# 论证 gsdv 规格检出（spec_source.rs）依赖的 git 机制：私有索引 + 独立工作树物化 `gsdv-spec/`。
#
# 论证点：
# 1. `GIT_INDEX_FILE` + `GIT_WORK_TREE`（cwd 在仓库目录）下 `read-tree <commit>:gsdv-spec` +
#    `checkout-index -a -f` 只物化 gsdv-spec 子树；不写用户仓库配置、不注册 worktree、不碰用户索引与目录。
# 2. 两树 `read-tree -m -u 旧树 新树` 只改变化的文件；检出里与变化无关的未提交改动保留。
# 3. 变化的文件在检出里有未提交改动时，`read-tree -m -u` 拒绝且什么都不写（不静默丢弃）。
# 4. `add -A`（私有索引）-> `write-tree` 得到 gsdv-spec 子树；`ls-tree` + `mktree` 把它嫁接回完整根树，
#    `commit-tree` 提交后其余路径不变；`.gitignore` 里的 sidecar 不进提交。
# 5. 用户仓库目录在别的分支上时，以上全部不受影响（只动 refs/heads/main 时目录文件不变）。
# 示例：sh tests/e2e/third_party/git_spec_checkout.sh -> ok: git spec checkout
set -eu
# 与 nmk_git 一致：不读用户全局 / 系统配置（如 core.autocrlf）。
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 LC_ALL=C

tmp="$(mktemp -d "${TMPDIR:-/tmp}/gsdv-spec-checkout.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
repo="$tmp/repo"
work="$tmp/store/spec/repo-1234/gsdv-spec"
index="$tmp/store/spec/repo-1234.index"

# 失败时打印原因并退出。示例：fail "x" -> stderr "FAIL: x"，退出 1。
fail() {
    printf 'FAIL: %s\n' "$1" >&2
    exit 1
}

# 在用户仓库里跑 git（用户视角，不带私有索引）。示例：ug rev-parse HEAD。
ug() {
    git -C "$repo" "$@"
}

# 以规格检出的私有索引与工作树跑 git，cwd 为仓库目录（与 nmk_git::command 一致）。
# 示例：sg read-tree <tree>。
sg() {
    (cd "$repo" && GIT_INDEX_FILE="$index" GIT_WORK_TREE="$work" git "$@")
}

# 检出相对私有索引的未提交改动（改动 + 未跟踪，尊重 .gitignore）；HEAD 是用户目录的，不参与比较。
# 示例：dirty -> "c3d4.root.md"。
dirty() {
    sg update-index -q --refresh >/dev/null 2>&1 || true
    sg diff-files --name-only
    sg ls-files --others --exclude-standard
}

git init -q -b main "$repo"
ug config user.name "Spec E2E"
ug config user.email "spec@example.test"
mkdir -p "$repo/gsdv-spec/ps/a1b2.p"
printf '.gsdv-wf-agents\n.*.gsdv-wf-agents\n' >"$repo/gsdv-spec/.gitignore"
printf 'root\n' >"$repo/gsdv-spec/c3d4.root.md"
printf 'task one\n' >"$repo/gsdv-spec/ps/a1b2.p/root.md"
printf 'keep\n' >"$repo/gsdv-spec/ps/a1b2.p/e5f6.task-x.md"
printf 'code\n' >"$repo/src.txt"
ug add -A
ug commit -qm base
c1="$(ug rev-parse HEAD)"
config_before="$(cat "$repo/.git/config")"

# 用户把目录切到别的分支并留下未提交改动：规格检出与它无关。
ug switch -qc feature
printf 'feature work\n' >"$repo/src.txt"

# 1. 首建：只物化 gsdv-spec。
mkdir -p "$work"
sg read-tree "$c1:gsdv-spec"
sg checkout-index -a -f
[ -f "$work/c3d4.root.md" ] || fail "root.md not materialized"
[ -f "$work/ps/a1b2.p/e5f6.task-x.md" ] || fail "task not materialized"
[ ! -e "$work/src.txt" ] && [ ! -e "$work/gsdv-spec" ] || fail "paths outside gsdv-spec materialized"
[ "$(cat "$repo/.git/config")" = "$config_before" ] || fail "repository config changed"
[ "$(ug worktree list --porcelain | grep -c '^worktree ')" = 1 ] || fail "a worktree was registered"
[ "$(cat "$repo/src.txt")" = "feature work" ] || fail "user directory touched"
[ -z "$(dirty)" ] || fail "fresh checkout is not clean: $(dirty)"

# 2. 规格分支前进（只动 refs/heads/main，用户目录在 feature 上）：两树更新只改变化的文件。
blob="$(printf 'task one v2\n' | ug hash-object -w --stdin)"
tmp_index="$tmp/commit.index"
GIT_INDEX_FILE="$tmp_index" ug read-tree "$c1"
GIT_INDEX_FILE="$tmp_index" ug update-index --add --cacheinfo "100644,$blob,gsdv-spec/ps/a1b2.p/root.md"
t2="$(GIT_INDEX_FILE="$tmp_index" ug write-tree)"
c2="$(ug commit-tree "$t2" -p "$c1" -m spec2)"
ug update-ref refs/heads/main "$c2" "$c1"
printf 'unrelated edit\n' >>"$work/ps/a1b2.p/e5f6.task-x.md"
sg update-index -q --refresh || true
sg read-tree -m -u "$c1:gsdv-spec" "$c2:gsdv-spec"
[ "$(cat "$work/ps/a1b2.p/root.md")" = "task one v2" ] || fail "changed file not updated"
grep -q 'unrelated edit' "$work/ps/a1b2.p/e5f6.task-x.md" || fail "unrelated dirty edit lost"
[ "$(cat "$repo/src.txt")" = "feature work" ] || fail "user directory touched by sync"

# 3. 变化的文件有未提交改动：拒绝，检出原样保留。
printf 'dirty root\n' >"$work/c3d4.root.md"
blob="$(printf 'root v3\n' | ug hash-object -w --stdin)"
GIT_INDEX_FILE="$tmp_index" ug read-tree "$c2"
GIT_INDEX_FILE="$tmp_index" ug update-index --add --cacheinfo "100644,$blob,gsdv-spec/c3d4.root.md"
t3="$(GIT_INDEX_FILE="$tmp_index" ug write-tree)"
c3="$(ug commit-tree "$t3" -p "$c2" -m spec3)"
ug update-ref refs/heads/main "$c3" "$c2"
sg update-index -q --refresh || true
if err="$(sg read-tree -m -u "$c2:gsdv-spec" "$c3:gsdv-spec" 2>&1)"; then
    fail "read-tree overwrote a dirty file"
fi
printf '%s\n' "$err" | grep -q "c3d4.root.md" || fail "refusal does not name the path: $err"
[ "$(cat "$work/c3d4.root.md")" = "dirty root" ] || fail "dirty file was overwritten"
[ "$(cat "$work/ps/a1b2.p/root.md")" = "task one v2" ] || fail "refused sync wrote other files"

# 4. 提交检出：add -A -> write-tree -> 嫁接回根树 -> commit-tree；sidecar 被 .gitignore 挡住。
printf 'root\n' >"$work/c3d4.root.md"
sg update-index -q --refresh || true
sg read-tree -m -u "$c2:gsdv-spec" "$c3:gsdv-spec"
printf 'new task\n' >"$work/ps/a1b2.p/f7a8.task-y.md"
printf '{}\n' >"$work/.gsdv-wf-agents"
sg add -A
sub="$(sg write-tree)"
root_tree="$(ug ls-tree "$c3" | awk -F '\t' -v t="$sub" '
    $2 == "gsdv-spec" { printf "040000 tree %s\tgsdv-spec\n", t; next } { print }' | ug mktree)"
c4="$(ug commit-tree "$root_tree" -p "$c3" -m checkout)"
[ "$(ug show "$c4:src.txt")" = "code" ] || fail "graft changed paths outside gsdv-spec"
[ "$(ug show "$c4:gsdv-spec/ps/a1b2.p/f7a8.task-y.md")" = "new task" ] || fail "new file not committed"
grep -q 'unrelated edit' <<EOF || fail "dirty edit not committed"
$(ug show "$c4:gsdv-spec/ps/a1b2.p/e5f6.task-x.md")
EOF
if ug cat-file -e "$c4:gsdv-spec/.gsdv-wf-agents" 2>/dev/null; then
    fail "ignored sidecar was committed"
fi
ug update-ref refs/heads/main "$c4" "$c3"
[ -z "$(dirty)" ] || fail "checkout not clean after commit: $(dirty)"
[ "$(cat "$repo/.git/config")" = "$config_before" ] || fail "repository config changed"
[ "$(cat "$repo/src.txt")" = "feature work" ] || fail "user directory touched by commit"
[ "$(ug symbolic-ref --short HEAD)" = "feature" ] || fail "user branch changed"

# 6. 用户仓库开着 sparse-checkout（cone：只要 src/）：仓库配置会漏进私有索引，`read-tree -m -u` 把新加的
#    `ps/…` 标成 skip-worktree、不写文件、退出码 0（加载看不到新 project）。命令行级
#    `core.sparseCheckout=false`（GIT_CONFIG_COUNT）挡住它；已被跳过的条目用 `update-index
#    --no-skip-worktree` + `checkout-index` 写回。
ug sparse-checkout set src 2>/dev/null
p2="$(printf 'project two\n' | ug hash-object -w --stdin)"
p2_dir="$(printf '100644 blob %s\troot.md\n' "$p2" | ug mktree)"
c4_spec="$(ug rev-parse "$c4:gsdv-spec")"
c4_ps="$(ug rev-parse "$c4:gsdv-spec/ps")"
ps5="$( (ug ls-tree "$c4_ps"; printf '040000 tree %s\tb9c8.q\n' "$p2_dir") | ug mktree)"
spec5="$(ug ls-tree "$c4_spec" | awk -F '\t' -v t="$ps5" '
    $2 == "ps" { printf "040000 tree %s\tps\n", t; next } { print }' | ug mktree)"
unsparse() {
    GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.sparseCheckout GIT_CONFIG_VALUE_0=false sg "$@"
}
cp "$index" "$tmp/index.before"
sg update-index -q --refresh || true
sg read-tree -m -u "$c4_spec" "$spec5"
[ ! -e "$work/ps/b9c8.q/root.md" ] || fail "the sparse hazard did not reproduce"
sg ls-files -t | grep -q '^S ps/b9c8.q/root.md$' || fail "new entry not marked skip-worktree"
# 自愈：清标记、写出文件。
sg ls-files -t -z | tr '\0' '\n' | sed -n 's/^S //p' | tr '\n' '\0' >"$tmp/skipped"
unsparse update-index --no-skip-worktree -z --stdin <"$tmp/skipped"
unsparse checkout-index -f -z --stdin <"$tmp/skipped"
[ "$(cat "$work/ps/b9c8.q/root.md")" = "project two" ] || fail "skipped entry not healed"
! sg ls-files -t | grep -q '^S ' || fail "skip-worktree left after healing"
# 带命令行级配置时一开始就不跳过。
cp "$tmp/index.before" "$index"
rm -rf "$work/ps/b9c8.q"
unsparse update-index -q --refresh || true
unsparse read-tree -m -u "$c4_spec" "$spec5"
[ "$(cat "$work/ps/b9c8.q/root.md")" = "project two" ] || fail "unsparse sync skipped the new project"
! sg ls-files -t | grep -q '^S ' || fail "unsparse sync marked skip-worktree"

printf 'ok: git spec checkout\n'
