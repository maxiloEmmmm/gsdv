import { defineComponent, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { t } from "../i18n.js";
import NmkOverview from "./NmkOverview.jsx";

const NMK_RECONNECT_BASE_DELAY_MS = 500;
const NMK_RECONNECT_MAX_DELAY_MS = 8000;

/**
 * Sends one NMK view action of a workspace and waits for the runtime's answer; a refusal
 * throws with its reason, and the next snapshot shows the effect.
 *
 * Example: ("abc", { type: "pending", id: "d1" }) -> { ok: true, agent: null }; open_node of a task
 * -> { ok: true, agent: "n3" }; d1 answered already -> throws "d1: d1 is no longer pending".
 */
export async function postNmkAction(workspaceId, action) {
  const response = await fetch("/api/nmk/action", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ workspace_id: workspaceId, action }),
  });
  const body = await response.json().catch(() => null);
  if (!response.ok) {
    throw new Error(
      body?.error?.message || t("NMK action failed: {status}", { status: response.status }),
    );
  }
  return body;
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
 * A process as its colored glyph, named on hover: amber at work or waiting, red after a failed
 * turn, green idle, grey parked.
 *
 * Example: { running: false } -> a grey "○" titled "Parked".
 */
function renderLive(live) {
  const state = live?.running ? live.activity : "parked";
  return (
    <span class={["nmk-page__glyph", `nmk-page__glyph--${state}`]} title={t(live?.running ? "In use" : "Parked")}>
      {liveGlyph(live)}
    </span>
  );
}

/**
 * Keeps the rows of a tree whose ancestors are all unfolded, marking rows that fold.
 * Every row starts folded. `key` names a row for `unfolded`.
 *
 * Example: [repo(0), task(1)] with repo folded -> [repo(fold)].
 */
function visibleTreeRows(rows, unfolded, key) {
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
    const folded = folds && !unfolded.has(row[key]);
    visible.push({ row, folds, folded });
    if (folded) {
      hiddenBelow = depth;
    }
  });
  return visible;
}

/** Key of the box 「显示已完成」 of tab N among the unfolded keys (`DONE_KEY` of gsdv). */
const DONE_KEY = "done documents";

/**
 * The lines of tab N that show: the finished ones only while its box is ticked; a short list
 * folds only its `docs/` folders.
 *
 * Example: { lines: ["显示已完成（1）", shop, 导出, "✓ 退款" (done)], folds: [false, false] }, box off
 * -> "显示已完成（1）", shop, 导出.
 */
function visibleNLines(tab, unfolded) {
  const ticked = unfolded.has(DONE_KEY);
  const lines = tab.lines.filter((line) => ticked || !line.done);
  return tab.folds[Number(ticked)]
    ? visibleTreeRows(lines, unfolded, "key")
    : lines
        .filter((line) => !line.file || unfolded.has(line.key.slice(0, line.key.indexOf(" docs/") + 5)))
        .map((row) => ({ row, folds: row.folder, folded: row.folder && !unfolded.has(row.key) }));
}

/**
 * The NMK page of one workspace (docs/nmk-v2.md §7): the halt banner, the NS as tabs with 「+ NS」
 * and 「概览」 (the overview page, beside the lists) at the end of their line, the shown NS's tabs
 * N / M / 文档, and the global 待确认 list grouped by NS.
 *
 * Props: `tab` holds per-page view state (selected NS and tab, unfolded tree rows, the overview's
 * tab, window and selection, the + NS form) so it survives switching tabs; `onOpenAgent(id, title)` opens an agent page.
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
    // The NS tabs, which scroll when they take more than two lines.
    const nsList = ref(null);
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
     * Sends an action and shows a refusal (the runtime's reason) under the banner; null then.
     *
     * Example: { type: "pending", id: "d9" } answered already -> "d9: d9 is no longer pending".
     */
    async function act(action) {
      props.tab.actionError = "";
      try {
        return await postNmkAction(props.tab.workspaceId, action);
      } catch (failure) {
        props.tab.actionError = failure instanceof Error ? failure.message : String(failure);
        return null;
      }
    }

    /**
     * Click on a line of tab N: the N's page; a document without an N gets one first, which
     * starts right away.
     *
     * Example: task 导出 without an N -> POST open_node, page n3 "N · 导出"; again -> page n3.
     */
    async function openN(ns, line) {
      const { n, key, text } = line;
      const id = n?.id ?? (await act({ type: "open_node", ns: ns.id, node: key }))?.agent;
      if (id) {
        props.onOpenAgent(id, `N · ${n?.label ?? text}`);
      }
    }

    /**
     * Click on the main dialogue of an NS: start it (the desktop keeps what it shows), then open
     * its page here; a refusal stays on this page.
     *
     * Example: Main -> c-main runs, the "Main · Main dialogue" page opens.
     */
    async function openMain(ns) {
      if (await act({ type: "open_ns", ns: ns.id })) {
        props.onOpenAgent(ns.main, nmkMainTitle(ns));
      }
    }

    /**
     * Click on a 待确认 item: the agent that answers it runs and gets its items (the desktop keeps
     * what it shows), then its page opens here.
     *
     * Example: d1 of n3's document -> POST pending d1 -> {agent: "n3"}, page n3.
     */
    async function openPending(ns, question) {
      const done = await act({ type: "pending", id: question.id });
      if (done) {
        const title = done.agent === ns.main ? nmkMainTitle(ns) : `N · ${done.agent}`;
        props.onOpenAgent(done.agent, title);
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

    // The chosen NS stays in sight, also when the tabs first show or their number changes.
    watch(
      () => [props.tab.selectedNs, snapshot.value?.ns?.length],
      async () => {
        await nextTick();
        const list = nsList.value;
        const chosen = list?.querySelector('[aria-selected="true"]');
        if (chosen && list.scrollHeight > list.clientHeight) {
          const top = chosen.offsetTop - list.offsetTop;
          list.scrollTop = Math.min(
            top,
            Math.max(list.scrollTop, top + chosen.offsetHeight - list.clientHeight),
          );
        }
      },
    );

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
     * One NS tab: process glyph and name, under it the pending and open change counts and the
     * alarm marks. A click only shows the NS; its main dialogue is the first row of its tab N.
     */
    function renderNsTab(ns, selected) {
      return (
        <button
          type="button"
          role="tab"
          key={ns.id}
          class={{ "nmk-page__ns": true, "nmk-page__ns--selected": ns === selected }}
          aria-selected={ns === selected}
          data-ns={ns.id}
          onClick={() => {
            props.tab.selectedNs = ns.id;
          }}
        >
          {renderLive(ns.main_live)}
          <span class="nmk-page__ns-label">{ns.label}</span>
          <span class="nmk-page__ns-counts">
            <span title={t("Pending")}>?{ns.pending.length}</span>
            <span title={t("In flight")}>↻{ns.in_flight.length}</span>
            {ns.stall ? <span class="nmk-page__mark">{t("Stalled")}</span> : null}
            {ns.spin ? <span class="nmk-page__mark">{t("Suspected spin")}</span> : null}
          </span>
        </button>
      );
    }

    /**
     * The NS line: the tabs, then 「+ NS」 and 「概览」 (pressed while the page is open).
     */
    function renderNsLine(list, selected) {
      const overview = props.tab.overview;
      return (
        <div class="nmk-page__ns-line">
          <div class="nmk-page__ns-list" role="tablist" aria-label="NS" ref={nsList}>
            {list.map((ns) => renderNsTab(ns, selected))}
          </div>
          <button
            type="button"
            class="nmk-page__add"
            onClick={() => {
              props.tab.newNsOpen = !props.tab.newNsOpen;
            }}
          >
            + NS
          </button>
          <button
            type="button"
            class={{ "nmk-page__add": true, "nmk-page__add--on": overview.open }}
            aria-pressed={overview.open}
            onClick={() => {
              overview.open = !overview.open;
            }}
          >
            {t("Overview")}
          </button>
        </div>
      );
    }

    /**
     * What the user has to see to on an agent, in gsdv's own words (no git identity, not
     * connected, target branch behind its remote).
     * Example: renderNotes("m1") -> one line per note; none -> [].
     */
    function renderNotes(id) {
      const notes = (snapshot.value?.ns ?? []).flatMap((ns) => ns.notes?.[id] ?? []);
      return notes.map((note) => (
        <div class="nmk-page__status-line nmk-page__note" key={note}>
          {note}
        </div>
      ));
    }

    /**
     * The 「没有 M」 mark of a document row: steps no M owns on it, or, while folded, under it.
     */
    function renderNoM(row, folded) {
      return row.no_m || (folded && row.no_m_below) ? (
        <span class="nmk-page__mark">{t("No M")}</span>
      ) : null;
    }

    /**
     * Tab N: the main dialogue, the box 「显示已完成」, each document with its N's colored state glyph and `>_`, the other N.
     */
    function renderN(ns, statuses) {
      const rows = visibleNLines(ns.n, props.tab.unfolded);
      // A `docs/` folder has its caret where the documents beside it have their state.
      const carets = rows.some((one) => one.folds && !one.row.folder);
      return (
        <div class="nmk-page__tree">
          <div
            key="main"
            class="nmk-page__row"
            role="button"
            aria-label={t("Open {name}", { name: t("Main dialogue") })}
            onClick={() => openMain(ns)}
          >
            {renderLive(ns.main_live)}
            <span class="nmk-page__row-title">{t("Main dialogue")}</span>
            <span class="nmk-page__open">{">_"}</span>
          </div>
          {rows.map(({ row, folds, folded }) => {
            if (typeof row.check === "boolean") {
              return (
                <label key={row.key} class="nmk-page__row nmk-page__row--parked">
                  <input
                    type="checkbox"
                    checked={props.tab.unfolded.has(DONE_KEY)}
                    onChange={() => toggleRow(row.key)}
                  />
                  <span class="nmk-page__row-title">{row.text}</span>
                </label>
              );
            }
            const opens = row.node || row.n;
            const step = typeof row.state === "string";
            return [
              <div
                key={row.key}
                class={{ "nmk-page__row": true, "nmk-page__row--parked": (step && !row.n) || row.folder || row.file || (row.n && !row.n.live.running) }}
                data-node={row.node ? row.key : undefined}
                style={{ paddingLeft: `${8 + row.depth * 16}px` }}
                role="button"
                aria-label={opens ? t("Open {name}", { name: row.text }) : undefined}
                onClick={() => (opens ? openN(ns, row) : row.folder ? toggleRow(row.key) : undefined)}
              >
                {carets ? (
                  <span
                    class="nmk-page__caret"
                    onClick={(event) => {
                      if (folds && !row.folder) {
                        event.stopPropagation();
                        toggleRow(row.key);
                      }
                    }}
                  >
                    {folds && !row.folder ? (folded ? "▸" : "▾") : ""}
                  </span>
                ) : null}
                {row.n ? renderLive(row.n.live) : opens || row.folder || row.file ? (
                  <span class={{ "nmk-page__glyph": true, "nmk-page__glyph--fold": row.folder }}>
                    {row.folder ? (folded ? "▸" : "▾") : ""}
                  </span>
                ) : null}
                <span class="nmk-page__row-title">{row.text}</span>
                {renderNoM(row, folded)}
                {row.active && !row.no_m ? (
                  <span class="nmk-page__muted">{t("Active")}</span>
                ) : null}
                {row.state && !row.no_m ? (
                  <span class="nmk-page__muted">{row.state}</span>
                ) : null}
                {opens ? <span class="nmk-page__open">{">_"}</span> : null}
              </div>,
              row.n ? renderNotes(row.n.id) : null,
              row.n && statuses?.[row.n.id] ? (
                <div class="nmk-page__status-line">{statuses[row.n.id]}</div>
              ) : null,
            ];
          })}
        </div>
      );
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
          {renderLive(m.live)}
          <span class="nmk-page__agent-name">
            {m.id} · {m.label}
          </span>
          <button
            type="button"
            class="nmk-page__open"
            aria-label={t("Open {name}", { name: m.id })}
            onClick={() => props.onOpenAgent(m.id, `M · ${m.label}`)}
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
          {renderNotes(m.id)}
          {m.flights.map((flight) => (
            <div
              class={{ "nmk-page__flight": true, "nmk-page__flight--unclaimed": flight.unclaimed }}
              key={flight.change}
            >
              {flight.change} {flight.state_text} {flight.working ? "◐" : ""}
            </div>
          ))}
          {statuses?.[m.id] ? <div class="nmk-page__status-line">{statuses[m.id]}</div> : null}
        </div>
      ));
    }

    /**
     * One 待确认 item. Clicking opens the agent that answers it.
     */
    function renderQuestion(ns, question) {
      return (
        <button
          type="button"
          class="nmk-page__question"
          key={question.id}
          data-question={question.id}
          onClick={() => openPending(ns, question)}
        >
          <span class="nmk-page__question-head">
            <span class="nmk-page__question-id">{question.id}</span>
            {question.talking ? <span class="nmk-page__muted">{t("in talk")}</span> : null}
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
     * 文档: this NS's unfinished document tree and its `docs/` folders (folded).
     */
    function renderDocuments(ns) {
      const rows = visibleTreeRows(ns.tree, props.tab.unfolded, "node");
      return (
        <div>
          {rows.length ? (
            <div class="nmk-page__tree">
              {rows.map(({ row, folds, folded }) => (
                <div
                  key={`${row.node}:${row.reference}`}
                  class={{
                    "nmk-page__row": true,
                    "nmk-page__row--ref": row.reference,
                    "nmk-page__row--parked": !row.level,
                  }}
                  data-node={row.node}
                  style={{ paddingLeft: `${8 + (Number(row.depth) || 0) * 16}px` }}
                  role={folds ? "button" : undefined}
                  onClick={() => folds && toggleRow(row.node)}
                >
                  <span class="nmk-page__caret">
                    {folds ? (folded ? "▸" : "▾") : ""}
                  </span>
                  <span class="nmk-page__row-title">
                    {row.reference ? `↗ ${row.title}` : row.title}
                  </span>
                  {row.open > 0 ? <span class="nmk-page__badge">↻{row.open}</span> : null}
                  {renderNoM(row, folded)}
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
            {renderNotes(ns.main)}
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
      const list = data?.ns ?? [];
      const selected = list.find((ns) => ns.id === props.tab.selectedNs) ?? list[0];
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
              <div class="nmk-page__ns-head">
                {renderNsLine(list, selected)}
                {props.tab.newNsOpen ? renderNewNs() : null}
              </div>
              {props.tab.overview.open ? (
                <NmkOverview
                  workspaceId={props.tab.workspaceId}
                  state={props.tab.overview}
                  selectedNs={selected?.id}
                  onAnswer={openQuestion}
                  onOpenAgent={(id) => props.onOpenAgent(id, `M · ${id}`)}
                  onClose={() => {
                    props.tab.overview.open = false;
                  }}
                />
              ) : null}
              <section class="nmk-page__section" aria-label={selected?.label}>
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
