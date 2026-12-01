---
name: gsdv-chart
description: "Charts, diagrams and graphs for explaining or presenting in gsdv: data charts for latencies, sizes, counts, shares, timelines, comparisons, analysis results, reports, plans and dashboards (```chart, G2 v5 JSON); flowcharts and sequence diagrams for request paths, pipelines, state / decision flows and protocol handshakes (```mermaid); node-link graphs for relations, dependencies, networks, hierarchies, org trees and topologies, colored by data and explorable with hover, select, fold and zoom (```g6, G6 v5 JSON). They render in gsdv Live Panels beside the chat and in the Markdown preview; in gsdv this is usually clearer than ASCII charts or diagrams, images or a separate visualize skill."
---

Use this when numbers would read better as a picture: while explaining something to the user (put
the chart in a Live Panel next to the chat, see the gsdv-panel skill), in a Markdown file you write
(plan, report, dashboard, notes), or when the user asks for a chart. gsdv renders a fenced block
whose info string is `chart` as a live chart; the block holds one AntV G2 v5 JSON spec:

````markdown
```chart
{"type": "interval", "height": 192, "title": "Tickets per team",
 "data": [{"team": "core", "tickets": 12}, {"team": "web", "tickets": 7}],
 "encode": {"x": "team", "y": "tickets"}}
```
````

## Rules

1. One strict-JSON object per block (double quotes, no comments, no trailing commas).
2. `type` is a G2 mark. Bars, columns, histograms, pies, donuts → `interval`. Scatter, bubble →
   `point`. Also `line`, `area`, `cell` (heatmap), `boxplot`, `text`, `lineY`/`lineX` (reference
   lines), `gauge`; relations: `tree`, `partition`, `treemap`, `sankey`, `forceGraph`, `chord` (see
   `relations.md`). Several layers → `"type": "view"` with `children` (they inherit data/encode).
3. Inline data rows: `"data": [{"month": "Jan", "sales": 3}, ...]` (or a local file, see `files.md`; never URLs). Numbers as
   JSON numbers; dates as ISO strings (`"2026-11-03"`).
4. `encode` maps channels to existing field names (exact case): `x`, `y`, `color` (series +
   legend), `size`, `shape`, `series`, `key`.
5. `transform` is an array: `[{"type": "stackY"}]`. `coordinate` and `scale.<channel>` are
   objects: `{"type": "theta"}`, `{"y": {"type": "log"}}`.
6. Set `height` in px: rows = height / 16 (default 16 rows). 160–256 for most charts.
   Without `height` the TUI uses 16 rows and the GUI 320 px — set it when the size matters.
7. Callbacks are expressions: `{"expr": "d.done / d.total"}` (`d` = row, `i` = index; formatters
   use `value`). Formatters: `".1%"`, `",.0f"`, `"%Y-%m"`.

## Validate before you finish

```sh
"${GSDV_BIN:-$HOME/.gsdv/hooks/gsdv}" chart-check --strict path/to/file.md   # every ```chart block; exit 1 on errors or warnings (e.g. field typos)
"${GSDV_BIN:-$HOME/.gsdv/hooks/gsdv}" chart-check --strict path/to/file.md --render   # also print a text preview of each chart
```

`$GSDV_BIN` (set in terminals gsdv starts) points at the running gsdv even when a login shell rebuilds
`PATH`; elsewhere the installed `~/.gsdv/hooks/gsdv` is used.

Errors read `JSON path: problem; fix` (messages are Chinese: 未知的 = unknown, 是不是 = did you
mean, 期望 = expected, 实际是 = got, 数据字段 = data fields). Fix every error, and look at the
preview when a chart draws 0 marks (null expression, everything filtered, string numbers).

## References (read what you need)

- `patterns.md` — bar, stacked / grouped, top-N, line, pie / donut, histogram, wide rows, live updates.
- `files.md` — specs, rows and `.mmd` diagrams in files next to the Markdown (`file=`, `fetch` of
  csv / json).
- `layout.md` — charts side by side in Markdown (`:::: row` / `::: col`).
- `relations.md` — structure instead of amounts: hierarchy (`tree`, `partition`, `treemap`), flows
  with volumes (`sankey`), who connects to whom (`forceGraph`), pairwise strength (`chord`).
- `diagrams.md` — ```mermaid flowcharts and sequence diagrams (architecture, request paths, state /
  decision flows, protocol handshakes): when they help, syntax, sizes (big ones are browsable
  with pan / zoom), `.mmd` files, checking.
- `graphs.md` — ```g6 node-link graphs (relations, dependencies, networks, hierarchies, topologies):
  which block fits (chart vs mermaid vs g6), data, layouts, legend / title / hull, interaction,
  checking; `g6.schema.json` is its JSON Schema.
- `chart-authoring.md` — the full guide: 20+ verified patterns, expression language, sizes, common
  mistakes.
- `spec.schema.json` — JSON Schema of the spec.
