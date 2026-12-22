#!/bin/sh
# Prints the path of a gsdv binary built from the current working tree, for E2E scripts.
# Binaries are shared across worktrees and agents in a cache keyed by the exact source content
# (HEAD tree + uncommitted diff + untracked files + rustc + profile; the web UI sources under
# web/ are part of that tree), so the same tree is built once and every script / agent reuses it;
# a changed tree, web sources included, never reuses a stale binary. On a cache miss web/dist is
# first brought up to date from web/src through the Makefile's `web/dist/index.html` rule, so the
# embedded web UI always matches the tree, even in a fresh worktree without web/dist.
# Example: sh tests/e2e/fixtures/gsdv_binary.sh -> ~/.cache/gsdv-work/e2e-bin/3f9c…-release-fast/gsdv
#
# Environment:
#   GSDV_E2E_BINARY   use this binary as is (no key, no build)
#   GSDV_E2E_PROFILE  cargo profile to build (default release-fast; see AGENTS.md "Build profiles")
#   GSDV_E2E_BIN_CACHE  cache root (default ~/.cache/gsdv-work/e2e-bin); keeps the newest 10 builds
#   GSDV_CARGO_SLOT   lock file serializing the build with other compiles (default
#                     ~/.cache/gsdv-work/cargo-slot.lock, used only when its directory exists;
#                     empty disables it — do not call this script while holding that lock)
set -eu

if [ -n "${GSDV_E2E_BINARY:-}" ]; then
  realpath "$GSDV_E2E_BINARY"
  exit 0
fi

repo_root=$(cd "$(dirname "$0")/../../.." && pwd)
profile=${GSDV_E2E_PROFILE:-release-fast}
cache=${GSDV_E2E_BIN_CACHE:-$HOME/.cache/gsdv-work/e2e-bin}
slot=${GSDV_CARGO_SLOT-$HOME/.cache/gsdv-work/cargo-slot.lock}
cd "$repo_root"

# Content key: read-only git queries (hash-object without -w writes nothing into .git).
key=$(
  {
    git rev-parse 'HEAD^{tree}'
    git diff HEAD --binary
    git ls-files --others --exclude-standard -z | xargs -0 -r git hash-object --
    git ls-files --others --exclude-standard
    # build.rs embeds web/dist unless GSDV_WEB_DEV=1. web/dist is built from the web sources
    # (already keyed above with the tree), so the sources, not the possibly stale dist, are keyed.
    echo "web_dev=${GSDV_WEB_DEV:-}"
    rustc -V
  } | shasum -a 256 | cut -c1-24
)
entry="$cache/$key-$profile"

if [ -x "$entry/gsdv" ]; then
  touch "$entry"
  echo "$entry/gsdv"
  exit 0
fi

echo "gsdv_binary: no cached build for this tree, building --profile $profile" >&2
# The embedded web UI: rebuild web/dist when web/src (or its build config) is newer or it is missing.
if [ "${GSDV_WEB_DEV:-}" != 1 ]; then
  make web/dist/index.html >&2
fi
if [ -n "$slot" ] && [ -d "$(dirname "$slot")" ]; then
  /usr/bin/lockf -k "$slot" cargo build --profile "$profile" --bin gsdv >&2
else
  cargo build --profile "$profile" --bin gsdv >&2
fi
target_dir=$(cargo metadata --no-deps --format-version 1 | jq -r '.target_directory')

# Publish atomically: a concurrent builder of the same tree may win the rename; both are identical.
mkdir -p "$cache"
staging=$(mktemp -d "$cache/.staging.XXXXXX")
cp "$target_dir/$profile/gsdv" "$staging/gsdv"
if [ -e "$entry" ]; then
  rm -rf "${staging:?}"
else
  mv "$staging" "$entry"
fi

# Keep the newest 10 builds (55 MB each).
ls -1t "$cache" | tail -n +11 | while read -r old; do
  rm -rf "${cache:?}/${old:?}"
done

echo "$entry/gsdv"
