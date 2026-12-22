import { defineComponent, onBeforeUnmount, onMounted, ref } from "vue";
import { t } from "../i18n.js";
import NmkOverview from "./NmkOverview.jsx";

const NMK_RECONNECT_BASE_DELAY_MS = 500;
const NMK_RECONNECT_MAX_DELAY_MS = 8000;

/**
 * Sends one NMK view action of a workspace and waits for the runtime's answer; a refusal
 * throws with its reason, and the next snapshot shows the effect.
 *
 * Example: ("abc", { type: "pending", id: "d1" }) -> resolves on 200; d1 answered already ->
 * throws "d1: d1 is no longer pending".
 */
export async function postNmkAction(workspaceId, action) {
  const response = await fetch("/api/nmk/action", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ workspace_id: workspaceId, action }),
  });
  if (!response.ok) {
    const body = await response.json().catch(() => null);
    throw new Error(
      body?.error?.message || t("NMK action failed: {status}", { status: response.status }),
    );
  }
}

/**
 * The title of an NS's main dialogue page.
 *
 * Example: { label: "Main" } -> "Main · Main dialogue".
 */
export function nmkMainTitle(ns) {
  return `${ns.label} · ${t("Main dialogue")}`;
}

/**
 * A process glyph: at work, waiting for the user, after a failed turn, running, or not running.
 *
 * Example: { running: true, activity: "idle" } -> "●".
 */
function liveGlyph(live) {
  if (!live?.running) {
    return "○";
  }
  return { busy: "◐", waiting: "?", error: "!" }[live.activity] ?? "●";
}

/**
 * Keeps the 文档 tree rows whose ancestors are all unfolded, marking rows that fold.
 * Every row starts folded.
 *
 * Example: [repo(0), task(1)] with repo folded -> [repo(fold)].
 */
function visibleTreeRows(rows, unfolded) {
  const visible = [];
  let hiddenBelow = Infinity;
  rows.forEach((row, index) => {
    const depth = Number(row.depth) || 0;
    if (depth > hiddenBelow) {
      return;
    }
    hiddenBelow = Infinity;
    const next = rows[index + 1];
    const folds = !row.reference && Boolean(next) && (Number(next.depth) || 0) > depth;
    visible.push({ row, folds });
    if (folds && !unfolded.has(row.node)) {
      hiddenBelow = depth;
    }
  });
  return visible;
}

/**
 * The NMK page of one workspace (docs/nmk-v2.md §7): the halt banner, 「概览」 (the overview page,
 * beside the lists), the NS list with its tabs N / M / 文档 and 「+ NS」, and the global 待确认 list
 * grouped by NS.
 *
 * Props: `tab` holds per-page view state (selected NS and tab, unfolded tree rows, the overview's
 * tab, window and selection, the + NS form) so it survives switching tabs; `onOpenAgent(id, title, question)` opens an agent page,
 * with the clicked 待确认 item as its detail.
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
     * Sends an action and shows a refusal (the runtime's reason) under the banner.
     *
     * Example: { type: "pending", id: "d9" } answered already -> "d9: d9 is no longer pending".
     */
    async function act(action) {
      props.tab.actionError = "";
      try {
        await postNmkAction(props.tab.workspaceId, action);
        return true;
      } catch (failure) {
        props.tab.actionError = failure instanceof Error ? failure.message : String(failure);
        return false;
      }
    }

    /**
     * Click on an NS: select it, start its main dialogue (the desktop keeps what it shows),
     * then open its page here; a refusal stays on this page.
     *
     * Example: Main -> c-main runs, the "Main · Main dialogue" page opens.
     */
    async function openNs(ns) {
      props.tab.selectedNs = ns.id;
      if (await act({ type: "open_ns", ns: ns.id })) {
        props.onOpenAgent(ns.main, nmkMainTitle(ns), null);
      }
    }

    /**
     * Click on a 待确认 item: the §6 flow (focus, the main dialogue runs and gets the item
     * once; the desktop keeps what it shows), then its main dialogue page here with the item's
     * detail.
     *
     * Example: d1 of Main -> POST pending d1, page c-main with d1's detail.
     */
    async function openPending(ns, question) {
      if (await act({ type: "pending", id: question.id })) {
        props.onOpenAgent(ns.main, nmkMainTitle(ns), question);
      }
    }

    /**
     * A click on a waiting row of the overview: the same as on its item in the 待确认 list.
     *
     * Example: "d1" -> openPending(Main, d1).
     */
    function openQuestion(id) {
      for (const group of snapshot.value?.pending ?? []) {
        const question = group.items.find((item) => item.id === id);
        if (question) {
          openPending(group, question);
        }
      }
    }

    /**
     * Creates the NS of the + NS form, then closes the form.
     *
     * Example: id "search", name "Search" -> POST new_ns.
     */
    async function submitNewNs() {
      const id = (props.tab.newNsId ?? "").trim();
      if (!id) {
        return;
      }
      if (await act({ type: "new_ns", id, label: (props.tab.newNsLabel ?? "").trim() })) {
        props.tab.newNsOpen = false;
        props.tab.newNsId = "";
        props.tab.newNsLabel = "";
        props.tab.selectedNs = id;
      }
    }

    /**
     * Folds or unfolds one 文档 tree row.
     */
    function toggleRow(node) {
      const next = new Set(props.tab.unfolded);
      if (next.has(node)) {
        next.delete(node);
      } else {
        next.add(node);
      }
      props.tab.unfolded = next;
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
     * The halt banner: why the workspace paused and 「确认恢复」.
     */
    function renderPause(pause) {
      return (
        <div class="nmk-page__pause" role="alert">
          <span class="nmk-page__pause-text">
            {t("NMK paused: {reason}", { reason: pause.reason })}
            <span class="nmk-page__muted"> · {pause.reported_by}</span>
          </span>
          <button
            type="button"
            class="nmk-page__primary"
            onClick={() => act({ type: "resume_pause" })}
          >
            {t("Confirm resume")}
          </button>
        </div>
      );
    }

    /**
     * One NS row: process glyph, name, pending and in-flight counts, marks.
     */
    function renderNsRow(ns) {
      return (
        <button
          type="button"
          key={ns.id}
          class={{
            "nmk-page__ns": true,
            "nmk-page__ns--selected": ns.id === props.tab.selectedNs,
          }}
          data-ns={ns.id}
          onClick={() => openNs(ns)}
        >
          <span class="nmk-page__glyph">{liveGlyph(ns.main_live)}</span>
          <span class="nmk-page__ns-label">{ns.label}</span>
          <span class="nmk-page__badge" title={t("Pending")}>
            ?{ns.pending.length}
          </span>
          <span class="nmk-page__badge" title={t("In flight")}>
            ↻{ns.in_flight.length}
          </span>
          {ns.stall ? <span class="nmk-page__mark">{t("Stalled")}</span> : null}
          {ns.spin ? <span class="nmk-page__mark">{t("Suspected spin")}</span> : null}
        </button>
      );
    }

    /**
     * What the user has to see to on an agent, in gsdv's own words (no git identity, not
     * connected, target branch behind its remote).
     * Example: renderNotes(main, "m1") -> one line per note; none -> [].
     */
    function renderNotes(ns, id) {
      return (ns.notes?.[id] || []).map((note) => (
        <div class="nmk-page__status-line nmk-page__note" key={note}>
          {note}
        </div>
      ));
    }

    /**
     * Tab N: each N with `>_` and 在用 / 已休眠.
     */
    function renderN(ns, statuses) {
      if (!ns.n.length) {
        return <div class="nmk-page__empty">{t("No N yet")}</div>;
      }
      return ns.n.map((n) => (
        <div class="nmk-page__agent-row" key={n.id}>
          <span class="nmk-page__glyph">{liveGlyph(n.live)}</span>
          <span class="nmk-page__agent-name">
            {n.id} · {n.label}
          </span>
          <button
            type="button"
            class="nmk-page__open"
            aria-label={t("Open {name}", { name: n.id })}
            onClick={() => props.onOpenAgent(n.id, `N · ${n.label}`, null)}
          >
            {">_"}
          </button>
          <span class="nmk-page__muted">{t(n.live.running ? "In use" : "Parked")}</span>
          {renderNotes(ns, n.id)}
          {statuses?.[n.id] ? <div class="nmk-page__status-line">{statuses[n.id]}</div> : null}
        </div>
      ));
    }

    /**
     * Tab M: each M with `>_`, its process, how many K it declared, unread mail, marks and its
     * open changes. K are counted, never listed.
     */
    function renderM(ns, statuses) {
      if (!ns.m.length) {
        return <div class="nmk-page__empty">{t("No M yet")}</div>;
      }
      return ns.m.map((m) => (
        <div class="nmk-page__agent-row" key={m.id}>
          <span class="nmk-page__glyph">{liveGlyph(m.live)}</span>
          <span class="nmk-page__agent-name">
            {m.id} · {m.label}
          </span>
          <button
            type="button"
            class="nmk-page__open"
            aria-label={t("Open {name}", { name: m.id })}
            onClick={() => props.onOpenAgent(m.id, `M · ${m.label}`, null)}
          >
            {">_"}
          </button>
          <span class="nmk-page__muted">{t(m.live.running ? "Running" : "Not running")}</span>
          <div class="nmk-page__status-line">
            K {m.ks} · {t("Unread {count}", { count: m.unread })}
            {m.stall ? <span class="nmk-page__mark">{t("Stalled")}</span> : null}
            {m.live.spinning ? <span class="nmk-page__mark">{t("Suspected spin")}</span> : null}
            {m.idle_unclaimed ? <span class="nmk-page__mark">{t("Unclaimed work")}</span> : null}
          </div>
          {renderNotes(ns, m.id)}
          {m.flights.map((flight) => (
            <div
              class={{ "nmk-page__flight": true, "nmk-page__flight--unclaimed": flight.unclaimed }}
              key={flight.change}
            >
              {flight.change} {flight.state_text}
            </div>
          ))}
          {statuses?.[m.id] ? <div class="nmk-page__status-line">{statuses[m.id]}</div> : null}
        </div>
      ));
    }

    /**
     * One 待确认 item: ▶ marks its NS's focus. Clicking runs the §6 flow.
     */
    function renderQuestion(ns, question) {
      return (
        <button
          type="button"
          class={{ "nmk-page__question": true, "nmk-page__question--focus": question.focus }}
          key={question.id}
          data-question={question.id}
          onClick={() => openPending(ns, question)}
        >
          <span class="nmk-page__question-head">
            <span class="nmk-page__question-id">
              {question.focus ? "▶ " : ""}
              {question.id}
            </span>
            <span class="nmk-page__muted">{question.asker}</span>
            {question.node_path ? (
              <span class="nmk-page__muted nmk-page__question-node">{question.node_path}</span>
            ) : null}
          </span>
          <span class="nmk-page__question-text">{question.text}</span>
        </button>
      );
    }

    /**
     * 文档: this NS's unfinished document tree (folded).
     */
    function renderDocuments(ns) {
      const rows = visibleTreeRows(ns.tree, props.tab.unfolded);
      return (
        <div>
          {rows.length ? (
            <div class="nmk-page__tree">
              {rows.map(({ row, folds }) => (
                <div
                  key={`${row.node}:${row.reference}`}
                  class={{ "nmk-page__row": true, "nmk-page__row--ref": row.reference }}
                  data-node={row.node}
                  style={{ paddingLeft: `${8 + (Number(row.depth) || 0) * 16}px` }}
                  role={folds ? "button" : undefined}
                  onClick={() => folds && toggleRow(row.node)}
                >
                  <span class="nmk-page__caret">
                    {folds ? (props.tab.unfolded.has(row.node) ? "▾" : "▸") : ""}
                  </span>
                  <span class="nmk-page__row-title">
                    {row.reference ? `↗ ${row.title}` : row.title}
                  </span>
                  {row.open > 0 ? <span class="nmk-page__badge">↻{row.open}</span> : null}
                  {row.route ? <span class="nmk-page__mark">R</span> : null}
                </div>
              ))}
            </div>
          ) : (
            <div class="nmk-page__empty">{t("Nothing unfinished")}</div>
          )}
        </div>
      );
    }

    /**
     * The selected NS's tabs N / M / 文档.
     */
    function renderNsTabs(ns, statuses) {
      const tabs = [
        ["n", "N"],
        ["m", "M"],
        ["documents", t("Documents")],
      ];
      const current = props.tab.nsTab ?? "n";
      return (
        <div class="nmk-page__ns-tabs">
          <div class="nmk-page__tab-strip" role="tablist">
            {tabs.map(([key, label]) => (
              <button
                type="button"
                role="tab"
                key={key}
                aria-selected={current === key}
                class={{ "nmk-page__tab": true, "nmk-page__tab--active": current === key }}
                onClick={() => {
                  props.tab.nsTab = key;
                }}
              >
                {label}
              </button>
            ))}
          </div>
          <div class="nmk-page__tab-body" role="tabpanel">
            {renderNotes(ns, ns.main)}
            {current === "n"
              ? renderN(ns, statuses)
              : current === "m"
                ? renderM(ns, statuses)
                : renderDocuments(ns)}
          </div>
        </div>
      );
    }

    /**
     * The + NS form.
     */
    function renderNewNs() {
      return (
        <form
          class="nmk-page__new-ns"
          onSubmit={(event) => {
            event.preventDefault();
            submitNewNs();
          }}
        >
          <input
            class="nmk-page__input"
            aria-label={t("NS ID")}
            placeholder={t("NS ID, e.g. search")}
            value={props.tab.newNsId ?? ""}
            onInput={(event) => {
              props.tab.newNsId = event.target.value;
            }}
          />
          <input
            class="nmk-page__input"
            aria-label={t("NS name")}
            placeholder={t("Name (optional)")}
            value={props.tab.newNsLabel ?? ""}
            onInput={(event) => {
              props.tab.newNsLabel = event.target.value;
            }}
          />
          <button type="submit" class="nmk-page__primary">
            {t("Create")}
          </button>
        </form>
      );
    }

    return () => {
      const data = snapshot.value;
      const nsList = data?.ns ?? [];
      const selected = nsList.find((ns) => ns.id === props.tab.selectedNs) ?? nsList[0];
      const groups = data?.pending ?? [];
      const total = groups.reduce((sum, group) => sum + group.items.length, 0);
      return (
        <div class="nmk-page">
          {error.value ? <div class="nmk-page__error">{t(error.value)}</div> : null}
          {data?.pause ? renderPause(data.pause) : null}
          {props.tab.actionError ? (
            <div class="nmk-page__error">{props.tab.actionError}</div>
          ) : null}
          {!data || data.loading ? (
            <div class="nmk-page__empty">{t("Loading NMK...")}</div>
          ) : (
            <div
              class={{
                "nmk-page__layout": true,
                "nmk-page__layout--overview": props.tab.overview.open,
              }}
            >
              {props.tab.overview.open ? (
                <NmkOverview
                  workspaceId={props.tab.workspaceId}
                  state={props.tab.overview}
                  selectedNs={selected?.id}
                  onAnswer={openQuestion}
                  onOpenAgent={(id) => props.onOpenAgent(id, `M · ${id}`, null)}
                  onClose={() => {
                    props.tab.overview.open = false;
                  }}
                />
              ) : null}
              <section class="nmk-page__section" aria-label="NS">
                <button
                  type="button"
                  class={{
                    "nmk-page__ns": true,
                    "nmk-page__overview-row": true,
                    "nmk-page__ns--selected": props.tab.overview.open,
                  }}
                  onClick={() => {
                    props.tab.overview.open = true;
                  }}
                >
                  <span class="nmk-page__ns-label">{t("Overview")}</span>
                </button>
                <h2 class="nmk-page__heading">
                  NS
                  <button
                    type="button"
                    class="nmk-page__add"
                    onClick={() => {
                      props.tab.newNsOpen = !props.tab.newNsOpen;
                    }}
                  >
                    + NS
                  </button>
                </h2>
                {props.tab.newNsOpen ? renderNewNs() : null}
                <div class="nmk-page__ns-list">{nsList.map(renderNsRow)}</div>
                {selected ? renderNsTabs(selected, data.statuses) : null}
              </section>
              <section class="nmk-page__section" aria-label={t("Pending")}>
                <h2 class="nmk-page__heading">
                  {t("Pending")}
                  {total ? <span class="nmk-page__count">{total}</span> : null}
                </h2>
                {groups.length ? (
                  groups.map((group) => (
                    <div class="nmk-page__group" key={group.ns}>
                      <div class="nmk-page__group-label">{group.label}</div>
                      {group.items.map((question) => renderQuestion(group, question))}
                    </div>
                  ))
                ) : (
                  <div class="nmk-page__empty">{t("Nothing pending")}</div>
                )}
              </section>
            </div>
          )}
        </div>
      );
    };
  },
});
