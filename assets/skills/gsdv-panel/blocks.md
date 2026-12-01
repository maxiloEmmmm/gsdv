# Panel commands, events and blocks

## `gsdv panel` commands (one-shot, no long-running process)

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

`send` takes the JSON as an argument or, with `-`, from stdin; a heredoc (`- <<'JSON'`) avoids
shell-quoting trouble with long JSON.

`--md-file` binds a Markdown file: gsdv watches it and refreshes the panel whenever the file
changes, so you can keep editing the file with your normal file tools (no size limit per update).
Events are validated locally; errors exit 2 with a message. Inside gsdv the command then waits
(≤ 2 s) for gsdv to apply them: rejected events (unknown panel or block id, wrong field types) exit
1 with `error:` / `hint:` lines on stderr. Only `open` / `layout` create a panel; see
`troubleshooting.md`.

## Events (protocol v1)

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
| `md` | `text` or `file` — any Markdown, including ```` ```chart ````, ```` ```mermaid ```` and ```` ```g6 ```` blocks (inline source; `file=` inside them is not resolved in panels; large diagrams are browsable, g6 graphs interactive) |
| `chart` | `spec` (G2 spec, same as ```` ```chart ````), `data`, `window` (keep last N rows), `height` (rows, or px when > 40 = px / 16 rows; default 12 rows; the GUI draws a row as 24 pt) |
| `progress` | `value` (0–1, or with `max`; `null` = indeterminate), `label` |
| `stat` | `value`, `label`, `delta`, `tone`: good / bad / neutral |
| `log` | `lines` (rows kept), `text` (initial) |
| `table` | `columns`, `rows` (arrays or objects), `max_rows` |
| `steps` | `items: [{"text", "state", "id"?}]`, state: todo / doing / done / failed / skipped |
| `image` | `path` or `data` (base64 data URL), `height` |
| `row` / `col` | `children`, `weights` — row = side by side, col = stacked |

Frames are limited to 64 KB: put large content in files (`md.file`, `image.path`; `md.file` is read
up to 512 KB). `spec.data` may be an array or the object form `{"value": [...], "transform": [...]}`:
streamed rows replace `value`, the transforms stay.

Chart specs follow the gsdv-chart skill (`../gsdv-chart/SKILL.md`, details in its `chart-authoring.md`).
Streaming works best with a `line`/`area`/`interval` spec whose `encode` names fields you append.

## What the user sees (TUI viewer controls)

Panels show beside the Agent view (or as a modal over any view); the fullscreen Terminal view
hides split panels until the user returns to the Agent view. Click tabs to switch panels, `[⇥ right]` to change layout, `[×]` to close, drag the splitter to
resize. Keys: F3 hide/show, F4 cycle layout, F6 next panel; in a modal: Esc hides, Tab switches,
`x` closes, arrows / PgUp / PgDn scroll. Layout and size chosen by the user win over later `layout`
events.
