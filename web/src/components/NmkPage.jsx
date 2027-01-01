import { defineComponent, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { t } from "../i18n.js";
import NmkMachines from "./NmkMachines.jsx";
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
 * The title of an NS's main dialogue page; as over an agent on the desktop, the NS is not named.
 *
 * Example: { main: "c-main" } -> "Main dialogue (c-main)".
 */
export function nmkMainTitle(ns) {
  return `${t("Main dialogue")} (${ns.main})`;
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
 * Keeps the rows of a tree whose ancestors are all open, marking rows that fold.
 * `isOpen` tells whether a row is.
 *
 * Example: [repo(0), task(1)] with repo closed -> [repo(fold)].
 */
function visibleTreeRows(rows, isOpen) {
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
    const folded = folds && !isOpen(row);
    visible.push({ row, folds, folded });
    if (folded) {
      hiddenBelow = depth;
    }
  });
  return visible;
}

/** Key of the box 「显示已完成」 of tab N among the turned rows (`DONE_KEY` of gsdv). */
const DONE_KEY = "done documents";

/** Key of the box 「仅活跃」 of tab N among the turned rows (`ACTIVE_KEY` of gsdv). */
const ACTIVE_KEY = "active only";

/** Key of the box 「仅未激活」 (`IDLE_KEY` of gsdv); of it and 「仅活跃」 one is on at a time. */
const IDLE_KEY = "idle only";

/**
 * The lines `wanted` takes and the documents above them, without the boxes.
 *
 * Example: ([shop, 导出, its step, 退款], line is the step) -> shop, 导出, its step.
 */
function withAbove(all, wanted) {
  const kept = new Set();
  const above = [];
  for (const line of all.filter((row) => typeof row.check !== "boolean")) {
    above.length = Math.min(above.length, line.depth);
    above[line.depth] = line;
    if (wanted(line)) {
      above.forEach((row) => kept.add(row));
    }
  }
  return all.filter((line) => kept.has(line));
}

/**
 * The lines of tab N with 「仅活跃」 ticked: each row whose N runs or is `open`, and the documents above
 * them; none folds.
 *
 * Example: [box, shop, 导出 (its N runs), its step, 退款] -> shop, 导出.
 */
function activeNLines(all, open) {
  const lines = withAbove(all, (line) => line.n && (line.n.live.running || line.n.id === open));
  return lines.map((row) => ({ row, folds: false, folded: false }));
}

/**
 * The lines of tab N with 「仅未激活」 ticked: the steps not begun and the documents above them, folded as
 * ever; a closed row counts only these steps.
 *
 * Example: 导出 closed, 2 of its 5 steps not begun -> shop, 导出 2.
 */
function idleNLines(all, isOpen) {
  const lines = withAbove(all, (line) => line.idle);
  return visibleTreeRows(lines, isOpen).map((shown) => {
    const { row, folded } = shown;
    if (!folded) {
      return shown;
    }
    const at = lines.indexOf(row);
    const end = lines.findIndex((line, index) => index > at && line.depth <= row.depth);
    const under = lines.slice(at + 1, end < 0 ? undefined : end);
    const below = { steps: under.filter((line) => line.idle).length };
    return { ...shown, row: { ...row, below } };
  });
}

/**
 * The lines of tab N that show: the finished ones only while its box is ticked, none under a closed
 * row. `turned` holds the rows the user turned from how gsdv starts them (`fold`), `open` is the agent
 * whose page the user had open last.
 *
 * Example: ["显示已完成（1）", shop (open), 导出 (closed), its step, "✓ 退款" (done)], nothing turned ->
 * "显示已完成（1）", shop, 导出.
 */
function visibleNLines(all, turned, open) {
  const isOpen = (line) => Boolean(line.fold) !== turned.has(line.key);
  const boxes = all.filter((line) => line.key === ACTIVE_KEY || line.key === IDLE_KEY);
  const box = (row) => ({ row, folds: false, folded: false });
  // Without its box, which goes with the last such row, there is no way to untick it.
  const on = (key) => turned.has(key) && boxes.some((line) => line.key === key);
  if (on(ACTIVE_KEY)) {
    return [...boxes.map(box), ...activeNLines(all, open)];
  }
  if (on(IDLE_KEY)) {
    return [...boxes.map(box), ...idleNLines(all, isOpen)];
  }
  const ticked = turned.has(DONE_KEY);
  const lines = all.filter((line) => ticked || !line.done);
  return visibleTreeRows(lines, isOpen);
}

/**
 * How a line of tab N stands to agent `open`, whose page the user had open last: "here" on its own
 * row, "hides" on a closed row above it, else "".
 *
 * Example: 导出 closed, n5 of its step open -> "hides".
 */
function lineStands(lines, { row, folded }, open) {
  if (!open) {
    return "";
  }
  if (row.n?.id === open) {
    return "here";
  }
  if (!folded) {
    return "";
  }
  for (const line of lines.slice(lines.indexOf(row) + 1)) {
    if (line.depth <= row.depth) {
      break;
    }
    if (line.n?.id === open) {
      return "hides";
    }
  }
  return "";
}

/** Where this browser keeps the turned rows of a workspace's NMK page. */
const foldsKey = (workspaceId) => `gsdv.nmk.folds:${workspaceId}`;

/**
 * The rows this browser turned in a workspace's tab N, 文档 and 机器, each a set of its own.
 *
 * Example: nothing kept -> { n: Set {}, documents: Set {}, machines: Set {} }.
 */
export function keptFolds(workspaceId) {
  let kept = {};
  try {
    kept = JSON.parse(window.localStorage.getItem(foldsKey(workspaceId)) ?? "{}") ?? {};
  } catch (_error) {
    // Without storage every row is as it starts.
  }
  const set = (keys) => new Set(Array.isArray(keys) ? keys : []);
  return { n: set(kept.n), documents: set(kept.documents), machines: set(kept.machines) };
}

/**
 * The NMK page of one workspace (docs/nmk-v2.md §7): the halt banner, the NS as tabs with 「+ NS」
 * and 「概览」 (the overview page, beside the lists) at the end of their line, the shown NS's tabs
 * N / M / 文档 / 机器, and the global 待确认 list grouped by NS.
 *
 * Props: `tab` holds per-page view state (selected NS and tab, turned rows, the overview's
 * tab, window and selection, the + NS form) so it survives switching tabs; `openAgent` is the agent
 * whose page the user had open last, null once it is closed; `onOpenAgent(id, title)` opens an agent page.
 */
export default defineComponent({
  name: "NmkPage",
  props: {
    tab: { type: Object, required: true },
    openAgent: { type: String, default: null },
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
    const page = ref(null);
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
     * Example: task 导出 without an N -> POST open_node, page n3 "task · 导出 (n3)"; again -> page n3.
     */
    async function openN(ns, line) {
      const { n, key, title } = line;
      const id = n?.id ?? (await act({ type: "open_node", ns: ns.id, node: key }))?.agent;
      if (id) {
        props.onOpenAgent(id, `${title} (${id})`);
      }
    }

    /**
     * Click on the main dialogue of an NS: open its page here (the desktop keeps what it shows); it
     * starts with the first message. A refusal stays on this page.
     *
     * Example: Main -> the "Main dialogue (c-main)" page opens.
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
        const lines = (snapshot.value?.ns ?? []).flatMap((one) => one.n);
        const title = lines.find((line) => line.n?.id === done.agent)?.title ?? "N";
        props.onOpenAgent(
          done.agent,
          done.agent === ns.main ? nmkMainTitle(ns) : `${title} (${done.agent})`,
        );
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
     * Folds or unfolds a row of `tab` ("n", "documents" or "machines"), or turns the box of tab N; this browser
     * remembers it. The box 「显示已完成」 ticked closes every task among `lines`: it lists down to them.
     *
     * Example: ("n", "shop#p1/t1") -> the steps of t1 show, also after a reload.
     */
    function toggleRow(tab, key, lines = []) {
      const next = new Set(props.tab.folds[tab]);
      if (!next.delete(key)) {
        next.add(key);
        if (key === ACTIVE_KEY || key === IDLE_KEY) {
          next.delete(key === ACTIVE_KEY ? IDLE_KEY : ACTIVE_KEY);
        }
        if (key === DONE_KEY) {
          const tasks = lines.filter((line) => line.node && !line.step && line.fold === false);
          tasks.forEach((line) => next.delete(line.key));
        }
      }
      props.tab.folds = { ...props.tab.folds, [tab]: next };
      const kept = Object.entries(props.tab.folds).map(([name, keys]) => [name, [...keys]]);
      try {
        window.localStorage.setItem(
          foldsKey(props.tab.workspaceId),
          JSON.stringify(Object.fromEntries(kept)),
        );
      } catch (_error) {
        // Without storage the folds last as long as the page.
      }
    }

    // The row of the open agent comes into view once, when it first shows.
    let revealed = null;
    watch(
      () => [props.openAgent, snapshot.value, props.tab.selectedNs, props.tab.nsTab],
      async () => {
        await nextTick();
        const row = page.value?.querySelector(".nmk-page__row--here, .nmk-page__row--hides");
        if (row && revealed !== props.openAgent) {
          revealed = props.openAgent;
          row.scrollIntoView({ block: "nearest" });
        }
      },
    );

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
     * alarm marks; a bar while it has the open agent and another NS shows. A click only shows the NS; its main dialogue is the first row of its tab N.
     */
    function renderNsTab(ns, selected) {
      const own = [ns.main, ...ns.n.map((line) => line.n?.id), ...ns.m.map((m) => m.id)];
      const hides = ns !== selected && Boolean(props.openAgent) && own.includes(props.openAgent);
      return (
        <button
          type="button"
          role="tab"
          key={ns.id}
          class={{
            "nmk-page__ns": true,
            "nmk-page__ns--selected": ns === selected,
            "nmk-page__ns--hides": hides,
          }}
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
     * Tab N: the main dialogue, the boxes 「仅未激活」, 「仅活跃」 and 「显示已完成」, each document with its N's colored state glyph
     * and `>_`, the other N. A closed row says how many steps to do are under it, what they are at and
     * the most urgent N.
     */
    function renderN(ns, statuses) {
      const rows = visibleNLines(ns.n, props.tab.folds.n, props.openAgent);
      return (
        <div class="nmk-page__tree">
          <div
            key="main"
            class={{ "nmk-page__row": true, "nmk-page__row--here": props.openAgent === ns.main }}
            role="button"
            aria-label={t("Open {name}", { name: t("Main dialogue") })}
            onClick={() => openMain(ns)}
          >
            {renderLive(ns.main_live)}
            <span class="nmk-page__row-title">{t("Main dialogue")}</span>
            <span class="nmk-page__open">{">_"}</span>
          </div>
          {rows.map((shown) => {
            const { row, folds, folded } = shown;
            if (typeof row.check === "boolean") {
              return (
                <label key={row.key} class="nmk-page__row nmk-page__row--parked">
                  <input
                    type="checkbox"
                    checked={props.tab.folds.n.has(row.key)}
                    onChange={() => toggleRow("n", row.key, ns.n)}
                  />
                  <span class="nmk-page__row-title">{row.text}</span>
                </label>
              );
            }
            const opens = row.node || row.n;
            const step = typeof row.state === "string";
            const below = folded ? row.below : null;
            const live = below?.live ?? row.n?.live;
            const moving = below?.state ?? (below?.moving > 0 ? `↻${below.moving}` : "");
            const stands = lineStands(ns.n, shown, props.openAgent);
            return [
              <div
                key={row.key}
                class={{
                  "nmk-page__row": true,
                  "nmk-page__row--parked": (step && !row.n) || row.folder || row.file || (row.n && !row.n.live.running),
                  "nmk-page__row--here": stands === "here",
                  "nmk-page__row--hides": stands === "hides",
                }}
                data-node={row.node ? row.key : undefined}
                style={{ paddingLeft: `${8 + row.depth * 16}px` }}
                role="button"
                aria-label={opens ? t("Open {name}", { name: row.text }) : undefined}
                onClick={() => (opens ? openN(ns, row) : row.folder ? toggleRow("n", row.key) : undefined)}
              >
                <span
                  class="nmk-page__caret"
                  onClick={(event) => {
                    if (folds) {
                      event.stopPropagation();
                      toggleRow("n", row.key);
                    }
                  }}
                >
                  {folds ? (folded ? "▸" : "▾") : ""}
                </span>
                {live ? renderLive(live) : <span class="nmk-page__glyph" />}
                <span class="nmk-page__row-title">{row.text}</span>
                {below?.steps > 0 ? <span class="nmk-page__muted">{below.steps}</span> : null}
                {renderNoM(row, folded)}
                {moving ? <span class={["nmk-page__muted", `nmk-page__tint--${below.tint}`]}>{moving}</span> : null}
                {row.active && !row.no_m ? (
                  <span class="nmk-page__muted">{t("Active")}</span>
                ) : null}
                {row.state && !row.no_m ? (
                  <span class={["nmk-page__muted", `nmk-page__tint--${row.tint}`]}>{row.state}</span>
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
        <div
          class={{
            "nmk-page__agent-row": true,
            "nmk-page__row--here": props.openAgent === m.id,
          }}
          key={m.id}
        >
          {renderLive(m.live)}
          <span class="nmk-page__agent-name">
            {m.id} · {m.label}
          </span>
          <button
            type="button"
            class="nmk-page__open"
            aria-label={t("Open {name}", { name: m.id })}
            onClick={() => props.onOpenAgent(m.id, `M · ${m.label} (${m.id})`)}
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
              {flight.at ? <div class="nmk-page__status-line">{flight.at}</div> : null}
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
      const rows = visibleTreeRows(ns.tree, (row) => props.tab.folds.documents.has(row.node));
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
                  onClick={() => folds && toggleRow("documents", row.node)}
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
     * What a tab of the selected NS shows; the machines are the same under every NS.
     */
    function renderTab(key, ns, statuses) {
      switch (key) {
        case "m":
          return renderM(ns, statuses);
        case "documents":
          return renderDocuments(ns);
        case "machines":
          return (
            <NmkMachines
              workspaceId={props.tab.workspaceId}
              opened={props.tab.folds.machines}
              onTurn={(name) => toggleRow("machines", name)}
            />
          );
        default:
          return renderN(ns, statuses);
      }
    }

    /**
     * The selected NS's tabs N / M / 文档 / 机器.
     */
    function renderNsTabs(ns, statuses) {
      const tabs = [
        ["n", "N"],
        ["m", "M"],
        ["documents", t("Documents")],
        ["machines", t("Machines")],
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
            {renderTab(current, ns, statuses)}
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
        <div class="nmk-page" ref={page}>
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
                  onOpenAgent={(id) => {
                    const m = list.flatMap((ns) => ns.m).find((one) => one.id === id);
                    props.onOpenAgent(id, `M · ${m?.label ?? id} (${id})`);
                  }}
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
