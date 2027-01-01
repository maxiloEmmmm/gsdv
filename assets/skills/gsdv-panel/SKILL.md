---
name: gsdv-panel
description: "Use only within gsdv. Whenever you would show the user something visual in chat (an ASCII sketch, a screen or UI layout, a structure, dependency, flow or impact diagram, an aligned comparison table, key numbers), put it in a Live Panel beside the chat instead. Covers composing Markdown, charts (gsdv-chart), drawings (gsdv-draw), tables and stats together on one canvas that scrolls both ways, updating it over several commands, and gsdv watch for command progress and logs."
---

## When a panel helps

In gsdv a panel is where visual material goes. Anything you would otherwise draw in the chat with
text characters reads better as native content beside it: a G6 graph for what depends on what or
what a change touches, a Mermaid flowchart or sequence diagram for steps and messages, a G2 chart
for numbers, a drawing for what a thing looks like, a table for exact values, and the panel's own
rows and columns (one labeled block per region) for where things sit on a screen. One panel holds
any mix of them: what answers one question belongs on one page, not in a panel for each kind. The
user reads the panel and the chat side by side, so whatever is in the panel stays out of the chat:
no second drawing, no restated list. The reply says in a sentence what the panel shows, plus
anything the user has to answer or decide. Teaching a subject in depth is the gsdv-ELI5 skill;
writing each figure is gsdv-chart, drawing a picture of something is gsdv-draw.

In the terminal a Markdown link prints its target after the text. To cite a source location, write
`path:line` as inline code instead of linking to an absolute path.

## Terminal or desktop

gsdv runs in a terminal and as a desktop window. The visible size every command prints ends with the
one that shows the panel: `(terminal)` or `(desktop)`. Figures, tables and text read well in both.
The desktop can also show:

- formulas, `$…$` in a line and `$$…$$` on their own, when the argument is mathematics;
- ```` ```svg ````, a blank drawing board for whatever the other figures cannot show: a screen, a floor
  plan, a device, a scene. Send the drawing again and its named parts move to their new places
  (`../gsdv-draw/SKILL.md`);
- ```` ```tikz ````, for a drawing whose positions carry the meaning: geometry, a construction with
  exact coordinates, a commutative diagram;
- ```` ```typst ````, for a passage that needs typesetting Markdown lacks: an aligned derivation, a
  formal table with merged cells. One self-contained document per block, no packages or files;
- `image`, for a screenshot or photo as evidence, with its text readable;
- finer charts: many marks, small labels, several side by side.

In the terminal a formula, `svg`, `tikz` or `typst` block is only a placeholder and a picture is coarse colour
blocks. There, show evidence as figures, tables and text, never as a screenshot. A document in a
repository is read in both, so what it says must be complete without these blocks.

## The canvas

A panel body is a canvas that extends in both directions. It scrolls down as far as the content
goes, and sideways when blocks are wider than the visible area (Shift+wheel or a horizontal wheel or
trackpad; arrow keys in a modal). Blocks without a `width` take the visible width but never less
than their content needs: a code block or log its longest line (up to 120 columns), a chart its spec
`width` (320 px without one), a diagram 320 px, a passage or table 320 px or its own width if
smaller (longer text wraps, also in the cells). A `row` needs the sum of its children. What does not fit stays at full size beyond the
right edge instead of being squeezed. Any block, including a `row` or a child of a row, can declare
`"width"` in px when its content needs a definite size; a declared width is kept as written.

Sizes use the chart unit: 8 px is one terminal column and 16 px one terminal row (a chart
`height: 320` is 20 rows); in the GUI 1 px is one point across. Every `gsdv panel` command inside
gsdv prints the target panel's visible size on stdout, for example `panel bgp viewport: 560x720 px (desktop)`.
`gsdv panel viewport --id ID` asks without changing anything, also before the panel exists.

The visible size describes one screen of a larger page. Use it as a guide where it matters: how
many figures fit side by side at a readable size, how large one figure must be for its labels to stay
legible. The whole document does not need to fit, and an individual figure or table can be wider
than the screen when the reader benefits from seeing it at full size.

## Composition

Compose around what the reader should see together. Two figures that answer the same question
can share a row. A passage can sit beside the figure it explains. The next paragraph or figure can
span the panel. Use `row` for side-by-side blocks, `col` for a vertical group inside a row, and
ordinary top-level blocks for full-width sections. In a row, children with a `width` keep it and the
others share the remaining width by `weights`, none narrower than its content needs. Put reasoning and calculations in wrapping Markdown
beside or below the figures; use tables for short labels and values.

## Building a document over several commands

One event carries at most 64 KB, and a long document reads best when it arrives in order. Open the
panel with a `layout` event, then extend it:

- `insert` with no anchor appends a block at the end; `after` / `before` / `parent` place it next to
  or inside an existing block.
- `set` revises one block in place (shallow merge; `"width": null` returns it to sizing by its content).
  New rows for a chart, or a replaced `md` text whose ```` ```chart ```` keeps its specification,
  move the drawn marks to their new values instead of redrawing them. A ```` ```g6 ```` or
  ```` ```mermaid ```` diagram in replaced `md` text does the same with its nodes and edges, matched
  by id. The reader then watches the change itself, which suits a follow-up such as "what if this
  node fails?". The earlier state is
  gone afterwards: when the reader will need both, give the new state its own block.
- `remove` drops a block.
- A new `layout` on the same panel id replaces the whole block list; blocks that keep their id keep
  their streamed rows and log lines.

For panel composition see `explain.md`. For the specification of an individual chart or diagram,
see `../gsdv-chart/SKILL.md`. For live output from a command, see `watch.md`.

## Core commands

Call gsdv as `"${GSDV_BIN:-gsdv}"`: `$GSDV_BIN` is set in terminals gsdv starts and survives login
shells that rebuild `PATH` (a bare `gsdv` may then be missing or an old install).

```sh
"${GSDV_BIN:-gsdv}" panel viewport --id ID                 # visible size of the panel (or of a new one)
"${GSDV_BIN:-gsdv}" panel send --id ID - <<'JSON'        # open / replace a panel: one `layout` event
{"op":"layout","title":"…","layout":"right","blocks":[ …blocks… ]}
JSON
"${GSDV_BIN:-gsdv}" panel send --id ID - <<'JSON'        # append a section at the end
{"op":"insert","block":{"id":"s2","type":"md","text":"## …"}}
JSON
"${GSDV_BIN:-gsdv}" panel set --id ID --block B --md "…"  # update one block as the chat moves on
"${GSDV_BIN:-gsdv}" watch --panel --delay 1000 -- cargo test   # run a command with a progress panel
```

Minimal example, a passage beside a wider figure:

```sh
"${GSDV_BIN:-gsdv}" panel send --id hello - <<'JSON'
{"op":"layout","title":"Cache hit rate","layout":"right","blocks":[
 {"type":"row","children":[
  {"id":"before","type":"stat","label":"before","value":"12%"},
  {"id":"after","type":"stat","label":"after","value":"91%","delta":"+79 pt","tone":"good"}]},
 {"type":"row","children":[
  {"id":"why","type":"md","width":320,"text":"Filling **both** levels on a miss means the next read stops at L1."},
  {"id":"how","type":"steps","items":[{"text":"check L1","state":"done"},{"text":"fall back to L2","state":"done"},{"text":"fetch origin, fill both"}]}]}]}
JSON
```

`gsdv panel` reports what gsdv rejected: exit 1 with `error:` / `hint:` lines on stderr (e.g. an
unknown `--id` or `--block`; `set` / `append` never create a panel, `open` / `layout` do), exit 2
for usage errors. Outside gsdv both commands are safe: `panel` exits 0 and prints nothing, `watch`
just runs the command.

## A panel a document refers to

Open panels are kept by gsdv itself and come back after a restart; closing one deletes it. Only when
the user asks for a document to refer to a panel, keep it for good:

```sh
"${GSDV_BIN:-gsdv}" panel save --id ID --repo REPO      # prints the reference, e.g. panel:0b8e6f0e-3c55-4f0a-9d53-0d6a1c0f7a11
```

gsdv writes it to `gsdv-spec/.panels/<uuid>.json` of that repository (on the spec branch while NMK
runs); never write there yourself. Saving and referring are one job: right after the save, put the
printed reference into the document this conversation is about, e.g. `1. panel:0b8e… — architecture`
in its References, cited as `[1]` in the text where it helps. A bare "save" / 「存一下」 about a panel in a
document's conversation (an N) means both. When no document is in question, ask which one instead of
saving. The user clicks the reference to open the panel over the ones shown, an agent reads the JSON
file.
It is the panel as it was then. When the user asks to update it, change the panel and save it again
with `--uuid UUID`; the document stays as it is.

## References (read what you need)

- `explain.md` — explanation and presentation layouts; a verified multi-block example (row with
  md + chart, stat cards, steps, table), plan files, result reports.
- `blocks.md` — all `gsdv panel` subcommands, event ops (`layout`, `set`, `append`, `insert`,
  `remove`, `status`, `close`) and every block type with its fields.
- `watch.md` — `gsdv watch` options, marker lines (`::gsdv {json}`), the side-channel fd, bash and
  Python templates.
- `troubleshooting.md` — `gsdv` not found / old build, nothing shows up, stdin errors, invalid
  events, size limits.
- Charts inside panels: the gsdv-chart skill (`../gsdv-chart/SKILL.md`); pictures: gsdv-draw
  (`../gsdv-draw/SKILL.md`).
