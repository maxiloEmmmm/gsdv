---
name: gsdv-chart
description: "Write ```chart blocks (G2 v5 JSON specs) that render as live charts in the gsdv Markdown preview and Live Panels — for reports, plans and dashboards, and for explaining or presenting results to the user (comparisons, analysis, summaries)"
---

Use this when a Markdown file you write (plan, report, dashboard, notes) would be clearer with a
chart, when you explain something to the user and numbers read better as a picture (put the chart
in a `gsdv panel` next to the chat, see the gsdv-panel skill), or the user asks for a chart. gsdv
renders a fenced block whose info string is `chart` as a live terminal chart; the block holds one
AntV G2 v5 JSON spec.

Full guide with 20+ verified patterns: `chart-authoring.md` next to this file. JSON Schema:
`spec.schema.json` next to this file.

## Rules

1. One strict-JSON object per block (double quotes, no comments, no trailing commas).
2. `type` is a G2 mark. Bars, columns, histograms, pies, donuts → `interval`. Scatter, bubble →
   `point`. Also `line`, `area`, `cell` (heatmap), `boxplot`, `text`, `lineY`/`lineX` (reference
   lines), `gauge`. Several layers → `"type": "view"` with `children` (they inherit data/encode).
3. Inline data rows: `"data": [{"month": "Jan", "sales": 3}, ...]` (or a local file, see below; never URLs). Numbers as
   JSON numbers; dates as ISO strings (`"2026-11-03"`).
4. `encode` maps channels to existing field names (exact case): `x`, `y`, `color` (series +
   legend), `size`, `shape`, `series`, `key`.
5. `transform` is an array: `[{"type": "stackY"}]`. `coordinate` and `scale.<channel>` are
   objects: `{"type": "theta"}`, `{"y": {"type": "log"}}`.
6. Set `height` in px: rows = height / 16 (default 16 rows). 160–256 for most charts.
   Without `height` the TUI uses 16 rows and the GUI 320 px — set it when the size matters.
7. Callbacks are expressions: `{"expr": "d.done / d.total"}` (`d` = row, `i` = index; formatters
   use `value`). Formatters: `".1%"`, `",.0f"`, `"%Y-%m"`.

## Patterns

Bar: `{"type": "interval", "height": 192, "data": [...], "encode": {"x": "team", "y": "tickets"}}`

Stacked / grouped: add `"color": "state"` and `"transform": [{"type": "stackY"}]` or
`[{"type": "dodgeX"}]`.

Top-N horizontal bars: `"transform": [{"type": "sortX", "by": "y", "reverse": true, "slice": 10}],
"coordinate": {"transform": [{"type": "transpose"}]}`.

Lines: `{"type": "line", "encode": {"x": "day", "y": "users", "color": "region"}}`.

Pie / donut: `{"type": "interval", "encode": {"y": "value", "color": "name"}, "transform":
[{"type": "stackY"}], "coordinate": {"type": "theta", "innerRadius": 0.6}}` (no `x`).

Histogram: `{"type": "rect", "encode": {"x": "ms"}, "transform": [{"type": "binX", "y": "count"}]}`.

Wide rows to series: `"data": {"value": [...], "transform": [{"type": "fold", "fields": ["plan",
"actual"], "key": "series", "value": "points"}]}`.

Live updates: rewrite only `data` of the same block; set `encode.key` to the entity id and
`"animate": {"update": {"duration": 400}}` so the preview morphs instead of redrawing.

## Spec and data files

Specs and rows can also live in files next to the Markdown (paths relative to the file that names
them, inside the workspace; local files only, no URLs):

````markdown
```chart file=charts/latency.json
```
````

- The block body may be empty or hold a JSON object merged over the file's spec (objects merge,
  arrays replace), e.g. `{"title": "p95 only", "height": 192}` to reuse one spec.
- `.json`, or `.json5` / `.js` with one plain object literal (`export default {…}`; comments,
  unquoted keys, trailing commas; no functions: callbacks stay expression strings).
- Rows from a file: `"data": {"type": "fetch", "value": "data/latency.csv"}` (`format` csv / json
  from the extension; csv `delimiter`, `autoType`; `transform` runs on the loaded rows).
- The preview reloads the chart when a referenced file changes; errors (missing file, bad JSON,
  path outside the workspace) show in the block. Live Panel charts stay inline.

This tends to pay off with many charts in one document, large or script-generated data, or one
spec reused with small changes; short specs read fine inline. Details: "Spec and data files" in
`chart-authoring.md`.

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


## Report layout

gsdv's Markdown preview can place blocks side by side with fenced divs. A row is `:::: row` …
`::::`, and each column inside it is `::: col` … `:::`, or `::: col 2` for a column twice as wide.
`::: box Title` draws a titled card. Use more colons on the outer fence. This helps when two charts
should be compared, or when a chart needs a short explanation beside it. A single chart or a long
narrative reads better as normal flow. Narrow panes stack the columns automatically, and other
renderers show the `:::` lines as text. Details: "Report layout" in `chart-authoring.md`.
