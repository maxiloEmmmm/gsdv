# Report layout (rows and columns in Markdown)

gsdv's Markdown preview can place blocks side by side with fenced divs. A row is `:::: row` …
`::::`, and each column inside it is `::: col` … `:::`, or `::: col 2` for a column twice as wide.
`::: box Title` draws a titled card. Use more colons on the outer fence. This helps when two charts
should be compared, or when a chart needs a short explanation beside it. A single chart or a long
narrative reads better as normal flow. Narrow panes stack the columns automatically, and other
renderers show the `:::` lines as text. Details: "Report layout" in `chart-authoring.md`.

In a Live Panel, use `row` / `col` blocks instead (see `../gsdv-panel/blocks.md`).
