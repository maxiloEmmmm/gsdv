/**
 * A drawing board (```svg) as gsdv sends it: a normalized SVG document in which nothing runs and nothing
 * leads outside, and, for a new version, the way each layer goes there from the version before. The page
 * reads no source; it puts the document in and moves its layers. A version that comes while the board
 * still moves starts from where everything is just then (the same rules as `svgboard::play`).
 */
import { t } from "../i18n.js";

/** The way through a change: slow, fast, slow; `svgboard::play::ease`. */
function ease(at) {
  return at < 0.5 ? 4 * at ** 3 : 1 - (-2 * at + 2) ** 3 / 2;
}

/** A times B for transforms [a, b, c, d, e, f]. */
function times([a, b, c, d, e, f], [g, h, i, j, k, l]) {
  return [a * g + c * h, b * g + d * h, a * i + c * j, b * i + d * j, a * k + c * l + e, b * k + d * l + f];
}

const STILL = [1, 0, 0, 1, 0, 0];

/** Straight from one list of numbers to another. Example: ([0], [10], 0.5) -> [5]. */
function mix(from, to, at) {
  return from.map((value, index) => value + (to[index] - value) * at);
}

/** Where a layer is when its change is `at` (0 to 1) of the way: { transform, opacity }. */
function stateOf(sprite, at) {
  const { frames } = sprite;
  let next = frames.findIndex((frame) => frame[0] >= at);
  next = next < 0 ? frames.length - 1 : Math.max(next, 1);
  const [from, to] = [frames[next - 1], frames[next]];
  const share = Math.min(Math.max((at - from[0]) / (to[0] - from[0] || 1), 0), 1);
  const numbers = mix(from, to, share);
  const own = numbers.slice(1, 7);
  // How far from the way's start it stood when the change began; gone at the end.
  const lead = mix(sprite.lead, STILL, at);
  return {
    transform: sprite.lead === STILL ? own : times(lead, own),
    opacity: Math.min(Math.max(numbers[7] + sprite.leadOpacity * (1 - at), 0), 1),
  };
}

/** A layer that stays where it is, `opacity` to `end`. */
function resting(element, index, opacity, transform = STILL, end = opacity) {
  return {
    element,
    index,
    fresh: true,
    frames: [
      [0, ...transform, opacity],
      [1, ...transform, end],
    ],
    lead: STILL,
    leadOpacity: 0,
  };
}

/** The document of a board as elements of this page. Throws what is wrong with it. */
function documentOf(svg) {
  const parsed = new DOMParser().parseFromString(svg, "image/svg+xml");
  const root = parsed.documentElement;
  if (root.nodeName !== "svg" || parsed.querySelector("parsererror")) {
    throw new Error("not an SVG document");
  }
  return document.importNode(root, true);
}

/** The layers of a document by their number. */
function layersOf(root) {
  const layers = [];
  for (const layer of root.querySelectorAll(":scope > g[data-layer]")) {
    layers[Number(layer.dataset.layer)] = layer;
  }
  return layers;
}

/** A layer's own opacity in its document. Example: `<g data-layer="1" opacity="0.5">` -> 0.5. */
function opacityOf(layer) {
  return Number(layer.getAttribute("opacity") ?? 1);
}

/** The web address a click there opens; null for any other link. Example: "docs/a.md" -> null. */
export function webAddress(target) {
  const link = target?.closest?.("[data-link]")?.dataset.link ?? "";
  return /^https?:\/\//i.test(link) ? link : null;
}

/**
 * Puts a board into an element and returns how to give it the next version.
 *
 * Example: { version: 7, svg: "<svg …>" } -> the drawing; then { version: 8, svg, change: { from: 7, … } } ->
 * its layers go to their new places.
 */
export async function drawBoard(element, first) {
  /**
   * What is shown: version, document, root element, the layers' own opacities, the sprites (lowest first), the
   * paints of versions still seen, begin and length of the change.
   */
  let shown = null;
  let frame = 0;
  const notes = document.createElement("div");
  notes.className = "nmk-figure__notes";

  /** How far the present change is. */
  function progress(now = performance.now()) {
    return shown.length ? ease(Math.min((now - shown.begun) / shown.length, 1)) : 1;
  }

  /** Puts every layer where it is now; again until the change is over. */
  function paint() {
    frame = 0;
    const at = progress();
    for (const sprite of shown.sprites) {
      const { transform, opacity } = stateOf(sprite, at);
      sprite.element.setAttribute("transform", `matrix(${transform.join(" ")})`);
      sprite.element.setAttribute("opacity", String(opacity));
    }
    if (at < 1) {
      frame = requestAnimationFrame(paint);
      return;
    }
    // Over: what has gone leaves the page, with the paints it used.
    shown.length = 0;
    shown.sprites = shown.sprites.filter((sprite) => sprite.fresh || (sprite.element.remove(), false));
    shown.old.forEach((defs) => defs.remove());
    shown.old = [];
  }

  /** The layers of `root` and those of what is shown now, on the way `change` tells. */
  function onTheWay(root, layers, change) {
    const at = progress();
    const now = [];
    const left = [];
    const under = [];
    for (const sprite of shown.sprites) {
      const state = stateOf(sprite, at);
      if (sprite.fresh) {
        now[sprite.index] = { ...state, element: sprite.element };
        under.push(...left.splice(0).map((one) => [sprite.index, one]));
      } else if (state.opacity > 0.01) {
        // It was going already: it goes on fading where it is.
        const going = resting(sprite.element, sprite.index, state.opacity, state.transform, 0);
        left.push({ ...going, fresh: false });
      } else {
        sprite.element.remove();
      }
    }
    under.push(...left.map((one) => [null, one]));
    const placed = new Set();
    const sprites = [];
    for (const step of change.steps) {
      const old = step.side === "old";
      const was = old ? step.index : step.before;
      if (was !== null) {
        placed.add(was);
        while (under.length && placed.has(under[0][0])) {
          sprites.push(under.shift()[1]);
        }
      }
      const caught = was === null ? null : now[was];
      const own = caught && !step.over ? caught.opacity - shown.opacities[was] : 0;
      sprites.push({
        element: old ? caught.element : layers[step.index],
        index: step.index,
        fresh: !old,
        frames: step.frames,
        lead: caught && caught.transform.some((n, i) => Math.abs(n - STILL[i]) > 1e-4) ? caught.transform : STILL,
        leadOpacity: own,
      });
    }
    sprites.push(...under.map(([, one]) => one));
    return sprites;
  }

  /** Shows a version: at once, or on the way from the one before when `board` tells it. */
  function show(board) {
    if (board.error) {
      throw new Error(board.error);
    }
    if (!board.svg || shown?.svg === board.svg) {
      return;
    }
    const root = documentOf(board.svg);
    const layers = layersOf(root);
    const opacities = layers.map(opacityOf);
    const calm = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const moves = shown && !calm && board.change?.from === shown.version;
    const sprites = moves
      ? onTheWay(root, layers, board.change)
      : layers.map((layer, index) => resting(layer, index, opacities[index]));
    const old = moves ? [...shown.old, ...shown.root.querySelectorAll(":scope > defs")] : [];
    const hits = root.querySelector(":scope > [data-hits]");
    // In drawing order, below the hints; the paints of the old version stay while it is seen.
    root.prepend(...old);
    for (const sprite of sprites) {
      root.insertBefore(sprite.element, hits);
    }
    cancelAnimationFrame(frame);
    shown = {
      version: board.version,
      svg: board.svg,
      root,
      opacities,
      sprites,
      old,
      begun: performance.now(),
      length: moves ? board.change.duration_ms : 0,
    };
    element.classList.toggle("nmk-figure__draw--light", board.paper);
    for (const area of root.querySelectorAll("[data-link]")) {
      area.classList.toggle("nmk-figure__link", Boolean(webAddress(area)));
    }
    notes.textContent = board.notes.length ? `ⓘ ${t("Not drawn")}: ${board.notes.join("; ")}` : "";
    element.replaceChildren(root, ...(notes.textContent ? [notes] : []));
    paint();
  }

  show(first);
  return {
    update: async (next) => show(next),
    resize: () => {},
    destroy: () => {
      cancelAnimationFrame(frame);
      element.classList.remove("nmk-figure__draw--light");
      element.replaceChildren();
    },
  };
}
