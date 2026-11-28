#!/usr/bin/env bash
set -euo pipefail

# Cargo invokes this mode only for the compiled test executable on the macOS host.
# Signing a private copy avoids repeated slow launches and does not alter Cargo artifacts.
if [[ ${1:-} == --macos-test-runner ]]; then
  shift
  binary=$1
  shift
  probe_dir=$(mktemp -d "${TMPDIR:-/tmp}/egui-antd.XXXXXXXX")
  trap 'if [[ -e "$probe_dir/test" ]]; then unlink "$probe_dir/test"; fi; rmdir "$probe_dir"' EXIT
  cp "$binary" "$probe_dir/test"
  codesign --force --sign - "$probe_dir/test"
  "$probe_dir/test" "$@"
  exit
fi

# Render all components, or pass Cargo test selectors after the capture directory.
# Example: egui_antd.sh "" --test display_e2e listy
repo_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
export EGUI_ANTD_CAPTURE_DIR="${1:-$repo_root/target/egui-antd/screenshots}"
if (( $# > 0 )); then
  shift
fi
if (( $# == 0 )); then
  set -- --tests
fi
cd "$repo_root"
# Cargo starts each test runner in the crate directory, where this relative path is stable.
if [[ $(uname -s) == Darwin ]]; then
  case "$(uname -m)" in
    x86_64) export CARGO_TARGET_X86_64_APPLE_DARWIN_RUNNER="${CARGO_TARGET_X86_64_APPLE_DARWIN_RUNNER:-bash ../../tests/e2e/third_party/egui_antd.sh --macos-test-runner}" ;;
    arm64) export CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER="${CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER:-bash ../../tests/e2e/third_party/egui_antd.sh --macos-test-runner}" ;;
  esac
fi
cargo test --manifest-path "$repo_root/crates/egui-antd/Cargo.toml" \
  --features gallery "$@" -- --nocapture
