import { defineComponent, onBeforeUnmount, onMounted, ref } from "vue";
import { t } from "../i18n.js";

const RECONNECT_MS = 2000;
/** How often the ages are written anew. */
const AGE_MS = 20_000;

/** How much of a machine is taken, before translation. */
const TAKEN = {
  free: "Free",
  partly: "Partly in use",
  whole: "Whole machine in use",
  off: "Out of use",
};

/** What shows instead of machines, before translation. */
const SAY = {
  waiting: "Reading the machines...",
  local: "This workspace tests on this computer only",
  unsettled: "How tests use machines is not settled yet",
};

/**
 * How long ago a time was, as the desktop words it.
 *
 * Example: 12 minutes ago -> "12 min ago"; 20 s ago -> "just now"; null -> "".
 */
function ago(now, at) {
  if (at === null) {
    return "";
  }
  const minutes = Math.max(0, Math.floor((now - at) / 60_000));
  if (minutes === 0) {
    return t("just now");
  }
  if (minutes < 120) {
    return t("{count} min ago", { count: minutes });
  }
  return minutes < 2880
    ? t("{count} h ago", { count: Math.floor(minutes / 60) })
    : t("{count} d ago", { count: Math.floor(minutes / 1440) });
}

/**
 * The names a holder holds, `*` in words. Example: ["*"] -> "the whole machine".
 */
function names(held) {
  return held.map((name) => (name === "*" ? t("the whole machine") : name)).join(t(", "));
}

/**
 * The tab 机器 of the NMK page: each machine with how much of it is taken and who holds something
 * there, in red once their time is over; an opened one says where it is and what each holds. Below
 * them is who waits for one and why. gsdv reads the machines only while this
 * is mounted and the browser shows the page.
 *
 * Props: `opened` are the names of the opened machines; `onTurn(name)` opens or closes one.
 */
export default defineComponent({
  name: "NmkMachines",
  props: {
    workspaceId: { type: String, required: true },
    opened: { type: Set, required: true },
    onTurn: { type: Function, required: true },
  },

  /**
   * Streams the machines and renders them.
   */
  setup(props) {
    const found = ref({ state: "waiting" });
    const now = ref(Date.now());
    let socket = null;
    let retry = 0;
    let clock = 0;

    /**
     * Ends the stream: gsdv stops reading.
     */
    function disconnect() {
      window.clearTimeout(retry);
      const last = socket;
      socket = null;
      last?.close();
    }

    /**
     * Opens the stream while the page is visible; gsdv sends the machines now and again on change.
     */
    function connect() {
      disconnect();
      if (document.visibilityState !== "visible") {
        return;
      }
      now.value = Date.now();
      const protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
      const params = new URLSearchParams({ workspace_id: props.workspaceId });
      const current = new WebSocket(
        `${protocol}//${window.location.host}/api/nmk/machines/ws?${params}`,
      );
      socket = current;
      current.onmessage = (event) => {
        found.value = JSON.parse(event.data);
        now.value = Date.now();
      };
      current.onclose = () => {
        if (socket === current) {
          retry = window.setTimeout(connect, RECONNECT_MS);
        }
      };
    }

    onMounted(() => {
      connect();
      document.addEventListener("visibilitychange", connect);
      clock = window.setInterval(() => {
        now.value = Date.now();
      }, AGE_MS);
    });
    onBeforeUnmount(() => {
      document.removeEventListener("visibilitychange", connect);
      window.clearInterval(clock);
      disconnect();
    });

    /**
     * Who holds something on a machine; in an opened one also what.
     */
    function renderHolder(holder, open) {
      return (
        <div
          class={["nmk-machines__holder", holder.late && "nmk-machines__holder--late"]}
          key={holder.who}
        >
          <span class="nmk-machines__who">{holder.who}</span>
          <span class="nmk-machines__what" title={holder.what}>{holder.what}</span>
          <span class="nmk-machines__age">{ago(now.value, holder.since)}</span>
          {open && holder.exclusive.length ? (
            <span class="nmk-machines__more">
              {t("Exclusive: {names}", { names: names(holder.exclusive) })}
            </span>
          ) : null}
          {open && holder.shared.length ? (
            <span class="nmk-machines__more">
              {t("Shared: {names}", { names: names(holder.shared) })}
            </span>
          ) : null}
        </div>
      );
    }

    /**
     * One machine with its holders.
     */
    function renderMachine(machine) {
      const open = props.opened.has(machine.name);
      const about = [machine.address, machine.about].filter(Boolean).join(" · ");
      return (
        <div class="nmk-machines__machine" key={machine.name} data-machine={machine.name}>
          <button
            type="button"
            class="nmk-machines__head"
            aria-expanded={open}
            onClick={() => props.onTurn(machine.name)}
          >
            <span class="nmk-page__caret">{open ? "▾" : "▸"}</span>
            <span class="nmk-machines__name">{machine.name}</span>
            <span class={`nmk-machines__taken nmk-machines__taken--${machine.taken}`}>
              {t(TAKEN[machine.taken])}
            </span>
          </button>
          {open && about ? <div class="nmk-machines__about">{about}</div> : null}
          {machine.holders.map((holder) => renderHolder(holder, open))}
        </div>
      );
    }

    /**
     * Who waits for a machine, if anybody does.
     */
    function renderQueue(queue, stopped) {
      if (!queue.length && !stopped) {
        return null;
      }
      const title = stopped ? "Queue ({count}), stopped" : "Queue ({count})";
      return (
        <div class="nmk-machines__queue">
          <div class={["nmk-machines__title", stopped && "nmk-machines__title--stopped"]}>
            {t(title, { count: queue.length })}
          </div>
          {queue.map((wait) => (
            <div class="nmk-machines__holder" key={wait.id} data-job={wait.id}>
              <span class="nmk-machines__who">{wait.id}</span>
              <span class="nmk-machines__what" title={wait.what}>{wait.what}</span>
              <span class="nmk-machines__age">{ago(now.value, wait.since)}</span>
              <span class="nmk-machines__more">{wait.why}</span>
            </div>
          ))}
        </div>
      );
    }

    return () => {
      const { state, why, machines, queue, stopped } = found.value;
      if (state === "failed") {
        return <div class="nmk-page__error">{why}</div>;
      }
      if (state !== "listed") {
        return <div class="nmk-page__empty">{t(SAY[state])}</div>;
      }
      return machines.length ? (
        <div class="nmk-machines">
          {machines.map(renderMachine)}
          {renderQueue(queue, stopped)}
        </div>
      ) : (
        <div class="nmk-page__empty">{t("No machines registered")}</div>
      );
    };
  },
});
