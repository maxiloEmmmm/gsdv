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
"${GSDV_BIN:-gsdv}" panel save   --id plan --repo app                      # for a document, see SKILL.md
"${GSDV_BIN:-gsdv}" panel viewport --id plan                               # print the visible size only
"${GSDV_BIN:-gsdv}" panel send   --id bench '{"op":"remove","id":"eta"}'   # raw event(s) as an argument
"${GSDV_BIN:-gsdv}" panel send   --id bench - <<'JSON'                      # or from stdin (`-`)
{"op":"remove","id":"eta"}
JSON
```

`send` takes the JSON as an argument or, with `-`, from stdin; a heredoc (`- <<'JSON'`) avoids
shell-quoting trouble with long JSON.

Inside gsdv each command prints the target panel's visible body size on stdout once gsdv has
applied it: `panel plan viewport: 560x720 px (terminal)`, or `(desktop)` (8 px = 1 terminal column, 16 px = 1 row; 1 px = 1
GUI point across). For a panel that is not open yet it is the size a new panel with that id would
get.

`--md-file` binds a Markdown file: gsdv re-reads it after your file-write tool edits it, when your
turn ends, and when the user returns to gsdv, so you can keep editing the file with your normal
file tools (no size limit per update).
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

Blocks (`id` needed for anything you update later). Every block also accepts `width` (px, 40–8192):
without it the block takes the width its parent gives it (the visible width at the top level) but
not less than its content needs (the longest code or log line up to 120 columns, a chart's spec
`width` or 320 px, 320 px for diagrams, 320 px for passages and tables unless smaller); with it the block keeps that
width. Either way the panel scrolls sideways when a block is wider than the screen. In a `row`,
children with a `width` keep it and the rest share what remains by `weights`, none narrower than its
content needs. `set` with `"width": null` removes it. `"autoFit": true` (G2's name) makes a block exactly
as wide as its parent gives it, never wider: a row shares its width among its children (a container
passes `autoFit` to all of them), so a narrow panel does not scroll sideways; a declared `width`
still wins.

| type | fields |
|---|---|
| `md` | `text` or `file` — any Markdown, including ```` ```chart ````, ```` ```mermaid ```` and ```` ```g6 ```` blocks (inline source; `file=` works in panels only for `svg`; large diagrams are browsable, g6 graphs interactive). On the desktop also ```` ```svg ```` drawings, `$…$`, `$$…$$`, ```` ```tikz ````, ```` ```typst ```` |
| `chart` | `spec` (G2 spec, same as ```` ```chart ````), `data`, `window` (keep last N rows), `height` (rows, or px when > 40 = px / 16 rows; default 12 rows; the GUI draws a row as 24 pt) |
| `progress` | `value` (0–1, or with `max`; `null` = indeterminate), `label` |
| `stat` | `value`, `label`, `delta`, `tone`: good / bad / neutral |
| `log` | `lines` (rows kept), `text` (initial) |
| `table` | `columns`, `rows` (arrays or objects), `max_rows` |
| `steps` | `items: [{"text", "state", "id"?}]`, state: todo / doing / done / failed / skipped |
| `image` | `path` or `data` (base64 data URL), `height` — for pictures that already exist (a screenshot, a photo), on the desktop: a click shows them over the full window. In the terminal they are coarse colour blocks with unreadable text. Never make a picture file of a diagram or drawing for it: `g6`, `mermaid`, `chart` and `svg` are blocks of their own in `md` |
| `row` / `col` | `children`, `weights` — row = side by side, col = stacked |
| any | `width` — px; `autoFit` — true to fit the parent width; see above |

Frames are limited to 64 KB: put large content in files (`md.file`, `image.path`; `md.file` is read
up to 512 KB). `spec.data` may be an array or the object form `{"value": [...], "transform": [...]}`:
streamed rows replace `value`, the transforms stay.

Chart specs follow the gsdv-chart skill (`../gsdv-chart/SKILL.md`, details in its `chart-authoring.md`).
Streaming works best with a `line`/`area`/`interval` spec whose `encode` names fields you append.

## What the user sees (terminal controls)

Panels show beside the Agent view (or as a modal over any view); the fullscreen Terminal view
hides split panels until the user returns to the Agent view. Click tabs to switch panels, `[⇥ right]` to change layout, `[×]` to close, drag the splitter to
resize. Keys: F3 hide/show, F4 cycle layout, F6 next panel; in a modal: Esc hides, Tab switches,
`x` closes, arrows / PgUp / PgDn scroll. The body scrolls vertically with the wheel and sideways with
Shift+wheel or a horizontal wheel / trackpad when blocks are wider than the panel (the TUI shows
`↔ first-last/total` columns in the corner). Layout and size chosen by the user win over later
`layout` events. A panel the user hid comes back when a later `gsdv panel` command changes its
content.
