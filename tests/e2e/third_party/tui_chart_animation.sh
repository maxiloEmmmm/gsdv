#!/usr/bin/env bash
# Verifies chart animation in the real TUI, measured from tmux captures: the Markdown preview plays
# `animate.enter` and morphs a block whose file is rewritten; a Live Panel plays the enter
# animation, morphs a `chart` block on `panel set` and a ```chart inside an `md` block when its text
# is replaced, keeps a `timingKeyframe` loop running, and reveals bars one after another with
# per-element `enterDelay`. "Ink" = filled eighths of the bar glyphs (█ = 8, ▄ = 4, ▁ = 1, ...).
# Cases (E2E_ONLY=<case>[,…] runs only those, E2E_ONLY=list lists them; all share one TUI):
# preview-morph, panel-set-morph, panel-md-morph, keyframe-loop, stagger-reveal. A panel case run
# without panel-set-morph first opens an empty Live Panel to measure against.
# Example: bash tests/e2e/third_party/tui_chart_animation.sh [binary] [capture-dir]
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"
source "$(dirname "$0")/../fixtures/e2e_cases.sh"
e2e_cases \
  preview-morph 'Markdown preview plays animate.enter, then morphs when the file is rewritten (focus-in)' \
  panel-set-morph 'Live Panel chart block plays its enter animation and morphs on `panel set` data' \
  panel-md-morph 'a ```chart inside a Live Panel md block morphs when the block text is replaced' \
  keyframe-loop 'timingKeyframe with an infinite alternate loop keeps changing in the Live Panel' \
  stagger-reveal 'per-element enterDelay reveals the bars one after another in the Live Panel'

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
binary="${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}"
binary="$(realpath "$binary")"
capture_dir="${2:-}"
# Short real path: unix socket paths are limited to ~104 bytes, and file watching reports real paths.
tmp_dir="$(cd "$(mktemp -d /tmp/gsdv-anim.XXXXXX)" && pwd -P)"
test_home="$tmp_dir/home"
workspace="$tmp_dir/ws"
store="$tmp_dir/store.json"
socket_name="gsdv-tui-anim-$$"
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
  find "$tmp_dir" -depth -delete 2>/dev/null || true
}
trap cleanup EXIT

capture() { tmux_capture "$socket_name" "$target"; }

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

click() {
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;'"$1;$2"'M'
  tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;'"$1;$2"'m'
}

# Ink of the current screen from column $INK_FROM on (1-based), e.g. ink -> 264. awk, not python3:
# a python start for each sample left 3 samples a second on a busy machine, too few to see a 1 s plateau.
INK_FROM=1
ink() {
  capture | cut -c"$INK_FROM"- | awk '
    BEGIN {
      n = split("█8 ▇7 ▆6 ▅5 ▄4 ▃3 ▂2 ▁1 ▐4 ▌4 ▀4 ▗1 ▖1 ▝1 ▘1 ▟3 ▙3 ▛3 ▜3", cells, " ")
      for (i = 1; i <= n; i++) { weight[i] = substr(cells[i], length(cells[i])); sub(/[0-9]$/, "", cells[i]) }
    }
    { for (i = 1; i <= n; i++) sum += weight[i] * gsub(cells[i], "") }
    END { print sum + 0 }'
}

# Sample the ink every 50 ms until it differs from $2 (up to 30 s), then for $3 more seconds; prints
# the values from the baseline on and keeps the screens under capture-dir/$1-NN.txt.
# Example: series panel-enter 0 4 -> "0 22 66 ... 264 264".
series() {
  local name=$1 baseline=$2 seconds=$3 started="" value i=0 out="" deadline end
  deadline=$((SECONDS + 30))
  while :; do
    value="$(ink)"
    i=$((i + 1))
    if [[ -n "$capture_dir" ]]; then mkdir -p "$capture_dir"; capture >"$capture_dir/$(printf '%s-%03d' "$name" "$i").txt"; fi
    if [[ -z "$started" && "$value" != "$baseline" ]]; then
      started=1
      end=$((SECONDS + seconds))
      out="$baseline"
    fi
    [[ -n "$started" ]] && out="$out $value"
    [[ -z "$started" && $SECONDS -ge $deadline ]] && fail "$name: nothing changed from $baseline"
    [[ -n "$started" && $SECONDS -ge $end ]] && break
    sleep 0.05
  done
  printf '%s: %s\n' "$name" "$out" >&2
  printf '%s\n' "$out"
}

# A transition settles on a new value with at least two distinct intermediate values strictly
# between the value before the change and the settled one. Example: "0 66 132 264 264 264" -> ok.
assert_transition() {
  python3 -I -c '
import sys
name, values = sys.argv[1], [int(v) for v in sys.argv[2].split()]
before, after = values[0], values[-1]
assert len(set(values[-3:])) == 1, f"{name}: did not settle {values[-3:]}"
assert before != after, f"{name}: nothing changed"
low, high = min(before, after), max(before, after)
between = {v for v in values if low < v < high}
assert len(between) >= 2, f"{name}: jumped without intermediate frames {values}"
' "$1" "$2" || fail "$1"
}

# Run `gsdv panel ...` against the TUI, e.g. gsdv_panel set --id p --block c --json '{...}'.
gsdv_panel() { env HOME="$test_home" GSDV_STORE_PATH="$store" GSDV_HOOK_ENDPOINT="$endpoint" "$binary" panel "$@" >/dev/null; }

# Open the Live Panel tab once (empty md block) for a panel case run without panel-set-morph,
# measure ink from its tab column on and take the empty panel's ink as `last`.
# Example: ensure_panel -> INK_FROM=101, last=0 (no-op when the panel is already open).
panel_open=""
last=0
ensure_panel() {
  [[ -n "$panel_open" ]] && return 0
  # Back to the Agent view first (preview-morph may have left the Markdown view open).
  tmux -L "$socket_name" send-keys -t "$target" Escape
  wait_for '[Ctrl+Q]'
  sleep 0.5
  gsdv_panel send --id anim - <<'JSON'
{"op":"layout","title":"Animation","layout":"right","blocks":[{"id":"w","type":"md","text":"### Waiting"}]}
JSON
  wait_for 'Waiting'
  tui_capture "$socket_name" "$target"
  tui_locate '● Animation' || fail "panel tab missing"
  INK_FROM=$TUI_COL
  panel_open=1
  last="$(ink)"
}

# Bar chart spec with entity keys, a fixed y domain and slow animations: bars 3 7 5 9 -> JSON.
bars() {
  jq -cn --argjson v "[$(IFS=,; echo "$*")]" '{type: "interval", height: 160, axis: {y: false}, legend: false,
    data: [$v | to_entries[] | {k: ([97 + .key] | implode), v: .value}],
    encode: {x: "k", y: "v", key: "k"}, scale: {y: {domain: [0, 10]}},
    animate: {enter: {type: "growInY", duration: 2500}, update: {duration: 2500}}}'
}

mkdir -p "$test_home/bin" "$workspace" "$tmp_dir/t"
printf '%s\n' '#!/bin/sh' 'while :; do sleep 1; done' >"$test_home/bin/codex"
chmod +x "$test_home/bin/codex"
printf '# Animation\n\nBars appear below.\n' >"$workspace/anim.md"
jq -n --arg path "$workspace" '{active: 0, default_agent_kind: "codex", runtime_settings: {remote_server_enabled: false},
  workspaces: [{path: $path, agent_kind: "codex", agent_id: "anim-agent"}]}' >"$store"

tmux -L "$socket_name" new-session -d -x 160 -y 48 -s "$session_name" \
  "cd '$workspace' && exec env -u XDG_RUNTIME_DIR HOME='$test_home' TMPDIR='$tmp_dir/t' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' '$binary' tui --fps 30"
pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' | head -n 1)"
endpoint="$tmp_dir/t/gsdv-$(id -u)/$pane_pid.sock"
for _ in $(seq 1 200); do [[ -S "$endpoint" ]] && break; sleep 0.025; done
[[ -S "$endpoint" ]] || fail "hook socket $endpoint missing"
wait_for '[Ctrl+Q]'

# 1. Markdown preview: open anim.md, add a chart block (enter), then rewrite its data (morph).
if e2e_case preview-morph; then
tui_quick_action "$socket_name" "$target" Dir
wait_for 'Root'
click 1 2
wait_for 'anim.md'
tui_capture "$socket_name" "$target"
tui_locate anim.md || fail "anim.md not listed"
click $((TUI_COL + 1)) "$TUI_ROW"
wait_for 'Bars appear below'
# Let the preview settle before taking the ink baseline. Nothing watches the disk: each write
# below is followed by a focus-in report, the moment gsdv checks visible files.
sleep 2
baseline="$(ink)"
printf '# Animation\n\n```chart\n%s\n```\n' "$(bars 3 7 5 9)" >"$workspace/anim.md"
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[I'
enter="$(series preview-enter "$baseline" 4)"
assert_transition preview-enter "$enter"
printf '# Animation\n\n```chart\n%s\n```\n' "$(bars 9 2 8 1)" >"$workspace/anim.md"
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[I'
morph="$(series preview-morph "${enter##* }" 4)"
assert_transition preview-morph "$morph"
fi

# 2. Live Panel beside the Agent view (Esc leaves the Markdown view).
if e2e_case panel-set-morph; then
tmux -L "$socket_name" send-keys -t "$target" Escape
wait_for '[Ctrl+Q]'
sleep 0.5
gsdv_panel send --id anim - <<JSON
{"op":"layout","title":"Animation","layout":"right","blocks":[{"id":"c","type":"chart","height":12,
 "spec":$(bars 3 7 5 9 | jq -c 'del(.data, .height)'),"data":$(bars 3 7 5 9 | jq -c .data)}]}
JSON
wait_for 'Animation'
tui_capture "$socket_name" "$target"
tui_locate '● Animation' || fail "panel tab missing"
INK_FROM=$TUI_COL
panel_open=1
enter="$(series panel-enter 0 4)"
assert_transition panel-enter "$enter"
gsdv_panel set --id anim --block c --json "{\"data\":$(bars 9 2 8 1 | jq -c .data)}"
morph="$(series panel-set-morph "${enter##* }" 4)"
assert_transition panel-set-morph "$morph"
last="${morph##* }"
fi

# 3. A ```chart inside an md block morphs when the block's text is replaced.
if e2e_case panel-md-morph; then
ensure_panel
md() { printf '### Queue\n\n```chart\n%s\n```\n' "$(bars "$@")"; }
gsdv_panel send --id anim - <<JSON
{"op":"layout","title":"Animation","layout":"right","blocks":[{"id":"m","type":"md","text":$(md 3 7 5 9 | jq -Rs .)}]}
JSON
shown="$(series panel-md-enter "$last" 4)"
gsdv_panel set --id anim --block m --md "$(md 9 2 8 1)"
morph="$(series panel-md-morph "${shown##* }" 4)"
assert_transition panel-md-morph "$morph"
last="${morph##* }"
fi

# 4. timingKeyframe with an infinite alternate loop keeps changing long after it started; the frames
#    differ in bar count (3 <-> 4), so a mark enters and leaves between keyframes.
if e2e_case keyframe-loop; then
ensure_panel
frames="$(jq -cn --argjson a "$(bars 2 8 4)" --argjson b "$(bars 9 1 6 3)" '[$a, $b] | map(del(.animate, .height))')"
gsdv_panel send --id anim - <<JSON
{"op":"layout","title":"Animation","layout":"right","blocks":[{"id":"kf","type":"chart","height":12,
 "spec":{"type":"timingKeyframe","duration":1200,"iterationCount":"infinite","direction":"alternate","children":$frames}}]}
JSON
looping="$(series panel-keyframe "$last" 10)"
late="$(tr ' ' '\n' <<<"$looping" | tail -n 40 | sort -u | wc -l | tr -d ' ')"
((late >= 4)) || fail "keyframe loop stopped: $looping"
last="${looping##* }"
fi

# 5. Per-element enterDelay reveals the bars one after another (1.5 s apart).
if e2e_case stagger-reveal; then
ensure_panel
stagger="$(bars 3 7 5 9 | jq -c '.data |= (to_entries | map(.value + {t: (.key * 1500)}))
  | .encode += {enterDelay: "t", enterDuration: {type: "constant", value: 500}}
  | .scale += {enterDelay: {type: "identity"}, enterDuration: {type: "identity"}}
  | .animate = {enter: {type: "growInY"}}')"
gsdv_panel send --id anim - <<JSON
{"op":"layout","title":"Animation","layout":"right","blocks":[{"id":"s","type":"md",
 "text":$(printf '### One by one\n\n```chart\n%s\n```\n' "$stagger" | jq -Rs .)}]}
JSON
reveal="$(series panel-stagger "$last" 7)"
python3 -I -c '
import sys, itertools
values = [int(v) for v in sys.argv[1].split()][1:]
while len(values) > 1 and values[0] > values[1]:
    values.pop(0)
runs = [k for k, g in itertools.groupby(values) if len(list(g)) >= 3]
assert values == sorted(values), f"not monotonic {values}"
assert len(set(runs)) >= 4, f"no step-by-step plateaus {values}"
' "$reveal" || fail "stagger reveal"
fi

printf 'PASS: TUI chart animation: preview enter + rewrite morph, panel enter, set morph, md morph, keyframe loop, staggered reveal\n'
