import { t } from "../i18n.js";
import { renderSessionMarkdown } from "../sessionMarkdown";

/**
 * Renders one panel block as the server sent it.
 *
 * Example: { type: "figure", kind: "chart" } -> the "view on desktop" line.
 */
function renderBlock(block, index) {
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
    <div class="nmk-panel__figure" key={index} data-kind={block.kind}>
      {t("View this figure on the desktop")}
    </div>
  );
}

/**
 * Renders an agent's open Live Panels, one titled section each.
 *
 * Example: [{ title: "Report", blocks: [md] }] -> "Report" heading and its Markdown.
 */
export function renderNmkPanels(panels) {
  return panels.map((panel) => (
    <section class="nmk-panel" key={panel.id}>
      <h3 class="nmk-panel__title">{panel.title}</h3>
      {(panel.blocks ?? []).map(renderBlock)}
    </section>
  ));
}
