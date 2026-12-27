# Drawing freely with ```svg

A ```` ```svg ```` fence is a blank drawing board: write any picture as one whole SVG document. Use it when
none of the other figures can say it: a screen of an app, a floor plan, a device, a memory layout, a
cross-section, a comic, a scene that changes step by step. Relations stay `g6`, values stay `chart`,
steps and messages stay `mermaid`: they lay themselves out and can be explored.

The desktop and the web page draw it. A terminal shows only the line `[View in the GUI]`, so where the
panel is a `(terminal)` one use the other figures, and in a repository document let the text say it too.

````markdown
```svg
<svg viewBox="0 0 640 200" font-family="sans-serif" fill="currentColor">
  <path d="M40 140H600" stroke="currentColor" opacity=".4"/>
  <g id="request" transform="translate(40 60)">
    <title>One request, 12 ms so far</title>
    <rect width="120" height="56" rx="8" fill="#2563eb"/>
    <text x="60" y="34" text-anchor="middle" fill="#fff">request</text>
  </g>
  <a href="docs/queue.md"><text id="queue" x="500" y="170">queue</text></a>
</svg>
```
````

## Rules

- `viewBox` gives the size: one unit is one px of the panel when there is room (a wider drawing is made
  smaller to fit). 640 to 900 units wide with text of 14 or more reads well. Leave a margin inside.
- Lines do not wrap: one `<tspan x="…" dy="1.4em">` for each line, and leave room for wide letters. No
  `<foreignObject>`, no HTML.
- Nothing moves or runs by itself: no `<animate>`, CSS animation, `:hover`, `@media` or script.
- Movement comes from the next version. Give each part that will change an `id` and put it in place with
  `transform`; then send the whole drawing again in the same place of the panel or document. The same
  `id` goes to its new place, size and turn, another drawing under it is crossfaded, new ones fade in,
  missing ones fade out. Keep the `viewBox` and the order.
- `<title>` in an element shows on hover. `<a href="…">` opens like a link in the text: a workspace path,
  `panel:<uuid>` or a web address (on the web page only the last).
- `currentColor` anywhere makes the drawing stand on the page in its theme: it is the text colour, and
  also the colour of whatever names none. Choose other colours that read on light and dark. Without
  `currentColor`, or with a `color` on the root, the drawing lies on white paper.
- Pictures: `<image href="…">` with a workspace file or a `data:` URI, never a web address.
- `<use>`, `<symbol>`, markers, gradients, patterns, masks, filters, `<style>` with classes and variables
  all work. Avoid `:nth-child` and `transform-box`.
- A file: ```` ```svg file=docs/plan.svg ````, relative to the document (in a panel, to the workspace).

Check it with `chart-check --strict file.md` (or a `.svg` file): errors name the line, warnings say what
will not be drawn. A panel event carries at most 64 KB; put a larger drawing in a file.
