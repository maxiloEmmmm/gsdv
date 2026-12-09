---
name: gsdv-panel
description: "Use only within gsdv. Open, arrange and update Live Panels beside the chat. Compose Markdown, charts, images and tables in rows and columns, or use gsdv watch to display command progress and logs."
---

Compose the panel around what the reader should see together. Two figures that answer the same
question can share a row. A passage can sit beside the figure it explains. The next paragraph or
figure can span the full panel. Use `row` for side-by-side blocks, `col` for a vertical group inside a
row, and ordinary top-level blocks for full-width sections.
Use tables for short labels and values. Put reasoning and worked calculations in wrapping
Markdown beside or below the figures so each step stays readable in a narrow panel.

Plan the composition as a canvas that can extend as far as the material calls for in either
direction. If the host supplies the visible width and height, use them as an optional guide for
individual labels, figures or comparisons. The current GUI and TUI scroll the document vertically
and divide a row's visible width among its children. Large Mermaid and G6 figures also support
panning within the figure.

For panel composition see `explain.md`. For the specification of an individual chart or diagram,
see `../gsdv-chart/SKILL.md`. For live output from a command, see `watch.md`.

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
