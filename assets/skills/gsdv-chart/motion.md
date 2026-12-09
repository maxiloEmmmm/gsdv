# Motion: showing change and movement

Charts and diagrams in gsdv can move, in the Markdown preview and in Live Panels, in the GUI and in
the TUI (the terminal moves in cells at its frame rate). Motion shows two different things.

- **A change between states.** Each mark or node keeps its identity from one state to the next,
  so the reader sees *which* thing grew, moved, appeared or vanished instead of matching labels
  between two pictures. That is worth something when each state holds several marks and the
  reader must follow which one went where: items trading places, a load spreading over servers,
  the links a route uses before and after a failure. When the change is in one or two numbers,
  there is nothing to follow. Their sequence drawn on an axis lets the reader see every state at
  once, while an animation shows them one at a time.
- **Something that keeps moving through a structure.** Dashes flowing along an edge show which way
  requests, packets or messages travel and which of the possible paths they take; a pulse on a node
  marks where to look. These never stop, and they say something only by contrast with the still
  parts of the figure.

| What the reader is trying to see | Mechanism |
|---|---|
| how one situation turns into another: traffic shifting after a node fails, ranks reordering, a distribution after a policy change | **update morph**: the same chart receives new rows; marks are matched by `encode.key` |
| a process running through several states: an array being sorted, replicas moving from v1 to v2, tasks moving between queues | **`timingKeyframe`**: one child view per state, played in order |
| the order in which parts come into play: the stages a request passes, the terms that add up to a total | **staggered entrance**: a per-row `enterDelay` |
| which way something travels through a topology or a flowchart, and along which of the available paths | **flowing edges** on the path in use: g6 `flow` / `ant-line`, mermaid `e1@{ animate: true }` |
| the one place the text is about: the failed node, the hop in progress, the origin of an announcement | **a pulse** on that node: g6 `breathe` (it is active, in trouble) or `ripple` (something spreads out from it) |
| what a failure, a cut link or an added node changes in a topology: which nodes and links are affected, where the path goes now | **the same diagram rewritten**: nodes and edges that keep their id move or change colour, new ones fade in, removed ones fade out |

## When motion gets in the way

- One quantity, or two, changing over steps or time (a window size, a balance, a temperature)
  reads better as a line or step chart, with the events labeled on the x axis. The reader then
  compares every state at once. Animating a lone bar or the points of that line shows one moment at
  a time and leaves nothing to compare against.
- A Live Panel chart already has a short default entrance. A longer or fancier entrance makes
  the reader wait and tells them nothing new. `"animate": false` keeps a chart completely still.
- A loop that never stops competes with the text beside it. Loop a cyclic process, or a short
  sequence that is meant to be watched more than once, and give each state time to be read.
  Flows and pulses are quiet loops that describe a standing condition (traffic is on this path,
  this node is down), so they can keep running, on the few elements the text discusses.
- When every edge flows, nothing stands out, and the reader learns no more than the arrowheads
  already say. Flow the path in use and leave the alternatives still. An edge that does not carry
  anything (a dependency, ownership, containment, a step in a decision rule) stays still. Speed
  reads only as faster or slower; for amounts, label the edge or use a Sankey (`relations.md`).
- One pulsing node points at something; three compete and point at nothing. A pulse also does not
  say what is wrong, and in the terminal it is a border that changes colour, so the node still
  needs a colour and a label that state its condition.
- A reader who needs exact before-and-after values needs both states visible at once: side by
  side, or as two series on shared axes. Motion can accompany that view, not replace it.
- A transition plays when it happens, and a finite sequence stops on its last state. A reader who
  arrives later sees only that state, so it has to answer the question by itself, and the text must
  say what changed. When the lesson lives in an intermediate state, loop the sequence or show
  that state in a still figure.

## Making a change legible

- **Identity.** Use `encode.key` to name each entity with the same field in every state. A mark
  whose key reappears moves; a new key enters, a missing key leaves. Diagram elements are matched
  by id: g6 node ids and edge ids (an edge without one is `source-target`), mermaid node ids and
  named edges (`A e1@--> B`).
- **Fixed scales.** Cover every state in `scale.y.domain` (and in `scale.x.domain` for categories).
  Otherwise the axis rescales and unchanged values appear to move. Fix the category order the
  same way, unless reordering is what the reader should notice.
- **Fixed positions.** A computed diagram layout can move every node when one edge disappears, and
  then the reader cannot tell what changed. Give g6 nodes `style.x` / `style.y`, or keep the same
  nodes and edges and change only their styles. A failed link or node that stays in place, marked
  red and dashed, shows where the failure is; one that vanishes leaves the reader to guess.
- **Pace.** 600 to 1200 ms per transition reads well. Repeat a keyframe to hold a state: two
  identical consecutive children show it still for one `duration`.
- **Orientation.** Give each keyframe a `title` that names the state, such as "Pass 2: 4 settles", so
  a reader who looks up mid-sequence knows where they are. The caption says what to watch.

## Update in place

Rewrite the rows and keep the specification. In a Live Panel, `set` a `chart` block's `data`,
or replace an `md` block's text while its ```` ```chart ```` keeps the same specification with new
rows. In a Markdown file, rewrite the block's data in place. The marks move to their new values
when the update arrives, so this suits a follow-up the reader is watching, such as "what if
backend B fails?". It replaces the earlier state. When the reader will also need that state
later, keep it in its own block. A ```` ```g6 ```` or ```` ```mermaid ```` diagram in an `md` block
updates the same way when its text is replaced by the diagram in the new state (see "Paths and
faults in a diagram" below).

```sh
"${GSDV_BIN:-gsdv}" panel send --id lb - <<'JSON'
{"op":"layout","title":"Load balancer","layout":"right","blocks":[
 {"id":"share","type":"chart","height":12,
  "spec":{"type":"interval","title":"Requests per second by backend",
   "encode":{"x":"backend","y":"rps","key":"backend","color":"backend"},
   "scale":{"x":{"domain":["A","B","C"]},"y":{"domain":[0,600]}},
   "labels":[{"text":"rps","position":"top"}],"legend":false,
   "animate":{"update":{"duration":900}}},
  "data":[{"backend":"A","rps":300},{"backend":"B","rps":300},{"backend":"C","rps":300}]}]}
JSON
# Later, when the reader asks what happens if B fails: B leaves, A and C grow.
"${GSDV_BIN:-gsdv}" panel set --id lb --block share --json '{"data":[{"backend":"A","rps":450},{"backend":"C","rps":450}]}'
```

## A sequence of states

`timingKeyframe` plays its children one after another and morphs between neighbours (G2
semantics): `duration` per step in ms, `iterationCount` (a number or `"infinite"`), `direction`
(`normal`, `reverse`, `alternate`, `reverse-alternate`). The sequence starts when the chart is first
drawn. Every child is a complete view. Keep `key`, scales and encodings identical and change only
the rows and the title. Here, bubble sort carries each value to its place. The first and last
states are held for an extra step.

```chart
{"type": "timingKeyframe", "height": 192, "duration": 1000, "iterationCount": "infinite",
 "children": [
  {"type": "interval", "title": "Start: 5 2 4 1",
   "data": [{"slot": "1", "id": "5", "v": 5}, {"slot": "2", "id": "2", "v": 2}, {"slot": "3", "id": "4", "v": 4}, {"slot": "4", "id": "1", "v": 1}],
   "encode": {"x": "slot", "y": "v", "key": "id", "color": "id"},
   "scale": {"x": {"domain": ["1", "2", "3", "4"]}, "y": {"domain": [0, 5]}},
   "axis": {"y": false}, "legend": false, "labels": [{"text": "v", "position": "top"}]},
  {"type": "interval", "title": "Start: 5 2 4 1",
   "data": [{"slot": "1", "id": "5", "v": 5}, {"slot": "2", "id": "2", "v": 2}, {"slot": "3", "id": "4", "v": 4}, {"slot": "4", "id": "1", "v": 1}],
   "encode": {"x": "slot", "y": "v", "key": "id", "color": "id"},
   "scale": {"x": {"domain": ["1", "2", "3", "4"]}, "y": {"domain": [0, 5]}},
   "axis": {"y": false}, "legend": false, "labels": [{"text": "v", "position": "top"}]},
  {"type": "interval", "title": "Pass 1: 5 sinks to the end",
   "data": [{"slot": "4", "id": "5", "v": 5}, {"slot": "1", "id": "2", "v": 2}, {"slot": "2", "id": "4", "v": 4}, {"slot": "3", "id": "1", "v": 1}],
   "encode": {"x": "slot", "y": "v", "key": "id", "color": "id"},
   "scale": {"x": {"domain": ["1", "2", "3", "4"]}, "y": {"domain": [0, 5]}},
   "axis": {"y": false}, "legend": false, "labels": [{"text": "v", "position": "top"}]},
  {"type": "interval", "title": "Pass 2: 4 settles",
   "data": [{"slot": "4", "id": "5", "v": 5}, {"slot": "1", "id": "2", "v": 2}, {"slot": "3", "id": "4", "v": 4}, {"slot": "2", "id": "1", "v": 1}],
   "encode": {"x": "slot", "y": "v", "key": "id", "color": "id"},
   "scale": {"x": {"domain": ["1", "2", "3", "4"]}, "y": {"domain": [0, 5]}},
   "axis": {"y": false}, "legend": false, "labels": [{"text": "v", "position": "top"}]},
  {"type": "interval", "title": "Pass 3: sorted",
   "data": [{"slot": "4", "id": "5", "v": 5}, {"slot": "2", "id": "2", "v": 2}, {"slot": "3", "id": "4", "v": 4}, {"slot": "1", "id": "1", "v": 1}],
   "encode": {"x": "slot", "y": "v", "key": "id", "color": "id"},
   "scale": {"x": {"domain": ["1", "2", "3", "4"]}, "y": {"domain": [0, 5]}},
   "axis": {"y": false}, "legend": false, "labels": [{"text": "v", "position": "top"}]},
  {"type": "interval", "title": "Pass 3: sorted",
   "data": [{"slot": "4", "id": "5", "v": 5}, {"slot": "2", "id": "2", "v": 2}, {"slot": "3", "id": "4", "v": 4}, {"slot": "1", "id": "1", "v": 1}],
   "encode": {"x": "slot", "y": "v", "key": "id", "color": "id"},
   "scale": {"x": {"domain": ["1", "2", "3", "4"]}, "y": {"domain": [0, 5]}},
   "axis": {"y": false}, "legend": false, "labels": [{"text": "v", "position": "top"}]}
 ]}
```

Other shapes work the same way: a stacked bar of replicas by version per step, points that
move between clusters, a line whose rows change. Children may also differ in mark type, and G2
then splits or merges marks by `groupKey` (bars breaking into points, for example).

## Parts in order

Give each row an `enterDelay` (ms, with an identity scale) to bring the marks in one after another
when the chart first appears, in the order the text discusses them. The reveal plays once; the
final state must still read on its own.

```chart
{"type": "interval", "height": 176, "title": "Where 120 ms of a request goes",
 "data": [{"stage": "DNS", "ms": 10, "at": 0}, {"stage": "TLS", "ms": 30, "at": 900},
          {"stage": "server", "ms": 60, "at": 1800}, {"stage": "transfer", "ms": 20, "at": 2700}],
 "encode": {"x": "stage", "y": "ms", "color": "stage", "key": "stage",
            "enterDelay": "at", "enterDuration": {"type": "constant", "value": 600}},
 "scale": {"x": {"domain": ["DNS", "TLS", "server", "transfer"]},
           "enterDelay": {"type": "identity"}, "enterDuration": {"type": "identity"}},
 "animate": {"enter": {"type": "growInY"}},
 "legend": false, "labels": [{"text": "ms", "position": "top"}]}
```

`stackEnter` (a transform) staggers stacked groups instead. Entrance types and easing: see
"Components and interaction" in `chart-authoring.md`.

## Paths and faults in a diagram

A map of a network shows where things *could* go. Flowing edges show where they go now, and a
pulse shows the place the text is talking about. Here parcels travel from the depot to the city
through the north hub; the south hub is spare. The arrowheads give the direction of every link,
and the flow singles out the route in use.

```g6
{"height": 240,
 "data": {
  "nodes": [
   {"id": "depot", "style": {"x": 0, "y": 90}},
   {"id": "north", "style": {"x": 200, "y": 0}},
   {"id": "south", "style": {"x": 200, "y": 180}},
   {"id": "city", "style": {"x": 400, "y": 90}}],
  "edges": [
   {"id": "dn", "source": "depot", "target": "north", "style": {"flow": true, "lineWidth": 3, "labelText": "in use"}},
   {"id": "nc", "source": "north", "target": "city", "style": {"flow": true, "lineWidth": 3}},
   {"id": "ds", "source": "depot", "target": "south", "style": {"labelText": "spare"}},
   {"id": "sc", "source": "south", "target": "city"}]},
 "node": {"style": {"labelText": {"expr": "d.id"}, "size": 28}},
 "edge": {"style": {"endArrow": true}}}
```

When the reader asks what happens if the north hub closes, write the same block again with the
same ids and positions and change only what the closure changes: the north hub turns red and
breathes, its two links turn red, dashed and still, and the flow moves to the south links. The
reader watches the route leave the closed hub and take the detour. In a Live Panel, replace the
`md` block's text (`set`); in a file, rewrite the block.

```g6
{"height": 240,
 "data": {
  "nodes": [
   {"id": "depot", "style": {"x": 0, "y": 90}},
   {"id": "north", "style": {"x": 200, "y": 0, "fill": "#dc2626", "breathe": true}},
   {"id": "south", "style": {"x": 200, "y": 180}},
   {"id": "city", "style": {"x": 400, "y": 90}}],
  "edges": [
   {"id": "dn", "source": "depot", "target": "north", "style": {"stroke": "#dc2626", "lineDash": [4, 4], "labelText": "closed"}},
   {"id": "nc", "source": "north", "target": "city", "style": {"stroke": "#dc2626", "lineDash": [4, 4]}},
   {"id": "ds", "source": "depot", "target": "south", "style": {"flow": true, "lineWidth": 3, "labelText": "detour"}},
   {"id": "sc", "source": "south", "target": "city", "style": {"flow": true, "lineWidth": 3}}]},
 "node": {"style": {"labelText": {"expr": "d.id"}, "size": 28}},
 "edge": {"style": {"endArrow": true}}}
```

- Put `flow`, `breathe` and `ripple` on the elements that carry them, in their own `style`, or as
  an expression on a data field (`"flow": {"expr": "d.data.active"}`). A key in `node.style` /
  `edge.style` overrides the same key in an element's own `style` (G6's rule), so a global
  `"flow": true` cannot be switched off for one edge.
- Flow follows the arrow, from `source` to `target`. A negative speed (`"flow": -40`) runs
  against it, for a reply travelling back along a request's edge.
- `ripple` suits something that spreads out from one node: an announcement, a broadcast, a failure
  whose effects are about to propagate. `breathe` suits a node that is active or in trouble.
- In a Mermaid flowchart, name the edges on the path the text follows and animate those
  (`A e1@--> B`, `e1@{ animate: true }`). Rewriting the block moves and fades the elements; its
  layout is computed, so keep the nodes and change the edges' style (`linkStyle`, `-.->`) where
  you can. Sequence diagrams do not animate: their vertical order already shows time.
- Every option and its defaults: `graphs.md` (Animation) and `diagrams.md`.
