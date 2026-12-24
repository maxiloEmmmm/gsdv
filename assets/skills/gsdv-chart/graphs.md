# Graphs: ```g6 node-link diagrams (relations, networks, hierarchies, topologies)

gsdv renders a fenced block whose info string is `g6` as an interactive node-link graph, in the
Markdown preview (TUI and GUI) and inside Live Panel `md` blocks. The block holds one AntV G6 v5
options object as strict JSON; callbacks are expressions, as in ```chart blocks.

## Which block fits

| What the picture says | Block |
|---|---|
| amounts: sizes, counts, trends, shares, distributions | ```chart (G2) |
| branches of a rule or the order in which named participants exchange messages | ```mermaid (`flowchart`, `sequenceDiagram`) |
| trace a route through a topology, compare candidate paths, or explore ownership, dependencies and shared failure domains | ```g6 |

Use a node for each entity and give each edge one clear meaning. When exploring reachability,
draw alternatives on the same map. An edge label can carry a cost or status. Stroke and a label
can pick out the route the text asks the reader to follow. To compare two states, reuse coordinates
or a stable layout. Choose a combo when folding a group should simplify the map, a hull when the
boundary and its members should stay visible together, and degree-one highlighting when the
reader needs to trace immediate neighbours. In the caption name a node or group to inspect and
the relationship the reader should find. [G6 combo playground](https://g6.antv.antgroup.com/en/examples/behavior/combo/collapse-expand/) · [Neighbour highlighting](https://g6.antv.antgroup.com/en/examples/behavior/highlight-element/activate-relations/) · [Hull](https://g6.antv.antgroup.com/en/examples/plugin/hull/basic/)

## Example

````markdown
```g6
{
  "data": {
    "nodes": [
      {"id": "gateway", "data": {"team": "edge"}},
      {"id": "auth", "data": {"team": "core"}},
      {"id": "orders", "data": {"team": "core"}},
      {"id": "billing", "data": {"team": "payments"}},
      {"id": "ledger", "data": {"team": "payments"}}
    ],
    "edges": [
      {"source": "gateway", "target": "auth"},
      {"source": "gateway", "target": "orders"},
      {"source": "orders", "target": "billing"},
      {"source": "billing", "target": "ledger"}
    ]
  },
  "node": {
    "style": {"labelText": {"expr": "d.id"}, "size": 28},
    "palette": {"field": "team"}
  },
  "edge": {"style": {"endArrow": true}},
  "layout": {"type": "dagre", "rankdir": "LR", "nodesep": 24, "ranksep": 48},
  "plugins": [{"type": "legend"}]
}
```
````

- `data.nodes` need a unique `id`; `data.edges` need `source` / `target` ids; `data.combos` are
  groups (a node joins one with `"combo": "id"`; combos nest the same way). A tree can be given
  as `{"id": …, "children": [ … ]}` instead of nodes / edges.
- Per-element fields go in `data` (anything you want to color, size or label by); per-element
  looks in `style`. `node.style` / `edge.style` / `combo.style` apply to all elements and may be
  expressions: `{"expr": "d.data.load > 0.8 ? '#dc2626' : '#2563eb'"}` (`d` = the element,
  `i` = its index).
- Common styles: `size` (number or `[w, h]`), `fill`, `stroke`, `lineWidth`, `labelText`,
  `labelPlacement` (`bottom` default, `center`, `right`, …), `labelFontSize`; edges
  `endArrow`, `lineDash`, `labelText`. Node `type`: `circle` (default), `rect` (with `radius`),
  `ellipse`, `diamond`, `triangle`, `star`, `hexagon`, `donut`. Edge `type`: `line` (default),
  `polyline` (with `router: {"type": "orth"}` for right angles), `cubic`, `cubic-horizontal`,
  `cubic-vertical`, `quadratic`, `cubic-radial`.
- One box with several connection points (inputs, outputs, slots): give the node `ports` and let each
  edge name its own, see "Connection points" below.
- `palette: {"field": "team"}` colors nodes (or edges) by a data field; `"type": "value"` maps a
  number onto a color ramp.

## Connection points

When it matters *where* a line meets a box (two inputs and two outputs of one service, a pipe that
passes through), keep one node and give it `ports`. Do not split it into small boxes and do not
fall back to a drawn picture.

```g6
{"data": {
  "nodes": [
    {"id": "client", "style": {"x": 0, "y": 60}},
    {"id": "gateway", "style": {"x": 260, "y": 60, "size": [160, 120], "ports": [
      {"key": "in-a", "placement": [0, 0.25], "r": 5, "fill": "#0d9488"},
      {"key": "in-b", "placement": [0, 0.75], "r": 5, "fill": "#2563eb"},
      {"key": "out-a", "placement": [1, 0.25], "r": 5, "fill": "#0d9488"},
      {"key": "out-b", "placement": [1, 0.75], "r": 5, "fill": "#2563eb"}]}},
    {"id": "store", "style": {"x": 520, "y": 20}},
    {"id": "queue", "style": {"x": 520, "y": 100}}],
  "edges": [
    {"source": "client", "target": "gateway", "style": {"targetPort": "in-a", "labelText": "read"}},
    {"source": "client", "target": "gateway", "style": {"targetPort": "in-b", "labelText": "write"}},
    {"source": "gateway", "target": "store", "style": {"sourcePort": "out-a"}},
    {"source": "gateway", "target": "queue", "style": {"sourcePort": "out-b"}}]},
 "node": {"type": "rect", "style": {"size": [100, 40], "labelText": {"expr": "d.id"}, "labelPlacement": "center"}},
 "edge": {"type": "polyline", "style": {"endArrow": true}}}
```

`placement` is a side (`left`, `right`, `top`, `bottom`) or `[x, y]` ratios of the box; `r` draws
the dot (without it the port is only an attachment point). An edge names its ends with `sourcePort`
/ `targetPort`; without a name it takes the port nearest to the other end. Works in the TUI and the
GUI.

## Layouts

| Shape of the data | `layout.type` |
|---|---|
| layered dependencies, call graphs, DAGs | `dagre` / `antv-dagre` (`rankdir` `TB` / `LR`, `nodesep`, `ranksep`) |
| a tree: org chart, file tree, taxonomy | `compact-box`, `dendrogram`, `indented`, `mindmap` (`direction` `LR` / `TB` / `H` …); `fishbone` for cause → effect |
| an unordered network, clusters, communities | `force`, `d3-force`, `fruchterman`, `force-atlas2` |
| centrality around one node | `radial` (`focusNode`, `unitRadius`), `concentric` (`sortBy`) |
| a ring or a plain grid | `circular`, `grid` |
| groups (combos) laid out inside and between | `combo-combined` |
| a process snaking across rows | `snake` |

Without a layout, nodes use their `style.x` / `style.y`, or a grid. Force layouts are seeded, so
the same data draws the same picture. An array runs layouts in order (`[{"type": "mds"},
{"type": "force"}]`).

## Plugins and behaviors

- Drawn into the picture: `{"type": "title", "title": "…", "subtitle": "…"}`;
  `{"type": "legend", "nodeField": "team"}` (categories of a data field with their colors; without
  a field it follows the palette's `field`; `position` `bottom` / `top` / `left` / `right`;
  hovering an item highlights its category, `"trigger": "click"` toggles it as a selection instead);
  `{"type": "hull", "members": ["a", "b"], "labelText": "core", "fill": "#2563eb"}` (a soft
  outline around a set of nodes).
- Interactive: `tooltip` (hovered element's label), `grid-line`, `watermark`, and `minimap`: an
  always-on thumbnail of the whole graph with a mask over the visible part; dragging the mask pans
  the graph. Options as in G6: `size` (`[240, 160]`), `padding` (10), `position`
  (`right-bottom`, `left-top`, …, or `[x, y]` ratios), `containerStyle` / `maskStyle`
  (`background`, `border` such as `"1px solid #ddd"`). It covers a corner of the graph even when
  the whole graph fits; without it, a graph larger than its block still gets a small minimap that
  shows while browsing. In the TUI it turns the cell minimap on (`m` toggles).
- `behaviors` choose the interaction. Without it the graph is browsable: drag the canvas, zoom,
  click to select, hover to highlight neighbours, double-click a combo or tree node to fold /
  unfold it. Listing `behaviors` replaces that set: `drag-canvas`, `zoom-canvas`, `scroll-canvas`,
  `drag-element` / `drag-element-force`, `click-select` (`multiple`, `degree`),
  `hover-activate` (`degree`), `collapse-expand`, `focus-element`, `brush-select`, `lasso-select`.
- In the TUI: click selects, a second click on the same cell folds, the pointer highlights, legend
  items react like in the GUI. Clicking a graph never takes the keyboard; the `keys` badge at its
  top right enters keyboard mode, where Tab / Shift+Tab walk the nodes and legend items, Space
  selects (or clicks the legend item), `c` folds, Esc clears and leaves. Elements are not dragged
  in a terminal.

## Animation

Three kinds of motion: transitions when the block changes (a rewrite, a fold, a new layout), edges
whose dashes flow, and nodes that pulse. `motion.md` covers when each helps the reader (the path in
use, the node in trouble, what a failure changes) and when it is noise. The options:

````markdown
```g6
{
  "data": {
    "nodes": [
      {"id": "api", "style": {"x": 0, "y": 0}},
      {"id": "queue", "type": "breathing-circle", "style": {"x": 160, "y": 0}},
      {"id": "worker", "type": "ripple-circle", "style": {"x": 320, "y": 0}}
    ],
    "edges": [
      {"source": "api", "target": "queue", "type": "ant-line"},
      {"source": "queue", "target": "worker", "style": {"flow": {"speed": 20, "dash": [6, 4]}}}
    ]
  },
  "animation": {"duration": 400, "easing": "ease-out-cubic"},
  "node": {
    "style": {"labelText": {"expr": "d.id"}, "size": 28},
    "animation": {"enter": "zoom-in", "update": [{"fields": ["x", "y", "fill"], "duration": 300}]}
  },
  "edge": {"style": {"endArrow": true}, "animation": {"exit": false}}
}
```
````

- Transitions run when the block is rewritten, folded or relaid out, and on first display.
  `"animation": false` turns them all off; a timing object (`duration`, `delay` in ms, `easing`,
  `iterations`, `direction`) is the base of every element effect.
- `node` / `edge` / `combo` `animation` overrides stages: `enter`, `exit`, `update`, `show`,
  `hide`, `collapse`, `expand`, `translate`. A stage is `false`, a name (`fade`, `translate`,
  `path-in`, `path-out`, `node-collapse`, `node-expand`, `combo-collapse`, `combo-expand`,
  `zoom-in`, `zoom-out`) or effects `[{"fields": [...], "shape": "key", "duration": 300}]`.
  Fields: `opacity`, `x`, `y`, `size`, `fill`, `stroke`, `lineWidth`, `sourceNode`, `targetNode`,
  `labelFill`; `shape` is `key` or `label`. Unnamed stages keep G6's defaults;
  `"edge": {"animation": false}` turns one kind off. Easing: `linear`, `ease-in-out`,
  `ease-out-cubic`, `cubic-bezier(…)`, ….
- Flowing edge: `"type": "ant-line"` (dashes from `lineDash`, default `[10, 10]`, 40 px/s from
  source to target), or the style key `"flow"` on any edge type: `true`, a speed in px/s
  (negative flows target → source), `{"speed": …, "dash": [on, off]}`, `false`.
- Looping node: `"type": "breathing-circle"` (halo 0 ↔ 20 px every second), `"type":
  "ripple-circle"` (5 rings, 5 s, 25 px out), or the style keys `"breathe": true | {"period",
  "width", "color"}` and `"ripple": true | {"period", "rings", "spread", "color"}` on any node type.
- `flow`, `breathe` and `ripple` work in `data` styles, `node.style` / `edge.style` and `state`
  styles, and may be expressions. As for every style key, `node.style` / `edge.style` override the
  element's own `style`: to flow some edges only, set `flow` on those edges or use an expression.

## Size and readability

- `width` / `height` (px) are the layout viewport (default 640×480); the figure itself is cropped
  to the content. A large graph fits the width first and stays browsable in place (pan, zoom,
  minimap), like big diagrams; size alone is no reason to split one.
- Use the node label for the name readers need while navigating. A `tooltip` or `legend` can carry
  an explanation shared by several nodes.
- `collapsed: true` on a combo (or `style.collapsed` on a tree node) starts it folded, which keeps
  a big structure readable until the reader opens a part.

## Files and checking

`file=` works as for charts and diagrams (`g6 file=graphs/deps.json`, relative to the Markdown
file, inside the workspace, local files only, 2 MiB, live reload, empty block body). Live Panel
`md` blocks take g6 inline only.

```sh
"${GSDV_BIN:-$HOME/.gsdv/hooks/gsdv}" chart-check --strict --render notes.md
```

reports JSON errors and warnings with `line:column` in the Markdown file: unknown options and
style keys, missing ids, edges to missing nodes, layouts / behaviors / plugins gsdv does not draw.
`g6.schema.json` next to this file is the JSON Schema of what gsdv supports. JavaScript functions
cannot run: write callbacks as `{"expr": "…"}`.
