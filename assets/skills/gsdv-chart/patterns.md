# Common chart patterns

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

Hierarchies, flows and networks (tree, partition, sankey, forceGraph, chord): `relations.md`.

More than 20 verified patterns (dual axes, heatmaps, box plots, gauges, annotations…): `chart-authoring.md`.
