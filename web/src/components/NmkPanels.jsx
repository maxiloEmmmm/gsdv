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
 * Renders the detail of the 待确认 item a click opened beside its main dialogue: question,
 * choices with the pick, asker, change, document and the asker's notes.
 *
 * Example: d1 from m1 with options ["30s", "60s"] -> "d1 · m1" heading, both choices, 30s marked.
 */
export function renderNmkDetail(question, onClose) {
  return (
    <section class="nmk-panel nmk-detail" key={`detail:${question.id}`}>
      <h3 class="nmk-panel__title nmk-detail__title">
        <span>
          {question.id} · {question.asker}
        </span>
        <button
          type="button"
          class="remote-shell__panel-close"
          aria-label={t("Close detail")}
          onClick={onClose}
        >
          x
        </button>
      </h3>
      <p class="nmk-detail__text">{question.text}</p>
      {question.options?.length ? (
        <div class="nmk-detail__options">
          {question.options.map((option) => (
            <span
              key={option}
              class={{
                "nmk-detail__option": true,
                "nmk-detail__option--recommended": option === question.recommend,
              }}
            >
              {option}
            </span>
          ))}
        </div>
      ) : null}
      {question.recommend ? (
        <div class="nmk-detail__meta">
          {t("Recommended")}: {question.recommend}
        </div>
      ) : null}
      {question.change ? (
        <div class="nmk-detail__meta">
          {t("Change")}: {question.change}
        </div>
      ) : null}
      {question.node_path || question.node ? (
        <div class="nmk-detail__meta">
          {t("Document")}: {question.node_path ?? question.node}
        </div>
      ) : null}
      {question.detail ? (
        <div
          class="nmk-panel__md remote-shell__session-markdown"
          innerHTML={renderSessionMarkdown(question.detail)}
        />
      ) : null}
    </section>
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
