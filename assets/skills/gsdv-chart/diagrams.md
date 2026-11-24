# Diagrams: ```mermaid flowcharts and sequence diagrams

gsdv renders a fenced block whose info string is `mermaid` as a figure, in the Markdown preview
(TUI and GUI) and inside Live Panel `md` blocks. Two Mermaid diagram types are supported:
`flowchart` (alias `graph`) and `sequenceDiagram`. Layout and drawing are gsdv's own, so the
output looks like gsdv rather than mermaid.js, but the syntax is Mermaid's.

## When a diagram helps

Charts show amounts; diagrams show structure with a direction or an order:

- architecture and data flow: which component calls which, where a request goes;
- request paths and pipelines: gateway → auth → queue → workers → storage;
- state and decision flows: retries, branches, a state machine;
- protocol handshakes and call sequences: who sends what to whom, in which order, with
  alternatives and loops (`sequenceDiagram`).

They usually read better than an ASCII drawing in a ```text block, and they stay editable. For
a plain ordered checklist a `steps` panel block or a list is enough; for who-talks-to-whom without
a direction, see `relations.md` (`forceGraph`).

## Flowchart

````markdown
```mermaid
flowchart TD
  client([Client]) -->|POST /upload| gw[API gateway]
  gw --> auth{Signed in?}
  auth -->|no| deny[/401/]
  auth -->|yes| q[[Upload queue]]
  subgraph workers [Worker pool]
    q --> resize[Resize]
    q --> scan[Scan]
  end
  resize --> store[(Object store)]
  scan -.->|metadata| store
```
````

- Direction: `TD` / `TB` (top-down), `LR`, `BT`, `RL`. A `subgraph` can set its own
  `direction LR` when no edge crosses its border (mermaid's rule).
- Shapes: `[rect]` `(round)` `([stadium])` `[[subroutine]]` `[(database)]` `((circle))`
  `{decision}` `{{hexagon}}` `[/in-out/]` `>flag]`, and `A@{ shape: doc, label: "…" }`.
- Edges: `-->` arrow, `---` line, `-.->` dotted, `==>` thick, `--o` `--x` `<-->`; labels as
  `-->|text|` or `-- text -->`; chains `A --> B --> C` and `A & B --> C`.
- Styling: `classDef hot fill:#fee2e2,stroke:#dc2626` + `class n hot` or `n:::hot`, `style n …`,
  `linkStyle 0 stroke:#…`. Without styles gsdv uses theme colors that work in light and dark.

## Sequence diagram

````markdown
```mermaid
sequenceDiagram
  autonumber
  actor U as User
  participant B as Browser
  participant S as Auth server
  U->>B: open /login
  B->>+S: POST /session
  alt password ok
    S-->>B: 200 + cookie
    Note right of S: token valid for 1h
  else wrong password
    S--xB: 401
  end
  loop every 5 min
    B-)S: refresh
  end
  S-->>-B: done
```
````

- Participants: `participant`, `actor`, `database`, `queue`, … with `as` aliases.
- Messages: `->>` call, `-->>` reply (dotted), `-x` failure, `-)` async; `+` / `-` after the
  arrow activate / deactivate the target.
- `Note left of A`, `Note right of A`, `Note over A,B`; fragments `alt`/`else`, `opt`, `loop`,
  `par`/`and`, `critical`, `break`, `rect rgb(…)`; `autonumber` numbers the messages.

## Size and readability

- The GUI scales a wide diagram down to fit (text not below 10pt), then scrolls sideways; the
  TUI tries tighter spacing and wrapped labels, then scrolls sideways (click it, then ←/→ or
  drag). Short labels (a few words; `<br>` for a second line) and about 3–12 nodes per diagram
  keep it readable everywhere, including a ~55-column panel.
- `LR` suits chains and pipelines; `TD` suits trees and decision flows. Several small diagrams
  usually read better than one big one.
- Diagrams work inside `:::: row` / `::: col` layouts (see `layout.md`), e.g. a diagram next to a
  bullet list of notes.

## Checking

The same checker as for charts reports Mermaid errors (with line:column and a hint) and warnings
for syntax gsdv ignores (`click`, `%%{init}%%` themes, icons):

```sh
"${GSDV_BIN:-$HOME/.gsdv/hooks/gsdv}" chart-check --strict --render notes.md
```

In the preview, a block that fails to parse shows an inline error box with the same message;
warnings only appear in the checker. Other Mermaid types (`classDiagram`, `stateDiagram`, `pie`,
`gantt`, …) are not rendered and show that error box.
