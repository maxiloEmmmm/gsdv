---
name: gsdv-panel
description: "Show a live panel next to the agent terminal in gsdv: progress, streaming charts, logs, step lists for long-running work (`gsdv watch`), and Markdown, tables, charts and stats for explaining or presenting things to the user while chatting — designs, option comparisons, analysis results, plans, end-of-task reports (`gsdv panel`)"
---

gsdv can show a **live panel** next to (or over) the agent terminal: Markdown, streaming charts,
progress bars, big-number stats, logs, tables, step lists and images. You decide whether a panel
helps and what goes in it; nothing opens unless you ask for it.

## When a panel helps

Two kinds of use; whether either fits the moment is your call:

- **Progress of long or streaming work** — builds, test suites, migrations, benchmarks, data
  loads: `gsdv watch` with a progress bar, step list, live chart and log tail.
- **Explanation and presentation** — walking through a design or architecture, comparing options
  in a table, showing analysis results with charts, presenting a plan for review, an end-of-task
  summary report, a step-by-step tutorial. A one-shot `gsdv panel open` with Markdown, charts,
  tables and stat blocks, updated with `gsdv panel set` (or by editing an `--md-file`) as the
  conversation goes on. The visual sits next to the chat, so the reply itself can stay short and
  the user reads both side by side.

Both commands are safe outside gsdv: without `GSDV_HOOK_ENDPOINT` (or if gsdv is unreachable)
they do nothing extra — `gsdv watch` still runs the command transparently, `gsdv panel` exits 0.

Call gsdv as `"${GSDV_BIN:-gsdv}"` (as in every example below): terminals started by gsdv set
`$GSDV_BIN` to the running gsdv, while a login shell (e.g. Codex's command runner) rebuilds `PATH`, so a
bare `gsdv` may be missing or an old install that does not know `panel` / `watch`. Outside gsdv,
`~/.gsdv/hooks/gsdv` is the installed shim. Live panels need a unix socket: on Windows they are not
supported yet (the commands run but no panel opens).

## `gsdv watch [options] -- cmd args…`

Runs `cmd` transparently: stdin is inherited, stdout/stderr are passed through byte-for-byte, the
exit code is the command's (signals → 128+N). Only lines that are panel events are removed.

Events can come from:

- **marker lines** on stdout or stderr: a whole line `::gsdv {json}` (or `::gsdv [json, …]`).
  Invalid JSON is passed through unchanged, so mistakes stay visible.
- **side channel**: write one JSON event per line to fd `$GSDV_PANEL_FD` (3) or the path
  `$GSDV_PANEL_PIPE` — stdout stays untouched.

By default no panel opens; the first event opens it.

| Option | Effect |
|---|---|
| `--id ID` | panel id (default `watch-<pid>`); reuse it to update the same panel across runs |
| `--title T` | panel title (default: the command line) |
| `--layout right\|bottom\|modal\|auto` | where the panel goes (default auto: right when wide, bottom when narrow) |
| `--panel` | open a **default panel** right away: title, elapsed time, last output lines (`_log`), final status (`_status`) |
| `--delay MS` | with `--panel`: only open the default panel if the command is still running after MS; quicker commands open nothing |
| `--lines N` | lines kept in the default `_log` block (default 200, max 2000) |

When the command ends, watch reports `ok` / `failed` with the exit code; the panel stays until the
user closes it. If your script sends its own `layout`, it replaces the default one; include blocks
with ids `_log` / `_status` to keep the automatic log tail / exit status.

## `gsdv panel …` (one-shot updates, no long-running process)

```sh
"${GSDV_BIN:-gsdv}" panel open   --id plan --title "Refactor plan" --layout right --md-file plan.md
"${GSDV_BIN:-gsdv}" panel set    --id plan --block step3 --md "⏳ migrating storage"
"${GSDV_BIN:-gsdv}" panel set    --id bench --block p --value 0.42 --label "42 / 100"
"${GSDV_BIN:-gsdv}" panel append --id bench --block latency --rows '[{"t": 12, "ms": 3.1}]'
"${GSDV_BIN:-gsdv}" panel append --id bench --block log --line "case 7 ok"
"${GSDV_BIN:-gsdv}" panel status --id bench --state ok --text "all green"
"${GSDV_BIN:-gsdv}" panel close  --id plan
"${GSDV_BIN:-gsdv}" panel send   --id bench '{"op":"remove","id":"eta"}'   # raw event(s) as an argument
"${GSDV_BIN:-gsdv}" panel send   --id bench - <<'JSON'                      # or from stdin (`-`)
{"op":"remove","id":"eta"}
JSON
```

`send` reads stdin only when it is a pipe or a file (heredoc, `< events.json`, `cmd |`); with a
terminal on stdin it exits 2 instead of waiting, and it gives up after 10 s without end of input. A
heredoc avoids shell-quoting trouble with long JSON.

`--md-file` binds a Markdown file: gsdv watches it and refreshes the panel whenever the file
changes, so you can keep editing the file with your normal file tools (no size limit per update).
Events are validated locally; errors exit 2 with a message.

## Protocol cheat-sheet (v1)

Every event is a JSON object with `op`; optional `panel` (defaults to the watch/CLI id) and `"v": 1`.

```json
{"op": "layout", "title": "Load test", "layout": "right", "blocks": [ …blocks… ]}
{"op": "set",    "id": "p", "value": 0.42, "label": "42 / 100"}      // shallow merge; "replace": true swaps the block
{"op": "append", "id": "tput", "rows": [{"t": 12, "mbps": 940}]}    // chart / table rows
{"op": "append", "id": "log",  "lines": ["test foo ... ok"]}        // log lines (ANSI colours kept)
{"op": "set",    "id": "plan", "patch": {"2": {"state": "done"}}}   // steps by index or item id
{"op": "insert", "after": "status", "block": {"id": "warn", "type": "md", "text": "⚠ packet loss"}}
{"op": "remove", "id": "eta"}
{"op": "status", "state": "running|ok|failed", "text": "…"}
{"op": "close"}
```

Blocks (`id` needed for anything you update later):

| type | fields |
|---|---|
| `md` | `text` or `file` — any Markdown, including ```` ```chart ```` blocks |
| `chart` | `spec` (G2 spec, same as ```` ```chart ````), `data`, `window` (keep last N rows), `height` (rows, or px when > 40 = px / 16 rows; default 12 rows; the GUI draws a row as 24 pt) |
| `progress` | `value` (0–1, or with `max`; `null` = indeterminate), `label` |
| `stat` | `value`, `label`, `delta`, `tone`: good / bad / neutral |
| `log` | `lines` (rows kept), `text` (initial) |
| `table` | `columns`, `rows` (arrays or objects), `max_rows` |
| `steps` | `items: [{"text", "state", "id"?}]`, state: todo / doing / done / failed / skipped |
| `image` | `path` or `data` (base64 data URL), `height` |
| `row` / `col` | `children`, `weights` — row = side by side, col = stacked |

Unknown block ids are ignored and counted ("N invalid updates" in the panel header with the last
error); a new panel id opens a new (empty) panel, so reuse the exact `--id`. `gsdv panel` only
checks events locally (exit 2 on malformed ones); it does not hear back from the panel.
`gsdv watch` passes lines that start with `::gsdv ` but are not valid JSON through unchanged, and
when the command ends (inside gsdv) prints one stderr summary of invalid event lines with the
first error. Numbers must be JSON numbers: `0.5`, not `.5` (what `bc` prints) or `"50%"`; for
progress prefer `"value": i, "max": n` over float maths in shell.
Frames are limited to 64 KB: put large content in files (`md.file`, `image.path`; `md.file` is read
up to 512 KB). `spec.data` may be an array or the object form `{"value": [...], "transform": [...]}`:
streamed rows replace `value`, the transforms stay.

Chart specs follow the gsdv-chart skill (`../gsdv-chart/SKILL.md` and its `chart-authoring.md`).
Streaming works best with a `line`/`area`/`interval` spec whose `encode` names fields you append.

## Viewer controls (TUI)

Panels show beside the Agent view (or as a modal over any view); the fullscreen Terminal view
hides split panels until the user returns to the Agent view. Click tabs to switch panels, `[⇥ right]` to change layout, `[×]` to close, drag the splitter to
resize. Keys: F3 hide/show, F4 cycle layout, F6 next panel; in a modal: Esc hides, Tab switches,
`x` closes, arrows / PgUp / PgDn scroll. Layout and size chosen by the user win over later `layout`
events.

## Templates

Bash — progress + streaming chart + log via marker lines:

```bash
#!/usr/bin/env bash
emit() { printf '::gsdv %s\n' "$(printf '%s' "$1" | tr -d '\n')"; }  # one event per line
emit '{"op":"layout","title":"Benchmark","layout":"right","blocks":[
  {"id":"p","type":"progress","value":0,"label":"0 / 20"},
  {"id":"lat","type":"chart","window":200,"spec":{"type":"line","encode":{"x":"i","y":"ms"}}},
  {"id":"log","type":"log","lines":50}]}'
for i in $(seq 1 20); do
  ms=$((RANDOM % 50 + 10))
  emit "{\"op\":\"append\",\"id\":\"lat\",\"rows\":[{\"i\":$i,\"ms\":$ms}]}"
  emit "{\"op\":\"set\",\"id\":\"p\",\"value\":$i,\"max\":20,\"label\":\"$i / 20\"}"
  echo "case $i: ${ms}ms"            # normal output: still printed
  emit "{\"op\":\"append\",\"id\":\"log\",\"lines\":[\"case $i: ${ms}ms\"]}"
  sleep 0.2
done
```

Run it with `"${GSDV_BIN:-gsdv}" watch -- ./bench.sh`.

Python — side channel, stdout untouched:

```python
import json, os, time
fd = int(os.environ.get("GSDV_PANEL_FD", "-1"))
out = os.fdopen(fd, "w", buffering=1) if fd >= 0 else None
def emit(event):
    if out:
        out.write(json.dumps(event) + "\n")

emit({"op": "layout", "title": "Migration", "blocks": [
    {"id": "steps", "type": "steps", "items": [{"text": t} for t in ["dump", "transform", "load"]]},
    {"id": "rows", "type": "stat", "label": "rows", "value": 0}]})
for i, step in enumerate(["dump", "transform", "load"]):
    emit({"op": "set", "id": "steps", "patch": {str(i): {"state": "doing"}}})
    time.sleep(1)
    emit({"op": "set", "id": "rows", "value": (i + 1) * 1000, "tone": "good"})
    emit({"op": "set", "id": "steps", "patch": {str(i): {"state": "done"}}})
print("migration finished")
```

Run it with `"${GSDV_BIN:-gsdv}" watch -- python3 migrate.py`.

Plan kept in a file, updated with normal file edits:

```sh
"${GSDV_BIN:-gsdv}" panel open --id plan --title "Plan" --layout right --md-file PLAN.md
```

Explaining a design while chatting — a table, a chart and the request path, updated as the
discussion moves on:

```sh
"${GSDV_BIN:-gsdv}" panel send --id explain '{"op":"layout","title":"Cache design","layout":"right","blocks":[
  {"id":"intro","type":"md","text":"## Read path\n| layer | hit rate | p95 |\n|---|---|---|\n| L1 memory | 82% | 0.2 ms |\n| L2 redis | 15% | 2 ms |\n| origin | 3% | 140 ms |"},
  {"id":"share","type":"chart","height":128,"spec":{"type":"interval","title":"Reads served (%)",
   "encode":{"x":"layer","y":"share","color":"layer"},"labels":[{"text":"share","position":"right"}],
   "coordinate":{"transform":[{"type":"transpose"}]},"legend":false},
   "data":[{"layer":"L1","share":82},{"layer":"L2","share":15},{"layer":"origin","share":3}]},
  {"id":"flow","type":"steps","items":[{"text":"check L1","state":"done"},{"text":"fall back to L2","state":"done"},{"text":"fetch origin, fill both","state":"todo"}]}]}'
"${GSDV_BIN:-gsdv}" panel set --id explain --block flow --json '{"patch":{"2":{"state":"doing"}}}'   # next point in the chat
```

Result report in a modal:

```sh
"${GSDV_BIN:-gsdv}" panel send --id report '{"op":"layout","title":"Results","layout":"modal","blocks":[
  {"type":"row","children":[
    {"id":"a","type":"stat","label":"before","value":"812 ms"},
    {"id":"b","type":"stat","label":"after","value":"148 ms","delta":"-82%","tone":"good"}]},
  {"id":"notes","type":"md","text":"Cache hit rate went from **12%** to **91%**."}]}'
```

Default panel for an ordinary command (only if it runs longer than 1 s):

```sh
"${GSDV_BIN:-gsdv}" watch --panel --delay 1000 -- cargo test
```
