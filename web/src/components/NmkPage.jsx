import { defineComponent, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { t } from "../i18n.js";

const NMK_RECONNECT_BASE_DELAY_MS = 500;
const NMK_RECONNECT_MAX_DELAY_MS = 8000;

/**
 * Names an NMK agent when only its id is known.
 *
 * Example: "n-i-export" -> "N · export"; "k13" -> "K13".
 */
export function nmkAgentTitle(id) {
  const agent = String(id ?? "");
  if (agent.startsWith("n-i-")) {
    return `N · ${agent.slice(4)}`;
  }
  return agent.startsWith("n-") ? "N" : agent.toUpperCase();
}

/**
 * Keeps the tree rows whose ancestors are all expanded, marking rows with children.
 *
 * Example: [a(0), b(1)] with a collapsed -> [a(hasChildren)].
 */
function visibleTreeRows(rows, collapsed) {
  const visible = [];
  let hiddenBelow = Infinity;
  rows.forEach((row, index) => {
    const level = Number(row.level) || 0;
    if (level > hiddenBelow) {
      return;
    }
    hiddenBelow = Infinity;
    const next = rows[index + 1];
    const hasChildren = Boolean(next) && (Number(next.level) || 0) > level;
    visible.push({ row, hasChildren });
    if (hasChildren && collapsed.has(row.node_id)) {
      hiddenBelow = level;
    }
  });
  return visible;
}

/**
 * Lists the node ids above one row, nearest first.
 *
 * Example: rows a(0), b(1), c(2), target c -> ["b", "a"].
 */
function treeAncestors(rows, nodeId) {
  const index = rows.findIndex((row) => row.node_id === nodeId && !row.ref);
  if (index < 0) {
    return [];
  }
  const ancestors = [];
  let level = Number(rows[index].level) || 0;
  for (let cursor = index - 1; cursor >= 0 && level > 0; cursor -= 1) {
    const rowLevel = Number(rows[cursor].level) || 0;
    if (rowLevel < level) {
      ancestors.push(rows[cursor].node_id);
      level = rowLevel;
    }
  }
  return ancestors;
}

/**
 * The NMK page of one workspace: the user's questions and the document tree.
 *
 * Props: `tab` holds per-page view state (folded rows, highlighted row) so it
 * survives switching tabs; `onOpenAgent(id, label)` opens an agent page.
 */
export default defineComponent({
  name: "NmkPage",
  props: {
    tab: { type: Object, required: true },
    onOpenAgent: { type: Function, required: true },
  },

  /**
   * Streams the NMK snapshot and renders it.
   */
  setup(props) {
    const snapshot = ref(null);
    const error = ref("");
    const treeElement = ref(null);
    let socket = null;
    let reconnectTimer = 0;
    let reconnectAttempt = 0;
    let closing = false;

    /**
     * Builds the snapshot WebSocket URL for this page's workspace.
     */
    function snapshotUrl() {
      const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
      const params = new URLSearchParams({ workspace_id: props.tab.workspaceId });
      return `${protocol}//${window.location.host}/api/nmk/ws?${params}`;
    }

    /**
     * Opens the snapshot stream; the server sends it now and again on change.
     */
    function connect() {
      const current = new WebSocket(snapshotUrl());
      socket = current;
      current.onopen = () => {
        reconnectAttempt = 0;
      };
      current.onmessage = (event) => {
        if (socket !== current) {
          return;
        }
        try {
          snapshot.value = JSON.parse(event.data);
          error.value = "";
        } catch (_error) {
          error.value = "NMK connection failed.";
        }
      };
      current.onclose = () => {
        if (socket !== current || closing) {
          return;
        }
        socket = null;
        error.value = "NMK connection failed.";
        const delay = Math.min(
          NMK_RECONNECT_MAX_DELAY_MS,
          NMK_RECONNECT_BASE_DELAY_MS * 2 ** reconnectAttempt,
        );
        reconnectAttempt = Math.min(reconnectAttempt + 1, 8);
        reconnectTimer = window.setTimeout(() => {
          reconnectTimer = 0;
          if (!closing) {
            connect();
          }
        }, delay);
      };
    }

    /**
     * Folds or unfolds one tree row.
     */
    function toggleRow(nodeId) {
      const next = new Set(props.tab.collapsed);
      if (next.has(nodeId)) {
        next.delete(nodeId);
      } else {
        next.add(nodeId);
      }
      props.tab.collapsed = next;
    }

    /**
     * Jumps from a reference to its target row: unfolds its ancestors, scrolls to it and marks it.
     *
     * Example: "↗ Export" -> the Export row is shown and highlighted.
     */
    function jumpToRow(nodeId) {
      const rows = snapshot.value?.tree ?? [];
      const next = new Set(props.tab.collapsed);
      for (const ancestor of treeAncestors(rows, nodeId)) {
        next.delete(ancestor);
      }
      props.tab.collapsed = next;
      props.tab.highlight = nodeId;
      nextTick(() => {
        const target = [...(treeElement.value?.querySelectorAll("[data-node-id]") ?? [])].find(
          (element) => element.dataset.nodeId === nodeId,
        );
        target?.scrollIntoView({ block: "center" });
      });
    }

    /**
     * Title of a tree node by id, for reference chips.
     */
    function rowTitle(nodeId) {
      return (snapshot.value?.tree ?? []).find((row) => row.node_id === nodeId && !row.ref)?.title ?? nodeId;
    }

    onMounted(connect);
    onBeforeUnmount(() => {
      closing = true;
      if (reconnectTimer !== 0) {
        window.clearTimeout(reconnectTimer);
      }
      socket?.close();
      socket = null;
    });

    /**
     * Renders one question card; clicking it opens the asking agent.
     */
    function renderQuestion(question) {
      return (
        <button
          type="button"
          class="nmk-page__question"
          key={question.id}
          onClick={() => props.onOpenAgent(question.agent, question.agent_label)}
        >
          <span class="nmk-page__question-head">
            <span class="nmk-page__agent">{question.agent_label}</span>
            {Number.isFinite(question.waited_minutes) ? (
              <span class="nmk-page__waited">
                {t("Waited {minutes} min", { minutes: question.waited_minutes })}
              </span>
            ) : null}
          </span>
          <span class="nmk-page__question-text">{question.question}</span>
          {question.options?.length ? (
            <span class="nmk-page__options">
              {question.options.map((option) => (
                <span
                  key={option}
                  class={{
                    "nmk-page__option": true,
                    "nmk-page__option--recommended": option === question.recommend,
                  }}
                >
                  {option}
                </span>
              ))}
            </span>
          ) : null}
          {question.recommend ? (
            <span class="nmk-page__recommend">
              {t("Recommended")}: {question.recommend}
            </span>
          ) : null}
        </button>
      );
    }

    /**
     * Renders one tree row: fold caret, title, K labels, status on the right.
     */
    function renderTreeRow({ row, hasChildren }) {
      const reference = Boolean(row.ref);
      const collapsed = props.tab.collapsed.has(row.node_id);
      return (
        <div
          class={{
            "nmk-page__row": true,
            "nmk-page__row--ref": reference,
            "nmk-page__row--highlight": !reference && props.tab.highlight === row.node_id,
          }}
          data-node-id={reference ? undefined : row.node_id}
          key={`${row.node_id}:${row.ref ?? ""}`}
          style={{ paddingLeft: `${8 + (Number(row.level) || 0) * 16}px` }}
          role="button"
          tabindex="0"
          onClick={() => {
            if (reference) {
              jumpToRow(row.ref);
            } else if (row.owner) {
              props.onOpenAgent(row.owner, nmkAgentTitle(row.owner));
            }
          }}
        >
          <span
            class="nmk-page__caret"
            aria-hidden={!hasChildren}
            onClick={(event) => {
              if (!hasChildren) {
                return;
              }
              event.stopPropagation();
              toggleRow(row.node_id);
            }}
          >
            {hasChildren ? (collapsed ? "▸" : "▾") : ""}
          </span>
          <span class="nmk-page__row-title">
            {reference ? `↗ ${row.title}` : row.title}
          </span>
          {(row.workers ?? []).map((worker) => (
            <button
              type="button"
              class="nmk-page__worker"
              key={worker}
              onClick={(event) => {
                event.stopPropagation();
                props.onOpenAgent(worker, nmkAgentTitle(worker));
              }}
            >
              {nmkAgentTitle(worker)}
            </button>
          ))}
          {!reference
            ? (row.refs ?? []).map((target) => (
                <button
                  type="button"
                  class="nmk-page__ref"
                  key={`ref:${target}`}
                  title={rowTitle(target)}
                  onClick={(event) => {
                    event.stopPropagation();
                    jumpToRow(target);
                  }}
                >
                  ↗
                </button>
              ))
            : null}
          <span class="nmk-page__status">{row.status}</span>
        </div>
      );
    }

    return () => {
      const data = snapshot.value;
      const questions = data?.questions ?? [];
      const rows = data?.tree ?? [];
      return (
        <div class="nmk-page">
          {error.value ? <div class="nmk-page__error">{t(error.value)}</div> : null}
          <section class="nmk-page__section" aria-label={t("Questions for you")}>
            <h2 class="nmk-page__heading">
              {t("Questions for you")}
              {questions.length ? <span class="nmk-page__count">{questions.length}</span> : null}
            </h2>
            {!data ? (
              <div class="nmk-page__empty">{t("Loading NMK...")}</div>
            ) : questions.length ? (
              <div class="nmk-page__questions">{questions.map(renderQuestion)}</div>
            ) : (
              <div class="nmk-page__empty">{t("No questions for you")}</div>
            )}
          </section>
          <section class="nmk-page__section" aria-label={t("Documents")}>
            <h2 class="nmk-page__heading">{t("Documents")}</h2>
            {data && rows.length === 0 ? (
              <div class="nmk-page__empty">{t("No documents yet")}</div>
            ) : (
              <div class="nmk-page__tree" ref={treeElement}>
                {visibleTreeRows(rows, props.tab.collapsed).map(renderTreeRow)}
              </div>
            )}
          </section>
        </div>
      );
    };
  },
});
