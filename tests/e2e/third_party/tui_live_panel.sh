#!/usr/bin/env bash
# Closed-loop Live Panel test against the real TUI: `gsdv watch` / `gsdv panel` talk to a running
# `gsdv tui --fps 30` over its hook socket; the screen is captured through an isolated tmux server.
# Covers: scripted layout + progress + streaming chart + log, default panel (`--panel`), quick
# commands opening nothing, one-shot `gsdv panel` incl. `--md-file` refresh, modal Esc, tabs,
# exit-code and stdout fidelity, the two-way canvas (declared `width`, Shift+wheel / horizontal
# wheel scrolling, `‹` / `›` edge indicators that page on click), natural block widths in a narrow panel (nothing squeezed, a wider terminal shows
# more), the viewport the one-shot commands report, and status colors (done -> success,
# failed -> danger, interrupted -> warning).
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; one TUI): quick-commands (1),
# watch-panels (2-3: the tab check cycles back to the bench panel of 2), panel-md-file (4, 4b),
# modal-report (5), interrupted-status (6), canvas-scroll (7), natural-widths (8), wide-single (9).
# Example: bash tests/e2e/third_party/tui_live_panel.sh [binary] [capture-dir]
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
source "$repo_root/tests/e2e/fixtures/tmux_capture.sh"
source "$repo_root/tests/e2e/fixtures/e2e_cases.sh"
e2e_cases \
  quick-commands '1: quick gsdv watch commands (and --panel --delay that ends first) open nothing; stdout kept' \
  watch-panels '2-3: scripted panel (layout, progress, streaming chart, log), stdout identical minus markers, exit code passthrough, done green / failed red, default --panel (running, tail, status), tabs F6' \
  panel-md-file '4: one-shot gsdv panel --md-file refreshes on focus-in, panel set / append; 4b: typo panel / block ids rejected with hints, outside gsdv a silent no-op' \
  modal-report '5: modal report: Esc hides, F3 shows, a content update shows it again, x closes' \
  interrupted-status '6: killing gsdv watch marks the panel interrupted in amber' \
  canvas-scroll '7: declared width extends the canvas, viewport reported, edge indicators page on click, Shift+wheel / horizontal wheel / kitty Shift scroll sideways' \
  natural-widths '8: blocks keep natural widths in a narrow panel (only the text in cells and passages wraps), a wider terminal shows the whole row' \
  wide-single '9: a wide table wraps in its cells, a long code line keeps its width (scrolled, not wrapped)'
binary="${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}"
binary="$(realpath "$binary")"
capture_dir="${2:-}"
# Short path: unix socket paths are limited to ~104 bytes.
tmp_dir="$(mktemp -d /tmp/gsdv-panel.XXXXXX)"
test_home="$tmp_dir/home"
workspace="$tmp_dir/ws"
store="$tmp_dir/store.json"
socket_name="gsdv-tui-panel-$$"
session_name="panel"
target="$session_name:0.0"

cleanup() {
  pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' 2>/dev/null | head -n 1 || true)"
  if [[ -n "$pane_pid" ]]; then
    pkill -TERM -P "$pane_pid" 2>/dev/null || true
    kill "$pane_pid" 2>/dev/null || true
  fi
  tmux -L "$socket_name" kill-server >/dev/null 2>&1 || true
  find "$tmp_dir" -depth -delete 2>/dev/null || true
}
trap cleanup EXIT

capture() { tmux_capture "$socket_name" "$target"; }

snapshot() {
  if [[ -n "$capture_dir" ]]; then
    mkdir -p "$capture_dir"
    capture >"$capture_dir/$1.txt"
    tmux_capture "$socket_name" "$target" -e >"$capture_dir/$1.ansi"
  fi
}

fail() {
  printf 'FAIL: %s\n' "$1" >&2
  capture >&2
  exit 1
}

wait_for() {
  for _ in $(seq 1 400); do
    capture | grep -F -- "$1" >/dev/null && return 0
    sleep 0.025
  done
  fail "timed out waiting for $1"
}

# `wait_colored <r;g;b> <text>`: wait until <text> is painted with that truecolor foreground
# (other SGR parameters and sequences may sit between the color and the text).
# Example: wait_colored '251;191;36' 'interrupted'.
wait_colored() {
  local esc=$'\033'
  local pattern="38;2;$1(;[0-9;:]*)?m(${esc}\\[[0-9;:]*m)*$2"
  for _ in $(seq 1 400); do
    tmux_capture "$socket_name" "$target" -e | grep -E -- "$pattern" >/dev/null && return 0
    sleep 0.025
  done
  tmux_capture "$socket_name" "$target" -e | grep -F -- "$2" | cat -v >&2 || true
  fail "$2 not painted in rgb($1)"
}

wait_gone() {
  for _ in $(seq 1 400); do
    capture | grep -F -- "$1" >/dev/null || return 0
    sleep 0.025
  done
  fail "still visible: $1"
}

mkdir -p "$test_home/bin" "$workspace" "$tmp_dir/t"
printf '%s\n' '#!/bin/sh' 'while :; do sleep 1; done' >"$test_home/bin/codex"
printf '%s\n' '#!/bin/sh' 'while :; do sleep 1; done' >"$test_home/bin/claude"
chmod +x "$test_home/bin/codex" "$test_home/bin/claude"
jq -n --arg path "$workspace" '{
    active: 0,
    default_agent_kind: "codex",
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{path: $path, agent_kind: "codex", agent_id: "panel-agent"}]
  }' >"$store"

tmux -L "$socket_name" new-session -d -x 160 -y 48 -s "$session_name" \
  "cd '$workspace' && exec env -u XDG_RUNTIME_DIR HOME='$test_home' TMPDIR='$tmp_dir/t' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' '$binary' tui --fps 30"
pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' | head -n 1)"
endpoint="$tmp_dir/t/gsdv-$(id -u)/$pane_pid.sock"
for _ in $(seq 1 200); do [[ -S "$endpoint" ]] && break; sleep 0.025; done
[[ -S "$endpoint" ]] || fail "hook socket $endpoint missing"
sleep 0.5

# Clients run outside the TUI with the hook endpoint pointing at it (like a hosted terminal).
gsdv_client() { env HOME="$test_home" GSDV_STORE_PATH="$store" GSDV_HOOK_ENDPOINT="$endpoint" "$binary" "$@"; }

if e2e_case quick-commands; then
# 1. Quick commands open nothing: no events, and `--panel --delay` that ends first.
out="$(gsdv_client watch -- sh -c 'echo plain')"
[[ "$out" == "plain" ]] || fail "plain watch stdout: $out"
out="$(gsdv_client watch --panel --delay 1500 --id quick -- sh -c 'echo fast')"
[[ "$out" == "fast" ]] || fail "quick watch stdout: $out"
sleep 0.4
if capture | grep -F -e 'echo plain' -e 'echo fast' >/dev/null; then fail "quick command opened a panel"; fi
snapshot 01-quick-nothing
fi

if e2e_case watch-panels; then
# 2. Scripted panel: layout + progress + streaming chart + log; stdout identical minus markers.
expected="$(bash "$repo_root/examples/panel/bench.sh" 24 0 | grep -v '^::gsdv ')"
set +e
actual="$(gsdv_client watch --id bench -- bash "$repo_root/examples/panel/bench.sh" 24 0.12)"
code=$?
set -e
[[ "$code" == 0 ]] || fail "bench exit code $code"
[[ "$actual" == "$expected" ]] || fail "bench stdout differs from the script's own output"
wait_for 'Benchmark demo'
wait_for '24 / 24'
wait_for 'done · exit 0'
# Finished OK -> success green.
wait_colored '34;197;94' 'done · exit 0'
snapshot 02-bench
screen="$(capture)"
for needle in 'throughput' 'p50 latency' 'ok case 24' '[×]'; do
  grep -F -- "$needle" <<<"$screen" >/dev/null || fail "bench panel missing $needle"
done
grep -E '[⠁-⣿]|[─│╭╮]' <<<"$screen" >/dev/null || fail "chart glyphs missing"
if grep -F '::gsdv' <<<"$screen" >/dev/null; then fail "marker lines leaked to the screen"; fi

# Exit codes pass through (and a failing run shows failed).
set +e
gsdv_client watch --id failing -- sh -c 'echo "::gsdv {\"op\":\"layout\",\"title\":\"Failing run\"}"; exit 5' >/dev/null
code=$?
set -e
[[ "$code" == 5 ]] || fail "exit code passthrough: $code"
wait_for 'Failing run'
wait_for 'failed · exit 5'
# Failed -> danger red.
wait_colored '248;113;113' 'failed · exit 5'
snapshot 03-failed-tab

# 3. Default panel for a plain command with --panel: elapsed time, output tail, final status.
# The job waits for go files, so `running` is checked while it really runs (no timing race on a
# loaded machine), and a line printed after the panel opened must stream in before the job ends.
gsdv_client watch --panel --id slow --title 'slow job' -- sh -c "echo step-one; while [ ! -e '$tmp_dir/go' ]; do sleep 0.1; done; echo step-two; while [ ! -e '$tmp_dir/go2' ]; do sleep 0.1; done; echo done" >"$tmp_dir/slow.out" &
watch_pid=$!
wait_for 'slow job'
wait_for 'step-one'
wait_for 'running ·'
snapshot 04-default-running
touch "$tmp_dir/go"
wait_for 'step-two'
capture | grep -F 'running ·' >/dev/null || fail "job ended before step-two showed"
touch "$tmp_dir/go2"
wait "$watch_pid"
[[ "$(cat "$tmp_dir/slow.out")" == $'step-one\nstep-two\ndone' ]] || fail "default panel stdout"
wait_for 'done · exit 0'
capture | grep -F 'exit 0' >/dev/null || fail "default status block"
snapshot 05-default-done

# Tabs: earlier panels stay; F6 cycles back to the first one (the benchmark).
tmux -L "$socket_name" send-keys -t "$target" F6
wait_for 'throughput'
wait_for 'Benchmark demo'
snapshot 05b-tab-cycle
fi

if e2e_case panel-md-file; then
# 4. One-shot `gsdv panel` with --md-file; edits to the file refresh the panel.
printf '# Plan\n\n- [x] protocol\n- [ ] renderer\n' >"$workspace/plan.md"
(cd "$workspace" && gsdv_client panel open --id plan --title 'Work plan' --layout right --md-file plan.md)
wait_for 'Work plan'
wait_for 'renderer'
printf '# Plan\n\n- [x] protocol\n- [x] renderer shipped\n' >"$workspace/plan.md"
# Focus-in is a check moment: the bound file is re-read.
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[I'
wait_for 'renderer shipped'
gsdv_client panel set --id plan --block md --md 'replaced by **panel set**'
wait_for 'replaced by panel set'
gsdv_client panel append --id plan --block md --line 'appended line'
wait_for 'appended line'
snapshot 06-md-file

# 4b. Acknowledgements: a typo'd panel / block id is rejected (exit 1 + hint) and opens nothing;
# the correct id exits 0 and updates the panel; outside gsdv the command is a silent no-op.
set +e
err="$(gsdv_client panel set --id plna --block md --md 'typo panel' 2>&1 >/dev/null)"
code=$?
set -e
[[ "$code" == 1 ]] || fail "typo'd panel id exit code $code ($err)"
grep -F 'unknown panel id `plna`' <<<"$err" >/dev/null || fail "typo'd panel error: $err"
grep -F 'did you mean `plan`?' <<<"$err" >/dev/null || fail "typo'd panel hint: $err"
set +e
err="$(gsdv_client panel append --id plan --block mdd --line 'typo block' 2>&1 >/dev/null)"
code=$?
set -e
[[ "$code" == 1 ]] || fail "typo'd block id exit code $code ($err)"
grep -F 'blocks in panel `plan`: `md`' <<<"$err" >/dev/null || fail "typo'd block hint: $err"
err="$(gsdv_client panel set --id plan --block md --md 'acked **update**' 2>&1 >/dev/null)"
[[ -z "$err" ]] || fail "accepted update printed: $err"
wait_for 'acked update'
sleep 0.2
if capture | grep -F -e 'plna' -e 'typo panel' -e 'typo block' >/dev/null; then
  fail "rejected update reached the screen"
fi
out="$(env -u GSDV_HOOK_ENDPOINT HOME="$test_home" GSDV_STORE_PATH="$store" "$binary" panel set --id nope --block x --md y 2>&1)"
[[ -z "$out" ]] || fail "panel outside gsdv printed: $out"
snapshot 06b-acks
fi

if e2e_case modal-report; then
# 5. Modal report: Esc hides it, F3 shows it again, a later one-shot content update (the agent
# answering what the user typed) shows it again, x closes it.
gsdv_client panel send --id report '{"op":"layout","title":"Results","layout":"modal","blocks":[{"id":"after","type":"stat","label":"after","value":"148 ms","delta":"-82%","tone":"good"}]}'
wait_for '148 ms'
wait_for '▣ modal'
snapshot 07-modal
tmux -L "$socket_name" send-keys -t "$target" Escape
wait_gone '148 ms'
tmux -L "$socket_name" send-keys -t "$target" F3
wait_for '148 ms'
tmux -L "$socket_name" send-keys -t "$target" Escape
wait_gone '148 ms'
gsdv_client panel send --id report '{"op":"insert","block":{"id":"note","type":"md","text":"follow-up answer"}}' >/dev/null
wait_for 'follow-up answer'
wait_for '148 ms'
tmux -L "$socket_name" send-keys -t "$target" x
wait_gone '148 ms'
snapshot 08-modal-closed
fi

if e2e_case interrupted-status; then
# 6. Interrupted producer: killing watch marks the panel interrupted.
gsdv_client watch --id killed -- sh -c 'echo "::gsdv {\"op\":\"layout\",\"title\":\"Killed run\"}"; sleep 30' >/dev/null &
killed_pid=$!
wait_for 'Killed run'
children="$(pgrep -P "$killed_pid" || true)"
kill -KILL "$killed_pid"
[[ -n "$children" ]] && kill $children 2>/dev/null || true
wait_for 'interrupted'
# Interrupted -> warning amber (not danger red).
wait_colored '251;191;36' 'interrupted'
snapshot 09-interrupted
fi

if e2e_case canvas-scroll; then
# 7. Canvas: blocks with a declared `width` extend the panel to the right; the one-shot command
# reports the visible viewport; Shift+wheel and the horizontal wheel scroll the canvas sideways.
out="$(gsdv_client panel viewport --id wide)"
grep -E '^panel wide viewport: [0-9]+x[0-9]+ px \(terminal\)$' <<<"$out" >/dev/null || fail "viewport query: $out"
out="$(gsdv_client panel send --id wide - <<'JSON'
{"op":"layout","title":"Wide canvas","layout":"right","blocks":[
 {"id":"lead","type":"md","text":"leadline fits the visible width"},
 {"type":"row","children":[
  {"id":"west","type":"md","width":480,"text":"westword"},
  {"id":"east","type":"md","width":320,"text":"eastword"}]}]}
JSON
)"
viewport="$(sed -nE 's/^panel wide viewport: ([0-9]+)x([0-9]+) px \(terminal\)$/\1 \2/p' <<<"$out")"
[[ -n "$viewport" ]] || fail "layout ack without viewport: $out"
read -r view_w view_h <<<"$viewport"
# Right split of the 160-column screen: about 0.42 of the agent area, in 8 px columns / 16 px rows.
(( view_w >= 400 && view_w <= 640 && view_h >= 500 )) || fail "unexpected viewport $viewport"
wait_for 'leadline fits'
wait_for 'westword'
wait_for '↔ 1-'
if capture | grep -F 'eastword' >/dev/null; then fail "east block visible before scrolling"; fi
snapshot 10-canvas-left
# Edge indicators: while canvas waits beyond an edge, that edge column of the body shows a dim
# column of `‹` (left) / `›` (right). The docked panel ends at the screen's right edge, so `›`
# ends its rows, and `‹` follows the splitter and the one-column inset (`│ ‹`).
# `wait_edges <left yes|no> <right yes|no>` waits until both edges match.
wait_edges() {
  local left=0 right=0 left_ok right_ok
  for _ in $(seq 1 400); do
    left="$(capture | grep -c -- '│ ‹' || true)"
    right="$(capture | grep -c -- '›$' || true)"
    if [[ "$1" == yes ]]; then left_ok=$((left >= 10)); else left_ok=$((left == 0)); fi
    if [[ "$2" == yes ]]; then right_ok=$((right >= 10)); else right_ok=$((right == 0)); fi
    ((left_ok && right_ok)) && return 0
    sleep 0.025
  done
  fail "edge indicators: wanted left=$1 right=$2, saw $left / $right rows"
}
# Left click at a 1-based screen cell (SGR press + release). Example: click_at 159 20.
click_at() {
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;'"$1;$2"'M'$'\033[<0;'"$1;$2"'m'
}
wait_edges no yes
# One Shift+wheel step (8 columns) leaves canvas on both sides; one step back hides `‹` again.
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<69;150;20M'
wait_edges yes yes
snapshot 10b-canvas-both-edges
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<68;150;20M'
wait_edges no yes
# Clicking `›` pages one viewport right, clamped at the end: `›` goes, `‹` comes. The body's
# right column is 159 (1-based) on the 160-column screen; its width comes from `↔ first-last/total`.
read -r first last < <(capture | sed -nE 's/.*↔ ([0-9]+)-([0-9]+)\/.*/\1 \2/p' | head -n 1)
right_col=159
left_col=$((right_col - (last - first)))
click_at "$right_col" 20
wait_for 'eastword'
wait_gone 'westword'
wait_edges yes no
read -r end total < <(capture | sed -nE 's/.*↔ [0-9]+-([0-9]+)\/([0-9]+).*/\1 \2/p' | head -n 1)
[[ "$end" == "$total" ]] || fail "paging right stopped at column $end of $total"
snapshot 10c-canvas-paged-right
# Clicking `‹` pages back to the start.
click_at "$left_col" 20
wait_for 'westword'
wait_gone 'eastword'
wait_edges no yes
wait_for '↔ 1-'
# Every way a terminal delivers sideways scrolling moves the canvas: `wheel_x <right> <left>` sends
# eight SGR reports of each button over the panel and checks the east block comes into view, then
# the west block comes back.
wheel_x() {
  for _ in {1..8}; do tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<'"$1"';150;20M'; done
  wait_for 'eastword'
  if capture | grep -F 'westword' >/dev/null; then fail "west block visible after button $1"; fi
  for _ in {1..8}; do tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<'"$2"';150;20M'; done
  wait_for 'westword'
  wait_gone 'eastword'
}
# Shift+wheel down / up (64 + shift 4 + down 1 / up 0), like the directory picker.
wheel_x 69 68
snapshot 11-canvas-shift-wheel
# Horizontal wheel (66 left / 67 right: tilt wheels, trackpads).
wheel_x 67 66
# Horizontal wheel with Shift held (70 / 71): macOS turns Shift+wheel into a horizontal wheel.
wheel_x 71 70
# A kitty-protocol terminal reports the Shift press itself first (output freezes for a native
# selection); the wheel that follows still scrolls and repaints.
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[57441;2u'
wheel_x 69 68
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[57441;1:3u'
snapshot 12-canvas-back
# Without declared widths the row fits the visible width again (no horizontal indicator).
gsdv_client panel set --id wide --block west --json '{"width":null}' >/dev/null
gsdv_client panel set --id wide --block east --json '{"width":null}' >/dev/null
wait_gone '↔'
wait_for 'eastword'
wait_edges no no
snapshot 13-canvas-fit
fi

if e2e_case natural-widths; then
# 8. Natural widths: blocks without `width` keep the width their content needs; only text wraps. A row of a table,
# a 480 px chart and a passage is wider than the visible area: nothing is squeezed, the rest of the
# row waits off-screen for Shift+wheel, and a wider terminal shows more of it at once.
gsdv_client panel send --id natural - >/dev/null <<'JSON'
{"op":"layout","title":"Natural widths","layout":"right","blocks":[
 {"type":"row","children":[
  {"id":"tbl","type":"table","columns":["service","region","p99"],"rows":[["alpha-service-gateway-primary","us-east-1","182 ms"],["beta-cache","eu-west-2","9 ms"]]},
  {"id":"fig","type":"chart","height":160,"spec":{"type":"interval","width":480,"data":[{"zone":"north","ms":12},{"zone":"south","ms":30}],"encode":{"x":"zone","y":"ms"}}},
  {"id":"txt","type":"md","text":"Passage words stay readable beside the table and the figure, wrapping at forty columns instead of a few characters."}]}]}
JSON
wait_for 'Natural widths'
# A table takes at most forty columns beside other blocks: its longest cell wraps, nothing is cut.
wait_for 'alpha-service-gateway'
wait_for '-primary '
wait_for '↔ 1-'
# Table 40 + chart 60 + passage 40 columns, plus gaps.
canvas_cols="$(capture | sed -nE 's/.*↔ [0-9]+-[0-9]+\/([0-9]+).*/\1/p' | head -n 1)"
(( canvas_cols >= 140 )) || fail "natural row canvas is only $canvas_cols columns"
if capture | grep -F 'Passage words' >/dev/null; then fail "passage visible before scrolling"; fi
snapshot 14-natural-left
for _ in {1..14}; do tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<69;150;20M'; done
# The passage keeps about forty columns per line.
wait_for 'Passage words stay readable beside'
wait_gone 'alpha-service-gateway'
snapshot 15-natural-right
# A wider terminal fits the whole row: table and passage together, no sideways indicator.
tmux -L "$socket_name" resize-window -t "$session_name" -x 420 -y 48
wait_for 'alpha-service-gateway-primary'
wait_for 'Passage words stay readable beside'
wait_gone '↔'
snapshot 16-natural-wide
tmux -L "$socket_name" resize-window -t "$session_name" -x 160 -y 48
fi

if e2e_case wide-single; then
# 9. A wide table wraps in its cells; a long code line keeps its width.
gsdv_client panel send --id single - >/dev/null <<'JSON'
{"op":"layout","title":"Single wide","layout":"right","blocks":[
 {"id":"cfg","type":"table","columns":["key","value","note"],"rows":[["listen_address","0.0.0.0:8443","public TLS endpoint terminated at the edge"],["pool_size","64","connections per worker"]]},
 {"id":"code","type":"md","text":"```sh\ncargo test -p gsdv-core --lib panel::canvas -- --nocapture --test-threads=1   # tail-marker-zz\n```"}]}
JSON
wait_for 'Single wide'
wait_for 'cargo test -p gsdv-core'
wait_for '↔ 1-'
if capture | grep -F 'tail-marker-zz' >/dev/null; then fail "code line end visible before scrolling"; fi
snapshot 17-single-left
for _ in {1..6}; do tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<69;150;20M'; done
# The end of the code line is on the same row as its middle: scrolled, not wrapped.
wait_for '--test-threads=1   # tail-marker-zz'
snapshot 18-single-right
tmux -L "$socket_name" resize-window -t "$session_name" -x 420 -y 48
wait_for 'public TLS endpoint terminated at the edge'
wait_for 'cargo test -p gsdv-core --lib panel::canvas -- --nocapture --test-threads=1   # tail-marker-zz'
wait_gone '↔'
snapshot 19-single-wide
tmux -L "$socket_name" resize-window -t "$session_name" -x 160 -y 48
fi

printf 'PASS: tui live panel\n'
