---
name: gsdv-chart
description: "Use only within gsdv. Write and validate native figures for Markdown files and Live Panels in place of ASCII art: G6 graphs for topology, dependencies, groups and paths; G2 charts for values, thresholds and flows; Mermaid flowcharts and sequence diagrams for decisions and message order; a free SVG drawing for anything else."
---

Choose the visual operation the reader needs to perform.

| What can the reader do with the evidence? | Native figure |
|---|---|
| Trace competing routes, find what shares a dependency, inspect a boundary | `g6`. Keep alternatives on one topology. Label important edges, distinguish the chosen or failed link, group members with a combo or outline a set with a hull. One box with several inputs or outputs is one node with `ports`. See `graphs.md`. |
| Locate a crossover, compare a distribution to a limit, follow how a total splits | `chart` (G2). Put competing series on shared axes, layer a reference line over observations, or encode additive flows as Sankey band widths. See `patterns.md` and `relations.md`. |
| Work through a decision rule, or determine which party can act next from message order | `mermaid` flowchart or sequence diagram. Name the condition or message on the arrow. See `diagrams.md`. |
| Recognise a thing by its look or place, where none of the above fits: a screen, a floor plan, a device, a scene that changes | `svg`, a blank drawing board on the desktop and the web page; a terminal shows only a placeholder. See `drawing.md`. |

When the point is a change itself (how one situation turns into another, a process running through states, the order in which parts come into play), a G2 chart can show it moving: the same marks morph to new rows, step through keyframes, or enter one after another. Diagrams move too. In a G6 or Mermaid figure, flowing edges show which way requests or traffic travel and which path they take, a pulse marks the node in trouble or the step in progress, and rewriting the block moves its nodes and edges to the new state (a link fails, a node joins). See `motion.md` for when motion helps the reader and when a still figure serves better.

Match each encoding to a stated meaning. A directed edge can be a dependency in G6, a quantity in a G2 Sankey, or a message in a sequence. For interaction, name an element to inspect and what should change. Use the local JSON examples and schema when translating an AntV Playground idea into gsdv. JavaScript event handlers in web demos require a local declarative equivalent. The desktop also typesets formulas, ```` ```tikz ```` and ```` ```typst ```` and draws finer charts than a terminal; when each serves is under "Terminal or desktop" in the gsdv-panel skill. For arranging figures, see `layout.md` for Markdown or the gsdv-panel skill for Live Panels.

A `chart` fence takes one G2-compatible JSON specification.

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
6. A Markdown chart can specify `height` in spec pixels. In the terminal, 16 spec pixels correspond
   to roughly one terminal row and 8 to one column. Omit the height to use the renderer’s default.
   A chart fills the width of the block it sits in; in a Live Panel, give that block a `width` in
   the same pixels when the figure needs a definite size (gsdv-panel).
7. Callbacks are expressions: `{"expr": "d.done / d.total"}` (`d` = row, `i` = index; formatters
   use `value`). Formatters: `".1%"`, `",.0f"`, `"%Y-%m"`.

## Validate before you finish

```sh
"${GSDV_BIN:-$HOME/.gsdv/hooks/gsdv}" chart-check --strict path/to/file.md   # every figure block; exit 1 on errors or warnings (e.g. field typos)
"${GSDV_BIN:-$HOME/.gsdv/hooks/gsdv}" chart-check --strict path/to/file.md --render   # also print a text preview of each chart
```

`$GSDV_BIN` (set in terminals gsdv starts) points at the running gsdv even when a login shell rebuilds
`PATH`; elsewhere the installed `~/.gsdv/hooks/gsdv` is used.

Errors read `JSON path: problem; fix` (messages are Chinese: 未知的 = unknown, 是不是 = did you
mean, 期望 = expected, 实际是 = got, 数据字段 = data fields). Fix every error, and look at the
preview when a chart draws 0 marks (null expression, everything filtered, string numbers).

## References (read what you need)

- `patterns.md` — bar, stacked / grouped, top-N, line, pie / donut, histogram, wide rows, live updates.
- `motion.md` — showing change and movement: chart update morph (`encode.key`, fixed scales),
  `timingKeyframe` sequences, staggered entrance; diagram flows along the path in use, a pulse on
  the node in trouble, a topology rewritten after a failure; when motion helps and when it gets in
  the way.
- `files.md` — specs, rows and `.mmd` diagrams in files next to the Markdown (`file=`, `fetch` of
  csv / json).
- `layout.md` — charts side by side in Markdown (`:::: row` / `::: col`).
- `relations.md` — structure instead of amounts: hierarchy (`tree`, `partition`, `treemap`), flows
  with volumes (`sankey`), who connects to whom (`forceGraph`), pairwise strength (`chord`).
- `diagrams.md` — ```mermaid flowcharts and sequence diagrams (branch conditions, state
  transitions, protocol handshakes): when they help, syntax, sizes (big ones are browsable
  with pan / zoom), `.mmd` files, checking.
- `graphs.md` — ```g6 node-link graphs (relations, dependencies, networks, hierarchies, topologies):
  which block fits (chart vs mermaid vs g6), data, layouts, legend / title / hull, interaction,
  checking; `g6.schema.json` is its JSON Schema.
- `drawing.md` — ```svg drawings of anything: when, a template, what works, moving parts by `id`, checking.
- `chart-authoring.md` — the full guide: 20+ verified patterns, expression language, sizes, common
  mistakes.
- `spec.schema.json` — JSON Schema of the spec.
