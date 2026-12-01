# G6 examples → option JSON

Turns AntV G6 v5 examples into JSON option files for the Rust `g6` front-end: the options object each
example passes to `new Graph(options)`, as it is when the graph is first rendered. Two corpora:

- **site**: every `packages/site/examples/**/demo/*.{js,ts}` (179 files);
- **tests**: G6's own SVG snapshots (`packages/g6/__tests__/snapshots/**/*.svg`, 537 files) that are taken
  on a graph still in its initial state, so options + SVG form an acceptance pair (rasterise the SVG
  with resvg on the Rust side).

Nothing generated goes into git. `regen.sh` writes to `~/.cache/gsdv-work/g6` (`GSDV_G6_WORK` overrides;
macOS cleans `/tmp`, do not use it). G6 is pinned at commit `deb6698f64fad527071a21bf4b51fd4ba40a243a`
(`@antv/g6` 5.1.1, MIT) and the npm package `@antv/g6@5.1.1` supplies the runtime. Steps with existing
output are skipped, `--force <step>` redoes a step and everything after it, `--help` lists the steps:

```sh
crates/g6/tools/g6-examples/regen.sh                  # fill in missing steps
crates/g6/tools/g6-examples/regen.sh --force resolve  # after changing the conversion: resolve + inventory
```

| Step | Does | Output (under `~/.cache/gsdv-work/g6/`) |
|---|---|---|
| `clone` | shallow fetch of the pinned commit | `G6/` |
| `deps` | `npm install` of `@antv/g6@5.1.1`, `esbuild`, `acorn` (~95 MB) | `harness/node_modules/` |
| `site` | `run.mjs site`: capture every site demo | `harness/site-raw/<id>.json` (+ `.err`) |
| `tests` | `run.mjs tests`: run every `__tests__/{unit,bugs}/**/*.spec.ts` | `harness/tests-raw/<spec>.json` |
| `resolve` | `resolve.mjs`: callbacks → expressions, snapshot mapping | `site/`, `site-unsupported.json`, `tests/`, `tests/index.tsv` |
| `inventory` | `inventory.mjs`: feature counts over both corpora | `inventory.txt` |

Node runs only here, for capture; the Rust side reads the JSON. Downloads made by demos
(`fetch('https://assets.antv.antgroup.com/…')`) are cached in `harness/data/` (file = sha1 of the URL,
`.url` next to it), so reruns are offline.

## Outputs

- `site/<category>-<section>-<basename>.json`, e.g. `layout-grid-basic.json`: the options of the first
  rendered Graph. Failures (build error, no graph rendered) are listed in `site-unsupported.json`
  (`failed: [{id, reason, detail}]`), together with every callback kept as `__fn`
  (`callbacks: [{id, path, reason}]`).
- `tests/<snapshot path without .svg>.json`, e.g. `tests/layouts/grid/sortby-default.json`, only for
  snapshots with status `initial`. Tests run on a 500×500 canvas (`utils/create.ts`), so these always
  have `width: 500, height: 500`, plus the context the harness spreads in (`animation: false`,
  `theme: 'light'`, and whatever the spec passes to `createDemoGraph`).
- `tests/index.tsv`: one row per SVG snapshot, columns `name` (path without `.svg`), `svg` (absolute
  path), `demo` (`demos/<file>.ts#<export>`, or `inline:<spec>` for graphs a spec builds itself with
  `createGraph` / `new Graph`), `status`, `reason`:
  - `initial`: taken before any mutating graph call; the JSON reproduces it;
  - `mutated`: taken after `setLayout` / `updateData` / `setElementState` / `emit` / `zoomTo` /
    `dispatchCanvasEvent` / any non-getter call (the reason names them), or an animation frame;
  - `failed`: the spec never reached the snapshot (error, or not rendered yet);
  - `no-demo`: no spec produces this name (stale snapshot), or the snapshot subject is not a Graph.
- `inventory.txt`: per feature, how many option files use it (site / tests split): node / edge / combo
  types (from `node.type` and from `data.nodes[].type`), layout types and the layout options seen,
  behaviors, plugins, transforms, palettes, themes, style keys, states, root keys, registered custom
  extensions, `__calls` methods, and the callback totals.

## JSON conventions

The options are G6's own option shapes, JSON-serialised; `container` is dropped. Extra markers:

| Marker | Where | Meaning |
|---|---|---|
| `{"expr": "<expression>"}` | any value that was a JS callback | termchart expression (`crates/termchart/src/expr.rs`); `d` is the datum G6 passes (node / edge / combo object: `d.id`, `d.data.cluster`, `d.style.x`), `i` the second parameter if any |
| `{"__fn": "<js source>"}` | callback values | not expressible: comparators (`sortBy: (a, b) => …`), `this`, statements with side effects, closures over unknown objects, async |
| `"__registered": ["node:custom", …]` | root | `register(ExtensionCategory.X, name, …)` calls (`<category>:<name>`); the implementation is JS. In tests only the names the options mention are kept (a spec bundle evaluates all demos) |
| `"__calls": [{"method", "args"}]` | root, site only | every non-getter method call on the graph after construction, in order, `render` / `draw` included as ordering marks (calls before the first `render` matter; later ones are interactions / timers). Args are serialised best-effort with callbacks converted the same way. At most 300 calls, `__callsDropped` counts the rest |
| `"__render": "draw"` | root | first rendered with `graph.draw()` instead of `render()`: G6 draws without running the layout (and without `autoFit`) |
| `"__graphs": N` | root | the page built N graphs; the file holds the first one rendered |
| `{"__obj": "Ctor", …fields}` | values | class instance (constructor name + own enumerable fields) |
| `{"__class": "Name"}` | values | a class reference (e.g. a custom layout class) |
| `{"__graph": true}`, `{"__map": […]}`, `{"__set": […]}`, `{"__regex": …}` | values | graph reference, Map / Set / RegExp |

Callbacks returning a whole style (`style: (d) => ({fill: …, size: …})`) are split into one `{expr}` per
key, which G6 treats identically (`computeElementCallbackStyle`).

## How capture works

- `run.mjs` bundles each example with esbuild. `@antv/g6` (and the tests' `@/src`) resolves to a virtual
  module: `export * from` the real `@antv/g6@5.1.1` ESM build, with `Graph` and `register` replaced by
  `mocks/g6.js`. Real utilities (`treeToGraphData`, `idOf`, base classes for `extends`) therefore behave
  exactly as in G6, so data built before construction is captured as G6 would see it.
- `mocks/g6.js` records instead of rendering: the first `render()` (or `draw()`) serialises the options
  and writes the capture; every other method call is recorded; getters (`get*`/`has*`/`is*`) answer
  from the captured data where it matters (`getNodeData`, `getData`, `getSize` …) and return inert
  stubs otherwise. `graph.on('afterrender' | 'afterlayout' | …)` handlers fire after `render` / `draw` /
  `layout`. Calls made through derived objects (`graph.getCanvas().…`, `graph.context.…`) count as
  mutations unless they are getters.
- Renderers, UI frameworks and anything that does not resolve (`@antv/g-canvas`, `g-svg`, `g6-extension-3d`,
  `react`, `antd`, `@antv/g2`, `lil-gui` …) are stub modules whose named exports are read from the
  importing file. `/demo-runtime.ts` (site) and `@@/utils` (tests) are replaced by `mocks/demo-runtime.js`
  and `mocks/test-utils.js` (same graph construction as the originals, no canvas).
- Tests: `mocks/jest.js` is a small jest runtime (describe / it / each / hooks / `jest.fn` / `spyOn`, no-op
  assertions). `expect(graph).toMatchSnapshot(__filename, name)` records the graph and how many calls /
  mutations it had at that moment; the snapshot name follows `__tests__/utils/dir.ts`. Running the spec
  (instead of scanning its source) handles `beforeEach`, loops, `it.each` and inline graphs.
- `setup.mjs`: minimal DOM, disk-cached `fetch`, fixed-seed `Math.random` (mulberry32), `TZ=UTC`, and an
  exit timer (site demos 4 s, specs 60 s; tests time out individually after 3 s).
- Closures: callbacks referencing variables (`(d) => colors[d.data.cluster]`) carry `__env` in the raw
  capture. The bundle gets a module-scope `eval` banner, and before each statement that renders inside a
  function `run.mjs` injects an accessor over the local names in scope, the technique of
  `crates/termchart/tools/g2-examples`.

## How callbacks are converted

`resolve.mjs` hands every `{__fn, __env}` to termchart's `convert.mjs` (copied from
`crates/termchart/tools/g2-examples` into `harness/` by `regen.sh`, together with `jsfree.mjs`): acorn
parse, symbolic evaluation of the body (const bindings, `if`/`switch` → ternary, template literals →
concatenation, closure constants inlined, helper functions expanded, `Math.*`, string methods, regex →
`replaceRegex` …). Parameter 1 becomes `d`, parameter 2 `i`. Kept as `__fn` instead:

- two-parameter functions under a key matching `sort` / `compar` (comparators);
- async functions, native functions, results that use a third (data-array) parameter;
- anything `convert.mjs` rejects (`this`, side-effect statements, unresolved free variables, objects with
  spread …); the reason is in `site-unsupported.json` / `harness/tests-callbacks.json`.

The expression is semantic, not textual: `(d) => d.id === 'a' ? 'red' : 'blue'` becomes
`(d.id == 'a') ? 'red' : 'blue'`.

## Known gaps

- Only `.js` / `.ts` site demos: the 3 `.jsx` demos (React nodes) are not captured, and React-rendered
  nodes inside `.js` demos are stubs (the options still list them). A demo that builds its graph inside
  a React component (`scene-case-default-performance-diagnosis-flowchart`) captures nothing.
- Site demos without `width` / `height` get none: G6 would use the browser container size. DOM elements
  report 640×480 (`clientWidth`, `scrollWidth` …), so data computed from the container size uses that.
- Event / panel driven code (`graph.on(NodeEvent.CLICK, …)`, `addPanel` controls) never runs, so site
  `__calls` are rare: only calls made directly, from timers, or from lifecycle handlers are seen.
- Loop variables and other names not in scope at the render statement (`for (let i …) layouts.push({
  nodeFilter: (n) => … i …})`) cannot be inlined: such callbacks stay `__fn`.
- Callbacks receiving something other than a datum (`getContent(event, items)`, `onClick(value)`,
  layout `getWidth(node)` etc.) are converted with the same `d` / `i` naming when possible; whether such
  an option is a datum callback is for the Rust side to know.
- `__calls` args are serialised at call time; objects mutated later by the demo are not tracked.
- The mutation check is conservative: any non-getter call before a snapshot marks it `mutated`, even
  when it does not change the picture (e.g. `fitView` on an already fitted graph). Calls hidden inside
  G6 internals reached without the graph object are not seen.
- Custom extensions (`__registered`) are names only; demos relying on them render differently without
  a Rust implementation.
