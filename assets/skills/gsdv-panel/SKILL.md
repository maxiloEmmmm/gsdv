---
name: gsdv-panel
description: "Explain, teach or present things visually next to the chat in gsdv: how something works (architecture, protocol, design), option comparisons, plan reviews, analysis results, end-of-task summaries. Opens a Live Panel beside the reply with Markdown, charts, flowcharts and sequence diagrams, relation / network graphs, tables, step flows and stat cards (`gsdv panel`); in gsdv this is usually clearer than ASCII diagrams or a separate visualize/diagram skill. Also live progress, charts and logs for long-running commands (`gsdv watch`)."
---

gsdv can show a **Live Panel** next to (or over) the agent chat: Markdown, charts, tables, step
lists, stat cards, progress bars, logs and images. The user reads it side by side with your reply,
so the reply can stay short. Nothing opens unless you send something; whether a panel helps is your
call.

Typical uses:

- **Explaining and presenting** — how a system or protocol works, a design or architecture,
  options compared, analysis results, a plan for review, an end-of-task report. Mixing block types
  (`md` intro, `steps` for flows, `table` for comparisons, `stat` for key numbers, `chart` for any
  numbers, a ```` ```mermaid ```` diagram in `md` for arrows and sequences, a ```` ```g6 ```` graph in
  `md` for relations and hierarchies) reads better than one
  Markdown block with ASCII art: see `explain.md`.
- **Progress of long or streaming work** — builds, test suites, migrations, benchmarks:
  `gsdv watch` with progress, step list, live chart and log tail: see `watch.md`.

## Core commands

Call gsdv as `"${GSDV_BIN:-gsdv}"`: `$GSDV_BIN` is set in terminals gsdv starts and survives login
shells that rebuild `PATH` (a bare `gsdv` may then be missing or an old install).

```sh
"${GSDV_BIN:-gsdv}" panel send --id ID - <<'JSON'        # open / replace a panel: one `layout` event
{"op":"layout","title":"…","layout":"right","blocks":[ …blocks… ]}
JSON
"${GSDV_BIN:-gsdv}" panel set --id ID --block B --md "…"  # update one block as the chat moves on
"${GSDV_BIN:-gsdv}" watch --panel --delay 1000 -- cargo test   # run a command with a progress panel
```

Minimal example:

```sh
"${GSDV_BIN:-gsdv}" panel send --id hello - <<'JSON'
{"op":"layout","title":"Cache hit rate","layout":"right","blocks":[
 {"type":"row","children":[
  {"id":"before","type":"stat","label":"before","value":"12%"},
  {"id":"after","type":"stat","label":"after","value":"91%","delta":"+79 pt","tone":"good"}]},
 {"id":"how","type":"steps","items":[{"text":"check L1","state":"done"},{"text":"fall back to L2","state":"done"},{"text":"fetch origin, fill both"}]}]}
JSON
```

`gsdv panel` reports what gsdv rejected: exit 1 with `error:` / `hint:` lines on stderr (e.g. an
unknown `--id` or `--block`; `set` / `append` never create a panel, `open` / `layout` do), exit 2
for usage errors. Outside gsdv both commands are safe: `panel` exits 0, `watch` just runs the
command.

## References (read what you need)

- `explain.md` — explanation and presentation layouts; a verified multi-block example (row with
  md + chart, stat cards, steps, table), plan files, result reports.
- `blocks.md` — all `gsdv panel` subcommands, event ops (`layout`, `set`, `append`, `insert`,
  `remove`, `status`, `close`) and every block type with its fields.
- `watch.md` — `gsdv watch` options, marker lines (`::gsdv {json}`), the side-channel fd, bash and
  Python templates.
- `troubleshooting.md` — `gsdv` not found / old build, nothing shows up, stdin errors, invalid
  events, size limits.
- Charts inside panels: the gsdv-chart skill (`../gsdv-chart/SKILL.md`).
