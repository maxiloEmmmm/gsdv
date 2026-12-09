# Report layout (rows and columns in Markdown)

gsdv's Markdown preview can place blocks side by side with fenced divs. A row is `:::: row` …
`::::`, and each column inside it is `::: col` … `:::`, or `::: col 2` for a column twice as wide.
`::: box Title` draws a titled card. Use more colons on the outer fence. Pair two figures for a comparison, or place a passage beside the figure it interprets.
Close the row to resume full-width text or give the next figure a row of its own. Narrow panes stack the columns automatically, and other
renderers show the `:::` lines as text. Details: "Report layout" in `chart-authoring.md`.

In a Live Panel, use `row` / `col` blocks instead (see `../gsdv-panel/blocks.md`).
