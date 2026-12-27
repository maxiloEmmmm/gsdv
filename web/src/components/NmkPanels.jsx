import { markRaw } from "vue";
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
  if (block.type === "board") {
    return <NmkFigure key={`${index}:board`} kind="board" source={block} />;
  }
  return (
    <NmkFigure key={`${index}:${block.kind}`} kind={block.kind} source={figureSource(block, agent)} />
  );
}

/**
 * `next` with the drawing boards the page has already: a board's document is sent once, later messages
 * name only its version.
 *
 * Example: version 7 shown, [{ type: "board", version: 7, svg: null }] -> the block with its document.
 */
export function keepBoards(panels, next) {
  const known = new Map();
  for (const block of panels.flatMap((panel) => panel.blocks ?? [])) {
    if (block.type === "board") {
      known.set(block.version, block);
    }
  }
  const keep = (block) => {
    if (block.type !== "board") {
      return block;
    }
    const old = known.get(block.version);
    // A restarted gsdv counts from the beginning: a document it sends is the one that holds.
    return old && !block.error && (!block.svg || block.svg === old.svg) ? old : markRaw(block);
  };
  return next.map((panel) => ({ ...panel, blocks: (panel.blocks ?? []).map(keep) }));
}

/**
 * The ID of the panel to show once `next` replaces `panels`: one that just opened comes to the
 * front, else the shown one stays, else the first.
 *
 * Example: plan shown, [plan] -> [plan, report] gives report; [plan, report] -> [plan] gives plan.
 */
export function shownPanel(panels, next, shown) {
  const opened = panels.length
    ? next.filter((panel) => !panels.some((old) => old.id === panel.id)).pop()
    : null;
  const kept = next.find((panel) => panel.id === shown);
  return (opened ?? kept ?? next[0])?.id ?? null;
}

/**
 * Tabs of an agent's open Live Panels; one that does not fit is reached by scrolling the row.
 *
 * Example: [plan, report], shown "plan" -> "Plan" (selected), "Report"; a click on it -> onShow("report").
 */
export function renderPanelTabs(panels, shown, onShow) {
  return (
    <div class="nmk-panel__tabs" role="tablist">
      {panels.map((panel) => (
        <button
          key={panel.id}
          type="button"
          role="tab"
          class={{ "nmk-panel__tab": true, "nmk-panel__tab--on": panel.id === shown }}
          aria-selected={panel.id === shown}
          title={panel.title}
          onClick={(event) => {
            onShow(panel.id);
            event.currentTarget.scrollIntoView({ block: "nearest", inline: "nearest" });
          }}
        >
          {panel.title}
        </button>
      ))}
    </div>
  );
}

/**
 * Renders the blocks of one Live Panel; `agent` is {workspace_id, agent}.
 *
 * Example: { id: "report", blocks: [md] } -> its Markdown.
 */
export function renderNmkPanel(panel, agent) {
  return (
    <section class="nmk-panel" key={panel.id}>
      {(panel.blocks ?? []).map((block, index) => renderBlock(block, index, agent))}
    </section>
  );
}
