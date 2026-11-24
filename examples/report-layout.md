# Weekly service report

This report uses gsdv's report layout: `:::: row` holds side-by-side `::: col` regions,
`::: col 2` gives a column twice the width, and `::: box Title` draws a titled card. On a
narrow pane the columns stack in order. Other Markdown renderers show the `:::` lines as
plain text and keep every word of the content.

:::: row
::: col
```chart
{
  "type": "interval",
  "title": "Tickets closed by team",
  "height": 192,
  "data": [
    {"team": "Core", "tickets": 42},
    {"team": "UI", "tickets": 31},
    {"team": "Infra", "tickets": 18},
    {"team": "Docs", "tickets": 9}
  ],
  "encode": {"x": "team", "y": "tickets", "color": "team"},
  "legend": false
}
```
:::
::: col
```chart
{
  "type": "line",
  "title": "Daily active users",
  "height": 192,
  "data": [
    {"day": "2026-11-16", "users": 1200}, {"day": "2026-11-17", "users": 1350},
    {"day": "2026-11-18", "users": 1280}, {"day": "2026-11-19", "users": 1490},
    {"day": "2026-11-20", "users": 1610}, {"day": "2026-11-21", "users": 1105},
    {"day": "2026-11-22", "users": 990}
  ],
  "encode": {"x": "day", "y": "users"},
  "axis": {"x": {"labelFormatter": "%m-%d"}}
}
```
:::
::::

## Latency

:::: row align=center
::: col 2
### What changed

The edge cache rollout finished on Wednesday. Tail latency dropped in every
region, with Asia-Pacific seeing the largest improvement.

- **us**: p95 down 6 ms after warm-up
- **eu**: steady; the remaining spikes come from batch exports
- **ap**: p95 down from 120 ms to under 90 ms

Next week we move the export jobs off-peak and re-measure.
:::
::: col 1
```chart
{
  "type": "line",
  "title": "p95 latency (ms)",
  "height": 208,
  "data": [
    {"t": 0, "region": "us", "ms": 42}, {"t": 0, "region": "eu", "ms": 55}, {"t": 0, "region": "ap", "ms": 120},
    {"t": 1, "region": "us", "ms": 45}, {"t": 1, "region": "eu", "ms": 52}, {"t": 1, "region": "ap", "ms": 110},
    {"t": 2, "region": "us", "ms": 40}, {"t": 2, "region": "eu", "ms": 61}, {"t": 2, "region": "ap", "ms": 98},
    {"t": 3, "region": "us", "ms": 38}, {"t": 3, "region": "eu", "ms": 58}, {"t": 3, "region": "ap", "ms": 92},
    {"t": 4, "region": "us", "ms": 36}, {"t": 4, "region": "eu", "ms": 50}, {"t": 4, "region": "ap", "ms": 87}
  ],
  "encode": {"x": "t", "y": "ms", "color": "region"},
  "axis": {"x": {"title": "day"}}
}
```
:::
::::

## Capacity

::::: row
:::: col 3
::: box Storage by tier
:::: row
::: col
```chart
{
  "type": "interval",
  "title": "Used (TB)",
  "height": 160,
  "data": [
    {"tier": "hot", "tb": 12},
    {"tier": "warm", "tb": 30},
    {"tier": "cold", "tb": 85}
  ],
  "encode": {"x": "tier", "y": "tb", "color": "tier"},
  "legend": false
}
```
:::
::: col
```chart
{
  "type": "interval",
  "title": "Share of spend",
  "height": 160,
  "data": [
    {"tier": "hot", "share": 0.55},
    {"tier": "warm", "share": 0.3},
    {"tier": "cold", "share": 0.15}
  ],
  "encode": {"y": "share", "color": "tier"},
  "transform": [{"type": "stackY"}],
  "coordinate": {"type": "theta", "innerRadius": 0.5}
}
```
:::
::::
:::
::::
:::: col 2
::: box Summary
| Tier | Used | Growth |
|---|---|---|
| hot | 12 TB | +4% |
| warm | 30 TB | +9% |
| cold | 85 TB | +2% |

Warm storage grows fastest; plan a 20 TB expansion before January.
:::
::::
:::::

## Notes

Plain Markdown continues below the layout as usual.
