/**
 * gsdv's figure sources as the options of the libraries they are written for: a ```chart is a G2 v5
 * spec and a ```g6 a G6 v5 options object, both JSON, with `{"expr": "…"}` for callbacks.
 */
import { compile, formatValue, isTimePattern, toDate } from "./expression";

/** Keys whose string is a format or an expression over `value`. */
const FORMATTERS = new Set(["labelFormatter", "formatter", "valueFormatter", "tickFormatter", "itemValueText"]);

/** Themes drawn for a white page; the others take the page's dark one. */
const LIGHT_THEMES = new Set(["light", "classic", "academy"]);

/** Marks that put a date in a band of its own, so it stays text. */
const BAND_MARKS = new Set(["interval", "cell", "heatmap", "boxplot", "box"]);

const ISO_DATE = /^\d{4}-\d{2}-\d{2}([T ]\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z|[+-]\d{2}:?\d{2})?)?$/;

/** Whether a JSON value is an object (not an array). */
function isObject(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

/**
 * A callback of G2: the row, its index, all rows; `value` is the first argument too.
 *
 * Example: chartCallback("d.a > 1 ? 'red' : 'gray'")({ a: 2 }, 0, rows) -> "red".
 */
function chartCallback(source) {
  const run = compile(source);
  return (d, i, data, channel) =>
    run({ d, datum: d, value: d, i, index: i, data, __data: data, channel, total: i });
}

/** A formatter string as a function. Example: ".1%" on 0.25 -> "25.0%"; "value + ' ms'" on 3 -> "3 ms". */
function formatter(pattern) {
  if (!isTimePattern(pattern)) {
    try {
      formatValue(0, pattern);
    } catch {
      return chartCallback(pattern);
    }
  }
  return (value) => formatValue(value, pattern);
}

/** A data transform's callback: an expression, or one per new field. */
function transformCallback(callback) {
  if (typeof callback === "string") {
    return chartCallback(callback);
  }
  if (isObject(callback) && typeof callback.expr !== "string") {
    const fields = Object.entries(callback).map(([name, source]) => [name, chartCallback(source.expr ?? source)]);
    return (row, i, data) => ({ ...row, ...Object.fromEntries(fields.map(([name, run]) => [name, run(row, i, data)])) });
  }
  return chartCallback(callback.expr);
}

/** Turns the expressions of a chart spec into functions. Example: {expr: "d.a"} -> (d) => d.a. */
function chartValue(value, key, place) {
  if (Array.isArray(value)) {
    return value.map((item) => chartValue(item, key, place));
  }
  if (typeof value === "string") {
    if (FORMATTERS.has(key)) {
      return formatter(value);
    }
    // An expression may stand without its wrapper where G2 takes a function.
    return place && /\bd(atum)?[.[]/.test(value) ? chartCallback(value) : value;
  }
  if (!isObject(value)) {
    return value;
  }
  if (typeof value.expr === "string") {
    return chartCallback(value.expr);
  }
  return Object.fromEntries(
    Object.entries(value)
      .filter(([name]) => name !== "terminal")
      .map(([name, item]) => {
        if (name === "data") {
          return [name, chartData(item)];
        }
        return [name, chartValue(item, name, place || ["encode", "style", "labels"].includes(name))];
      }),
  );
}

/** Rows given as plain values take the field `value`. Example: [12, 15] -> [{value: 12}, {value: 15}]. */
function valueRows(rows) {
  return rows.map((row) => (isObject(row) || Array.isArray(row) ? row : { value: row }));
}

/** The data of a view: rows as objects, transforms with their callbacks. */
function chartData(data) {
  if (Array.isArray(data)) {
    return valueRows(data);
  }
  if (!isObject(data)) {
    return data;
  }
  if (data.type === "fetch") {
    throw new Error(`a panel's chart has its rows inline, not in ${data.value}`);
  }
  if (!Array.isArray(data.transform)) {
    return data;
  }
  const transform = data.transform.map((step) =>
    step.callback === undefined ? step : { ...step, callback: transformCallback(step.callback) },
  );
  return { ...data, transform };
}

/** Views that lay out or play whole views, which take no theme from them. */
const HOLDS_VIEWS = new Set(["facetRect", "facetCircle", "repeatMatrix", "spaceFlex", "spaceLayer", "timingKeyframe"]);

/** Gives every view inside a composition the theme of the whole. */
function themed(view, theme) {
  const children = view.children?.map((child) => themed(HOLDS_VIEWS.has(view.type) ? { ...child, theme } : child, theme));
  return children ? { ...view, children } : view;
}

/** Every part of a hierarchy with the sum of what is in it. Example: {children: [2, 3]} -> value 5. */
function withTotals(part) {
  if (!part.children?.length) {
    return part;
  }
  const children = part.children.map(withTotals);
  return { ...part, children, value: part.value ?? children.reduce((sum, child) => sum + (child.value ?? 0), 0) };
}

/**
 * Labels take their place from the bar as it is when it is drawn, so a labeled mark may not begin as a
 * sliver along the wrong side: its own enter type goes, G2's fits the bar's direction.
 */
function steadyLabels(view) {
  const next = view.children ? { ...view, children: view.children.map(steadyLabels) } : view;
  if (!next.labels || !next.animate?.enter?.type) {
    return next;
  }
  const { type: _type, ...enter } = next.animate.enter;
  return { ...next, animate: { ...next.animate, enter } };
}

/** What G2 wants written otherwise at the top of a spec. */
function topLevel(spec) {
  if (spec.type === "facetRect") {
    // The outer axes of the facets are drawn into the padding, which G2 leaves at nothing.
    return { paddingLeft: 48, paddingBottom: 44, ...spec };
  }
  if (spec.type === "partition" && isObject(spec.data?.value)) {
    // It takes a list of roots, each part with its own total, and puts every label but a centered one
    // at the start of the row.
    const labels = spec.labels?.map((label) => ({ ...label, position: "inside" }));
    return { ...spec, labels, data: { ...spec.data, value: [withTotals(spec.data.value)] } };
  }
  if (spec.type === "tree" && spec.coordinate) {
    // The mark drops its own coordinate; its view keeps it.
    const { coordinate, title, ...tree } = spec;
    return { type: "view", title, coordinate, children: [tree] };
  }
  return spec;
}

/** Every mark type and x / y field at or below a view. */
function marksOf(view, found = { types: new Set(), fields: new Set() }) {
  if (typeof view.type === "string") {
    found.types.add(view.type);
  }
  for (const channel of ["x", "y", "x1", "y1"]) {
    if (typeof view.encode?.[channel] === "string") {
      found.fields.add(view.encode[channel]);
    }
  }
  (view.children ?? []).forEach((child) => marksOf(child, found));
  return found;
}

/**
 * Dates on a continuous axis become Dates, as gsdv reads them; G2 would take the text as categories.
 *
 * Example: a line over {day: "2026-11-03"} -> a time axis; bars over the same rows -> unchanged.
 */
function withDates(view) {
  const rows = Array.isArray(view.data) ? view.data : view.data?.value;
  const next = { ...view };
  if (Array.isArray(rows) && rows.length > 0) {
    const { types, fields } = marksOf(view);
    const dates = [...fields].filter((name) =>
      rows.every((row) => row?.[name] === undefined || row[name] === null || (typeof row[name] === "string" && ISO_DATE.test(row[name]))) &&
      rows.some((row) => typeof row?.[name] === "string"),
    );
    if (dates.length > 0 && ![...types].some((type) => BAND_MARKS.has(type))) {
      const dated = rows.map((row) => ({ ...row, ...Object.fromEntries(dates.map((name) => [name, toDate(row[name])])) }));
      next.data = Array.isArray(view.data) ? dated : { ...view.data, value: dated };
      next.scale = { ...view.scale, x: { utc: true, ...view.scale?.x } };
    }
  }
  if (Array.isArray(view.children)) {
    next.children = view.children.map(withDates);
  }
  return next;
}

/**
 * A chart's source as G2 options, with the height it asks for and whether it needs a white ground.
 *
 * Example: '{"type":"line","height":200,…}' -> { options, height: 200, light: false }.
 */
export function chartOptions(source) {
  const { height, width: _width, theme, ...spec } = JSON.parse(source);
  const name = typeof theme === "string" ? theme : theme?.type;
  const light = LIGHT_THEMES.has(name);
  const whole = {
    ...(light ? {} : { text: { text: { fill: "#dfe3e8" } } }),
    ...(isObject(theme) ? theme : {}),
    type: light || name === "dark" ? name : "classicDark",
  };
  return {
    options: { ...themed(chartValue(withDates(steadyLabels(topLevel(spec))), "", false), whole), theme: whole },
    // Heights are written for terminal rows; with a browser's axes and titles less than this is all frame.
    height: typeof height !== "number" ? 300 : height < 120 ? height : Math.max(height, 260),
    light,
  };
}

/** Turns the expressions of a G6 options object into functions of the element. */
function graphValue(value, index) {
  if (Array.isArray(value)) {
    return value.map((item) => graphValue(item, index));
  }
  if (!isObject(value)) {
    return value;
  }
  if (typeof value.expr === "string") {
    const run = compile(value.expr);
    return (d, ...rest) => run({ d, datum: d, value: d, i: index.get(d?.id) ?? rest[0] ?? 0 });
  }
  return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, graphValue(item, index)]));
}

/** Element types of G6's motion examples, which its library does not have, as a type and a style key. */
const MOTION_TYPES = {
  "ant-line": ["line", "flow"],
  "breathing-circle": ["circle", "breathe"],
  "ripple-circle": ["circle", "ripple"],
};

/** An element or its options with a plain type, and a halo for what pulses. */
function plainType(element) {
  if (!isObject(element)) {
    return element;
  }
  const { animation: _animation, ...rest } = element;
  const [type, key] = MOTION_TYPES[element.type] ?? [];
  const style = { ...(key ? { [key]: true } : {}), ...element.style };
  if (style.breathe || style.ripple) {
    style.halo = true;
    style.haloLineWidth = 0;
  }
  return { ...rest, ...(type ? { type } : {}), style };
}

/** Behaviors that move the whole graph: on a page they would take its scrolling and its clicks. */
const MOVES_CANVAS = new Set(["drag-canvas", "zoom-canvas", "scroll-canvas"]);

/**
 * A g6 fence as G6 options. `full`: over the whole page, where it can be dragged and zoomed.
 *
 * Example: a tree {id, children} -> nodes and edges; nodes without x, y or a layout -> a grid.
 */
export function graphOptions(source, full, treeToGraphData) {
  const { width: _width, height: _height, ...spec } = JSON.parse(source);
  const tree = spec.data?.children || (spec.data?.id && !spec.data.nodes);
  const given = tree ? treeToGraphData(spec.data) : (spec.data ?? {});
  const nodes = (given.nodes ?? []).map(plainType);
  // Two edges may join the same nodes: G6 names an edge by its ends unless it has an ID.
  const edges = (given.edges ?? []).map((edge, at) => plainType({ id: `edge-${at}`, ...edge }));
  const data = { ...given, nodes, edges };
  const index = new Map();
  for (const list of [nodes, edges, data.combos ?? []]) {
    list.forEach((item, at) => index.set(item.id, at));
  }
  const placed = nodes.some((node) => node.style?.x !== undefined || node.style?.y !== undefined);
  const behaviors = (spec.behaviors ?? []).filter((behavior) => !MOVES_CANVAS.has(behavior.type ?? behavior));
  const options = graphValue({ ...spec, data: undefined, node: plainType(spec.node), edge: plainType(spec.edge) }, index);
  return {
    theme: "dark",
    ...(spec.layout || placed ? {} : { layout: { type: "grid" } }),
    ...options,
    data,
    behaviors: full ? [...graphValue(behaviors, index), "drag-canvas", "zoom-canvas"] : graphValue(behaviors, index),
  };
}
