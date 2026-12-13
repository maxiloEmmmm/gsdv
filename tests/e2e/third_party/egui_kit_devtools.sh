#!/usr/bin/env bash
set -euo pipefail

# Exercise the inspector against the native Gallery window. Pass the two binary paths
# to test a different profile, e.g. egui_kit_devtools.sh target/release/{antd-gallery,egui-devtools}.
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
gallery=${1:-"$repo/target/debug/antd-gallery"}
client=${2:-"$repo/target/debug/egui-devtools"}
captures=${EGUI_KIT_CAPTURE_DIR:-"$repo/target/egui-kit/screenshots/devtools"}
[[ -x "$gallery" && -x "$client" ]] || {
  echo "Build antd-gallery and egui-devtools with the devtools feature first." >&2
  exit 1
}
command -v jq >/dev/null
command -v magick >/dev/null
scratch=$(mktemp -d "${TMPDIR:-/tmp}/egui-kit-devtools.XXXXXXXX")
gallery_pid=

# Dispose only resources owned by this run, e.g. a failed assertion closes the child window.
cleanup() {
  local status=$?
  if [[ -n "$gallery_pid" ]]; then
    kill "$gallery_pid" 2>/dev/null || true
    wait "$gallery_pid" 2>/dev/null || true
  fi
  if (( status != 0 )) && [[ -f "$scratch/gallery.log" ]]; then
    cat "$scratch/gallery.log" >&2
  fi
  rm -rf "$scratch"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'echo "Failed at line $LINENO: $BASH_COMMAND" >&2' ERR

mkdir -p "$captures"
if [[ $(uname -s) == Darwin ]]; then
  # macOS checks each fresh executable. Sign private copies once across all CLI calls.
  cp "$client" "$scratch/client"
  cp "$gallery" "$scratch/gallery"
  codesign --force --sign - "$scratch/client" "$scratch/gallery"
  client="$scratch/client"
  gallery="$scratch/gallery"
fi
EGUI_KIT_DEVTOOLS_ADDR=127.0.0.1:0 GSDV_STORE_PATH="$scratch/store" \
  "$gallery" modal >"$scratch/gallery.log" 2>&1 &
gallery_pid=$!
addr=
deadline=$((SECONDS + 40))
while kill -0 "$gallery_pid" 2>/dev/null && (( SECONDS < deadline )); do
  addr=$(sed -nE 's/^EGUI_KIT_DEVTOOLS_ADDR=(127\.0\.0\.1:[0-9]+)$/\1/p' "$scratch/gallery.log")
  [[ -n "$addr" ]] && break
  sleep 0.1
done
[[ -n "$addr" ]] || { echo "Gallery did not publish its loopback endpoint." >&2; exit 1; }

# Invoke one command against this run's ephemeral server, e.g. ctl find "Open modal".
ctl() {
  "$client" "$addr" "$@"
}

# Wait for a rendered frame satisfying a JSON condition, e.g. a dialog's Close button appears.
await_json() {
  local match=$1 last='' until_time=$((SECONDS + 10))
  shift
  while (( SECONDS < until_time )); do
    last=$(ctl "$@") || return 1
    if jq -e "$match" >/dev/null <<<"$last"; then
      return 0
    fi
    sleep 0.05
  done
  echo "Timed out waiting for [$*] to match [$match]. Got: $last" >&2
  return 1
}

# Move keyboard focus using the window's real tab order, e.g. Tab from the opener to Close.
tab_to() {
  local target=$1 until_time=$((SECONDS + 35))
  while (( SECONDS < until_time )); do
    if ctl focus | jq -e --arg target "$target" '.id == $target' >/dev/null; then
      return 0
    fi
    ctl key Tab >/dev/null
  done
  echo "Keyboard Tab did not reach $target." >&2
  return 1
}

# Capture from the viewport backend and verify the file format, e.g. modal-open -> PNG.
capture() {
  local path="$scratch/$1.png"
  ctl screenshot "$path" >/dev/null
  file -b "$path" | grep -q '^PNG image data, [1-9][0-9]* x [1-9][0-9]*'
}

# Measure the unobstructed lower-right surface in 8-bit luminance, e.g. a modal mask darkens white.
corner_luma() {
  magick "$scratch/$1.png" -gravity southeast -crop 12x12+8+8 +repage -colorspace gray \
    -format '%[fx:round(255*mean)]' info:
}

await_json 'length == 1' find 'Open modal'
trigger=$(ctl find 'Open modal' | jq -er '.[0] | select(.enabled) | .id')
ctl list | jq -e --arg id "$trigger" 'any(.[]; .id == $id and .label == "Open modal")' >/dev/null
ctl find "$trigger" | jq -e 'length == 1 and .[0].label == "Open modal"' >/dev/null
ctl find 'Missing devtools target' | jq -e 'length == 0' >/dev/null
if ctl click 'Missing devtools target' >"$scratch/missing" 2>&1; then
  echo "Click accepted a missing target." >&2
  exit 1
fi
grep -q 'found 0' "$scratch/missing"

tab_to "$trigger"
read -r x y < <(ctl find "$trigger" | jq -r '.[0].hit_rect | "\((.[0]+.[2])/2) \((.[1]+.[3])/2)"')
ctl hit "$x" "$y" | jq -e --arg id "$trigger" \
  '(.hovered | index($id) != null) and (.contains | index($id) != null)' >/dev/null
capture modal-before
# Trace while an independent client drives a real repaint. The click stays usable
# during sampling, and its repaint site is visible in the completed report.
ctl trace 5s >"$scratch/trace.json" &
trace_pid=$!
sleep 0.2
ctl click 'Open modal' | jq -e --arg id "$trigger" '.clicked == $id' >/dev/null
await_json 'length == 1' find 'Review changes'
wait "$trace_pid"
jq -e '.duration_ms == 5000 and any(.viewports[];
  .viewport == "root" and .frames > 0 and .passes >= .frames and
  .unattributed_passes <= .passes and
  any(.causes[]; (.file | endswith("devtools/transport.rs")) and .line > 0 and .requests > 0))' \
  "$scratch/trace.json" >/dev/null
close=$(ctl find Close | jq -er 'select(length == 1) | .[0].id')
tab_to "$close"
capture modal-open
before_luma=$(corner_luma modal-before)
open_luma=$(corner_luma modal-open)
(( before_luma - open_luma > 25 )) || { echo "Modal mask did not darken the viewport." >&2; exit 1; }
ctl key Escape | jq -e '.applied' >/dev/null
await_json 'length == 0' find 'Review changes'
await_json 'length == 1' find 'Modal closed'
await_json ".id == \"$trigger\"" focus
capture modal-closed
closed_luma=$(corner_luma modal-closed)
(( closed_luma - open_luma > 25 )) || { echo "Modal mask remained visible after Escape." >&2; exit 1; }

# Three genuine, overlapping confirmations expose identical button labels. egui's hit
# result identifies the interactive one even though all three occupy the same screen area.
ctl click 'Open three confirmations' >/dev/null
destroy='Click to destroy all'
await_json 'length == 3 and (map(.id) | unique | length == 3)' find "$destroy"
if ctl click "$destroy" >"$scratch/ambiguous" 2>&1; then
  echo "Click accepted an ambiguous label." >&2
  exit 1
fi
grep -q 'found 3' "$scratch/ambiguous"
targets=$(ctl find "$destroy")
top=
while read -r candidate x y; do
  if ctl hit "$x" "$y" | jq -e --arg id "$candidate" '.hovered | index($id) != null' >/dev/null; then
    top=$candidate
    break
  fi
done < <(jq -r '.[] | .hit_rect as $r | "\(.id) \(($r[0]+$r[2])/2) \(($r[1]+$r[3])/2)"' <<<"$targets")
[[ -n "$top" ]] || { echo "No confirmation was reachable by pointer." >&2; exit 1; }
ctl click "$top" | jq -e --arg id "$top" '.clicked == $id' >/dev/null
await_json 'length == 0' find "$destroy"

# The input borrows its visible label through AccessKit. Its clear action becomes
# available only when the host actually stores the text sent by the remote client.
await_json 'length == 1 and .[0].enabled' find Overview
ctl click Overview >/dev/null
await_json 'any(.[]; .role == "TextInput")' find 'Display name'
field=$(ctl find 'Display name' | jq -er '.[] | select(.role == "TextInput") | .id')
ctl click "$field" >/dev/null
await_json ".id == \"$field\"" focus
ctl find 'Clear display name' | jq -e 'length == 0' >/dev/null
ctl text '北极星 Polaris' | jq -e '.applied' >/dev/null
await_json 'length == 1' find 'Clear display name'
ctl click 'Clear display name' >/dev/null
await_json 'length == 0' find 'Clear display name'
mv "$scratch"/modal-*.png "$captures/"
echo "Native modal interaction verified. Screenshots in $captures"
