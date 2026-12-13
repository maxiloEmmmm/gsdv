# Authoring charts for gsdv (guide for LLM agents)

gsdv renders a fenced code block whose info string is `chart` as a live chart in the Markdown
preview and in Live Panels. The block holds **one JSON object**: an
[AntV G2 v5](https://g2.antv.antgroup.com/) spec, rendered in the terminal by termchart. Use it
whenever numbers are easier to read as a picture: plans, reports and dashboards, and also when
explaining something to the user (comparing options, showing analysis results, a summary at the
end of a task) — in a Markdown file or a `gsdv panel` next to the conversation.

- JSON Schema: `spec.schema.json` — next to this guide in the installed `gsdv-chart` skill
  (`~/.claude/skills/gsdv-chart/`, `~/.codex/skills/gsdv-chart/`); in the gsdv repository it is
  `crates/termchart/schema/spec.schema.json`.
- Validate before you finish (checks every ```` ```chart ```` block, exit code 1 on errors):

  ```sh
  # Any repository (installed by gsdv; same rules and size as the preview):
  "${GSDV_BIN:-$HOME/.gsdv/hooks/gsdv}" chart-check --strict path/to/file.md   # report; exit 1 on errors or warnings
  "${GSDV_BIN:-$HOME/.gsdv/hooks/gsdv}" chart-check --strict path/to/file.md --render   # + text preview of each chart
  "${GSDV_BIN:-$HOME/.gsdv/hooks/gsdv}" chart-check --render --width 120 path/to/file.md   # preview at a wider pane
  # In the gsdv repository (also checks the JSON Schema):
  cargo run -q -p termchart --example validate -- --strict path/to/file.md --render
  ```

  `--render` draws at 80 columns by default; the preview uses the pane width, so check a wide
  layout with `--width`.

## Checklist

1. One JSON object per block. Strict JSON: double quotes, no comments, no trailing commas.
2. `type` is a G2 mark: bars, columns, histograms, pies and donuts are all **`interval`**;
   scatter and bubble charts are **`point`**. Several marks → `"type": "view"` + `children`.
3. Data is inline: `"data": [{...}, ...]`, or a local file (see Spec and data files). No URLs.
4. `encode` maps channels to **field names that exist in the data** (exact spelling and case).
5. `transform` is an **array**: `[{"type": "stackY"}]`. `coordinate` and every `scale.<channel>`
   are **objects**: `{"type": "theta"}`, `{"y": {"type": "log"}}`.
6. Set `height` in spec pixels when the chart needs a particular height. In the TUI, 16 pixels correspond to roughly one row.
7. Run the validator; fix what it reports (errors name the JSON path and the fix).

## Mental model

```text
data ──data.transform──▶ rows ──encode──▶ channels ──transform──▶ scale ──▶ coordinate ──▶ mark
```

- **data**: rows of objects. Nested objects become dotted fields (`d.a.b`), ISO-8601 strings
  (`"2026-11-03"`, `"2026-11-03T10:00:00Z"`) become time values, scalars become field `value`.
- **data.transform**: row-level reshaping before encoding (`fold` wide → long, `filter`, `sortBy`,
  `slice`, `map`, …).
- **encode**: channel → field. `x`, `y` position; `color` groups into series + legend; `size`,
  `shape`, `opacity`; `series` groups without color; `key` matches elements across updates;
  `text` for text marks; `x1`/`y1` interval ends (`"y": ["low", "high"]` sets `y` and `y1`).
- **transform** (mark transforms): reshape channels — `stackY`, `dodgeX`, `normalizeY`,
  `groupX`/`binX` (aggregate), `sortX` (order + top-N), `filter`, `jitter`, …
- **scale**: inferred from the data (numbers → linear, strings → band/ordinal, dates → time);
  override per channel: `{"y": {"type": "log"}}`, `{"color": {"range": ["#2563EB", "#F59E0B"]}}`.
- **coordinate**: cartesian by default; `{"transform": [{"type": "transpose"}]}` for horizontal
  bars, `theta` for pie/donut, `polar`, `radial`, `radar`.
- **mark**: the geometry. Components (axes, legend, title, labels, tooltip) are options on it.

A view's `data`, `encode`, `scale`, `transform`, `axis` and `legend` are inherited by its
children, so shared settings go on the view.

## Spec skeleton

```json
{
  "type": "interval",
  "title": "Title" ,
  "height": 192,
  "data": [{"category": "A", "value": 3}],
  "encode": {"x": "category", "y": "value", "color": "category"},
  "transform": [],
  "scale": {},
  "coordinate": {},
  "axis": {"x": {"title": "category"}, "y": {"labelFormatter": ",.0f"}},
  "legend": {"color": {"position": "right"}},
  "labels": [{"text": "value", "position": "top"}],
  "tooltip": {"items": ["value"]},
  "style": {"fillOpacity": 0.8},
  "interaction": {"elementHighlight": true},
  "animate": {"enter": {"type": "growInY", "duration": 600}},
  "terminal": {"bandStep": 2}
}
```

Everything except `type`, `data` and `encode` is optional; omit what you do not need.

## Size and layout

| Key | Meaning in gsdv |
|---|---|
| `height` | px; the block is `round(height / 16)` rows tall in the TUI, at least 4. Default 16 rows (256px). The GUI draws the same proportion: one row = 24pt, so `height × 1.5` points (192 → 288pt; default 384pt). |
| `width` | px; `width / 8` columns in the TUI, `width` points in the GUI; never wider than the preview. Default: full preview width. |
| `padding*`, `inset`, `dx`/`dy`, `size` | px: about 8px per column, 16px per row. `padding` may also be `"auto"` or a CSS-order array `[top, right, bottom, left]`; `paddingLeft` etc. may be `"auto"`. |
| `terminal.padding` | cells, `n` or `[top, right, bottom, left]`. |

Rows needed: title 1, legend 1, x axis 2, plus the plot. Suggested heights: sparkline 48–64,
compact bar 128–160, normal chart 192–256, facets / dashboards 256–320. A chart with more
categories than rows (horizontal bars) or columns gets a scrollbar; give it more height or use
`sortX` + `slice` to show a top-N.

## Patterns

### 1. Bar (column) chart

```chart
{
  "type": "interval",
  "title": "Tickets by team",
  "height": 192,
  "data": [
    {"team": "Core", "tickets": 42},
    {"team": "UI", "tickets": 31},
    {"team": "Infra", "tickets": 18},
    {"team": "Docs", "tickets": 7}
  ],
  "encode": {"x": "team", "y": "tickets", "color": "team"},
  "labels": [{"text": "tickets", "position": "top"}],
  "legend": false
}
```

### 2. Sorted top-N horizontal bars

`sortX` orders the x categories by the y value; `slice` keeps the first N. `transpose` turns
columns into bars; `terminal.bandStep: 2` gives each bar at most two rows.

```chart
{
  "type": "interval",
  "title": "Slowest endpoints (p95 ms, top 5)",
  "height": 128,
  "data": [
    {"endpoint": "/search", "p95": 840},
    {"endpoint": "/login", "p95": 120},
    {"endpoint": "/export", "p95": 1310},
    {"endpoint": "/feed", "p95": 460},
    {"endpoint": "/upload", "p95": 990},
    {"endpoint": "/health", "p95": 4},
    {"endpoint": "/profile", "p95": 210}
  ],
  "encode": {"x": "endpoint", "y": "p95"},
  "transform": [{"type": "sortX", "by": "y", "reverse": true, "slice": 5}],
  "coordinate": {"transform": [{"type": "transpose"}]},
  "labels": [{"text": "p95", "position": "right"}],
  "axis": {"y": false},
  "terminal": {"bandStep": 2}
}
```

### 3. Stacked columns

```chart
{
  "type": "interval",
  "title": "Issues per sprint by state",
  "height": 224,
  "data": [
    {"sprint": "S1", "state": "done", "n": 21}, {"sprint": "S1", "state": "open", "n": 6},
    {"sprint": "S2", "state": "done", "n": 18}, {"sprint": "S2", "state": "open", "n": 9},
    {"sprint": "S3", "state": "done", "n": 25}, {"sprint": "S3", "state": "open", "n": 4},
    {"sprint": "S4", "state": "done", "n": 14}, {"sprint": "S4", "state": "open", "n": 12}
  ],
  "encode": {"x": "sprint", "y": "n", "color": "state"},
  "transform": [{"type": "stackY"}]
}
```

### 4. Grouped columns

```chart
{
  "type": "interval",
  "title": "Build time (s) by platform",
  "height": 224,
  "data": [
    {"release": "v1.0", "os": "linux", "secs": 312}, {"release": "v1.0", "os": "macos", "secs": 401},
    {"release": "v1.1", "os": "linux", "secs": 288}, {"release": "v1.1", "os": "macos", "secs": 365},
    {"release": "v1.2", "os": "linux", "secs": 251}, {"release": "v1.2", "os": "macos", "secs": 330}
  ],
  "encode": {"x": "release", "y": "secs", "color": "os"},
  "transform": [{"type": "dodgeX"}]
}
```

### 5. 100% stacked bars (shares)

```chart
{
  "type": "interval",
  "title": "Test outcome share per suite",
  "height": 192,
  "data": [
    {"suite": "unit", "result": "pass", "n": 940}, {"suite": "unit", "result": "fail", "n": 12},
    {"suite": "unit", "result": "skip", "n": 30},
    {"suite": "e2e", "result": "pass", "n": 120}, {"suite": "e2e", "result": "fail", "n": 9},
    {"suite": "e2e", "result": "skip", "n": 21}
  ],
  "encode": {"x": "suite", "y": "n", "color": "result"},
  "transform": [{"type": "stackY"}, {"type": "normalizeY"}],
  "coordinate": {"transform": [{"type": "transpose"}]},
  "axis": {"y": {"labelFormatter": ".0%"}}
}
```

### 6. Time series

ISO dates are parsed automatically; `labelFormatter` takes a strftime pattern for time axes.

```chart
{
  "type": "line",
  "title": "Daily active users",
  "height": 192,
  "data": [
    {"day": "2026-11-01", "users": 1200}, {"day": "2026-11-02", "users": 1350},
    {"day": "2026-11-03", "users": 1280}, {"day": "2026-11-04", "users": 1490},
    {"day": "2026-11-05", "users": 1610}, {"day": "2026-11-06", "users": 1105},
    {"day": "2026-11-07", "users": 990}, {"day": "2026-11-08", "users": 1530}
  ],
  "encode": {"x": "day", "y": "users"},
  "axis": {"x": {"labelFormatter": "%m-%d"}}
}
```

### 7. Multi-series lines

One line per distinct `color` value (use `series` instead to split without colors/legend).

```chart
{
  "type": "line",
  "title": "Latency by region (ms)",
  "height": 208,
  "data": [
    {"t": 0, "region": "us", "ms": 42}, {"t": 0, "region": "eu", "ms": 55}, {"t": 0, "region": "ap", "ms": 90},
    {"t": 1, "region": "us", "ms": 45}, {"t": 1, "region": "eu", "ms": 52}, {"t": 1, "region": "ap", "ms": 120},
    {"t": 2, "region": "us", "ms": 40}, {"t": 2, "region": "eu", "ms": 61}, {"t": 2, "region": "ap", "ms": 98},
    {"t": 3, "region": "us", "ms": 48}, {"t": 3, "region": "eu", "ms": 58}, {"t": 3, "region": "ap", "ms": 105},
    {"t": 4, "region": "us", "ms": 44}, {"t": 4, "region": "eu", "ms": 50}, {"t": 4, "region": "ap", "ms": 87}
  ],
  "encode": {"x": "t", "y": "ms", "color": "region"},
  "axis": {"x": {"title": "minute"}}
}
```

### 8. Stacked area

```chart
{
  "type": "area",
  "title": "Memory by component (MB)",
  "height": 208,
  "data": [
    {"t": 0, "part": "cache", "mb": 120}, {"t": 0, "part": "heap", "mb": 300},
    {"t": 1, "part": "cache", "mb": 180}, {"t": 1, "part": "heap", "mb": 320},
    {"t": 2, "part": "cache", "mb": 260}, {"t": 2, "part": "heap", "mb": 310},
    {"t": 3, "part": "cache", "mb": 240}, {"t": 3, "part": "heap", "mb": 380},
    {"t": 4, "part": "cache", "mb": 300}, {"t": 4, "part": "heap", "mb": 360}
  ],
  "encode": {"x": "t", "y": "mb", "color": "part"},
  "transform": [{"type": "stackY"}],
  "style": {"fillOpacity": 0.8}
}
```

### 9. Scatter plot

```chart
{
  "type": "point",
  "title": "Change size vs. review time",
  "height": 208,
  "data": [
    {"loc": 40, "hours": 1.0, "kind": "fix"}, {"loc": 120, "hours": 2.5, "kind": "feat"},
    {"loc": 300, "hours": 6.0, "kind": "feat"}, {"loc": 15, "hours": 0.5, "kind": "fix"},
    {"loc": 220, "hours": 3.0, "kind": "refactor"}, {"loc": 480, "hours": 9.5, "kind": "feat"},
    {"loc": 90, "hours": 1.5, "kind": "refactor"}, {"loc": 60, "hours": 2.0, "kind": "fix"}
  ],
  "encode": {"x": "loc", "y": "hours", "color": "kind", "shape": "point"},
  "axis": {"x": {"title": "lines changed"}, "y": {"title": "hours"}}
}
```

### 10. Bubble chart

```chart
{
  "type": "point",
  "title": "Services: traffic vs. error rate (size = cost)",
  "height": 208,
  "data": [
    {"svc": "api", "rps": 1200, "err": 0.4, "cost": 90},
    {"svc": "auth", "rps": 300, "err": 0.1, "cost": 20},
    {"svc": "search", "rps": 800, "err": 1.2, "cost": 140},
    {"svc": "billing", "rps": 90, "err": 2.5, "cost": 35}
  ],
  "encode": {"x": "rps", "y": "err", "size": "cost", "color": "svc"},
  "scale": {"size": {"range": [3, 14]}, "y": {"domainMax": 3}},
  "labels": [{"text": "svc", "position": "top"}],
  "legend": false
}
```

### 11. Pie

A pie is a stacked `interval` in `theta` coordinates: encode only `y` (the value) and `color`.

```chart
{
  "type": "interval",
  "title": "Language share",
  "height": 224,
  "data": [
    {"lang": "Rust", "pct": 61}, {"lang": "TypeScript", "pct": 22},
    {"lang": "Shell", "pct": 9}, {"lang": "Other", "pct": 8}
  ],
  "encode": {"y": "pct", "color": "lang"},
  "transform": [{"type": "stackY"}],
  "coordinate": {"type": "theta", "outerRadius": 0.85},
  "legend": {"color": {"position": "right"}}
}
```

### 12. Donut

```chart
{
  "type": "interval",
  "title": "Disk usage (GB)",
  "height": 224,
  "data": [{"kind": "used", "gb": 412}, {"kind": "free", "gb": 88}],
  "encode": {"y": "gb", "color": "kind"},
  "transform": [{"type": "stackY"}],
  "coordinate": {"type": "theta", "innerRadius": 0.6, "outerRadius": 0.9},
  "scale": {"color": {"range": ["#2563EB", "#CBD5E1"]}},
  "legend": {"color": {"position": "right"}}
}
```

### 13. Histogram

`binX` buckets x and writes the reducer result into `y`. Scalar data rows are field `value`.

```chart
{
  "type": "rect",
  "title": "Response time distribution (ms)",
  "height": 192,
  "data": [12, 15, 18, 22, 25, 25, 27, 30, 31, 33, 35, 36, 38, 40, 41, 44, 45, 48, 52, 55, 61, 66, 70, 85, 110, 140],
  "encode": {"x": "value"},
  "transform": [{"type": "binX", "y": "count", "thresholds": 8}],
  "style": {"inset": 0.5}
}
```

### 14. Heatmap

```chart
{
  "type": "cell",
  "title": "Commits by weekday and hour",
  "height": 192,
  "data": [
    {"day": "Mon", "hour": "09", "n": 4}, {"day": "Mon", "hour": "12", "n": 2}, {"day": "Mon", "hour": "15", "n": 7}, {"day": "Mon", "hour": "18", "n": 3},
    {"day": "Tue", "hour": "09", "n": 6}, {"day": "Tue", "hour": "12", "n": 1}, {"day": "Tue", "hour": "15", "n": 9}, {"day": "Tue", "hour": "18", "n": 5},
    {"day": "Wed", "hour": "09", "n": 3}, {"day": "Wed", "hour": "12", "n": 4}, {"day": "Wed", "hour": "15", "n": 8}, {"day": "Wed", "hour": "18", "n": 2},
    {"day": "Thu", "hour": "09", "n": 5}, {"day": "Thu", "hour": "12", "n": 2}, {"day": "Thu", "hour": "15", "n": 6}, {"day": "Thu", "hour": "18", "n": 8},
    {"day": "Fri", "hour": "09", "n": 2}, {"day": "Fri", "hour": "12", "n": 0}, {"day": "Fri", "hour": "15", "n": 3}, {"day": "Fri", "hour": "18", "n": 1}
  ],
  "encode": {"x": "hour", "y": "day", "color": "n"},
  "scale": {"color": {"palette": "blues"}},
  "labels": [{"text": "n", "position": "inside"}],
  "style": {"inset": 0.5}
}
```

### 15. Box plot

`boxplot` computes quartiles and outliers from raw values per x.

```chart
{
  "type": "boxplot",
  "title": "Request latency by version (ms)",
  "height": 208,
  "data": [
    {"v": "1.0", "ms": 40}, {"v": "1.0", "ms": 48}, {"v": "1.0", "ms": 52}, {"v": "1.0", "ms": 61}, {"v": "1.0", "ms": 75}, {"v": "1.0", "ms": 140},
    {"v": "1.1", "ms": 32}, {"v": "1.1", "ms": 35}, {"v": "1.1", "ms": 41}, {"v": "1.1", "ms": 44}, {"v": "1.1", "ms": 52}, {"v": "1.1", "ms": 60},
    {"v": "1.2", "ms": 28}, {"v": "1.2", "ms": 30}, {"v": "1.2", "ms": 33}, {"v": "1.2", "ms": 39}, {"v": "1.2", "ms": 41}, {"v": "1.2", "ms": 95}
  ],
  "encode": {"x": "v", "y": "ms"}
}
```

### 16. Dual axis

Two marks in a `view`; `scale.y.independent` gives the second its own y scale, drawn on the right.

```chart
{
  "type": "view",
  "title": "Revenue (bars) and margin (line)",
  "height": 224,
  "data": [
    {"q": "Q1", "revenue": 120, "margin": 0.18}, {"q": "Q2", "revenue": 150, "margin": 0.22},
    {"q": "Q3", "revenue": 135, "margin": 0.15}, {"q": "Q4", "revenue": 190, "margin": 0.27}
  ],
  "children": [
    {"type": "interval", "encode": {"x": "q", "y": "revenue"}, "style": {"fillOpacity": 0.6}},
    {
      "type": "line",
      "encode": {"x": "q", "y": "margin"},
      "scale": {"y": {"independent": true}},
      "style": {"stroke": "#F59E0B", "lineWidth": 2},
      "axis": {"y": {"position": "right", "labelFormatter": ".0%", "title": "margin"}}
    }
  ]
}
```

To make the two y axes share grid lines, add `"groupTransform": "syncTicks"` to the first
mark's `scale.y` (each domain is rounded and scaled so the tick positions line up).

### 17. Small multiples (facets)

`facetRect` splits the data by `encode.x` (columns) and/or `encode.y` (rows); children are
drawn in every cell with shared scales.

```chart
{
  "type": "facetRect",
  "title": "CPU % by host",
  "height": 256,
  "data": [
    {"host": "a", "t": 0, "cpu": 20}, {"host": "a", "t": 1, "cpu": 35}, {"host": "a", "t": 2, "cpu": 30}, {"host": "a", "t": 3, "cpu": 55},
    {"host": "b", "t": 0, "cpu": 60}, {"host": "b", "t": 1, "cpu": 62}, {"host": "b", "t": 2, "cpu": 80}, {"host": "b", "t": 3, "cpu": 75},
    {"host": "c", "t": 0, "cpu": 10}, {"host": "c", "t": 1, "cpu": 12}, {"host": "c", "t": 2, "cpu": 9}, {"host": "c", "t": 3, "cpu": 15}
  ],
  "encode": {"x": "host"},
  "children": [{"type": "area", "encode": {"x": "t", "y": "cpu"}, "style": {"fillOpacity": 0.6}}]
}
```

### 18. Annotations: threshold line, callout, conditional color

```chart
{
  "type": "view",
  "title": "Error rate with SLO line",
  "height": 208,
  "data": [
    {"day": "Mon", "rate": 0.8}, {"day": "Tue", "rate": 1.4}, {"day": "Wed", "rate": 2.6},
    {"day": "Thu", "rate": 0.9}, {"day": "Fri", "rate": 0.7}
  ],
  "axis": {"y": {"title": "error %"}},
  "children": [
    {
      "type": "interval",
      "encode": {"x": "day", "y": "rate", "color": {"expr": "d.rate > 2 ? 'breach' : 'ok'"}},
      "scale": {"color": {"domain": ["ok", "breach"], "range": ["#2563EB", "#DC2626"]}}
    },
    {
      "type": "lineY",
      "data": [2],
      "encode": {"y": "value"},
      "style": {"stroke": "#DC2626", "lineDash": [4, 4]},
      "labels": [{"text": "SLO 2%", "position": "right"}]
    },
    {
      "type": "text",
      "data": [{"day": "Wed", "rate": 2.6}],
      "encode": {"x": "day", "y": "rate", "text": {"type": "constant", "value": "incident"}},
      "style": {"dy": -16}
    }
  ]
}
```

`lineX` draws vertical reference lines the same way (`"encode": {"x": "value"}`); `rangeX` /
`rangeY` shade a band (`"encode": {"x": "start", "x1": "end"}`).

### 19. Progress: gauge and progress bars

```chart
{
  "type": "gauge",
  "title": "Sprint progress",
  "height": 208,
  "data": {"value": {"target": 68, "total": 100, "name": "done %"}},
  "legend": false
}
```

Progress bars: a grey 100% track under the value bar (`y: 1` is a constant position).

```chart
{
  "type": "view",
  "title": "Milestones",
  "height": 128,
  "data": [
    {"task": "parser", "done": 1.0}, {"task": "renderer", "done": 0.7}, {"task": "docs", "done": 0.35}
  ],
  "coordinate": {"transform": [{"type": "transpose"}]},
  "scale": {"y": {"domain": [0, 1]}},
  "axis": {"y": false},
  "children": [
    {"type": "interval", "encode": {"x": "task", "y": 1}, "style": {"fill": "#94A3B8", "fillOpacity": 0.25}, "tooltip": false},
    {
      "type": "interval",
      "encode": {"x": "task", "y": "done"},
      "labels": [{"text": {"expr": "Math.round(d.done * 100) + '%'"}, "position": "right", "dx": -4, "fill": "#fff"}]
    }
  ]
}
```

### 20. Sparkline

No axes, no legend, a few rows. `{"expr": "i"}` uses the row index as x.

```chart
{
  "type": "area",
  "height": 64,
  "data": [3, 5, 4, 6, 8, 7, 9, 12, 10, 11, 14, 13],
  "encode": {"x": {"expr": "i"}, "y": "value"},
  "axis": false,
  "legend": false,
  "style": {"fillOpacity": 0.5}
}
```

### 20b. Statistic card with a stamp

A big number (`fontSize` ≥ 24 is drawn twice as large), a caption, and a `shape` mark drawing a
translucent stamp from a G shape tree.

```chart
{
  "type": "view",
  "height": 160,
  "children": [
    {"type": "text", "style": {"text": "1,284", "x": "50%", "y": "40%", "fontSize": 36, "fontWeight": "bold", "fill": "#2563EB", "textAlign": "center"}},
    {"type": "text", "style": {"text": "orders today", "x": "50%", "y": "70%", "textAlign": "center", "fill": "#64748B"}},
    {"type": "shape", "style": {"x": "85%", "y": "45%", "render": {"type": "g", "children": [
      {"type": "circle", "style": {"cx": 0, "cy": 0, "r": 36, "stroke": "#DC2626", "lineWidth": 2, "opacity": 0.5}},
      {"type": "text", "style": {"x": 0, "y": 0, "text": "LIVE", "fill": "#DC2626", "textAlign": "center", "textBaseline": "middle"}}
    ]}}}
  ]
}
```

### 21. Live-updating chart

When the same block (same position in the file) is rewritten with new data, gsdv keeps the chart
and morphs it: elements with the same `key` slide to their new size and rank, new ones grow in,
removed ones shrink out. Keep the spec stable and only change `data`; set `encode.key` to the
entity id. `animate.enter` plays when the chart first appears; `animate.update.duration` sets the
morph time. (Blocks above 64 KB are rebuilt without morphing.)

```chart
{
  "type": "interval",
  "title": "Queue depth (rewritten every few seconds)",
  "height": 144,
  "data": [
    {"queue": "ingest", "depth": 31}, {"queue": "index", "depth": 12},
    {"queue": "email", "depth": 4}, {"queue": "export", "depth": 19}
  ],
  "encode": {"x": "queue", "y": "depth", "color": "queue", "key": "queue"},
  "transform": [{"type": "sortX", "by": "y", "reverse": true}],
  "coordinate": {"transform": [{"type": "transpose"}]},
  "labels": [{"text": "depth", "position": "right"}],
  "legend": false,
  "animate": {"enter": {"type": "growInX", "duration": 600}, "update": {"duration": 400}},
  "terminal": {"bandStep": 2}
}
```

For programs (not Markdown), the same spec drives `termchart::Chart`: replace rows with
`chart.set_data(table)` / append with `chart.push_rows(...)`, call `chart.set_animate_updates(true)`,
and schedule frames with `chart.next_frame(now)`. See `crates/termchart/docs/recipes.md`.

### 21b. A sequence of states (`timingKeyframe`)

When the subject is a process whose states each hold several marks (a sort, a rolling update), put one
complete view per state into a `timingKeyframe` composition. gsdv plays the children in order and
morphs each into the next, matching marks by `encode.key` (G2 semantics: `duration` per step in ms,
`iterationCount` a number or `"infinite"`, `direction` `normal` / `reverse` / `alternate` /
`reverse-alternate`). The sequence starts when the chart is first drawn. Keep `key`, scales and
encodings identical in every child and fix the scale domains, so only the data moves; give each
child a `title` naming the state. Two identical consecutive children hold that state for one step.

```chart
{
  "type": "timingKeyframe",
  "height": 176,
  "duration": 1000,
  "iterationCount": "infinite",
  "children": [
    {"type": "interval", "title": "Before the deploy: 4 × v1",
     "data": [{"pod": "p1", "v": "v1", "n": 1}, {"pod": "p2", "v": "v1", "n": 1}, {"pod": "p3", "v": "v1", "n": 1}, {"pod": "p4", "v": "v1", "n": 1}],
     "encode": {"x": "pod", "y": "n", "color": "v", "key": "pod"},
     "scale": {"y": {"domain": [0, 1]}, "color": {"domain": ["v1", "v2"]}}, "axis": {"y": false}},
    {"type": "interval", "title": "Step 1: p1 replaced",
     "data": [{"pod": "p1", "v": "v2", "n": 1}, {"pod": "p2", "v": "v1", "n": 1}, {"pod": "p3", "v": "v1", "n": 1}, {"pod": "p4", "v": "v1", "n": 1}],
     "encode": {"x": "pod", "y": "n", "color": "v", "key": "pod"},
     "scale": {"y": {"domain": [0, 1]}, "color": {"domain": ["v1", "v2"]}}, "axis": {"y": false}},
    {"type": "interval", "title": "Step 2: p2 replaced",
     "data": [{"pod": "p1", "v": "v2", "n": 1}, {"pod": "p2", "v": "v2", "n": 1}, {"pod": "p3", "v": "v1", "n": 1}, {"pod": "p4", "v": "v1", "n": 1}],
     "encode": {"x": "pod", "y": "n", "color": "v", "key": "pod"},
     "scale": {"y": {"domain": [0, 1]}, "color": {"domain": ["v1", "v2"]}}, "axis": {"y": false}}
  ]
}
```

### 21c. Parts in order (`enterDelay`)

To bring marks in one after another when the chart first appears (in the order the text discusses
them), give each row a delay in ms and map it with an identity scale. The reveal plays once.

```chart
{
  "type": "interval",
  "title": "Where 120 ms of a request goes",
  "height": 160,
  "data": [{"stage": "DNS", "ms": 10, "at": 0}, {"stage": "TLS", "ms": 30, "at": 900},
           {"stage": "server", "ms": 60, "at": 1800}, {"stage": "transfer", "ms": 20, "at": 2700}],
  "encode": {"x": "stage", "y": "ms", "key": "stage", "enterDelay": "at",
             "enterDuration": {"type": "constant", "value": 600}},
  "scale": {"x": {"domain": ["DNS", "TLS", "server", "transfer"]},
            "enterDelay": {"type": "identity"}, "enterDuration": {"type": "identity"}},
  "animate": {"enter": {"type": "growInY"}},
  "labels": [{"text": "ms", "position": "top"}]
}
```

When motion helps the reader and when a still figure serves better: the `motion.md` reference
next to this guide in the `gsdv-chart` skill.

### 22. Wide rows → long rows (`fold`)

G2 wants one row per (x, series, value). If your data has one column per series, `fold` it.

```chart
{
  "type": "line",
  "title": "Planned vs. actual story points",
  "height": 192,
  "data": {
    "type": "inline",
    "value": [
      {"week": "W1", "plan": 10, "actual": 8},
      {"week": "W2", "plan": 20, "actual": 17},
      {"week": "W3", "plan": 30, "actual": 29},
      {"week": "W4", "plan": 40, "actual": 33}
    ],
    "transform": [{"type": "fold", "fields": ["plan", "actual"], "key": "series", "value": "points"}]
  },
  "encode": {"x": "week", "y": "points", "color": "series"}
}
```

### 23. Dashboard row (`spaceFlex`)

```chart
{
  "type": "spaceFlex",
  "height": 192,
  "ratio": [2, 1],
  "children": [
    {
      "type": "line",
      "title": "Throughput",
      "data": [{"t": 0, "v": 3}, {"t": 1, "v": 5}, {"t": 2, "v": 4}, {"t": 3, "v": 7}],
      "encode": {"x": "t", "y": "v"}
    },
    {
      "type": "interval",
      "title": "Errors",
      "data": [{"k": "4xx", "n": 12}, {"k": "5xx", "n": 3}],
      "encode": {"x": "k", "y": "n", "color": "k"},
      "legend": false
    }
  ]
}
```

`"direction": "col"` stacks children vertically; `spaceLayer` overlays them.

## Spec and data files

A block can load its spec from a file next to the Markdown, and a spec can load its rows from a
data file. Nothing changes for inline blocks; these are options for when inlining gets in the way.

````markdown
```chart file=charts/latency.json
```

```chart file=charts/latency.json
{"title": "p95 only", "height": 192}
```
````

- `file=path` (or `file="path with spaces"`) in the info string names the spec file, relative to
  the Markdown file. The block body may be empty, or hold a JSON object that is deep-merged over
  the file's spec: objects merge key by key, arrays and other values replace. One spec file can
  so serve several blocks with a different title, height, scale or data transform.
- Spec files: `.json` (strict JSON), or `.json5` / `.js` holding one plain object literal:
  `export default {…}`, `module.exports = {…}` or a bare `{…}`, with comments, trailing commas
  and unquoted keys. No functions or other code (gsdv runs no JavaScript): callbacks are
  expression strings (see Expressions).
- Data files use G2's fetch form, anywhere `data` is allowed (also in `children`):
  `"data": {"type": "fetch", "value": "data/latency.csv"}`. `format` is `"csv"` or `"json"`
  (inferred from `.csv` / `.tsv` / `.json`); CSV options `delimiter` (default `,`) and `autoType`
  (default `true`: numbers, `true`/`false` and empty cells are converted, like G2); a `transform`
  array on the same object runs on the loaded rows. A JSON data file holds the rows array.
- Paths are relative to the file that contains them: the Markdown for the block, the spec file for
  a spec loaded with `file=`. They must stay inside the workspace (or the Markdown's folder when
  it is outside any workspace) after symlinks are resolved. Only local regular files are read:
  spec files up to 2 MB, data files up to 50 MB. URLs are not fetched.
- The preview re-checks the files it read when your file-write tool saves one, when your turn
  ends, and when the user returns to gsdv: a changed spec or data file updates the chart in place
  with the update animation, as if the block had been edited.
- A missing file, invalid JSON or a disallowed path shows as an error inside the chart block,
  naming the file and the reason. `chart-check` resolves the same references (relative to the
  Markdown file, inside its git repository) and checks the merged spec.
- Live Panel chart blocks stay inline: a panel has no Markdown file to resolve paths against.

Splitting out tends to help when a document has many charts (the prose stays readable), when the
data is large or generated by a script (rewrite the CSV, the chart follows), or when one spec is
reused with small differences. A short inline spec is usually simpler to keep in the block.

## Encode values

| Form | Meaning |
|---|---|
| `"field"` | Read that field. A string that is **not** a field is a constant (fine for `color`, `shape`, `text`; an error for `x`/`y`). |
| `42`, `true` | Constant. `"y": 1` is a constant position on the shared scale. |
| `"#2563EB"` (color channels) | Literal color, no legend. |
| `["low", "high"]` | Several fields: `y` and `y1` (ranges, error bars, box ends). |
| `{"expr": "d.a / d.b"}` | Computed per row (see expressions). |
| `{"type": "constant", "value": "Total"}` | Explicit constant (use when the text could be mistaken for a field). |
| `{"type": "field", "value": "a"}` | Explicit field. |

## Transform reference

Mark transforms (`transform: [...]`, run in order):

| Transform | Use | Options |
|---|---|---|
| `stackY` | stack y per x (stacked bars/areas, pies) | `orderBy`, `reverse` |
| `normalizeY` | scale each stack to 0..1 | `basis` |
| `dodgeX` | side-by-side groups by `color`/`series` | `padding` |
| `groupX` / `groupY` / `group` | aggregate rows per x / y / (x, y) | `"y": "sum"` etc. — reducers: count, sum, mean, avg, median, min, max, first, last, deviation, variance |
| `binX` / `bin` | histogram buckets (x / x and y) | `thresholds`, `"y": "count"` |
| `sortX` / `sortY` / `sortColor` | order categories (`by` channel, reducer) | `by`, `reverse`, `slice` (top-N), `reducer` |
| `filter` | drop rows | `"expr": "d.v > 0"` or per channel `"y": "value > 0"` |
| `select` / `selectX` / `selectY` | keep one row per group | `selector`: first, last, min, max |
| `symmetryY`, `diffY`, `jitter`, `jitterX`, `jitterY`, `sample`, `flexX`, `pack` | special layouts | |

Data transforms (`data: {"value": [...], "transform": [...]}`, run before encode): `fold`
(`fields`, `key`, `value`), `filter` (`callback` expression), `sortBy` (`fields`), `slice`
(`start`, `end`), `map` (`callback`: `{"newField": "expression"}`), `pick`, `rename`, `ema`, `kde`,
`join`, `venn`, `regression` (d3-regression: `method` linear / exponential / logarithmic / power /
quadratic / polynomial (`order`) / loess (`bandwidth`, default 0.3); `domain: [x0, x1]` extends the
curve across that x range; output rows have fields `"0"` (x) and `"1"` (y)).

## Expressions (instead of JS callbacks)

Strings or `{"expr": "..."}` wherever G2 takes a function: encode values, `filter`, labels `text`,
formatters, tooltip items, `style` values.

- Variables: `d` (the row: `d.sold`, `d['field with space']`, `d.a.b`, `d.arr[0]`), `i` (row
  index), `value` (the value being formatted, in formatters), `data` (all rows, like G2's third
  callback argument: `data.length`, `data[i - 1].x`), `channel` (G2's fourth argument:
  `channel.y[i]` is the transformed y value of row i, e.g. after `groupX`).
- Operators: `+ - * / % **`, `== != === !== < <= > >=`, `&& || !`, `a ? b : c`, `|` (`x | 0`
  truncates), string concatenation with `+`.
- `Math.*`: `abs sign floor ceil round trunc sqrt cbrt pow exp log log2 log10 sin cos tan atan
  atan2 hypot min max`, `Math.PI`, `Math.E`; `Math.random()` is always 0.5 (renders are
  reproducible). Also `Number(x)`, `String(x)`, `parseFloat`, `parseInt`, `isNaN`, `isFinite`.
- Helpers: `format(x, ",.2f")` (d3-format; on a date, dayjs tokens: `format(d, "YYYY/M/D")`), `time(t, "%Y-%m")` (strftime), `len upper lower trim
  contains startsWith endsWith`.
- Numbers: `x.toFixed(1)`, `x.toPrecision(3)`, `x.toLocaleString()` (thousands separators).
- Strings: `.length`, `toUpperCase toLowerCase trim trimStart trimEnd padStart padEnd slice
  substring substr includes startsWith endsWith indexOf lastIndexOf replace charAt charCodeAt at
  repeat concat localeCompare split`; arrays: `['a', 'b'][i]`,
  `[...].includes(x)`, `.join(', ')`.
- Dates (UTC): `new Date(d.day)`, `Date.UTC(y, m, d)`, `Date.parse(s)`, `.getFullYear()`,
  `.getMonth()` (0-based), `.getDate() .getDay() .getHours() .getMinutes() .getTime()`,
  `.toISOString()`.
- Not available: arrow functions, statements, assignment, `map`/`filter`/`reduce` with callbacks,
  outside variables. **An unknown function or method evaluates to null** (no error), so a typo
  shows up as missing marks — check the preview.
- G2 template strings also work inside `style`, `encode` and `labels`:
  `"{a.value > 10 ? 'red' : 'gray'}"` (`a` = row, `b` = index).

Formatters (`labelFormatter`, label `formatter`, tooltip `valueFormatter`): a d3-format string
(`",.0f"`, `".1%"`, `"~s"`, `"$,.2f"`), a strftime string for time (`"%Y-%m-%d"`, `"%H:%M"`),
or an expression using `value`: `"value + ' ms'"`.

## Scales and coordinates

- Scale types: `linear log pow sqrt time band point ordinal identity sequential quantize
  quantile threshold`. Common options: `domain`, `range`, `domainMin`/`domainMax`, `nice`,
  `zero`, `padding`, `palette` (`category10`, `tableau10`, `blues`, `greens`, `reds`,
  `viridis`, …), `offset` for palette colors (`{"expr": "1 - d"}` reverses the palette,
  `"d * 0.8 + 0.1"` skips its ends), `relations` (`[[{"expr": "d === null"}, "#eee"], [0, "#fff"]]`
  maps values before the scale), `independent` (second axis).
- Fixed colors per category: `"scale": {"color": {"domain": ["ok", "fail"], "range": ["#16A34A", "#DC2626"]}}`.
- Coordinates: `cartesian` (default), `transpose` (as a transform), `theta` (pie / donut;
  `innerRadius` 0..1 for donuts), `polar` (rose / radial bars), `radial`, `radar`, `parallel`,
  `helix`, `fisheye`, `cartesian3D` (with `point3D`, `line3D`, `interval3D`, `surface3D`; root
  `"depth": 400` and `"camera": {"rotate": [-40, 30, 0], "projection": "perspective"}`; dragging
  the plot rotates it).
- `flexX` transform (or `"scale": {"x": {"flex": [...]}}`): band widths proportional to a field
  (marimekko).
- Fills: `"fill": "l(270) 0:#ffffff 1:#2563EB"` (linear gradient, angle in degrees, 0 = left to
  right, 270 = bottom to top), `"r(0.5, 0.5, 0.1) 0:#fff 1:#000"` (radial), or a pattern
  `{"image": {"type": "lines", "stroke": "#2563EB", "spacing": 6}, "transform": "rotate(45deg)"}`
  (`dots`, `lines`, `squares`). Gradients also work in `scale.color.range` and text `fill`.
- `image` mark: `"src"` can be a `data:` URI (PNG decoded and drawn); remote / local images are
  loaded by the host and shown with the terminal's image protocol when available. In the gsdv GUI
  (Markdown preview and Live Panel) local paths are read in the background — relative to the
  Markdown file, or to the workspace root for panel charts — and drawn as textures; remote URLs
  are not fetched.
- `viewStyle`: `{"viewFill": "...", "contentFill": "...", "plotStroke": "...", "viewRadius": 4}`;
  on a facet child it styles every cell.
- Continuous color ranges interpolate in RGB; `"interpolate": "hcl"` (also `lab`, `hsl`,
  `cubehelix`, `hcl-long`, …) picks another color space.
- Axis breaks for values of very different size:
  `"axis": {"y": {"breaks": [{"start": 6000, "end": 100000, "gap": "3%"}]}}` — the range is
  squeezed into a thin `≈` band. Custom ticks: `"tickMethod": "[0, 50, 100]"` or
  `{"expr": "start + (end - start) * i / 4"}`.

## Components and interaction

- `title`: string or `{"title": "...", "subtitle": "...", "align": "center"}`;
  `"titleFontSize": 28` (≥ 24) draws the title twice as large (two rows; real big text in
  terminals with kitty text sizing or DEC double-height lines, block letters elsewhere).
- Big numbers (statistic cards, the center of a donut): a `text` mark with `"fontSize": 32`
  (≥ 24) is drawn twice as large; gauge and liquid center values are enlarged automatically.
- `axis`: `false` hides all; per channel `{"x": {"title": "...", "labelFormatter": "...",
  "tickCount": 5, "grid": false, "lineStroke": "#888", "titleFill": "#2563EB"}, "y": false}`.
  Grid lines: `gridStroke` (color), `gridLineWidth` (`0` hides, `>= 2` solid `─`, `>= 4` heavy
  `━`), `gridLineDash: [0, 0]` (solid); these keys may also sit in the axis `style` object.
  Crowded labels are hidden or truncated; `"labelTransform": "rotate(90)"` writes labels
  vertically (one character per row — use it only for short category names).
- `legend`: `false` or `{"color": {"position": "top" | "bottom" | "left" | "right",
  "itemMarker": "diamond", "itemLabelText": {"expr": "d.label + ' (' + (i + 1) + ')'"}}}`
  (`itemMarker` may also be an expression returning a symbol name per item). `itemValueText`
  appends a value after each label; `itemLabelFill` / `itemBackgroundFill` (+
  `itemBackgroundFillOpacity`) color the label / item background (string or expression over
  `d.color`, `i`); `"layout": {"justifyContent": "flex-start"}` left-aligns a top legend;
  `"position": "center"` lists the items in the middle of the plot (inside a donut).
- `labels`: array of `{"text": field | expr, "position": "top" | "right" | "inside" |
  "outside" | ..., "formatter": "...", "transform": [{"type": "overlapHide"}]}`.
- `tooltip`: `false` or `{"title": "field", "items": ["field", {"field": "v", "name": "Value",
  "valueFormatter": ".1f"}]}`. Hover shows it in gsdv.
- `interaction`: `tooltip`, `legendFilter` (click legend), `elementHighlight`,
  `elementHighlightByColor`, `elementSelect`, `brushXFilter`, `sliderWheel` (wheel zooms the x
  window), … — `{"name": true}` or an options object.
- `slider` / `scrollbar`: `{"x": true}` adds a one-row track that shows and pans the window;
  `{"x": {"handleIconShape": "diamond", "handleIconFill": "#DB2777"}}` changes the handles.
- Effects: `style.shadowColor` with `shadowBlur` / `shadowOffsetX` / `shadowOffsetY` casts a
  cell shadow (grey shadows only show with a known theme background), `"filter": "blur(8px)"`
  spreads a soft halo, `"transform": "rotate(90)"` on a text mark writes it vertically.
- Huge scatters: in the gsdv GUI a point mark with ≥ 100,000 points whose dots would cover the
  plot about four times over is drawn as a density image (every point counted per pixel, colour =
  class colour, opacity = log of the count). `"style": {"density": true}` forces it,
  `"density": false` keeps one dot per point, `"densityScale": "linear"` uses a linear ramp.
  Tooltips still hit single points. The terminal ignores these keys.
- Custom drawings: a `shape` mark with `"style": {"x": "80%", "y": "20%", "render": {"type":
  "g", "children": [{"type": "circle", "style": {"cx": 0, "cy": 0, "r": 40, "stroke": "red"}},
  {"type": "text", "style": {"text": "DRAFT", "fill": "red", "textAlign": "center"}}]}}`
  draws a G shape tree (px, 8 per column / 16 per row, relative to `x` / `y`); gauge
  `pointerShape` / `pinShape` and liquid `shape` accept trees too.
- `animate`: `false`, or `{"enter": {"type": "growInY", "duration": 600}, "update":
  {"duration": 400}, "exit": {"type": "fadeOut"}}`. Types: `growInX growInY scaleInX scaleInY
  scaleOutX scaleOutY pathIn waveIn zoomIn zoomOut fadeIn fadeOut morphing`; easing names like
  `"ease-in-out"`, `"easeOutBounce"`, `"cubic-bezier(0.4, 0, 0.2, 1)"`. Per element: encode
  `enterDelay` / `enterDuration` (ms; scale `{"type": "identity"}` for raw values),
  `enterType`, `enterEasing`; the `stackEnter` transform staggers groups.
- `theme`: `"light"`, `"dark"`, `"classic"`, `"academy"`, `"gsdv"`; gsdv picks a theme matching
  its background when omitted.

## Terminal options (`terminal`)

| Key | Values | Use |
|---|---|---|
| `resolution` | `braille` (lines, points), `halfblock` (areas), `quadrant`, `sextant`, `eighths` (bars), `eighthsH`, `cell` (heatmaps) | sub-cell resolution of the mark |
| `bandStep` | number | max cells per category (leaderboards: 1 or 2) |
| `overflow` | `"scroll"` (default) / `"squeeze"` | too many categories: scrollbar, or squeeze all in |
| `padding` | cells, `n` or `[t, r, b, l]` | outer padding in cells |
| `sample` | `false` | disable automatic down-sampling of long lines |

## Common mistakes and how errors read

Errors are `JSON path: what is wrong; what to write instead`. The validator prints termchart's
message first (most specific) and then JSON Schema findings. A field name in `encode` that is not in
the data is a **warning** (`!`), not an error: G2 treats such strings as constants, so the spec is
valid and still renders — but it is almost always a typo. Run the checker with `--strict` so
warnings fail too:

```text
✗ notes.md:12 (chart #1)
    termchart: $.type: 未知的 mark 类型 "bar"。是不是 "interval"？柱状图 / 条形图用 interval；横向条加 "coordinate": {"transform": [{"type": "transpose"}]}，直方图加 binX 变换。可用 mark：…
    schema: $.type: "bar" is not one of "area", "axisX" or 45 other candidates
! notes.md:30 (chart #2)
    termchart: $.encode.y: 字段 "Sold" 不在数据里。是不是 "sold"？数据字段：genre, sold（常量位置写数字，或 {"type": "constant", "value": "Sold"}）
✗ notes.md:41 (chart #3)
    termchart: $.transform: 期望数组，实际是对象；变换按顺序执行，写成 "transform": [{"type": "stackY"}]
```

(Messages are in Chinese: 未知的 = unknown, 是不是 = did you mean, 期望 = expected,
实际是 = got, 可用 = available, 数据字段 = data fields, 缺少 = missing.)

| Mistake | Fix |
|---|---|
| `"type": "bar"` / `"pie"` / `"scatter"` | `interval` (+ `theta` for pie) / `point` |
| `"encoding"`, `"mark"`, `"transforms"`, `"scales"`, `xField` (other libraries) | `encode`, `type`, `transform`, `scale`, `encode.x` |
| `"y": {"field": "sales", "type": "quantitative"}` (Vega-Lite) | `"y": "sales"`; scale types go in `scale` |
| `"transform": {"type": "stackY"}` | `"transform": [{"type": "stackY"}]` |
| `"coordinate": "theta"`, `"scale": {"y": "log"}` | `{"type": "theta"}`, `{"y": {"type": "log"}}` |
| `"data": "file.csv"`, `{"values": [...]}` | inline rows `"data": [...]` / `{"type": "inline", "value": [...]}`, or a local file `{"type": "fetch", "value": "file.csv"}` |
| `"data": {"type": "fetch", "value": "https://..."}` | remote data is not fetched: save it to a file next to the Markdown |
| `fold` in `transform` / `stackY` in `data.transform` | `fold` is a data transform, `stackY` a mark transform |
| Field typo or wrong case in `encode` | use the exact field name (the warning lists them; `--strict` fails on it) |
| Pie with `x` encoded | pies encode only `y` + `color`, with `stackY` |
| Numbers as strings (`"sold": "275"`) | write JSON numbers, otherwise they are categories |
| Many categories in a short chart | more `height`, `sortX` + `slice`, or horizontal bars |
| Text centered on a point near the plot edge (first / last event of a timeline) spills outside the plot | leave about half a label's width of domain padding at both ends, e.g. `"scale": {"x": {"domainMin": 1974, "domainMax": 2020}}` when events run 1977–2016. The TUI shifts such text back inside, but padding keeps the layout as intended in both GUI and TUI |
| Labels like `"{value} ms"` | formatter expression: `"value + ' ms'"` |
| `"height": "200px"` | numbers only: `"height": 200` |
| Comments / trailing commas | strict JSON |

A chart that validates but draws nothing (validator warning "0 个图元" = 0 marks) usually means
an expression evaluated to null, a `filter` removed every row, or y values are strings.


## Diagrams (Mermaid)

Use a Mermaid flowchart to follow a decision rule, or a sequence diagram to trace the order of
messages between parties. Use a G6 graph to inspect the available paths through a topology or
a G2 Sankey chart to follow quantities as they split and rejoin. gsdv renders two
Mermaid types with its own layout (TUI and GUI previews, Live Panel `md` blocks): `flowchart` /
`graph` and `sequenceDiagram`.

````text
```mermaid
flowchart TD
  gw[API gateway] --> ok{Signed in?}
  ok -->|yes| q[[Queue]] --> w[Worker] --> db[(Postgres)]
  ok -->|no| deny[/401/]
```

```mermaid
sequenceDiagram
  autonumber
  Browser->>+Server: POST /session
  alt password ok
    Server-->>Browser: 200 + cookie
  else wrong password
    Server--xBrowser: 401
  end
  Server-->>-Browser: done
```
````

- Like charts, a diagram is a plain figure; a parse error shows an inline box with `line:col`
  (counted from the first line inside the block) and a hint. Warnings (syntax gsdv ignores: `click`, `%%{init}%%`, icons) only appear in `chart-check`,
  which checks `mermaid` blocks next to `chart` blocks.
- Wide diagrams: the GUI scales down to fit (text ≥ 10pt), then scrolls sideways; the TUI tries
  tighter spacing and wrapped labels, then scrolls sideways (click, then ←/→ or drag).
- Choose the direction from the relationship being drawn. `LR` suits a chain and `TD` suits a tree.
- Syntax summary and examples: the gsdv-chart skill's `diagrams.md`; supported syntax and limits:
  `crates/mermaid/README.md`.

## Report layout (rows, columns, cards)

A Markdown file can place content side by side with Pandoc/MyST-style fenced divs. gsdv's
Markdown preview (TUI and GUI) and `md` blocks in Live Panels render them; every other renderer
(GitHub, editors) shows the `:::` lines as plain text and keeps all the content, so a report
stays readable everywhere.

Group charts that the reader should compare in a row, or give an explanation and its figure
neighboring columns. Closing a row restores the full document width for the next passage or figure.

````text
Intro paragraph…

:::: row
::: col
(a chart block)
:::
::: col
(another chart block)
:::
::::

:::: row align=center
::: col 2
### What changed
Headings, lists, tables and code all work inside a column.
:::
::: col 1
(a chart block)
:::
::::
````

| Syntax | Meaning |
|---|---|
| `:::: row` … `::::` | Horizontal container. Its children are `col`s; other content directly inside a row becomes a column of weight 1. Also accepts `{.columns}`. |
| `gap=N` | Space between columns in cells (default 2; the GUI uses 8 px per cell). |
| `align=top\|center\|bottom` | Vertical alignment of shorter columns (default `top`). |
| `::: col`, `::: col 2` | A column; the bare number is its width weight (default 1). Also `{width=2}`, `{.col width=2}`, `{.column width="40%"}`. |
| `min=N` | Minimum column width in cells (GUI: N × 8 px). |
| `::: box Title`, `::: card Title` | A card with a subtle border and an optional title (`title="…"` also works). |
| `::: anything-else` | A plain container: the content is shown and nothing is reported as an error. |

Rules:

- A fence opens with 3 or more colons followed by a name. It closes with a line of only colons,
  at least as long as the opener. When you nest, give the outer fence more colons
  (`:::::` row > `::::` col > `:::` inner row) so every closer is unambiguous. Rows can be nested
  inside columns up to 8 levels deep; deeper fences are shown as plain containers.
- `:::` lines inside code fences are never layout.
- An unclosed fence is closed at the end of the document, and a small warning is shown there. A
  closer with no matching opener is shown as text. Content is never hidden.
- Responsive: when a row's columns would get narrower than 32 cells (TUI) or 260 px (GUI), the
  columns stack vertically in document order. Narrow columns first grow to that minimum and take
  width from wider ones, and the row only stacks if that still doesn't fit.
- A chart inside a column uses the column width. The height rules are unchanged (`height` / 16
  rows), and the chart re-lays out when the pane is resized. To make two charts in a row line up,
  give them the same `height`.
- Headings inside columns still appear in the outline, in document order.
- Each column is parsed as its own Markdown fragment, so reference-style links and footnote
  definitions must be in the same column as the text that uses them.

A complete example with side-by-side charts, a description next to a chart, a nested row inside a
card, and a table is in `examples/report-layout.md` in the gsdv repository.
