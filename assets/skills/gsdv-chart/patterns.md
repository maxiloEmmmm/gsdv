# Common chart patterns

Bar: `{"type": "interval", "height": 192, "data": [...], "encode": {"x": "team", "y": "tickets"}}`

Stacked / grouped: add `"color": "state"` and `"transform": [{"type": "stackY"}]` or
`[{"type": "dodgeX"}]`.

Top-N horizontal bars: `"transform": [{"type": "sortX", "by": "y", "reverse": true, "slice": 10}],
"coordinate": {"transform": [{"type": "transpose"}]}`.

Lines: `{"type": "line", "encode": {"x": "day", "y": "users", "color": "region"}}`.

For a crossover, put both alternatives on the same axes and use real units. In this worked example,
the express takes 16 minutes plus the wait. The local takes 24 minutes. At an eight-minute wait
the two trips take the same time. The reader can point to the intersection and predict the faster
option on either side.

```chart
{
  "type": "view", "title": "Travel time including the wait", "height": 224,
  "axis": {"x": {"title": "Wait for express (min)"}, "y": {"title": "Trip (min)"}},
  "children": [
    {"type": "line", "data": [{"wait": 0, "trip": 16}, {"wait": 8, "trip": 24}, {"wait": 16, "trip": 32}],
     "encode": {"x": "wait", "y": "trip"}, "style": {"stroke": "#2563eb"}},
    {"type": "lineY", "data": [24], "encode": {"y": "value"},
     "style": {"stroke": "#d97706", "lineDash": [4, 4]}, "labels": [{"text": "Local (24 min)", "position": "right"}]}
  ]
}
```

For an overview and a close-up, keep the same time units and label the interval the detail covers.
A single local chart can offer an x slider. Two separate panel blocks have independent state.
For flow quantities, give each link a value in the same unit and explain what the widths add up
to at a junction. [G2 reference line playground](https://g2.antv.antgroup.com/en/examples/annotation/line/interval-mean-line/) · [Overview and detail](https://g2.antv.antgroup.com/en/examples/interaction/multi-view/focus-context/) · [Sankey](https://g2.antv.antgroup.com/en/examples/graph/network/sankey/)

Pie / donut: `{"type": "interval", "encode": {"y": "value", "color": "name"}, "transform":
[{"type": "stackY"}], "coordinate": {"type": "theta", "innerRadius": 0.6}}` (no `x`).

Histogram: `{"type": "rect", "encode": {"x": "ms"}, "transform": [{"type": "binX", "y": "count"}]}`.

Wide rows to series: `"data": {"value": [...], "transform": [{"type": "fold", "fields": ["plan",
"actual"], "key": "series", "value": "points"}]}`.

Live updates: rewrite only `data` of the same block; set `encode.key` to the entity id and
`"animate": {"update": {"duration": 400}}` so the preview morphs instead of redrawing. Sequences
of states and staggered entrances: `motion.md`.

Hierarchies, flows and networks (tree, partition, sankey, forceGraph, chord): `relations.md`.

More than 20 verified patterns (dual axes, heatmaps, box plots, gauges, annotations…): `chart-authoring.md`.
