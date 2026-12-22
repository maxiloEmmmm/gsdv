#!/bin/sh
# macOS quit (AppKit `terminate:`: Cmd+Q, the menu, the Dock) in a real window: with unsaved work
# it reaches the app as a close request and does not end the process; otherwise it ends it.
# Opens a small window for two seconds.
# Example: sh tests/e2e/system/gui_macos_quit.sh -> "PASS gui_macos_quit"
set -eu
cd "$(dirname "$0")/../../.."
[ "$(uname)" = Darwin ] || { echo 'requires macOS'; exit 1; }
out=$(cargo run -q -p gsdv-gui --example macos_quit)
[ "$out" = "asked
ending" ] || { echo "FAIL: $out"; exit 1; }
echo 'PASS gui_macos_quit'
