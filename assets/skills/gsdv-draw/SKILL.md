---
name: gsdv-draw
description: "Use only within gsdv. Draw any picture for the user, shown in a Live Panel (gsdv-panel) on its own or together with charts, tables and text: whenever they ask you to draw or sketch something (画、画一下、画个图、示意图、步骤图、流程插画、漫画、界面草图、户型图), or a thing is easier to show than to say: how something is made step by step, a scene, a device, a screen, a floor plan, a cross-section, a comic. You write it as SVG; text in it is sharp and in any language, you can change any part later, and its parts move to their new places. Prefer it to generated bitmap images unless the user wants a photo-like picture or an image file."
---

# Drawing

A ```` ```svg ```` fence is a blank drawing board: one whole SVG document, drawn on the desktop and on the
web page. Draw the thing itself, not boxes with its name in them: a pot is a pot, rice is grains, heat is
flames.

Other figures serve better where they fit, because they lay themselves out and can be explored: who
depends on whom, values on axes, messages in order. Those are in the gsdv-chart skill.

## Where it goes

A drawing is one piece of a Live Panel, like a chart, a table or a passage. The panel is the page: opening
it, arranging it and changing it is the gsdv-panel skill, and it holds all of these together. Ask what the
reader needs for this answer and put it on one page: how crispy rice is made is a drawing of the steps, and
beside or below it perhaps a chart of oil temperature and a table of amounts. When the conversation already
has a panel on the subject, the drawing goes into that one. A request for just a picture gets just the
picture.

In a panel the fence sits in an `md` block, so it can share a `row` with a chart. A Markdown file holds
everything one under another, and is the easiest to correct, because the panel follows the file:

`````sh
cat > "$TMPDIR/rice.md" <<'MD'
```svg
<svg viewBox="0 0 720 260" font-family="sans-serif" fill="currentColor">
  <g id="press" transform="translate(40 50)">
    <title>About 5 mm thick</title>
    <ellipse cx="90" cy="120" rx="86" ry="20" fill="#475569"/>
    <ellipse cx="90" cy="112" rx="70" ry="14" fill="#fef3c7" stroke="#d6a645"/>
    <path d="M90 10v70m-12-14 12 14 12-14" fill="none" stroke="#2563eb" stroke-width="4"/>
    <text x="90" y="176" text-anchor="middle" font-size="17" font-weight="600">1 Press it flat</text>
  </g>
  <path d="M250 150h60m-12-9 12 9-12 9" fill="none" stroke="currentColor" stroke-width="3" opacity=".5"/>
</svg>
```

Medium heat is enough: above 180 °C it browns before it is dry.

```chart
{"type": "line", "height": 200, "title": "Minutes until golden",
 "data": [{"oil °C": 140, "minutes": 9}, {"oil °C": 160, "minutes": 6}, {"oil °C": 180, "minutes": 3}],
 "encode": {"x": "oil °C", "y": "minutes"}}
```
MD
"${GSDV_BIN:-gsdv}" panel open --id rice --title "Crispy rice" --layout right --md-file "$TMPDIR/rice.md"
`````

`(terminal)` in the visible size that `panel` prints means that only the line `[View in the GUI]` shows for
a drawing there, so use the other figures or say it in words. A repository document is read in both, so its
text has to say it too.

## Make it good

- Decide what the reader should recognise at a glance, and give that the room. Several steps are several
  scenes of the same size, left to right and then down, with a number, a short caption and an arrow.
- One thing keeps its shape, colour and size from scene to scene, so what changed stands out.
- Build things from a few plain shapes with an outline a little darker than the fill; a shadow, a
  highlight or steam goes a long way. A handful of colours, one of them for what matters.
- Text of 14 or more, captions under the picture, nothing over an edge or over another text. Chinese
  letters are as wide as the font is high: count them before you place a label.
- Look at it once as the reader would: does each scene say its step without the caption?

## Rules

- `viewBox` gives the size: one unit is one px of the panel when there is room (a wider drawing is made
  smaller to fit). 640 to 900 units wide reads well. Leave a margin inside.
- Lines do not wrap: one `<tspan x="…" dy="1.4em">` for each line. No `<foreignObject>`, no HTML.
- Nothing moves or runs by itself: no `<animate>`, CSS animation, `:hover`, `@media` or script.
- Movement comes from the next version. Give each part that will change an `id` and put it in place with
  `transform`; then write the whole drawing again in the same place. The same `id` goes to its new place,
  size and turn, another drawing under it is crossfaded, new ones fade in, missing ones fade out. Keep the
  `viewBox` and the order.
- `<title>` in an element shows on hover. `<a href="…">` opens like a link in the text: a workspace path,
  `panel:<uuid>` or a web address (on the web page only the last).
- `currentColor` anywhere makes the drawing stand on the page in its theme: it is the text colour, and
  also the colour of whatever names none. Choose other colours that read on light and dark. Without
  `currentColor`, or with a `color` on the root, the drawing lies on white paper.
- Pictures: `<image href="…">` with a workspace file or a `data:` URI, never a web address.
- `<use>`, `<symbol>`, markers, gradients, patterns, masks, filters, `<style>` with classes and variables
  all work. Avoid `:nth-child` and `transform-box`.
- A file: ```` ```svg file=docs/plan.svg ````, relative to the document (in a panel, to the workspace). A
  panel event carries at most 64 KB; a `--md-file` has no such limit.

Check it with `"${GSDV_BIN:-gsdv}" chart-check --strict file.md` (or a `.svg` file): errors name the line,
warnings say what will not be drawn.
