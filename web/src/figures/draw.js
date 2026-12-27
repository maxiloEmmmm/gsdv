/**
 * Draws one figure of a Live Panel into an element. Each library is loaded by the first figure that
 * needs it.
 */
import { renderMermaid } from "../sessionMermaid";
import { drawBoard } from "./board";
import { chartOptions, graphOptions } from "./spec";

/** Height of a graph on the page before its shape is known, and the most it takes there. */
const GRAPH_HEIGHT = 360;

/** Free space around a graph, both sides together. */
const MARGIN = 32;

/** A chart (AntV G2). `full` takes the element's height instead of the spec's. */
async function drawChart(element, source, full) {
  const { Chart } = await import("@antv/g2");
  const height = (spec) => (full ? element.clientHeight : spec.height);
  let spec = chartOptions(source);
  element.classList.toggle("nmk-figure__draw--light", spec.light);
  const chart = new Chart({ container: element, autoFit: true, height: height(spec) });
  chart.options(spec.options);
  await chart.render();
  return {
    // The marks move to the new rows.
    async update(next) {
      spec = chartOptions(next);
      element.classList.toggle("nmk-figure__draw--light", spec.light);
      chart.options({ ...spec.options, height: height(spec) });
      await chart.render();
    },
    resize: () => chart.forceFit(),
    destroy: () => chart.destroy(),
  };
}

/** Dashes and speed (px/s) of a flowing edge. Example: 20 -> { dash: [10, 10], speed: 20 }. */
function flowOf(style) {
  const { flow } = style;
  const { speed = 40, dash = style.lineDash || [10, 10] } =
    typeof flow === "number" ? { speed: flow } : typeof flow === "object" ? flow : {};
  return { speed, dash: Array.isArray(dash) ? dash : [dash, dash] };
}

/** Sets the motion of a graph going: `flow` on edges, `breathe` and `ripple` on nodes (motion.md). */
function startMotion(graph) {
  const shape = (id, name) => graph.context.element.getElement(id)?.getShape(name);
  for (const { id } of graph.getEdgeData()) {
    const style = graph.getElementRenderStyle(id);
    if (style.flow) {
      const { speed, dash } = flowOf(style);
      const round = dash.reduce((sum, part) => sum + part, 0) * 2;
      const key = shape(id, "key");
      key?.attr("lineDash", dash);
      if (speed !== 0) {
        key?.animate(
          [{ lineDashOffset: speed > 0 ? round : 0 }, { lineDashOffset: speed > 0 ? 0 : round }],
          { duration: (round / Math.abs(speed)) * 1000, iterations: Infinity },
        );
      }
    }
  }
  for (const { id } of graph.getNodeData()) {
    const { breathe, ripple } = graph.getElementRenderStyle(id);
    if (breathe) {
      const { width = 20, period = 1000 } = breathe;
      shape(id, "halo")?.animate([{ lineWidth: 0 }, { lineWidth: width }], {
        duration: period,
        iterations: Infinity,
        direction: "alternate",
      });
    } else if (ripple) {
      const { spread = 25, period = 5000, rings = 5 } = ripple;
      shape(id, "halo")?.animate(
        [{ lineWidth: 0, strokeOpacity: 0.5 }, { lineWidth: spread * 2, strokeOpacity: 0 }],
        { duration: (period / rings) * 2, iterations: Infinity },
      );
    }
  }
}

/** A graph (AntV G6), as high as its shape needs at the element's width. */
async function drawGraph(element, source, full) {
  const { Graph, treeToGraphData } = await import("@antv/g6");
  element.style.height = full ? "100%" : `${GRAPH_HEIGHT}px`;
  const graph = new Graph({ container: element, ...graphOptions(source, full, treeToGraphData) });
  await graph.render();
  /**
   * Fits the graph in the element's width and gives the page no more height than it fills. A small one
   * keeps its size there, and grows up to twice over the whole page.
   */
  async function fit() {
    const { min, max } = graph.getCanvas().getBounds("elements");
    const [width, height] = [Math.max(max[0] - min[0], 1), Math.max(max[1] - min[1], 1)];
    let zoom = Math.min(full ? 2 : 1, (element.clientWidth - MARGIN) / width);
    if (!full) {
      element.style.height = `${Math.round(Math.min(Math.max(height * zoom + MARGIN, 80), GRAPH_HEIGHT))}px`;
    }
    zoom = Math.min(zoom, (element.clientHeight - MARGIN) / height);
    graph.resize(element.clientWidth, element.clientHeight);
    await graph.zoomTo(zoom, false);
    await graph.fitCenter(false);
  }
  await fit();
  startMotion(graph);
  return {
    async update(next) {
      graph.setOptions(graphOptions(next, full, treeToGraphData));
      await graph.render();
      await fit();
      startMotion(graph);
    },
    resize: fit,
    destroy: () => graph.destroy(),
  };
}

/** A Mermaid diagram as SVG. */
async function drawMermaid(element, source) {
  const draw = async (text) => {
    const { svg, bindFunctions } = await renderMermaid(text);
    element.innerHTML = svg;
    bindFunctions?.(element);
  };
  await draw(source);
  return { update: draw, resize: () => {}, destroy: () => element.replaceChildren() };
}

/** An image file of the panel; `source` is its URL here. */
async function drawImage(element, source) {
  const image = document.createElement("img");
  image.alt = "";
  const load = async (url) => {
    image.src = url;
    await image.decode();
  };
  await load(source);
  element.replaceChildren(image);
  return { update: load, resize: () => {}, destroy: () => element.replaceChildren() };
}

const DRAW = { chart: drawChart, g6: drawGraph, mermaid: drawMermaid, image: drawImage, board: drawBoard };

/**
 * Draws a figure and returns how to give it another source, fit it to its element and drop it.
 *
 * Example: (element, "chart", '{"type":"interval",…}', false) -> bars in the element.
 */
export function drawFigure(element, kind, source, full) {
  return DRAW[kind](element, source, full);
}
