# Spec and data files

Specs and rows can also live in files next to the Markdown (paths relative to the file that names
them, inside the workspace; local files only, no URLs):

````markdown
```chart file=charts/latency.json
```
````

- The block body may be empty or hold a JSON object merged over the file's spec (objects merge,
  arrays replace), e.g. `{"title": "p95 only", "height": 192}` to reuse one spec.
- `.json`, or `.json5` / `.js` with one plain object literal (`export default {…}`; comments,
  unquoted keys, trailing commas; no functions: callbacks stay expression strings).
- Rows from a file: `"data": {"type": "fetch", "value": "data/latency.csv"}` (`format` csv / json
  from the extension; csv `delimiter`, `autoType`; `transform` runs on the loaded rows).
- The preview reloads the chart when a referenced file changed (checked after your file-write tool
  saves, at your turn end, and when the user returns to gsdv); errors (missing file, bad JSON,
  path outside the workspace) show in the block. Live Panel charts stay inline.

This tends to pay off with many charts in one document, large or script-generated data, or one
spec reused with small changes; short specs read fine inline. Details: "Spec and data files" in
`chart-authoring.md`.

## Mermaid sources

```` ```mermaid file=diagrams/flow.mmd ```` works the same way (same path rules, 2 MiB, live
reload, checked by `chart-check`), except that the block body must be empty: a text diagram can't
be merged like a JSON spec. Live Panel `md` blocks take mermaid inline only. See `diagrams.md`.
