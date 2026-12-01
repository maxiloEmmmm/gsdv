// Recording replacement for `Graph` / `register` of @antv/g6 (every other export is the real G6 5.1.1,
// see run.mjs `g6mock`). Nothing is rendered: the options object handed to `new Graph(options)` is
// serialised when the graph is first rendered, and later method calls on the graph are recorded.
//
// Output (`SPEC_OUT`, written at first render and again on process exit):
//   {graphs: [{demo, options, calls, rendered}], registered: ['node:custom', …], snapshots, errors}
// Functions become `{__fn: source, __env?: {name: value}}`; `__env` holds the closure variables the
// callback references (read through the scope accessors run.mjs injects), resolve.mjs inlines them.
// Top-level names carry the `g6m` prefix so esbuild never renames a demo's own variables.
import fs from 'node:fs';

const g6mTools = process.env.G6_TOOLS;
const g6mJsfree = g6mTools ? await import(`${g6mTools}/jsfree.mjs`) : null;

// ---- closure capture ----
const g6mFreeCache = new Map();
function g6mFreeNames(src) {
  if (!g6mJsfree) return [];
  if (!g6mFreeCache.has(src)) {
    const node = g6mJsfree.parseFn(src);
    g6mFreeCache.set(src, node ? g6mJsfree.freeVars(node) : []);
  }
  return g6mFreeCache.get(src);
}
// Scope in effect while serialising: the accessor injected before the render statement (function
// locals), falling back to the module-scope `eval` banner.
let g6mScope = null;
function g6mEnvOf(fn, depth) {
  const scopes = [g6mScope, globalThis.__g6scope].filter((s) => typeof s === 'function');
  if (!scopes.length || depth > 3) return undefined;
  const env = {};
  for (const name of g6mFreeNames(fn.toString())) {
    if (name in globalThis || name === 'arguments') continue;
    let value;
    // esbuild renames bundled symbols (`data` → `data2`) but not the `case 'data':` labels of the
    // injected accessor: retry it without the numeric suffix.
    const tries = [];
    for (const scope of scopes) {
      tries.push([scope, name]);
      if (scope === g6mScope && /\D\d+$/.test(name)) tries.push([scope, name.replace(/\d+$/, '')]);
    }
    for (const [scope, n] of tries) {
      try { value = scope(n); } catch { continue; }
      if (value !== undefined) break;
    }
    if (value === undefined) continue;
    if (value && value.__g6mGraph) { env[name] = { __graph: true }; continue; }
    const s = g6mEnvValue(value, depth);
    if (s !== undefined) env[name] = s;
  }
  return Object.keys(env).length ? env : undefined;
}
function g6mEnvValue(v, depth) {
  // Imported modules / classes: not inlinable, the callback stays `__fn`.
  if (typeof v === 'function' && /^class[\s{]/.test(Function.prototype.toString.call(v))) return { __class: v.name || '?' };
  const s = g6mSer(v, new WeakSet(), depth + 1);
  // Whole datasets are not inlined into callbacks.
  return JSON.stringify(s ?? null).length > 200000 ? undefined : s;
}
function g6mFnValue(fn, depth) {
  const src = Function.prototype.toString.call(fn);
  if (src.includes('[native code]')) return { __fn: src, __native: fn.name || '' };
  if (/^class[\s{]/.test(src)) return { __class: fn.name || '?' };
  const env = g6mEnvOf(fn, depth + 1);
  return env ? { __fn: src, __env: env } : { __fn: src };
}

// ---- serialisation ----
export function g6mSer(v, seen = new WeakSet(), depth = 0) {
  if (typeof v === 'function') return depth > 4 ? { __fn: Function.prototype.toString.call(v) } : g6mFnValue(v, depth);
  if (typeof v === 'bigint') return Number(v);
  if (v === null || typeof v !== 'object') return typeof v === 'number' && !Number.isFinite(v) ? null : v;
  if (v.__g6mGraph) return { __graph: true };
  if (v.__g6mCanvas) return { __canvas: v.__g6mCanvas };
  if (v instanceof Date) return v.toISOString();
  if (v instanceof RegExp) return { __regex: v.source, flags: v.flags };
  if (ArrayBuffer.isView(v)) return Array.from(v);
  if (v instanceof Map) return { __map: [...v.entries()].map((e) => g6mSer(e, seen, depth)) };
  if (v instanceof Set) return { __set: [...v].map((x) => g6mSer(x, seen, depth)) };
  if (seen.has(v)) return { __cycle: true };
  seen.add(v);
  let out;
  if (Array.isArray(v)) out = v.map((x) => (x === undefined ? null : g6mSer(x, seen, depth)));
  else {
    const proto = Object.getPrototypeOf(v);
    out = {};
    // Class instances (custom plugin / layout objects, G shapes …): constructor name + own fields.
    if (proto && proto !== Object.prototype && proto.constructor && proto.constructor.name && proto.constructor.name !== 'Object') {
      out.__obj = proto.constructor.name;
      if (proto.constructor.name.startsWith('HTML') || v.nodeType !== undefined) { seen.delete(v); return out; }
    }
    for (const k of Object.keys(v)) {
      const x = v[k];
      if (x === undefined) continue;
      out[k] = g6mSer(x, seen, depth);
    }
  }
  seen.delete(v);
  return out;
}

// ---- state shared with the test runner (mocks/jest.js) ----
const G6M = (globalThis.__g6m ||= { graphs: [], registered: [], snapshots: [], errors: [], demo: null });
const G6M_MAX_CALLS = 300;
const g6mReadonly = (name) => /^(get|has|is|to)[A-Z]/.test(name) || ['on', 'once', 'off', 'destroy', 'getCanvas'].includes(name);

function g6mOut() {
  return {
    graphs: G6M.graphs.map((g) => ({
      demo: g.demo,
      rendered: g.rendered,
      via: g.via,
      options: g.snapshot,
      calls: g.calls,
      callsDropped: g.dropped || undefined,
      mutations: g.mutations.slice(0, 5),
      mutationCount: g.mutations.length,
      size: g.size,
    })),
    registered: G6M.registered,
    snapshots: G6M.snapshots,
    errors: G6M.errors,
    done: G6M.done || false,
  };
}
export function g6mWrite() {
  if (!process.env.SPEC_OUT) return;
  try {
    fs.writeFileSync(process.env.SPEC_OUT, JSON.stringify(g6mOut()));
  } catch (e) {
    fs.writeFileSync(process.env.SPEC_OUT + '.err', 'write: ' + String(e && e.stack));
  }
}
process.on('exit', g6mWrite);

// Options as passed to `new Graph`, serialised now (with the current closure scope).
function g6mSnapshot(rec) {
  g6mScope = globalThis.__g6nextScope || null;
  try {
    const opts = rec.options || {};
    const { container, ...rest } = opts;
    const out = g6mSer(rest);
    // Test harness canvases (createGraphCanvas, 500×500 by default) fix the drawing size.
    if (container && container.__g6mCanvas) {
      rec.size = [container.__g6mCanvas.width, container.__g6mCanvas.height];
      out.width = container.__g6mCanvas.width;
      out.height = container.__g6mCanvas.height;
    }
    return out;
  } finally {
    g6mScope = null;
  }
}

// Value returned from anything we do not model: callable, any property, never a thenable.
// `mark(path)` is told about every call made through it (mutation tracking for derived objects
// such as `graph.getCanvas().…` or `graph.context.element.…`).
export function g6mTaint(path, mark) {
  const f = function () {};
  return new Proxy(f, {
    get(_, k) {
      if (k === 'then' || typeof k === 'symbol') return k === Symbol.toPrimitive ? () => '' : k === Symbol.iterator ? function* () {} : undefined;
      if (k === 'toJSON') return () => ({ __stub: path });
      return g6mTaint(`${path}.${String(k)}`, mark);
    },
    set(_, k) { mark && mark(`${path}.${String(k)}=`); return true; },
    apply() { mark && mark(`${path}()`); return g6mTaint(`${path}()`, mark); },
    construct() { return g6mTaint(`new ${path}`, mark); },
  });
}

const G6M_FIRE = {
  render: ['beforerender', 'beforedraw', 'afterdraw', 'beforelayout', 'afterlayout', 'afterrender'],
  draw: ['beforedraw', 'afterdraw'],
  layout: ['beforelayout', 'afterlayout'],
};

function g6mItems(list, id) {
  if (!Array.isArray(list)) return id === undefined ? [] : undefined;
  if (id === undefined) return list;
  if (Array.isArray(id)) return id.map((x) => list.find((d) => d && d.id === x));
  return list.find((d) => d && d.id === id);
}

export class Graph {
  constructor(options = {}) {
    const rec = { index: G6M.graphs.length, demo: G6M.demo, options, calls: [], mutations: [], rendered: false, snapshot: null, handlers: new Map(), size: null };
    G6M.graphs.push(rec);
    this.__g6mRec = rec;
    this.__g6mGraph = true;
    const self = this;
    const mark = (what) => { if (rec.rendered) rec.mutations.push(what); };
    const record = (name, args) => {
      if (rec.calls.length >= G6M_MAX_CALLS) { rec.dropped = (rec.dropped || 0) + 1; return; }
      let a;
      try { a = args.map((x) => g6mSer(x)); } catch { a = ['<unserialisable>']; }
      rec.calls.push({ method: name, args: a });
    };
    const fire = (events) => {
      for (const ev of events) {
        for (const h of rec.handlers.get(ev) || []) {
          try { const r = h.fn.call(proxy, { type: ev, target: proxy }); if (r && typeof r.catch === 'function') r.catch(() => {}); } catch {}
          if (h.once) rec.handlers.get(ev).delete(h);
        }
      }
    };
    const data = () => (rec.options && rec.options.data) || {};
    // First render() — or draw(), which some demos (3D) use instead — fixes the captured options.
    const first = (via) => {
      if (rec.rendered) return;
      rec.snapshot = g6mSnapshot(rec);
      rec.rendered = true;
      rec.via = via;
      g6mWrite();
    };
    const methods = {
      render() { record('render', []); first('render'); fire(G6M_FIRE.render); return Promise.resolve(); },
      draw() { record('draw', []); first('draw'); fire(G6M_FIRE.draw); return Promise.resolve(); },
      on(ev, fn) { if (!rec.handlers.has(ev)) rec.handlers.set(ev, new Set()); rec.handlers.get(ev).add({ fn, once: false }); return proxy; },
      once(ev, fn) { if (!rec.handlers.has(ev)) rec.handlers.set(ev, new Set()); rec.handlers.get(ev).add({ fn, once: true }); return proxy; },
      off() { return proxy; },
      destroy() { rec.destroyed = true; },
      getOptions() { return rec.options; },
      getData() { return data(); },
      getNodeData(id) { return g6mItems(data().nodes, id); },
      getEdgeData(id) { return g6mItems(data().edges, id); },
      getComboData(id) { return g6mItems(data().combos, id); },
      getSize() { return rec.size || [rec.options.width || 640, rec.options.height || 480]; },
      getZoom() { return 1; },
      getBehaviors() { return rec.options.behaviors; },
      getPlugins() { return rec.options.plugins; },
      getLayout() { return rec.options.layout; },
      getTheme() { return rec.options.theme; },
    };
    const proxy = new Proxy(this, {
      get(t, k, r) {
        if (typeof k === 'symbol' || k === 'then') return undefined;
        if (k in methods) return methods[k];
        if (k in t) return Reflect.get(t, k, r);
        if (k === 'destroyed') return !!rec.destroyed;
        // Unknown method: record it; anything but a getter changes what a snapshot would show.
        return (...args) => {
          if (!g6mReadonly(k)) {
            record(k, args);
            mark(k);
          }
          if (k in G6M_FIRE) fire(G6M_FIRE[k]);
          return g6mTaint(`${k}()`, (what) => { if (!/\.(get|has|is)[A-Z]\w*\(\)$/.test(what)) mark(what); });
        };
      },
      set(t, k, v) { mark(`set ${String(k)}`); t[k] = v; return true; },
    });
    // Property-style access to internals (`graph.context.…`) goes through a taint proxy.
    Object.defineProperty(this, 'context', { get: () => g6mTaint('context', (what) => { if (!/\.(get|has|is)[A-Z]\w*\(\)$/.test(what)) mark(what); }) });
    return proxy;
  }
}

// `register(ExtensionCategory.NODE, 'name', Ctor)` → `registered: ['node:name']`.
export function register(category, name) {
  G6M.registered.push(`${category}:${name}`);
}
