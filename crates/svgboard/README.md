# svgboard

A blank board an LLM draws anything on. The language is SVG, the whole document each time. The desktop and
the web page show the same reading of it: the desktop draws `Scene::raster`, the page puts
`Scene::to_svg` into its DOM.

```rust
let scene = svgboard::Scene::parse(source, &svgboard::Options::default())?; // Err: line and reason
scene.notes;                         // what will not show, for the agent that wrote it
scene.layers;                        // elements with an `id`, and what lies between them
scene.raster(index, scale)?;         // premultiplied RGBA of one layer and where it goes
svgboard::diff(&old, &scene).steps;  // keep, move, vanish + appear, enter, exit
step.at(0.3);                        // transform and opacity at that moment
scene.hit(x, y);                     // <title> and <a href> under a point
scene.to_svg("b7-");                 // the normalized document for a browser
```

`load_fonts()` once at the start keeps the first board from waiting for the system's fonts. Parse, diff,
raster and `to_svg` belong on a background thread; `Step::at` and `hit` are cheap.

## The baseline

The same picture on the desktop and in the browser (checked with `examples/baseline.rs`: under 0.1 % of
the pixels differ at 2x, up to 0.5 % at the edges of clips and emoji):

- shapes and paths, strokes with dashes, caps and joins; fills, `evenodd`, `paint-order`
- linear and radial gradients, patterns, `clipPath`, `mask`, opacity of elements and groups
- `transform` as an attribute or in CSS, `transform-origin` in units, nested `<svg>` with `viewBox`
- markers, `<use>`, `<symbol>`, pictures as data or from the workspace
- filters: blur, drop shadow, offset, merge, colour and component changes, also CSS `blur()` and
  `drop-shadow()`; `mix-blend-mode` (the board is then one layer and does not move in parts)
- text in every installed font, Chinese and emoji within one line, bold, `text-anchor`,
  `letter-spacing`, `<tspan>`, `<textPath>`; it is drawn as outlines on both sides
- style sheets with classes, ids, `>`, `:first-child` and variables; `currentColor` is the page's
  text colour, and in a board that uses it also the colour of what names none; a root with a `color` of its own
  is drawn for paper like a board without `currentColor`

What an author sees different from a browser on the source itself:

- `dominant-baseline="hanging"` and `middle` land 1–3 px off at 16 px text; `dy=".35em"` does not
- no lines wrap: one `<tspan x dy>` for each line; no `<foreignObject>`
- nothing runs: no scripts, handlers, `<animate>`, CSS animation, `:hover`, `@media`. Movement comes from
  the next document with the same `id`s
- no `transform-box: fill-box` (write `rotate(45 110 50)`), no percentages in a CSS `translate()`, no
  `:nth-child`; `+` and `~` in selectors miss elements that have an `id`
- text without a font is sans, not serif

Limits: 4 MB of source, 20 000 elements with `<use>` expanded, 128 levels, 16 384 units a side, 1 000
layers (more ids: only the outer ones count, then none), 16 million pixels a raster.

## Checks

```sh
cargo run -p svgboard --example gallery  -- OUT_DIR [SCALE] [FILE.svg …]   # PNGs to look at
cargo run -p svgboard --example baseline -- CHROMIUM OUT_DIR               # ours beside a browser
cargo run -p svgboard --release --example speed
```
