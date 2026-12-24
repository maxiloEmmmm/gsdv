#!/usr/bin/env bash
# Verifies diagram animation (termdiagram::anim::Animator) in the real TUI Markdown preview and Live
# Panel: (a) g6 `ant-line` / `flow` edges and a mermaid `e1@{ animate: true }` edge move between two
# moments; (b) g6 `breathing-circle` / `ripple-circle` nodes pulse; (c) rewriting a mermaid block on
# disk and updating a Live Panel md block show an in-between frame (neither the old nor the new
# figure); (d) folding a g6 tree node shows an in-between frame; (e) an animated diagram that is not
# on screen (scrolled out, another file, panel closed) makes the TUI write zero bytes, measured on the
# pane's raw output (tmux pipe-pane).
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one TUI, each case opens
# its own file): edge-flow (a), node-pulse (b), rewrite-midway (c, file), fold-midway (d),
# offscreen-silence (e: scrolled out, another file), panel-flow (Live Panel flow, update midway, close).
# Example: bash tests/e2e/third_party/tui_diagram_anim.sh [binary] [capture-dir]
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"
source "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  edge-flow '(a) mermaid animate: true and g6 ant-line / flow edges move between two moments' \
  node-pulse '(b) g6 breathing-circle / ripple-circle nodes pulse' \
  rewrite-midway '(c) rewriting a mermaid block on disk shows an in-between frame (focus-in reload)' \
  fold-midway '(d) folding a g6 tree node (double click) shows an in-between frame, +2 marker' \
  offscreen-silence '(e) an animated diagram scrolled out of the preview or behind another file writes zero bytes (pipe-pane); scrolled back it resumes' \
  panel-flow 'Live Panel md block flow animates, updating the block shows an in-between frame, closing the panel stops all output'

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
binary="${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}"
binary="$(realpath "$binary")"
capture_dir="${2:-}"
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/gsdv-tui-anim.XXXXXX")"
test_home="$tmp_dir/home"
workspace="$tmp_dir/workspace"
store="$tmp_dir/store.json"
burst_dir="$tmp_dir/burst"
output_log="$tmp_dir/pane-output.log"
socket_name="anim-$$"
session_name="anim"
target="$session_name:0.0"

# Stops only this test's isolated tmux server and process tree.
cleanup() {
  pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' 2>/dev/null | head -n 1 || true)"
  if [[ -n "$pane_pid" ]]; then
    pkill -TERM -P "$pane_pid" 2>/dev/null || true
    kill "$pane_pid" 2>/dev/null || true
  fi
  tmux -L "$socket_name" kill-server >/dev/null 2>&1 || true
  find "$tmp_dir" -depth -delete
}
trap cleanup EXIT

capture() {
  tmux_capture "$socket_name" "$target"
}

capture_ansi() {
  tmux_capture "$socket_name" "$target" -e
}

snapshot() {
  if [[ -n "$capture_dir" ]]; then
    mkdir -p "$capture_dir"
    capture >"$capture_dir/$1.txt"
    capture_ansi >"$capture_dir/$1.ansi"
  fi
}

# Keeps an already captured ANSI frame ($1) as evidence named $2 (.ansi and plain .txt).
keep() {
  if [[ -n "$capture_dir" ]]; then
    mkdir -p "$capture_dir"
    cp "$1" "$capture_dir/$2.ansi"
    strip <"$1" >"$capture_dir/$2.txt"
  fi
}

# Removes SGR escapes: ANSI capture -> plain text.
strip() {
  perl -pe 's/\e\[[0-9;:]*m//g'
}

wait_for() {
  for _ in $(seq 1 400); do
    capture | grep -F -- "$1" >/dev/null && return 0
    sleep 0.02
  done
  printf 'FAIL: timed out waiting for %s\n' "$1" >&2
  capture >&2
  exit 1
}

wait_gone() {
  for _ in $(seq 1 400); do
    capture | grep -F -- "$1" >/dev/null || return 0
    sleep 0.02
  done
  printf 'FAIL: %s did not disappear\n' "$1" >&2
  capture >&2
  exit 1
}

absent() {
  if capture | grep -F -- "$1" >/dev/null; then
    printf 'FAIL: unexpected %s\n' "$1" >&2
    capture >&2
    exit 1
  fi
}

# Prints "column row" (1-based display cells, for SGR mouse) of the first match of $1, column + $2.
locate() {
  python3 -c '
import sys, unicodedata
needle, offset = sys.argv[1], int(sys.argv[2])
for row, line in enumerate(sys.stdin.read().split("\n"), 1):
    index = line.find(needle)
    if index >= 0:
        col = sum(2 if unicodedata.east_asian_width(c) in "WF" else 1 for c in line[:index])
        print(col + 1 + offset, row)
        break
' "$1" "$2"
}

click() {
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;'"$1;$2"'M'
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;'"$1;$2"'m'
}

# SGR mouse wheel at column $1 row $2: $3 = 64 up / 65 down.
wheel() {
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<'"$3;$1;$2"'M'
}

key() {
  tmux -L "$socket_name" send-keys -t "$target" "$@"
}

open_file() {
  read -r file_col file_row < <(capture | locate "$1" 1)
  click "$file_col" "$file_row"
}

# Plain rows of an ANSI frame file ($1) from the first row containing $2 through the first later row
# containing $3: the figure region, so changes elsewhere on screen never count as animation.
region() {
  strip <"$1" | awk -v a="$2" -v b="$3" 'index($0, a) { on = 1 } on { print } on && index($0, b) { exit }'
}

# Captures ANSI frames as fast as tmux allows (about 5-10 ms each) into $burst_dir/$1-NNNN.ansi until
# the screen has (or, with $3 = gone, no longer has) $2, then 80 more frames to cover the rest of the
# transition. Gives up after 2000 frames.
burst() {
  mkdir -p "$burst_dir"
  local i=0 after=-1 frame seen
  while ((i < 2000)); do
    i=$((i + 1))
    frame="$(printf '%s/%s-%04d.ansi' "$burst_dir" "$1" "$i")"
    capture_ansi >"$frame"
    if ((after < 0)); then
      seen=0
      strip <"$frame" | grep -F -- "$2" >/dev/null && seen=1
      if [[ "${3:-}" == gone ]]; then seen=$((1 - seen)); fi
      ((seen == 1)) && after=80
    else
      after=$((after - 1))
      ((after == 0)) && return 0
    fi
  done
}

# Fails unless the figure between $2 and $3 shows at least two different pictures among the frames
# matching the glob $1; keeps the first two distinct frames as $4-a / $4-b.
expect_motion() {
  local first="" first_region="" frame
  for frame in $1; do
    if [[ -z "$first" ]]; then
      first="$frame"
      first_region="$(region "$frame" "$2" "$3")"
      continue
    fi
    if [[ "$(region "$frame" "$2" "$3")" != "$first_region" ]]; then
      keep "$first" "$4-a"
      keep "$frame" "$4-b"
      return 0
    fi
  done
  printf 'FAIL: %s did not move\n%s\n' "$4" "$first_region" >&2
  exit 1
}

# Figure region with runs of spaces squeezed: a figure that only moved sideways (re-centred) compares
# equal, so only real interpolation counts as an in-between frame.
shape() {
  region "$@" | tr -s ' '
}

# Finds a frame among $burst_dir/$1-*.ansi whose figure (between $2 and $3) is neither the old figure
# ($4, ANSI frame) nor the settled new one ($5), even ignoring sideways shifts; keeps it as evidence $6.
expect_midway() {
  local old new frame
  old="$(shape "$4" "$2" "$3")"
  new="$(shape "$5" "$2" "$3")"
  if [[ "$old" == "$new" ]]; then
    printf 'FAIL: %s: the figure did not change\n%s\n' "$6" "$new" >&2
    exit 1
  fi
  for frame in "$burst_dir/$1"-*.ansi; do
    local now
    now="$(shape "$frame" "$2" "$3")"
    if [[ "$now" != "$old" && "$now" != "$new" ]]; then
      keep "$frame" "$6"
      return 0
    fi
  done
  printf 'FAIL: %s: no in-between frame (transition skipped)\n' "$6" >&2
  exit 1
}

# Bytes the TUI wrote to the pane during $1 seconds (tmux pipe-pane log).
output_bytes() {
  local before after
  before="$(wc -c <"$output_log")"
  sleep "$1"
  after="$(wc -c <"$output_log")"
  echo $((after - before))
}

mkdir -p "$test_home/bin" "$workspace"
fence='```'
cat >"$workspace/mflow.md" <<EOF
# Mermaid flow

${fence}mermaid
flowchart LR
  client[Client] e1@--> api[API]
  api e2@--> db[(Orders DB)]
  e1@{ animate: true }
  e2@{ animation: slow }
${fence}

End of mermaid flow.
EOF
cat >"$workspace/gflow.md" <<EOF
# G6 flow

${fence}g6
{"data": {"nodes": [{"id": "api", "style": {"x": 0, "y": 0}}, {"id": "queue", "style": {"x": 220, "y": 0}},
  {"id": "worker", "style": {"x": 440, "y": 0}}],
 "edges": [{"source": "api", "target": "queue", "type": "ant-line"},
  {"source": "queue", "target": "worker", "style": {"flow": {"speed": 20, "dash": [6, 4]}}}]},
 "node": {"style": {"labelText": {"expr": "d.id"}, "size": 28}}, "edge": {"style": {"endArrow": true}}}
${fence}

End of g6 flow.
EOF
cat >"$workspace/pulse.md" <<EOF
# G6 pulse

${fence}g6
{"data": {"nodes": [{"id": "api", "style": {"x": 0, "y": 0}},
  {"id": "queue", "type": "breathing-circle", "style": {"x": 220, "y": 0}},
  {"id": "worker", "type": "ripple-circle", "style": {"x": 440, "y": 0}}],
 "edges": [{"source": "api", "target": "queue"}, {"source": "queue", "target": "worker"}]},
 "node": {"style": {"labelText": {"expr": "d.id"}, "size": 28}}, "edge": {"style": {"endArrow": true}}}
${fence}

End of g6 pulse.
EOF
cat >"$workspace/rewrite.md" <<EOF
# Rewrite target

${fence}mermaid
flowchart LR
  client[Client] --> api[API]
  api --> db[(Orders DB)]
${fence}

End of rewrite.
EOF
cat >"$workspace/tree.md" <<EOF
# Module tree

${fence}g6
{"data": {"id": "app", "children": [
  {"id": "ui", "children": [{"id": "panels"}, {"id": "editor"}]},
  {"id": "core", "children": [{"id": "store"}, {"id": "events"}]}]},
 "node": {"style": {"labelText": {"expr": "d.id"}, "labelPlacement": "right"}},
 "edge": {"type": "polyline"},
 "layout": {"type": "indented", "direction": "LR", "indent": 60, "getHeight": {"expr": "16"}, "getWidth": {"expr": "16"}}}
${fence}

End of tree.
EOF
{
  printf '# Long page\n\n%smermaid\nflowchart LR\n  client[Client] e1@--> api[API]\n  e1@{ animate: true }\n%s\n\n' "$fence" "$fence"
  for i in $(seq 1 120); do printf 'Filler paragraph %s.\n\n' "$i"; done
  printf 'End of long page.\n'
} >"$workspace/long.md"
cat >"$workspace/static.md" <<EOF
# Static

Plain text, nothing moves.
EOF
cat >"$workspace/explain.md" <<EOF
# Panel flow

${fence}mermaid
flowchart LR
  up[Uploader] e1@--> px[Proxy]
  e1@{ animate: true }
${fence}

Panel rewrite section.

${fence}mermaid
flowchart LR
  a[Draft] --> b[Review]
${fence}

End of panel.
EOF
for agent in codex claude; do
  printf '%s\n' '#!/bin/sh' 'while :; do sleep 1; done' >"$test_home/bin/$agent"
  chmod +x "$test_home/bin/$agent"
done
jq -n \
  --arg path "$workspace" \
  '{
    active: 0,
    default_agent_kind: "codex",
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: $path, agent_kind: "codex", agent_id: "anim-agent"}]
  }' >"$store"

mkdir -p "$tmp_dir/t"
tmux -L "$socket_name" new-session -d -x 150 -y 60 -s "$session_name" \
  "cd '$workspace' && exec env -u XDG_RUNTIME_DIR HOME='$test_home' TMPDIR='$tmp_dir/t' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' '$binary' tui --fps 30"
wait_for '[Ctrl+Q]'
pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' | head -n 1)"
endpoint="$tmp_dir/t/gsdv-$(id -u)/$pane_pid.sock"
gsdv_client() { env HOME="$test_home" GSDV_STORE_PATH="$store" GSDV_HOOK_ENDPOINT="$endpoint" "$binary" "$@"; }
: >"$output_log"
tmux -L "$socket_name" pipe-pane -t "$target" -o "cat >> '$output_log'"

tui_quick_action "$socket_name" "$target" Dir
wait_for 'Root'
click 1 2
wait_for 'mflow.md'

mkdir -p "$burst_dir"

if e2e_case edge-flow; then
# (a) Edge flows: the dashes move between two moments (mermaid `animate: true`, g6 ant-line / flow).
open_file 'mflow.md'
wait_for 'Orders DB'
sleep 0.4
for i in 1 2 3 4 5; do capture_ansi >"$burst_dir/mflow-$i.ansi"; sleep 0.12; done
expect_motion "$burst_dir/mflow-*.ansi" 'Mermaid flow' 'End of mermaid flow' a-mermaid-flow

open_file 'gflow.md'
wait_for 'worker'
# G6 plays its enter transition first; the flow keeps moving after it.
sleep 1.2
for i in 1 2 3 4 5; do capture_ansi >"$burst_dir/gflow-$i.ansi"; sleep 0.12; done
expect_motion "$burst_dir/gflow-*.ansi" 'G6 flow' 'End of g6 flow' a-g6-flow
fi

if e2e_case node-pulse; then
# (b) Pulses: the breathing node's border and the ripple ring change over a few cycles.
open_file 'pulse.md'
wait_for 'worker'
sleep 1.2
for i in $(seq -w 1 20); do capture_ansi >"$burst_dir/pulse-$i.ansi"; sleep 0.1; done
expect_motion "$burst_dir/pulse-*.ansi" 'G6 pulse' 'End of g6 pulse' b-g6-pulse
fi

if e2e_case rewrite-midway; then
# (c) Rewriting the block on disk: a frame between the old and the new figure.
open_file 'rewrite.md'
wait_for 'Orders DB'
sleep 0.6
capture_ansi >"$burst_dir/rewrite-old.ansi"
keep "$burst_dir/rewrite-old.ansi" c-rewrite-0-old
cat >"$workspace/rewrite.md" <<EOF
# Rewrite target

${fence}mermaid
flowchart LR
  client[Client] --> api[API]
  api --> cache[[Cache]]
  cache --> db[(Orders DB)]
${fence}

End of rewrite.
EOF
# Focus-in is the moment gsdv checks the open file.
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[I'
burst rewrite Cache
wait_for 'Cache'
sleep 1
capture_ansi >"$burst_dir/rewrite-new.ansi"
keep "$burst_dir/rewrite-new.ansi" c-rewrite-2-new
expect_midway rewrite 'Rewrite target' 'End of rewrite' "$burst_dir/rewrite-old.ansi" "$burst_dir/rewrite-new.ansi" c-rewrite-1-midway
fi

if e2e_case fold-midway; then
# (d) Folding a tree node (double click on `ui`): a frame between unfolded and folded.
open_file 'tree.md'
wait_for 'panels'
# A click in the text opens the figure over the whole screen; folding happens there.
read -r col row < <(capture | locate ' ui' 1)
click "$((col - 2))" "$row"
wait_for 'Esc closes'
sleep 1.5
capture_ansi >"$burst_dir/fold-old.ansi"
keep "$burst_dir/fold-old.ansi" d-fold-0-old
read -r col row < <(capture | locate ' ui' 1)
for _ in 1 2; do click "$((col - 2))" "$row"; done
burst fold panels gone
wait_gone 'panels'
sleep 1.5
capture_ansi >"$burst_dir/fold-new.ansi"
keep "$burst_dir/fold-new.ansi" d-fold-2-new
grep -F '+2' <(strip <"$burst_dir/fold-new.ansi") >/dev/null || { printf 'FAIL: folded marker missing\n' >&2; exit 1; }
expect_midway fold 'Esc closes' '\[Ctrl+Q\]' "$burst_dir/fold-old.ansi" "$burst_dir/fold-new.ansi" d-fold-1-midway
tmux -L "$socket_name" send-keys -t "$target" Escape
wait_gone 'Esc closes'
fi

if e2e_case offscreen-silence; then
# (e) Off-screen animation writes nothing: visible flow keeps producing frames; scrolled out of the
# preview, another file, and a closed Live Panel produce zero bytes.
open_file 'long.md'
wait_for 'Filler paragraph 1.'
sleep 0.5
visible_bytes="$(output_bytes 1)"
snapshot e-1-visible
[[ "$visible_bytes" -gt 2000 ]] || { printf 'FAIL: visible flow wrote only %s bytes in 1s\n' "$visible_bytes" >&2; exit 1; }
read -r col row < <(capture | locate 'Filler paragraph 3.' 0)
for _ in $(seq 1 40); do wheel "$col" "$row" 65; done
wait_for 'End of long page'
absent 'Client'
sleep 0.5
scrolled_bytes="$(output_bytes 1.5)"
snapshot e-2-scrolled-out
[[ "$scrolled_bytes" -eq 0 ]] || { printf 'FAIL: scrolled-out flow still wrote %s bytes\n' "$scrolled_bytes" >&2; exit 1; }
for _ in $(seq 1 60); do wheel "$col" "$row" 64; done
wait_for 'Client'
sleep 0.3
back_bytes="$(output_bytes 1)"
[[ "$back_bytes" -gt 2000 ]] || { printf 'FAIL: flow did not resume (%s bytes)\n' "$back_bytes" >&2; exit 1; }
open_file 'static.md'
wait_for 'nothing moves'
sleep 0.5
other_bytes="$(output_bytes 1.5)"
snapshot e-3-other-file
[[ "$other_bytes" -eq 0 ]] || { printf 'FAIL: hidden preview still wrote %s bytes\n' "$other_bytes" >&2; exit 1; }
fi

if e2e_case panel-flow; then
# Live Panel md block: the flow animates while the panel shows it; updating the block shows an
# in-between frame; closing the panel stops all output.
key Escape
sleep 0.3
(cd "$workspace" && gsdv_client panel open --id flow --title 'Panel flow' --layout right --md-file explain.md)
wait_for 'Uploader'
sleep 0.5
panel_bytes="$(output_bytes 1)"
snapshot e-4-panel
[[ "$panel_bytes" -gt 1000 ]] || { printf 'FAIL: panel flow wrote only %s bytes in 1s\n' "$panel_bytes" >&2; exit 1; }
capture_ansi >"$burst_dir/panel-old.ansi"
keep "$burst_dir/panel-old.ansi" c-panel-0-old
# Same panel, updated content: the second (static) block is rewritten, the flow block is unchanged.
sed 's/a\[Draft\] --> b\[Review\]/a[Draft] --> b[Review] --> c[Publish]/' "$workspace/explain.md" >"$tmp_dir/explain.md"
mv "$tmp_dir/explain.md" "$workspace/explain.md"
(cd "$workspace" && gsdv_client panel open --id flow --title 'Panel flow' --layout right --md-file explain.md)
burst panel Publish
wait_for 'Publish'
sleep 1
capture_ansi >"$burst_dir/panel-new.ansi"
keep "$burst_dir/panel-new.ansi" c-panel-2-new
expect_midway panel 'Panel rewrite' 'End of panel' "$burst_dir/panel-old.ansi" "$burst_dir/panel-new.ansi" c-panel-1-midway
gsdv_client panel close --id flow >/dev/null
wait_gone 'Uploader'
sleep 0.5
closed_bytes="$(output_bytes 1.5)"
snapshot e-5-panel-closed
[[ "$closed_bytes" -eq 0 ]] || { printf 'FAIL: closed panel still wrote %s bytes\n' "$closed_bytes" >&2; exit 1; }
fi

if [[ -n "$capture_dir" ]]; then
  printf 'visible %s\nscrolled-out %s\nback %s\nother-file %s\npanel %s\npanel-closed %s\n' \
    "${visible_bytes:--}" "${scrolled_bytes:--}" "${back_bytes:--}" "${other_bytes:--}" "${panel_bytes:--}" "${closed_bytes:--}" \
    >"$capture_dir/e-bytes.txt"
fi
echo "tui_diagram_anim: ok"
