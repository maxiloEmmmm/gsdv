import { defineComponent, onBeforeUnmount, onMounted, ref, shallowRef, Teleport, watch } from "vue";
import { webAddress } from "../figures/board";
import { drawFigure } from "../figures/draw";
import { t } from "../i18n.js";

/** Farthest a pointer moves in a click, in CSS pixels; more is a drag. */
const CLICK_SLOP = 5;

/**
 * One drawing of a figure, redrawn in place when its source changes; what cannot be drawn shows why.
 *
 * Example: kind "g6" with a graph's JSON -> the graph; broken JSON -> the parser's message.
 */
const FigureDrawing = defineComponent({
  name: "FigureDrawing",
  props: {
    kind: { type: String, required: true },
    source: { type: [String, Object], required: true },
    full: { type: Boolean, default: false },
  },
  setup(props) {
    const element = ref(null);
    const error = ref("");
    const drawing = shallowRef(null);
    let gone = false;
    let sizes = null;
    // One step after the other: a source that changes while the figure loads is drawn after it.
    let steps = Promise.resolve();

    /** Draws the present source, once per call of `step`. */
    function step() {
      const { source } = props;
      steps = steps.then(async () => {
        if (gone || source !== props.source) {
          return;
        }
        try {
          if (drawing.value) {
            await drawing.value.update(source);
          } else {
            drawing.value = await drawFigure(element.value, props.kind, source, props.full);
          }
          error.value = "";
        } catch (failure) {
          drawing.value?.destroy();
          drawing.value = null;
          element.value?.replaceChildren();
          error.value = failure instanceof Error ? failure.message : String(failure);
        }
        if (gone) {
          drawing.value?.destroy();
        }
      });
    }

    onMounted(() => {
      step();
      let width = element.value.clientWidth;
      sizes = new ResizeObserver(() => {
        const now = element.value?.clientWidth;
        if (now && now !== width) {
          width = now;
          steps = steps.then(() => drawing.value?.resize()).catch(() => {});
        }
      });
      sizes.observe(element.value);
    });
    watch(() => props.source, step);
    onBeforeUnmount(() => {
      gone = true;
      sizes?.disconnect();
      steps = steps.then(() => {
        drawing.value?.destroy();
        drawing.value = null;
      });
    });

    return () => (
      <div class={["nmk-figure__drawing", props.full && "nmk-figure__drawing--full"]}>
        <div
          class="nmk-figure__draw"
          ref={element}
          hidden={Boolean(error.value)}
          onClick={(event) => {
            const address = webAddress(event.target);
            if (address) {
              window.open(address, "_blank", "noopener,noreferrer");
            }
          }}
        />
        {error.value ? (
          <pre class="nmk-figure__error">
            {t("This figure cannot be drawn")}: {error.value}
          </pre>
        ) : null}
      </div>
    );
  },
});

/**
 * A figure of a Live Panel: chart, g6, mermaid, image, or a drawing board, whose `source` is the block.
 * A click shows it over the whole page, where a graph can be dragged and zoomed; Esc or × leads back. A
 * drag is not a click, and a click on a web link of a board opens that.
 *
 * Example: a chart block -> the chart in the panel; clicked -> the same chart as large as the page.
 */
export default defineComponent({
  name: "NmkFigure",
  props: {
    kind: { type: String, required: true },
    source: { type: [String, Object], required: true },
  },
  setup(props) {
    const full = ref(false);
    let pressed = null;

    /** Esc closes the large figure, and nothing behind it hears the key. */
    function onKey(event) {
      if (event.key === "Escape") {
        event.stopPropagation();
        full.value = false;
      }
    }
    watch(full, (open) => {
      if (open) {
        window.addEventListener("keydown", onKey, true);
      } else {
        window.removeEventListener("keydown", onKey, true);
      }
    });
    onBeforeUnmount(() => window.removeEventListener("keydown", onKey, true));

    return () => (
      <div
        class="nmk-figure"
        data-kind={props.kind}
        onPointerdown={(event) => {
          pressed = event.button === 0 ? [event.clientX, event.clientY] : null;
        }}
        onPointerup={(event) => {
          const near = pressed && Math.hypot(event.clientX - pressed[0], event.clientY - pressed[1]) <= CLICK_SLOP;
          pressed = null;
          if (near && props.source && !webAddress(event.target)) {
            full.value = true;
          }
        }}
      >
        {props.source ? (
          <FigureDrawing kind={props.kind} source={props.source} />
        ) : (
          <span class="nmk-figure__waiting">{t("Loading")}</span>
        )}
        {full.value ? (
          <Teleport to="body">
            <div class="nmk-figure__full">
              <FigureDrawing kind={props.kind} source={props.source} full />
              <button
                type="button"
                class="nmk-figure__close"
                aria-label={t("Close figure")}
                onClick={() => {
                  full.value = false;
                }}
              >
                ×
              </button>
            </div>
          </Teleport>
        ) : null}
      </div>
    );
  },
});
