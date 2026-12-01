// Minimal jest runtime for G6 spec files: collects describe / it / hooks, then runs them in jest's
// order. Assertions are no-ops; `expect(graph).toMatchSnapshot(dir, detail)` records which graph a
// snapshot is taken of and how many calls / mutations that graph had at that moment
// (`snapshots` in SPEC_OUT, see mocks/g6.js). The spec bundle imports this module first.
// Importing g6.js registers its exit writer even for specs that never import @antv/g6.
import './g6.js';

const G6M = (globalThis.__g6m ||={ graphs: [], registered: [], snapshots: [], errors: [], demo: null });
const TEST_MS = Number(process.env.TEST_MS || 3000);

const mkSuite = (name, parent) => ({ name, parent, children: [], beforeAll: [], afterAll: [], beforeEach: [], afterEach: [] });
const root = mkSuite('', null);
let cur = root;
let currentTest = '';

const fmt = (name, row) => {
  let s = String(name);
  const args = Array.isArray(row) ? row : [row];
  let i = 0;
  s = s.replace(/%[sdipfjo#%]/g, (m) => (m === '%%' ? '%' : m === '%#' ? '' : String(args[i++])));
  if (row && typeof row === 'object' && !Array.isArray(row)) s = s.replace(/\$(\w+)/g, (_, k) => String(row[k]));
  return s;
};

function describe(name, fn) {
  const s = mkSuite(String(name), cur);
  cur.children.push(s);
  const prev = cur;
  cur = s;
  try { fn(); } catch (e) { G6M.errors.push({ where: `describe ${name}`, error: String(e && e.stack || e).slice(0, 400) }); }
  cur = prev;
}
describe.only = describe;
describe.skip = () => {};
describe.each = (table) => (name, fn) => table.forEach((row) => describe(fmt(name, row), () => fn(...(Array.isArray(row) ? row : [row]))));
function it(name, fn) {
  if (typeof fn === 'function') cur.children.push({ test: String(name), fn, parent: cur });
}
it.only = it;
it.skip = () => {};
it.todo = () => {};
it.concurrent = it;
it.each = (table) => (name, fn) => table.forEach((row) => it(fmt(name, row), () => fn(...(Array.isArray(row) ? row : [row]))));
const hook = (kind) => (fn) => cur[kind].push(fn);

// Runs one test / hook function: `done` callbacks, promises, and a per-function timeout.
function call(fn, label) {
  return new Promise((resolve) => {
    let finished = false;
    const end = (err) => {
      if (finished) return;
      finished = true;
      clearTimeout(timer);
      if (err) G6M.errors.push({ where: label, error: String((err && err.stack) || err).slice(0, 400) });
      resolve();
    };
    const timer = setTimeout(() => end(new Error('timeout')), TEST_MS);
    try {
      if (fn.length > 0) fn((e) => end(e));
      else Promise.resolve(fn()).then(() => end(), end);
    } catch (e) {
      end(e);
    }
  });
}

const chain = (s) => { const out = []; for (let x = s; x; x = x.parent) out.unshift(x); return out; };
const fullName = (t) => [...chain(t.parent).map((s) => s.name).filter(Boolean), t.test].join(' > ');

async function runSuite(s) {
  for (const f of s.beforeAll) await call(f, `beforeAll ${s.name}`);
  for (const c of s.children) {
    if (c.test === undefined) { await runSuite(c); continue; }
    currentTest = fullName(c);
    const suites = chain(c.parent);
    for (const x of suites) for (const f of x.beforeEach) await call(f, `beforeEach ${currentTest}`);
    await call(c.fn, currentTest);
    for (const x of suites.reverse()) for (const f of x.afterEach) await call(f, `afterEach ${currentTest}`);
  }
  for (const f of s.afterAll) await call(f, `afterAll ${s.name}`);
}

// ---- expect ----
function snapshotOf(received, dir, detail, extra) {
  const rec = received && received.__g6mRec;
  G6M.snapshots.push({
    dir: String(dir),
    detail: detail === undefined ? 'default' : String(detail),
    test: currentTest,
    graph: rec ? rec.index : null,
    rendered: rec ? rec.rendered : false,
    calls: rec ? rec.calls.length : 0,
    mutations: rec ? rec.mutations.length : 0,
    ...extra,
  });
}
const anything = () => new Proxy(function () {}, { get: (_, k) => (k === 'then' || typeof k === 'symbol' ? undefined : anything()), apply: () => anything() });
function expect(received) {
  const matchers = new Proxy({}, {
    get(_, k) {
      if (k === 'then' || typeof k === 'symbol') return undefined;
      if (k === 'not' || k === 'resolves' || k === 'rejects') return matchers;
      if (k === 'toMatchSnapshot') return async (dir, detail) => snapshotOf(received, dir, detail);
      if (k === 'toMatchSVGSnapshot') return async (dir, detail) => snapshotOf(received, dir, detail, { svgDir: true });
      if (k === 'toMatchAnimation') {
        return async (dir, frames, op, detail = 'default') => {
          try { await op(); } catch (e) { G6M.errors.push({ where: currentTest, error: String(e).slice(0, 300) }); }
          for (const f of frames) snapshotOf(received, dir, `${detail}-${f}`, { animation: true });
        };
      }
      return () => undefined;
    },
  });
  return matchers;
}
expect.extend = () => {};
expect.any = () => anything();
expect.anything = () => anything();
expect.objectContaining = (x) => x;
expect.arrayContaining = (x) => x;
expect.stringContaining = (x) => x;
expect.assertions = () => {};

// ---- jest ----
function fnMock(impl) {
  let impl0 = impl;
  const f = function (...args) { f.mock.calls.push(args); return impl0 ? impl0.apply(this, args) : undefined; };
  f.mock = { calls: [], results: [] };
  f.mockImplementation = (g) => { impl0 = g; return f; };
  f.mockReturnValue = (v) => { impl0 = () => v; return f; };
  f.mockResolvedValue = (v) => { impl0 = () => Promise.resolve(v); return f; };
  f.mockReturnThis = () => { impl0 = function () { return this; }; return f; };
  f.mockClear = f.mockReset = f.mockRestore = () => f;
  return f;
}
const jest = {
  fn: fnMock,
  spyOn: (obj, name) => { const orig = obj && obj[name]; return fnMock(typeof orig === 'function' ? orig : undefined); },
  useFakeTimers() {}, useRealTimers() {}, advanceTimersByTime() {}, runAllTimers() {}, runOnlyPendingTimers() {},
  setTimeout() {}, clearAllMocks() {}, resetAllMocks() {}, restoreAllMocks() {}, mock() {},
};

Object.assign(globalThis, {
  describe, it, test: it, xit: it.skip, xdescribe: describe.skip,
  beforeAll: hook('beforeAll'), afterAll: hook('afterAll'), beforeEach: hook('beforeEach'), afterEach: hook('afterEach'),
  expect, jest,
});

// Called by the generated entry after the spec module has been evaluated.
globalThis.__g6RunTests = async () => {
  await runSuite(root);
  G6M.done = true;
};
