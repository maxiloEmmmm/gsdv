import { computed, defineComponent, onBeforeUnmount, onMounted, ref } from "vue";
import { t } from "../i18n.js";

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
/** The zoom steps: how much past shows. The same as core's `nmk_overview/window.rs`. */
const SPANS = [
  [30 * MINUTE, "30m"],
  [2 * HOUR, "2h"],
  [8 * HOUR, "8h"],
  [DAY, "24h"],
  [7 * DAY, "7d"],
];
/** Distances between two times on the axis; the first that leaves room is taken. */
const STEPS = [1, 5, 10, 15, 30, 60, 120, 180, 360, 720, 1440, 2880, 10080].map((m) => m * MINUTE);
/** Share of the plot right of now, for what comes next and what is wanted. */
const AHEAD = 0.4;
/** Pixels between two times on the axis. */
const TICK = 64;
const RECONNECT_MS = 2000;

/** The name of a phase before translation, e.g. dev -> "Develop". */
const PHASES = {
  dev: "Develop",
  verify: "Verify",
  land: "Land",
  you: "For you",
  stuck: "Stuck",
  wait: "Wait",
};

/**
 * How long something took, as the desktop words it.
 *
 * Example: 42_000 -> "42s"; 750_000 -> "12m"; 11_100_000 -> "3h05m"; 180_000_000 -> "2d2h".
 */
function duration(ms) {
  const seconds = Math.max(0, Math.floor(ms / 1000));
  const minutes = Math.floor(seconds / 60);
  const hours = Math.floor(minutes / 60);
  if (seconds < 60) {
    return `${seconds}s`;
  }
  if (minutes < 60) {
    return `${minutes}m`;
  }
  return hours < 24
    ? `${hours}h${String(minutes % 60).padStart(2, "0")}m`
    : `${Math.floor(hours / 24)}d${hours % 24}h`;
}

/**
 * A local time, or its date at midnight and for steps of a day.
 *
 * Example: (21:30, false) -> "21:30"; (00:00, false) -> "12-22".
 */
function timeLabel(at, byDay) {
  const time = new Date(at);
  const pad = (value) => String(value).padStart(2, "0");
  return byDay || (time.getHours() === 0 && time.getMinutes() === 0)
    ? `${pad(time.getMonth() + 1)}-${pad(time.getDate())}`
    : `${pad(time.getHours())}:${pad(time.getMinutes())}`;
}

/**
 * The overview page of one workspace (docs/nmk-v2.md §7): a tab per NS, the timeline with a row
 * per piece of work, the now line, what waiting rows want and the next steps right of it, and
 * the strip of the selected row. The rows come from gsdv's shared model; the page only places
 * them and moves its now line.
 *
 * Props: `state` keeps tab, zoom, pan and selection across page switches; `onAnswer(id)` runs the
 * 待确认 click of a question; `onOpenAgent(id)` opens an M's conversation.
 */
export default defineComponent({
  name: "NmkOverview",
  props: {
    workspaceId: { type: String, required: true },
    state: { type: Object, required: true },
    selectedNs: { type: String, default: "" },
    onAnswer: { type: Function, required: true },
    onOpenAgent: { type: Function, required: true },
    onClose: { type: Function, required: true },
  },

  /**
   * Streams the model and renders it.
   */
  setup(props) {
    const model = ref(null);
    const now = ref(Date.now());
    const width = ref(0);
    const plot = ref(null);
    let socket = null;
    let retry = 0;
    let clock = 0;
    let closing = false;
    let resize = null;
    // How far gsdv's clock is ahead of this browser's, in ms.
    let skew = 0;
    let dragged = null;
    let turned = 0;

    if (!props.state.ns) {
      props.state.ns = props.selectedNs;
    }

    const shown = computed(() => {
      const all = model.value?.ns ?? [];
      return all.find((ns) => ns.id === props.state.ns) ?? all[0];
    });
    const axis = computed(() => {
      const span = SPANS[props.state.zoom][0];
      const past = Math.max(1, width.value * (1 - AHEAD));
      const perMs = past / span;
      const nowX = past + props.state.back * perMs;
      return { perMs, nowX, x: (at) => nowX - (now.value - at) * perMs };
    });

    /**
     * Moves the now line when it would look different, at most once a second, and only while the
     * page is visible and something on it grows.
     */
    function tick() {
      window.clearTimeout(clock);
      const live = shown.value?.rows.some((row) => row.bars.length && row.bars.at(-1).to === null);
      if (closing || document.visibilityState !== "visible" || !live) {
        return;
      }
      const row = selectedRow();
      const last = row?.bars.at(-1);
      const young = last && last.to === null && now.value - last.from < MINUTE;
      const wait = young ? 1000 : Math.min(30_000, Math.max(1000, 1 / axis.value.perMs));
      clock = window.setTimeout(refresh, wait);
    }

    /**
     * Reads the clock again, e.g. when the browser tab comes back.
     */
    function refresh() {
      now.value = Date.now() + skew;
      tick();
    }

    /**
     * Opens the model stream; gsdv sends it now and again on change.
     */
    function connect() {
      const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
      const params = new URLSearchParams({ workspace_id: props.workspaceId });
      const current = new WebSocket(
        `${protocol}//${window.location.host}/api/nmk/overview/ws?${params}`,
      );
      socket = current;
      current.onmessage = (event) => {
        model.value = JSON.parse(event.data);
        refresh();
      };
      current.onclose = () => {
        if (!closing) {
          retry = window.setTimeout(connect, RECONNECT_MS);
        }
      };
    }

    onMounted(async () => {
      resize = new ResizeObserver(([entry]) => {
        width.value = entry.contentRect.width;
      });
      connect();
      document.addEventListener("visibilitychange", refresh);
      const response = await fetch("/", { method: "HEAD" }).catch(() => null);
      const theirs = Date.parse(response?.headers.get("date") ?? "");
      if (Math.abs(theirs - Date.now()) > 5000) {
        skew = theirs - Date.now();
        refresh();
      }
    });
    onBeforeUnmount(() => {
      closing = true;
      window.clearTimeout(clock);
      window.clearTimeout(retry);
      document.removeEventListener("visibilitychange", refresh);
      resize?.disconnect();
      socket?.close();
    });

    /**
     * Watches the plot's width once it is in the page.
     */
    function plotElement(element) {
      if (element && element !== plot.value) {
        plot.value = element;
        resize?.observe(element);
      }
    }

    /**
     * The selected row while the shown NS still has it.
     */
    function selectedRow() {
      return shown.value?.rows.find((row) => row.key === props.state.selected);
    }

    /**
     * One zoom step out (more time) or in. Example: 2h, true -> 8h.
     */
    function zoom(out) {
      props.state.zoom = Math.min(SPANS.length - 1, Math.max(0, props.state.zoom + (out ? 1 : -1)));
      tick();
    }

    /**
     * Moves the window by pixels: right shows older times, at most until the oldest work stands
     * at the now line's place.
     */
    function pan(pixels) {
      const starts = shown.value.rows.flatMap((row) => (row.bars.length ? [row.bars[0].from] : []));
      const oldest = Math.min(now.value, ...starts);
      const back = props.state.back + pixels / axis.value.perMs;
      props.state.back = Math.min(now.value - oldest, Math.max(0, back));
    }

    /**
     * Ctrl + wheel zooms, a sideways or Shift wheel pans; else the rows scroll.
     */
    function wheel(event) {
      if (event.ctrlKey || event.metaKey) {
        event.preventDefault();
        turned += event.deltaY;
        if (Math.abs(turned) >= 40) {
          zoom(turned > 0);
          turned = 0;
        }
      } else if (Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
        event.preventDefault();
        pan(-event.deltaX);
      }
    }

    /**
     * Keeps a drag of the plot: pointer down, moves, up.
     */
    const drag = {
      onPointerdown: (event) => {
        dragged = event.button === 0 ? event.clientX : null;
      },
      onPointermove: (event) => {
        if (dragged === null || event.buttons === 0) {
          return;
        }
        if (Math.abs(event.clientX - dragged) > 2) {
          pan(event.clientX - dragged);
          dragged = event.clientX;
        }
      },
      onPointerup: () => {
        dragged = null;
      },
    };

    /**
     * The tab line: every NS with its orange and red counts; the finished steps at its end.
     */
    function renderTabs(ns) {
      return (
        <div class="nmk-overview__tabs">
          <div class="nmk-overview__tab-list" role="tablist">
            {model.value.ns.map((item) => (
              <button
                type="button"
                role="tab"
                key={item.id}
                data-overview-ns={item.id}
                aria-selected={item.id === ns.id}
                class={{ "nmk-overview__tab": true, "nmk-overview__tab--on": item.id === ns.id }}
                onClick={() => {
                  props.state.ns = item.id;
                  props.state.selected = "";
                  tick();
                }}
              >
                {item.label}
                {item.you ? (
                  <span class="nmk-overview__count nmk-overview__count--you">{item.you}</span>
                ) : null}
                {item.stuck ? (
                  <span class="nmk-overview__count nmk-overview__count--stuck">{item.stuck}</span>
                ) : null}
              </button>
            ))}
          </div>
          <span class="nmk-overview__steps">
            {ns.done}/{ns.steps}
          </span>
          <button
            type="button"
            class="nmk-overview__tool"
            aria-label={t("Close overview")}
            onClick={props.onClose}
          >
            ×
          </button>
        </div>
      );
    }

    /**
     * The local times on the axis, at least TICK pixels apart, none beside the clock of now.
     */
    function ticks() {
      const { perMs, nowX, x } = axis.value;
      const step = STEPS.find((item) => item * perMs >= TICK) ?? STEPS.at(-1);
      const from = now.value - nowX / perMs;
      const inside = nowX < width.value;
      const midnight = new Date(from).setHours(0, 0, 0, 0);
      const items = [];
      for (let at = midnight; at <= now.value; at += step) {
        const left = x(at);
        if (left >= 14 && left <= width.value - 14 && !(inside && left > nowX - 48)) {
          items.push({ left, label: timeLabel(at, step >= DAY) });
        }
      }
      return items;
    }

    /**
     * The axis over the rows: zoom, times, the clock of now, what the plain colors mean.
     */
    function renderAxis() {
      const inside = axis.value.nowX < width.value;
      return (
        <div class="nmk-overview__axis">
          <div class="nmk-overview__title nmk-overview__zoom">
            <button
              type="button"
              class="nmk-overview__tool"
              aria-label={t("Zoom out")}
              onClick={() => zoom(true)}
            >
              −
            </button>
            <span class="nmk-overview__span">{SPANS[props.state.zoom][1]}</span>
            <button
              type="button"
              class="nmk-overview__tool"
              aria-label={t("Zoom in")}
              onClick={() => zoom(false)}
            >
              +
            </button>
          </div>
          <div class="nmk-overview__plot" ref={plotElement}>
            {ticks().map((tick_) => (
              <span class="nmk-overview__tick" key={tick_.left} style={{ left: `${tick_.left}px` }}>
                {tick_.label}
              </span>
            ))}
            {inside ? (
              <span
                class="nmk-overview__tick nmk-overview__tick--now"
                style={{ left: `${axis.value.nowX}px` }}
              >
                {timeLabel(now.value, false)}
              </span>
            ) : null}
            {props.state.back > 0 ? (
              <button
                type="button"
                class="nmk-overview__back"
                onClick={() => {
                  props.state.back = 0;
                }}
              >
                {t("Back to now")}
              </button>
            ) : width.value >= 480 ? (
              <span class="nmk-overview__legend">
                {["dev", "verify", "land"].map((phase) => (
                  <span key={phase}>
                    <i class={`nmk-overview__key nmk-overview__bar--${phase}`} />
                    {t(PHASES[phase])}
                  </span>
                ))}
              </span>
            ) : null}
          </div>
        </div>
      );
    }

    /**
     * One row: its title, its bars, the gray bar of a step not started and the text behind; a
     * click on what waits for the user answers it, elsewhere the row is selected.
     */
    function renderRow(row, columns) {
      const { nowX, x } = axis.value;
      const inside = nowX < width.value;
      let after = nowX + 10;
      let step = null;
      if (row.column !== undefined) {
        // Equal bars, narrower the more columns there are, so that words still fit behind.
        const room = Math.max(0, width.value - after - 110);
        const each = Math.min(76, Math.max(20, room / (columns + 1)));
        after += Math.min(row.column, Math.max(0, Math.floor((room - each) / each))) * each;
        step = { left: `${after}px`, width: `${each - 4}px` };
        after += each + 4;
      }
      return (
        <div
          key={row.key}
          data-row={row.key}
          class={{
            "nmk-overview__row": true,
            [`nmk-overview__row--${row.group}`]: true,
            "nmk-overview__row--on": row.key === props.state.selected,
          }}
          onClick={() => {
            props.state.selected = row.key;
            tick();
          }}
        >
          <div class="nmk-overview__title" title={row.title}>
            {row.title}
          </div>
          <div class="nmk-overview__plot">
            {row.bars.map((bar, index) => {
              const joins = row.bars[index - 1]?.to === bar.from;
              const joined = bar.to !== null && row.bars[index + 1]?.from === bar.to;
              // What is going on shows beside the now line, however short it is at this zoom.
              const from = bar.to === null ? Math.min(x(bar.from), nowX - 5) : x(bar.from);
              const left = Math.max(-4, from);
              const right = Math.min(width.value + 4, bar.to === null ? nowX : x(bar.to));
              const wide = Math.max(2, right - left);
              return right < 0 || left > width.value ? null : (
                <span
                  key={bar.from}
                  class={{
                    "nmk-overview__bar": true,
                    [`nmk-overview__bar--${bar.phase}`]: true,
                    "nmk-overview__bar--first": !joins,
                    "nmk-overview__bar--last": !joined,
                  }}
                  style={{ left: `${left}px`, width: `${wide}px` }}
                >
                  {wide >= 48 ? <b>{t(PHASES[bar.phase])}</b> : null}
                </span>
              );
            })}
            {inside && step ? (
              <span
                class="nmk-overview__bar nmk-overview__bar--next nmk-overview__bar--first nmk-overview__bar--last"
                style={step}
              />
            ) : null}
            {inside && row.text ? (
              row.question ? (
                <button
                  type="button"
                  class="nmk-overview__text nmk-overview__text--ask"
                  data-question={row.question}
                  style={{ left: `${after}px`, maxWidth: `${Math.max(0, width.value - after)}px` }}
                  onClick={(event) => {
                    event.stopPropagation();
                    props.onAnswer(row.question);
                  }}
                >
                  {row.text}
                </button>
              ) : (
                <span class="nmk-overview__text" style={{ left: `${after}px` }}>
                  {row.text}
                </span>
              )
            ) : null}
          </div>
        </div>
      );
    }

    /**
     * The selected row's story: each phase with its length and what came of it; the last one in
     * full. Example: "开发 32m → 验证 3m 没过：用例「重名」 → 开发 23m → 等你 12m：覆盖还是改名？".
     */
    function story(row) {
      const parts = [];
      for (const bar of row.bars) {
        const took = (bar.to ?? now.value) - bar.from;
        const last = parts.at(-1);
        // A pause of gsdv splits a phase on the timeline, not in the story.
        if (last?.phase === bar.phase) {
          last.took += took;
          last.note = bar.note ?? last.note;
        } else {
          parts.push({ phase: bar.phase, took, note: bar.note });
        }
      }
      // The moments until a K took it are not worth a word once over.
      const told = parts.filter(
        (part, index) => part.phase !== "wait" || part.took >= MINUTE || index === parts.length - 1,
      );
      return told.map((part, index) => {
        const asks = ["you", "stuck", "wait"].includes(part.phase);
        const note = part.note && (index === told.length - 1 || !asks) ? part.note : "";
        const text = `${t(PHASES[part.phase])} ${duration(part.took)}`;
        return { phase: part.phase, text: note ? `${text}${asks ? "：" : " "}${note}` : text };
      });
    }

    /**
     * The strip of the selected row: title, M and time, what it opens, its story.
     */
    function renderStrip(row) {
      const first = row.bars[0];
      const end = row.bars.at(-1)?.to ?? now.value;
      const head = [
        row.title,
        row.m && !row.title.startsWith(row.m) ? row.m : "",
        first ? duration(end - first.from) : "",
        row.end,
      ].filter(Boolean);
      return (
        <div class="nmk-overview__strip">
          <div class="nmk-overview__strip-head">
            <strong>{head.join(" · ")}</strong>
            {row.question ? (
              <button type="button" class="nmk-page__primary" onClick={() => props.onAnswer(row.question)}>
                {t("Answer")}
              </button>
            ) : null}
            {row.m ? (
              <button type="button" class="nmk-page__open" onClick={() => props.onOpenAgent(row.m)}>
                {t("Conversation")}
              </button>
            ) : null}
          </div>
          <div class="nmk-overview__story">
            {row.bars.length
              ? story(row).map((part, index) => (
                  <span key={index}>
                    {index ? <span class="nmk-page__muted"> → </span> : null}
                    <span class={`nmk-overview__word--${part.phase}`}>{part.text}</span>
                  </span>
                ))
              : row.text}
          </div>
        </div>
      );
    }

    return () => {
      const ns = shown.value;
      if (!ns) {
        return <section class="nmk-overview" aria-label={t("Overview")} />;
      }
      const from = now.value - axis.value.nowX / axis.value.perMs;
      const rows = ns.rows.filter((row) => row.group !== "done" || row.bars.at(-1).to >= from);
      const earlier = ns.rows.length - rows.length;
      const columns = Math.max(0, ...ns.rows.map((row) => row.column ?? 0));
      const row = selectedRow();
      return (
        <section class="nmk-overview" aria-label={t("Overview")}>
          {renderTabs(ns)}
          {ns.rows.length ? (
            <div class="nmk-overview__timeline" onWheel={wheel} {...drag}>
              {renderAxis()}
              <div class="nmk-overview__rows">
                <div class="nmk-overview__canvas">
                  {rows.map((item) => renderRow(item, columns))}
                  {axis.value.nowX < width.value ? (
                    <div class="nmk-overview__now-lane" aria-hidden="true">
                      <div class="nmk-overview__title" />
                      <div class="nmk-overview__plot">
                        <i style={{ left: `${axis.value.nowX}px` }} />
                      </div>
                    </div>
                  ) : null}
                </div>
                {earlier ? (
                  <div class="nmk-overview__earlier">
                    {t("{count} finished earlier", { count: earlier })}
                  </div>
                ) : null}
              </div>
            </div>
          ) : (
            <div class="nmk-page__empty nmk-overview__none">{t("Nothing to do yet")}</div>
          )}
          {row ? renderStrip(row) : null}
        </section>
      );
    };
  },
});
