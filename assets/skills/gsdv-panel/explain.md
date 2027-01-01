# Explaining and presenting with a panel

Choose the arrangement from the relationship between the material. For example, two route maps
can share a row so the reader can compare where the paths diverge. A later row can pair a passage
with a close-up of the junction it describes. A paragraph after either row spans the panel again.
When two measurements need a common axis, put the series on the same plot.

A panel's `layout` field chooses where it opens. Arrange content inside it with `blocks`, using a
`row` with `children` for a comparison and optional `weights` for unequal column widths. A child
with `width` keeps that size: give a figure the width its labels need and let the passage beside it
take the rest. A block never shrinks below what its content needs, so when a pair cannot both be
readable inside the visible width, it extends past it and the reader scrolls the whole page
sideways to reach the second half.

| content | block |
|---|---|
| a passage introducing or interpreting a figure | `md` before, beside or after the figure |
| a checklist or progress through named phases | `steps` (mark the current step) |
| options or components with short, comparable values | `table` for the values, wrapping `md` for their interpretation |
| a few key numbers (limits, sizes, counts, before / after) | `stat` cards in a `row` |
| any series of numbers: latencies, sizes, counts, shares, timelines | `chart` (bar, line, pie…; see gsdv-chart) |
| a hierarchy: module / package tree, what a size or time is made of | `chart` with `tree`, `partition` or `treemap` |
| a volume moving between stages: request routing, funnel, budget split | `chart` with `sankey` |
| which route is available, which components share a dependency, which group contains them | `md` with a ```` ```g6 ```` graph. Label the links, keep candidate paths visible together, and place the inference alongside it. |
| what something looks like, or how it is made, step by step | `md` with a ```` ```svg ```` drawing (gsdv-draw) |
| how a rule branches on a condition | `md` with a ```` ```mermaid ```` flowchart |
| a protocol handshake or call sequence between parties | `md` with a ```` ```mermaid ```` sequence diagram |
| how one situation turns into another, or a process runs through several states | a `chart` that moves: new rows via `set` on the same block, or a `timingKeyframe` sequence (gsdv-chart `motion.md`). Say in the passage what to watch. |
| which way requests or traffic travel through a topology, where they go when a link or node fails | `md` with a ```` ```g6 ```` map (or a Mermaid flowchart) whose path in use flows and whose failed node pulses; `set` the block with the new state for a follow-up (gsdv-chart `motion.md`). Say in the passage what to watch. |
| the point where one option overtakes another | a single `chart` with common axes for both series, followed by the calculation for the crossover |
| how strongly each pair is linked: co-changes, traffic between teams | `chart` with `chord` |

Examples of relation specs are in gsdv-chart's `relations.md`. Directed flowcharts and sequence diagrams are
```` ```mermaid ```` blocks inside an `md` block (gsdv-chart's `diagrams.md`); they sit well next to a
`table` of the parties or the numbers, e.g. a `row` with the sequence diagram and a table. In a
panel they are browsable like in the preview (pan / zoom, minimap; over the full screen the
participant row stays pinned), so a long handshake can stay one diagram; the source is written
inline in the `md` text (`file=` is not resolved in panels).

This example pairs a description of a write path with measured latency, then continues below the row.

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
while preserving the surrounding layout.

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
