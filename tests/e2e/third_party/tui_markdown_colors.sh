#!/usr/bin/env bash
# Verifies that TUI Markdown preview uses the shared low-luminance dark palette, and that it
# parses with the shared options: bold closes beside full-width CJK punctuation (no literal `**`),
# footnotes keep their reference and definition, and smart punctuation keeps every word. Formulas
# show a bold `[公式@gui]`, a ```tikz block a bold `[TikZ@gui]` line and a ```typst block a bold
# `[Typst@gui]` line instead of their source.
# Example: bash tests/e2e/third_party/tui_markdown_colors.sh target/release/gsdv
set -euo pipefail
source "$(dirname "$0")/../fixtures/tui_quick_action.sh"

repo_root="$(cd "$(dirname "$0")/../../.." && pwd)"
binary="${1:-$("$repo_root/tests/e2e/fixtures/gsdv_binary.sh")}"
binary="$(realpath "$binary")"
tmp_dir="$(mktemp -d "${TMPDIR:-/tmp}/gsdv-tui-markdown.XXXXXX")"
test_home="$tmp_dir/home"
workspace="$tmp_dir/workspace"
store="$tmp_dir/store.json"
raw_output="$tmp_dir/tui-output.bin"
socket_name="gsdv-tui-markdown-$$"
session_name="markdown"
target="$session_name:0.0"

# Stops only this test's isolated tmux server and process tree.
cleanup() {
  pane_pid="$(tmux -L "$socket_name" list-panes -t "$target" -F '#{pane_pid}' 2>/dev/null | head -n 1 || true)"
  if [[ -n "$pane_pid" ]]; then
    pkill -TERM -P "$pane_pid" 2>/dev/null || true
    kill "$pane_pid" 2>/dev/null || true
  fi
  tmux -L "$socket_name" kill-server >/dev/null 2>&1 || true
  rm -rf -- "$tmp_dir"
}
trap cleanup EXIT

mkdir -p "$test_home/bin" "$workspace"
printf '%s\n' \
  '# Palette heading' \
  '' \
  'Body palette fixture.' \
  '' \
  '> Muted palette fixture.' \
  '' \
  '```text' \
  'Code palette fixture.' \
  '```' \
  '' \
  '**TFM（TeX Font Metric）**是一个文件' \
  '' \
  'Footnote anchor fixture[^n] ends here.' \
  '' \
  'Smart "quoted" fixture -- dash and it'"'"'s done.' \
  '' \
  'Inline math fixture $x^2$ ends.' \
  '' \
  '前文 $$\frac{a}{b}$$ 后文' \
  '' \
  'Price fixture costs $5 and $10 today.' \
  '' \
  '设 $x^2+1$ 的值' \
  '' \
  '面积是 $\pi r^2$。' \
  '' \
  '@$HOME/a.md' \
  '@$HOME/b.md' \
  '' \
  'export A=$HOME/x; B=$PATH' \
  '' \
  'Code fixture `$HOME/x` stays code.' \
  '' \
  'Glued fixture $a$b stays text.' \
  '' \
  '```tikz' \
  '\begin{tikzpicture}' \
  '\draw[->] (0,0) -- node[above]{TikZ source fixture} (2,0);' \
  '\end{tikzpicture}' \
  '```' \
  '' \
  '```typst' \
  '$ sum_(k=1)^n k = (n(n+1))/2 $ Typst source fixture' \
  '```' \
  '' \
  '[^n]: Footnote body fixture.' >"$workspace/README.md"

printf '%s\n' \
  '#!/bin/sh' \
  'while :; do sleep 1; done' >"$test_home/bin/codex"
chmod +x "$test_home/bin/codex"

jq -n \
  --arg path "$workspace" \
  '{
    active: 0,
    default_agent_kind: "codex",
    runtime_settings: {remote_server_enabled: false},
    workspaces: [{
      path: $path,
      agent_kind: "codex",
      agent_id: "markdown-fixture-agent"
    }]
  }' >"$store"

tmux -L "$socket_name" new-session -d -x 120 -y 60 -s "$session_name" \
  "cd '$workspace' && exec env HOME='$test_home' GSDV_STORE_PATH='$store' PATH='$test_home/bin:$PATH' '$binary' tui --fps 60"
tmux -L "$socket_name" pipe-pane -O -t "$target" "cat >'$raw_output'"

for _ in $(seq 1 300); do
  if tmux -L "$socket_name" capture-pane -p -t "$target" | grep -F '[Ctrl+Q]' >/dev/null; then
    break
  fi
  sleep 0.02
done
tmux -L "$socket_name" capture-pane -p -t "$target" | grep -F '[Ctrl+Q]' >/dev/null || {
  echo 'FAIL: TUI main view did not become ready' >&2
  exit 1
}

# SGR mouse coordinates are one-based: open Dir, workspace root, then README.md.
tui_quick_action "$socket_name" "$target" Dir
for _ in $(seq 1 200); do
  if tmux -L "$socket_name" capture-pane -p -t "$target" | grep -F 'Root' >/dev/null; then
    break
  fi
  sleep 0.02
done
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;1;2M'
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;1;2m'
for _ in $(seq 1 200); do
  if tmux -L "$socket_name" capture-pane -p -t "$target" | grep -F 'README.md' >/dev/null; then
    break
  fi
  sleep 0.02
done
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;23;2M'
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;23;2m'

for _ in $(seq 1 300); do
  if tmux -L "$socket_name" capture-pane -p -t "$target" | grep -F 'Code palette fixture.' >/dev/null; then
    break
  fi
  sleep 0.02
done
tmux -L "$socket_name" capture-pane -p -t "$target" | grep -F 'Code palette fixture.' >/dev/null || {
  tmux -L "$socket_name" capture-pane -p -t "$target" >&2 || true
  echo 'FAIL: Markdown preview did not load' >&2
  exit 1
}

# Shared parse options: CJK-friendly emphasis, footnotes and smart punctuation lose no text.
for _ in $(seq 1 200); do
  if tmux -L "$socket_name" capture-pane -p -t "$target" | grep -F 'Footnote body fixture.' >/dev/null; then
    break
  fi
  sleep 0.02
done
preview="$(tmux -L "$socket_name" capture-pane -p -t "$target")"
for expected in \
  'TFM（TeX Font Metric）是一个文件' \
  'Footnote anchor fixture[^n] ends here.' \
  'Smart “quoted” fixture – dash and it’s done.' \
  'Inline math fixture [公式@gui] ends.' \
  '前文' \
  '后文' \
  'Price fixture costs $5 and $10 today.' \
  '设 [公式@gui] 的值' \
  '面积是 [公式@gui]。' \
  '@$HOME/a.md @$HOME/b.md' \
  'export A=$HOME/x; B=$PATH' \
  'Code fixture `$HOME/x` stays code.' \
  'Glued fixture $a$b stays text.' \
  '[^n]: Footnote body fixture.'; do
  grep -F -- "$expected" <<<"$preview" >/dev/null || {
    printf '%s\n' "$preview" >&2
    echo "FAIL: preview misses: $expected" >&2
    exit 1
  }
done
if grep -F -- '**' <<<"$preview" >/dev/null; then
  printf '%s\n' "$preview" >&2
  echo 'FAIL: bold beside CJK punctuation kept literal **' >&2
  exit 1
fi
# Formulas: the TUI shows a bold `[公式@gui]` (inline in the flow, display math on its own line)
# and never the LaTeX source; prices, shell variables, code spans and `$a$b` are not math.
grep -F -- '[公式@gui]' <<<"$preview" | grep -v -F -e 'Inline math' -e '前文' -e '后文' >/dev/null || {
  printf '%s\n' "$preview" >&2
  echo 'FAIL: display math is not on its own [公式@gui] line' >&2
  exit 1
}
if grep -F -e '\frac' -e '\pi' -e '$x^2' -e '$$' <<<"$preview" >/dev/null; then
  printf '%s\n' "$preview" >&2
  echo 'FAIL: TUI shows formula source' >&2
  exit 1
fi
LC_ALL=C grep -a -F $'\033[0;1;38;2;163;174;187;48;2;11;16;22m[公式@gui]' "$raw_output" >/dev/null || {
  echo 'FAIL: [公式@gui] is not bold' >&2
  exit 1
}
# TikZ: a ```tikz block is one bold `[TikZ@gui]` line (markdoc::tikz), never its source.
grep -x -- ' *\[TikZ@gui\] *' <<<"$(sed 's/^.*│//' <<<"$preview")" >/dev/null || {
  printf '%s\n' "$preview" >&2
  echo 'FAIL: ```tikz block is not a [TikZ@gui] line of its own' >&2
  exit 1
}
if grep -F -e 'tikzpicture' -e 'TikZ source fixture' -e '\draw' <<<"$preview" >/dev/null; then
  printf '%s\n' "$preview" >&2
  echo 'FAIL: TUI shows TikZ source' >&2
  exit 1
fi
LC_ALL=C grep -a -F $'\033[0;1;38;2;163;174;187;48;2;11;16;22m[TikZ@gui]' "$raw_output" >/dev/null || {
  echo 'FAIL: [TikZ@gui] is not bold' >&2
  exit 1
}
# Typst: a ```typst block is one bold `[Typst@gui]` line (markdoc::typst), never its source.
grep -x -- ' *\[Typst@gui\] *' <<<"$(sed 's/^.*│//' <<<"$preview")" >/dev/null || {
  printf '%s\n' "$preview" >&2
  echo 'FAIL: ```typst block is not a [Typst@gui] line of its own' >&2
  exit 1
}
if grep -F -e 'Typst source fixture' -e 'sum_(k=1)' <<<"$preview" >/dev/null; then
  printf '%s\n' "$preview" >&2
  echo 'FAIL: TUI shows Typst source' >&2
  exit 1
fi
LC_ALL=C grep -a -F $'\033[0;1;38;2;163;174;187;48;2;11;16;22m[Typst@gui]' "$raw_output" >/dev/null || {
  echo 'FAIL: [Typst@gui] is not bold' >&2
  exit 1
}

LC_ALL=C grep -a -F $'\033[0;1;38;2;96;165;250;48;2;11;16;22mPalette heading' "$raw_output" >/dev/null
LC_ALL=C grep -a -F $'\033[0;38;2;163;174;187;48;2;11;16;22mBody palette fixture.' "$raw_output" >/dev/null
LC_ALL=C grep -a -F $'\033[0;38;2;145;164;183;48;2;11;16;22m│ Muted palette fixture.' "$raw_output" >/dev/null
LC_ALL=C grep -a -F $'\033[0;38;2;147;172;202;48;2;11;16;22mCode palette fixture.' "$raw_output" >/dev/null

if LC_ALL=C grep -a -F $'38;2;226;232;240;48;2;11;16;22mBody palette fixture.' "$raw_output" >/dev/null; then
  echo 'FAIL: Markdown body still uses the old bright color' >&2
  exit 1
fi
if LC_ALL=C grep -a -F $'38;2;45;212;191;48;2;11;16;22mCode palette fixture.' "$raw_output" >/dev/null; then
  echo 'FAIL: Markdown code still uses the old saturated color' >&2
  exit 1
fi

# The workbench starts at column 45; click its Edit button and verify raw source styling.
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;55;1M'
tmux -L "$socket_name" send-keys -t "$target" -l $'\033[<0;55;1m'
for _ in $(seq 1 200); do
  if tmux -L "$socket_name" capture-pane -p -t "$target" | grep -F '# Palette heading' >/dev/null; then
    break
  fi
  sleep 0.02
done
tmux -L "$socket_name" capture-pane -p -t "$target" | grep -F '# Palette heading' >/dev/null || {
  echo 'FAIL: Markdown editor did not open' >&2
  exit 1
}
tmux -L "$socket_name" pipe-pane -t "$target"
LC_ALL=C grep -a -F $'\033[0;38;2;163;174;187;48;2;11;16;22m# Palette heading' "$raw_output" >/dev/null

printf 'PASS: TUI Markdown preview and editor use the shared dark palette\n'
