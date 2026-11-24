# Service report (external chart files)

This document keeps its chart specs and data next to it instead of inlining them:

```text
report.md
charts/latency.json        spec, loads ../data/latency.csv
charts/throughput.json5    spec as a JS object literal, loads ../data/regions.json
data/latency.csv           28 days of p50 / p95 / p99
data/regions.json          rows
```

Edit any of those files while the preview is open: the chart updates in place.

## Latency

A spec file, used as is:

```chart file=charts/latency.json
```

The same spec reused: the block body is merged over the file (title, height, and a data
transform that keeps only p95).

```chart file=charts/latency.json
{
  "title": "p95 only",
  "height": 192,
  "data": {"transform": [{"type": "fold", "fields": ["p95"], "key": "percentile", "value": "ms"}]}
}
```

## Throughput

```chart file="charts/throughput.json5"
```

## Inline spec, data from a file

The spec stays in the Markdown and only the rows come from a CSV (path relative to this file):

```chart
{
  "type": "point",
  "title": "p95 vs p50 (ms)",
  "height": 192,
  "data": {"type": "fetch", "value": "data/latency.csv"},
  "encode": {"x": "p50", "y": "p95", "size": "p99", "color": "p99"},
  "legend": false
}
```
