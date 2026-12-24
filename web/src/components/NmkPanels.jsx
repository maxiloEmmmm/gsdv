import NmkFigure from "./NmkFigure.jsx";
import { renderSessionMarkdown } from "../sessionMarkdown";

/**
 * What a figure is drawn from; an image file is fetched through the agent whose panel shows it.
 *
 * Example: { kind: "image", source: "/w/a.png" } of n1 -> "/api/nmk/agent/panel/image?…&path=%2Fw%2Fa.png".
 */
function figureSource(block, agent) {
  if (block.kind !== "image" || !block.source) {
    return block.source;
  }
  return `/api/nmk/agent/panel/image?${new URLSearchParams({ ...agent, path: block.source })}`;
}

/**
 * Renders one panel block as the server sent it; `agent` is {workspace_id, agent}.
 *
 * Example: { type: "figure", kind: "chart", source: "{…}" } -> the chart.
 */
function renderBlock(block, index, agent) {
  if (block.type === "md") {
    return (
      <div
        class="nmk-panel__md remote-shell__session-markdown"
        key={index}
        innerHTML={renderSessionMarkdown(block.text)}
      />
    );
  }
  if (block.type === "table") {
    return (
      <div class="nmk-panel__table-wrap" key={index}>
        <table class="nmk-panel__table">
          <thead>
            <tr>
              {(block.columns ?? []).map((column, column_index) => (
                <th key={column_index}>{column}</th>
              ))}
            </tr>
          </thead>
          <tbody>
            {(block.rows ?? []).map((row, row_index) => (
              <tr key={row_index}>
                {row.map((cell, cell_index) => (
                  <td key={cell_index}>{cell}</td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }
  if (block.type === "text") {
    return (
      <pre class="nmk-panel__text" key={index}>
        {block.text}
      </pre>
    );
  }
  return (
    <NmkFigure key={`${index}:${block.kind}`} kind={block.kind} source={figureSource(block, agent)} />
  );
}

/**
 * Renders an agent's open Live Panels, one titled section each; `agent` is {workspace_id, agent}.
 *
 * Example: [{ title: "Report", blocks: [md] }] -> "Report" heading and its Markdown.
 */
export function renderNmkPanels(panels, agent) {
  return panels.map((panel) => (
    <section class="nmk-panel" key={panel.id}>
      <h3 class="nmk-panel__title">{panel.title}</h3>
      {(panel.blocks ?? []).map((block, index) => renderBlock(block, index, agent))}
    </section>
  ));
}
