# Relations: hierarchies, flows, networks

When an explanation is about how things connect rather than how big they are, a relation mark can
show the structure at a glance. Pick by the question the reader has:

| question | mark |
|---|---|
| what contains what (modules, org chart, config tree) | `tree` |
| what contains what, sized (disk / binary size, time per phase) | `partition` (icicle), `treemap` (also `sunburst`, `pack`) |
| where a volume flows (requests, money, energy, funnel stages) | `sankey` |
| who talks to whom (services, imports, people) | `forceGraph` |
| how strongly each pair is linked (co-changes, traffic between teams) | `chord` |

Each block below passes `chart-check --strict --render` and reads in a ~55-column TUI panel and in
the GUI. In a panel, use the same spec in a `chart` block (`{"type":"chart","height":12,"spec":{…}}`)
or inside a `md` block's ```chart fence.

Hierarchy: data is one root object (`name`, `children`, leaf `value`), wrapped as `{"value": …}`.

```chart
{"type": "tree", "height": 192, "title": "Module tree",
 "data": {"value": {"name": "app", "children": [
   {"name": "ui", "children": [{"name": "panel"}, {"name": "preview"}]},
   {"name": "core", "children": [{"name": "store"}, {"name": "git"}]},
   {"name": "cli"}]}},
 "coordinate": {"transform": [{"type": "transpose"}]},
 "style": {"labelText": {"expr": "d.data.name"}, "labelPosition": "right"}}
```

```chart
{"type": "partition", "height": 192, "title": "Binary size (KB)",
 "data": {"value": {"name": "gsdv", "children": [
   {"name": "gui", "children": [{"name": "egui", "value": 900}, {"name": "charts", "value": 600}]},
   {"name": "tui", "value": 500},
   {"name": "reviewer", "value": 300}]}},
 "encode": {"value": "value"},
 "labels": [{"text": "name", "position": "left"}], "axis": false}
```

`treemap`, `sunburst` and `pack` take the same data and `encode`. `treemap` reads well in a narrow
panel with `"legend": false`; `sunburst` and `pack` show no labels at ~55 TUI columns, so prefer
`partition` or `treemap` there.

Flow with volumes: data is an array of `{source, target, value}` links.

```chart
{"type": "sankey", "height": 192, "title": "Requests (k/day)",
 "data": [
   {"source": "web", "target": "api", "value": 60},
   {"source": "mobile", "target": "api", "value": 40},
   {"source": "api", "target": "cache hit", "value": 70},
   {"source": "api", "target": "database", "value": 30}]}
```

Who connects to whom: `nodes` (with an optional `group` for color) and unweighted `links`.

```chart
{"type": "forceGraph", "height": 224, "title": "Service calls",
 "data": {"value": {
   "nodes": [{"id": "gateway", "group": "edge"}, {"id": "auth", "group": "core"},
             {"id": "orders", "group": "core"}, {"id": "billing", "group": "core"},
             {"id": "postgres", "group": "data"}, {"id": "redis", "group": "data"}],
   "links": [{"source": "gateway", "target": "auth"}, {"source": "gateway", "target": "orders"},
             {"source": "orders", "target": "billing"}, {"source": "orders", "target": "postgres"},
             {"source": "billing", "target": "postgres"}, {"source": "auth", "target": "redis"}]}},
 "nodeLabels": [{"text": "id", "position": "top", "dy": -6}], "inset": 24}
```

Pairwise strength: weighted `links` only; node names come from the links.

```chart
{"type": "chord", "height": 224, "title": "Co-changed files",
 "data": {"value": {"links": [
   {"source": "app.rs", "target": "tui.rs", "value": 12},
   {"source": "app.rs", "target": "theme.rs", "value": 5},
   {"source": "tui.rs", "target": "panel.rs", "value": 8},
   {"source": "panel.rs", "target": "theme.rs", "value": 3}]}}}
```

## Limits

- Keep it small: about 4–12 nodes and short names (≤ 10 characters). In the TUI, sankey bands and
  chord ribbons are told apart by color, and labels of crowded nodes overlap.
- `forceGraph` places nodes by simulation: no arrows, no ranks, no left-to-right order. Flowcharts,
  state machines, sequence diagrams and dependency DAGs with a direction are not available as charts
  yet; for those use a `steps` list or a short table (Mermaid diagrams are planned).
- A `sankey` must not contain cycles (A → B → A).
