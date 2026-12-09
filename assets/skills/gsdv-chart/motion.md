# Motion: showing a change as it happens

A chart in gsdv can move from one state to another, in the Markdown preview and in Live Panels,
in the GUI and in the TUI (the terminal moves in cells at its frame rate). Motion keeps each mark's
identity across states, so the reader sees *which* thing grew, shrank, moved, appeared or vanished
instead of matching labels between two pictures. That is worth something when each state holds
several marks and the reader must follow which one went where: items trading places, a load
spreading over servers, pods switching version one by one. When the change is in one or two
numbers, there is nothing to follow. Their sequence drawn on an axis lets the reader see every
state at once, while an animation shows them one at a time.

| What the reader is trying to see | Mechanism |
|---|---|
| how one situation turns into another: traffic shifting after a node fails, ranks reordering, a distribution after a policy change | **update morph**: the same chart receives new rows; marks are matched by `encode.key` |
| a process running through several states: an array being sorted, replicas moving from v1 to v2, tasks moving between queues | **`timingKeyframe`**: one child view per state, played in order |
| the order in which parts come into play: the stages a request passes, the terms that add up to a total | **staggered entrance**: a per-row `enterDelay` |

## When motion gets in the way

- One quantity, or two, changing over steps or time (a window size, a balance, a temperature)
  reads better as a line or step chart, with the events labeled on the x axis. The reader then
  compares every state at once. Animating a lone bar or the points of that line shows one moment at
  a time and leaves nothing to compare against.
- A Live Panel chart already has a short default entrance. A longer or fancier entrance makes
  the reader wait and tells them nothing new. `"animate": false` keeps a chart completely still.
- A loop that never stops competes with the text beside it. Loop a cyclic process, or a short
  sequence that is meant to be watched more than once, and give each state time to be read.
- A reader who needs exact before-and-after values needs both states visible at once: side by
  side, or as two series on shared axes. Motion can accompany that view, not replace it.
- A transition plays when it happens, and a finite sequence stops on its last state. A reader who
  arrives later sees only that state, so it has to answer the question by itself, and the text must
  say what changed. When the lesson lives in an intermediate state, loop the sequence or show
  that state in a still figure.

## Making a change legible

- **Identity.** Use `encode.key` to name each entity with the same field in every state. A mark
  whose key reappears moves; a new key enters, a missing key leaves.
- **Fixed scales.** Cover every state in `scale.y.domain` (and in `scale.x.domain` for categories).
  Otherwise the axis rescales and unchanged values appear to move. Fix the category order the
  same way, unless reordering is what the reader should notice.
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
later, keep it in its own block.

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
