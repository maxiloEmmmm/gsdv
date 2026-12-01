# Explaining and presenting with a panel

A text-only panel (one Markdown block with an ASCII diagram) adds little over the chat reply. The
panel's strength is mixing block types, each carrying the part it shows best:

| content | block |
|---|---|
| what it is, in two or three sentences | `md` intro (often in a `row` next to a chart) |
| a flow, request path, lifecycle, sequence of phases | `steps` (states can mark the step the reply is talking about) |
| options or components side by side | `table` |
| a few key numbers (limits, sizes, counts, before / after) | `stat` cards in a `row` |
| any series of numbers: latencies, sizes, counts, shares, timelines | `chart` (bar, line, pie…; see gsdv-chart) |
| a hierarchy: module / package tree, what a size or time is made of | `chart` with `tree`, `partition` or `treemap` |
| a volume moving between stages: request routing, funnel, budget split | `chart` with `sankey` |
| who talks to / depends on whom, without a direction or order | `chart` with `forceGraph` |
| architecture, request path, state / decision flow with arrows | `md` with a ```` ```mermaid ```` flowchart |
| a protocol handshake or call sequence between parties | `md` with a ```` ```mermaid ```` sequence diagram |
| dependencies, a network, an org / module tree, clusters (relations without a fixed order) | `md` with a ```` ```g6 ```` graph (gsdv-chart's `graphs.md`) |
| how strongly each pair is linked: co-changes, traffic between teams | `chart` with `chord` |

The relation specs (verified in a ~55-column TUI panel and the GUI) are in gsdv-chart's
`relations.md`; keep them to about 4–12 nodes. Directed flowcharts and sequence diagrams are
```` ```mermaid ```` blocks inside an `md` block (gsdv-chart's `diagrams.md`); they sit well next to a
`table` of the parties or the numbers, e.g. a `row` with the sequence diagram and a table. In a
panel they are browsable like in the preview (pan / zoom, minimap, pinned participant row in long
sequences), so a long handshake can stay one diagram; the source is written inline in the `md`
text (`file=` is not resolved in panels).

A typical explanation layout, verified in the TUI and GUI panel (numbers here are illustrative):

```sh
"${GSDV_BIN:-gsdv}" panel send --id explain - <<'JSON'
{"op":"layout","title":"Kubernetes write path","layout":"right","blocks":[
 {"type":"row","weights":[1,1],"children":[
  {"id":"intro","type":"md","text":"### API server in front of etcd\n**kube-apiserver** is the only component that talks to **etcd**. A write is checked, admitted, then committed by Raft before any watcher sees it."},
  {"id":"lat","type":"chart","height":10,"spec":{"type":"interval","title":"Latency (ms)","encode":{"x":"stage","y":"ms","color":"stage"},"coordinate":{"transform":[{"type":"transpose"}]},"legend":false,"labels":[{"text":"ms","position":"right"}]},
   "data":[{"stage":"auth","ms":1},{"stage":"admit","ms":3},{"stage":"raft","ms":8},{"stage":"watch","ms":2}]}]},
 {"type":"row","children":[
  {"id":"members","type":"stat","label":"etcd members","value":"3","delta":"quorum 2","tone":"neutral"},
  {"id":"req","type":"stat","label":"max request","value":"1.5 MiB"},
  {"id":"quota","type":"stat","label":"default DB quota","value":"2 GiB"}]},
 {"id":"flow","type":"steps","items":[
  {"text":"authenticate + authorize (RBAC)","state":"done"},
  {"text":"mutating, then validating admission","state":"done"},
  {"text":"leader appends to Raft log, commits on quorum","state":"doing"},
  {"text":"watch events reach controllers and kubelets"}]},
 {"id":"roles","type":"table","columns":["component","keeps state","talks to etcd"],"rows":[
  ["kube-apiserver","cache only","yes"],
  ["etcd","source of truth","-"],
  ["controllers","no","via API server"]]}]}
JSON
```

Later turns can update single blocks (`panel set --id explain --block flow --json '{"patch":…}'`)
instead of resending the layout. Keep block texts short: the panel is often ~55 columns wide in the
TUI; long table cells and chart titles are cut.

## More layouts

Plan kept in a file, updated with normal file edits:

```sh
"${GSDV_BIN:-gsdv}" panel open --id plan --title "Plan" --layout right --md-file PLAN.md
```

Result report in a modal:

```sh
"${GSDV_BIN:-gsdv}" panel send --id report '{"op":"layout","title":"Results","layout":"modal","blocks":[
  {"type":"row","children":[
    {"id":"a","type":"stat","label":"before","value":"812 ms"},
    {"id":"b","type":"stat","label":"after","value":"148 ms","delta":"-82%","tone":"good"}]},
  {"id":"notes","type":"md","text":"Cache hit rate went from **12%** to **91%**."}]}'
```
