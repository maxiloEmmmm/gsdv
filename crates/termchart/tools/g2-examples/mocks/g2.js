// 只记录、不渲染的 G2：捕获 chart.options(...)，render() 时写出 JSON。
import fs from 'node:fs';
import * as g2mNodeModule from 'node:module';

// acorn（jsfree.mjs）与 d3-dsv 在运行时从工具目录加载，不打进示例的包：打进去会和示例的顶层
// 变量重名，esbuild 改名后回调源码（data → data2 等）就和以前的捕获不一样了。
// 本文件新增的顶层名字也都带 g2m 前缀，同样是为了不触发改名。
const g2mTools = process.env.G2_TOOLS;
const g2mLoad = (p) => import(String(p));
const g2mJsfree = g2mTools ? await g2mLoad(`${g2mTools}/jsfree.mjs`) : null;
const g2mDsv = g2mTools ? await g2mLoad(g2mNodeModule.createRequire(`${g2mTools}/package.json`).resolve('d3-dsv')) : null;

// 回调引用的闭包变量：run.mjs 在打包结果开头注入 `globalThis.__g2scope = (n) => eval(n)`，
// 在模块作用域里按名字取值。值写进 `{__fn, __env: {名字: 值}}`，convert.mjs 转换时内联。
const g2mFreeCache = new Map();
function g2mFreeNames(src) {
  if (!g2mJsfree) return [];
  if (!g2mFreeCache.has(src)) {
    const node = g2mJsfree.parseFn(src);
    g2mFreeCache.set(src, node ? g2mJsfree.freeVars(node) : []);
  }
  return g2mFreeCache.get(src);
}
function g2mEnvOf(fn, depth) {
  const scope = g2mScope || globalThis.__g2scope;
  if (typeof scope !== 'function' || depth > 3) return undefined;
  const env = {};
  for (const name of g2mFreeNames(fn.toString())) {
    if (name in globalThis || name === 'arguments') continue;
    let value;
    try { value = scope(name); } catch { continue; }
    if (value === undefined) continue;
    // Chart 实例（medal(i) 里 chart.getContext().canvas.document 建 G 图形）：只留标记。
    if (value instanceof Chart) { env[name] = { __chart: true }; continue; }
    const s = g2mEnvValue(value, depth);
    if (s !== undefined) env[name] = s;
  }
  return Object.keys(env).length ? env : undefined;
}
function g2mFnValue(fn, depth) {
  if (fn.__pattern) return { __pattern: fn.__pattern };
  if (fn.__composite) return { __composite_mark: fn.__composite };
  const src = fn.toString();
  if (src.includes('[native code]')) return undefined;
  const env = g2mEnvOf(fn, depth + 1);
  const out = env ? { __fn: src, __env: env } : { __fn: src };
  // 捕获时执行出的静态 G 图形树（g2mEvalShapes）：resolve.mjs 用它替换回调。
  if (G2M_FNTREE.has(fn)) out.__tree = G2M_FNTREE.get(fn);
  // d3-regression 的回归函数：读出 .domain() / .order() / .bandwidth() 的当前值（resolve.mjs 写进
  // regression 数据变换的同名选项）。
  if (typeof fn.domain === 'function' && typeof fn.x === 'function' && typeof fn.y === 'function') {
    const reg = {};
    for (const k of ['domain', 'order', 'bandwidth']) {
      if (typeof fn[k] !== 'function') continue;
      try { const v = fn[k](); if (v !== undefined && typeof v !== 'function') reg[k] = ser(v, new WeakSet(), depth + 1); } catch {}
    }
    out.__regression = reg;
  }
  return out;
}

// ---- 自定义图形回调 → 静态 G 图形树 ----
// shape mark 的 `style.render(style, context)`、liquid 的 `style.shape(x, y, r)` 只依赖参数与闭包常量时，
// 捕获时按 termchart 的约定调用一次：render 的坐标相对挂载点（x = y = 0），liquid 是单位半径、原点在
// 中心（x = y = 0、r = 1）。render 再用另一个挂载点调用一次核对：结果只能是整体平移（或完全不依赖挂载点
// 且挂载点就是 0），否则不转换（原因记在 `__tree_error`）。
const G2M_FNTREE = new WeakMap();
const g2mPlainTree = (t) => JSON.parse(JSON.stringify(t));
function g2mTranslated(a, b, dx, dy) {
  if (Array.isArray(a)) return Array.isArray(b) && a.length === b.length && a.every((x, i) => g2mTranslated(x, b[i], dx, dy));
  if (a && typeof a === 'object') {
    if (!b || typeof b !== 'object') return false;
    const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
    for (const k of keys) {
      const x = a[k], y = b[k];
      if (typeof x === 'number' && typeof y === 'number' && x !== y) {
        if (['x', 'cx', 'x1', 'x2'].includes(k) && Math.abs(y - x - dx) < 1e-9) continue;
        if (['y', 'cy', 'y1', 'y2'].includes(k) && Math.abs(y - x - dy) < 1e-9) continue;
        return false;
      }
      if (!g2mTranslated(x, y, dx, dy)) return false;
    }
    return true;
  }
  return a === b;
}
function g2mShapeTree(kind, fn, style) {
  const doc = () => g2mGDocument();
  if (kind === 'liquid') {
    const r = fn(0, 0, 1);
    if (typeof r === 'string' || Array.isArray(r)) return { type: 'path', style: { d: r } };
    throw new Error('liquid shape 没有返回 path');
  }
  const { render, ...rest } = style;
  const at = (x, y) => {
    const d = doc();
    const t = fn({ ...rest, x, y }, { document: d, canvas: { document: d } });
    if (!t || typeof t !== 'object' || typeof t.type !== 'string') throw new Error('render 没有返回 G 图形');
    return g2mPlainTree(t);
  };
  const t0 = at(0, 0), t1 = at(13, 7);
  const zero = (v) => v === undefined || v === 0 || v === '0%';
  if (JSON.stringify(t0) === JSON.stringify(t1)) {
    if (zero(rest.x) && zero(rest.y)) return t0;
    throw new Error('图形不随挂载点移动，而挂载点不是 0');
  }
  if (g2mTranslated(t0, t1, 13, 7)) return t0;
  throw new Error('图形随挂载点变化，不只是平移');
}
function g2mEvalShapes(o, seen = new Set()) {
  if (!o || typeof o !== 'object' || seen.has(o)) return;
  seen.add(o);
  if (Array.isArray(o)) { o.forEach((x) => g2mEvalShapes(x, seen)); return; }
  const st = o.style;
  const kind = o.type === 'shape' && st && typeof st.render === 'function' ? 'render' : o.type === 'liquid' && st && typeof st.shape === 'function' ? 'liquid' : null;
  if (kind) {
    const fn = kind === 'render' ? st.render : st.shape;
    if (!G2M_FNTREE.has(fn)) {
      try { G2M_FNTREE.set(fn, g2mShapeTree(kind, fn, st)); } catch (e) { G2M_FNTREE.set(fn, { __tree_error: String(e && e.message || e) }); }
    }
  }
  for (const [k, v] of Object.entries(o)) if (k !== 'data') g2mEvalShapes(v, seen);
}
function g2mEnvValue(v, depth) {
  if (typeof v === 'function') return g2mFnValue(v, depth);
  if (v && typeof v === 'object' && v.__esModule) {
    // 被替换的包（mocks/stub.cjs）：只保留 g-pattern 这类有意义的导出。
    const out = {};
    for (const k of Object.keys(v)) if (typeof v[k] === 'function' && v[k].__pattern) out[k] = { __pattern: v[k].__pattern };
    return Object.keys(out).length ? out : undefined;
  }
  const s = ser(v, new WeakSet(), depth + 1);
  // 太大的值（整份数据等）不内联。
  return JSON.stringify(s ?? null).length > 200000 ? undefined : s;
}

function ser(v, seen, depth = 0) {
  if (typeof v === 'function') return depth > 3 ? { __fn: v.toString() } : g2mFnValue(v, depth);
  if (v === null || typeof v !== 'object') return typeof v === 'number' && !Number.isFinite(v) ? null : v;
  if (typeof v.__gtree === 'function') return v.__gtree();
  if (v instanceof Date) return v.toISOString();
  if (ArrayBuffer.isView(v)) return Array.from(v);
  // Map / Set（闭包常量，如 area__label 的 RegionStateMap）：convert.mjs 还原后在常量上调用 get / has。
  if (v instanceof Map) return { __map: [...v.entries()].map((e) => ser(e, seen, depth)) };
  if (v instanceof Set) return { __set: [...v].map((x) => ser(x, seen, depth)) };
  if (seen.has(v)) return { __cycle: true };
  seen.add(v);
  let out;
  // 展开过的复合 mark（g2-extension-ava）：数组里就地换成展开后的 mark，单个节点换成一个 mark 或 view。
  if (Array.isArray(v)) out = v.flatMap((x) => (x && G2M_COMPOSITE.has(x) ? g2mExpanded(x, seen, depth) : [ser(x, seen, depth)]));
  else if (G2M_COMPOSITE.has(v)) {
    const marks = g2mExpanded(v, seen, depth);
    out = marks.length === 1 ? marks[0] : { type: 'view', children: marks.map(({ __composite, ...m }) => m), __composite: marks[0] && marks[0].__composite };
  } else {
    const proto = Object.getPrototypeOf(v);
    if (proto && proto !== Object.prototype && !Array.isArray(v) && proto.constructor && proto.constructor.name && !['Object'].includes(proto.constructor.name) && typeof v.toJSON !== 'function') {
      // 第三方对象（DataSet View、G 图形等）：尽量取可枚举字段。
      out = { __obj: proto.constructor.name };
      if (Array.isArray(v.rows)) out.rows = ser(v.rows, seen, depth);
    } else {
      out = {};
      for (const k of Object.keys(v)) out[k] = ser(v[k], seen, depth);
    }
  }
  if (G2M_EVALUATED.has(v) && !Array.isArray(out)) out.__evaluated = G2M_EVALUATED.get(v);
  seen.delete(v);
  return out;
}

// ---- 捕获时执行数据变换里的回调（custom / map / filter），结果记在 data 节点的 `__evaluated` ----
// resolve.mjs 在回调转换不了时改用这份数据（treemap / voronoi / DataSet / 累计和等）。
// 示例 `register('data.<名字>', fn)` 注册的数据变换也在这里执行（hexjson-usa）。
const G2M_EVALUATED = new WeakMap();
const G2M_CALLBACK_TRANSFORMS = new Set(['custom', 'map', 'filter']);
const G2M_REGISTRY = new Map();
const g2mApplicable = (t) => !!t && ((G2M_CALLBACK_TRANSFORMS.has(t.type) && typeof t.callback === 'function') || G2M_REGISTRY.has(`data.${t.type}`));

// ---- 复合 mark（@antv/g2-extension-ava 的 Auto / Insight / Trend …）----
// mocks/stub.cjs 导出带 `__composite` 名字的占位函数；捕获时从 G2_AVA 目录加载真正的扩展，
// 按 G2 的做法（继承外层视图的 data / encode，data 解包成数组）调用，展开结果记在这里。
const G2M_COMPOSITE = new WeakMap();
function g2mExpanded(node, seen, depth) {
  const { mark, marks, options } = G2M_COMPOSITE.get(node);
  return marks.map((m, part) => ({ ...ser(m, seen, depth), __composite: { mark, part, options } }));
}
let g2mAva;
function g2mAvaLib() {
  if (g2mAva === undefined) {
    g2mAva = null;
    const dir = process.env.G2_AVA;
    if (dir) try { g2mAva = g2mNodeModule.createRequire(`${dir}/package.json`)('@antv/g2-extension-ava'); } catch (e) { process.stderr.write(`g2-extension-ava: ${e}\n`); }
  }
  return g2mAva;
}
// 复合 mark 节点和它外层的节点（由近到远）。
function g2mCompositeNodes(o, out = [], seen = new Set(), ancestors = []) {
  if (!o || typeof o !== 'object' || seen.has(o)) return out;
  seen.add(o);
  if (Array.isArray(o)) { o.forEach((x) => g2mCompositeNodes(x, out, seen, ancestors)); return out; }
  if (typeof o.type === 'function' && o.type.__composite) out.push({ node: o, ancestors });
  for (const [k, v] of Object.entries(o)) if (k !== 'data') g2mCompositeNodes(v, out, seen, [o, ...ancestors]);
  return out;
}
async function g2mExpandComposites(chart) {
  const found = g2mCompositeNodes(chart._opts);
  if (!found.length) return;
  const lib = g2mAvaLib();
  for (const { node, ancestors } of found) {
    const name = node.type.__composite;
    const fn = lib && lib[name];
    if (typeof fn !== 'function') { process.stderr.write(`composite ${name}: 扩展未加载（设置 G2_AVA）\n`); continue; }
    try {
      const chain = ancestors.map((a) => a.data).filter((d) => d !== undefined);
      let rows = await g2mSource(node.data ?? {}, chain);
      if (node.data && !Array.isArray(node.data) && Array.isArray(node.data.transform) && node.data.transform.length) {
        const [r, upto] = g2mApply(rows, node.data.transform);
        if (upto !== node.data.transform.length - 1) throw new Error('复合 mark 的数据变换无法执行');
        rows = r;
      }
      const encode = Object.assign({}, ...ancestors.slice().reverse().map((a) => a.encode || {}), node.encode || {});
      const { type, data, ...rest } = node;
      const result = await fn({ ...rest, data: rows, encode });
      const marks = (Array.isArray(result) ? result : [result]).filter((m) => m && typeof m === 'object' && Object.keys(m).length);
      G2M_COMPOSITE.set(node, { mark: name, marks, options: ser(rest, new WeakSet(), 4) });
      rewrite(chart);
    } catch (e) {
      process.stderr.write(`composite ${name}: ${e && e.stack || e}\n`);
    }
  }
}

// 数据行 → 普通 JSON：嵌套的类实例（d3 层次结构的 parent / children 等）丢掉，环截断。
function g2mPlainRows(v, depth = 0, seen = new WeakSet()) {
  if (v === null || v === undefined) return null;
  if (typeof v === 'number') return Number.isFinite(v) ? v : null;
  if (typeof v !== 'object') return typeof v === 'function' ? undefined : v;
  if (v instanceof Date) return v.toISOString();
  if (seen.has(v) || depth > 6) return undefined;
  seen.add(v);
  let out;
  if (Array.isArray(v)) {
    out = v.map((x) => g2mPlainRows(x, depth + 1, seen)).filter((x) => x !== undefined);
  } else {
    const proto = Object.getPrototypeOf(v);
    if (depth > 1 && proto && proto !== Object.prototype && proto !== null) out = undefined;
    else {
      out = {};
      for (const k of Object.keys(v)) {
        const x = g2mPlainRows(v[k], depth + 1, seen);
        if (x !== undefined) out[k] = x;
      }
    }
  }
  seen.delete(v);
  return out;
}

async function g2mRawData(data) {
  if (data.type === 'fetch' && typeof data.value === 'string') {
    const res = await fetch(data.value);
    const text = await res.text();
    const fmt = data.format || (data.value.endsWith('.csv') ? 'csv' : 'json');
    return fmt === 'csv' ? g2mDsv.csvParse(text, g2mDsv.autoType) : JSON.parse(text);
  }
  if ((data.type === undefined || data.type === 'inline') && data.value !== undefined) return structuredClone(data.value);
  return undefined;
}

// chain：外层视图的 data（由近到远）；子节点的 data 只有 transform 时继承父视图的数据。
function g2mDataNodes(o, out = [], seen = new Set(), chain = []) {
  if (!o || typeof o !== 'object' || seen.has(o)) return out;
  seen.add(o);
  if (Array.isArray(o)) { o.forEach((x) => g2mDataNodes(x, out, seen, chain)); return out; }
  const inner = o.data !== undefined ? [o.data, ...chain] : chain;
  for (const [k, v] of Object.entries(o)) {
    if (k === 'data' && v && typeof v === 'object' && !Array.isArray(v) && Array.isArray(v.transform)
      && v.transform.some(g2mApplicable)) out.push({ node: v, chain });
    else if (k !== 'data') g2mDataNodes(v, out, seen, inner);
  }
  return out;
}
// 依次执行回调类变换；返回 [行, 最后执行的下标]。
function g2mApply(rows, transform = []) {
  let upto = -1;
  for (const [i, t] of transform.entries()) {
    if (!g2mApplicable(t)) break;
    if (G2M_REGISTRY.has(`data.${t.type}`) && !(G2M_CALLBACK_TRANSFORMS.has(t.type) && typeof t.callback === 'function')) {
      // 注册的数据变换 `(options) => (data) => data`；对象数据在 G2 里包成 {value}，两种都试。
      const fn = G2M_REGISTRY.get(`data.${t.type}`)(t);
      let r;
      try { r = fn(rows); } catch {}
      if (!Array.isArray(r) && rows && !Array.isArray(rows)) {
        try { const w = fn({ value: rows }); if (Array.isArray(w) || r === undefined) r = w; } catch {}
      }
      if (r === undefined) break;
      rows = r;
    } else if (t.type === 'custom') rows = t.callback(rows);
    else if (t.type === 'map') rows = rows.map(t.callback);
    else rows = rows.filter(t.callback);
    upto = i;
  }
  return [rows, upto];
}
// 数据节点的原始数据；没有自己的数据时取父视图（父视图的变换必须全部能执行）。
async function g2mSource(data, chain) {
  if (Array.isArray(data)) return structuredClone(data);
  if (data && (data.type !== undefined || data.value !== undefined)) return g2mRawData(data);
  if (!chain.length) return undefined;
  const [parent, ...rest] = chain;
  const rows = await g2mSource(parent, rest);
  if (rows === undefined || Array.isArray(parent) || !parent.transform || !parent.transform.length) return rows;
  const [out, upto] = g2mApply(rows, parent.transform);
  return upto === parent.transform.length - 1 ? out : undefined;
}

async function g2mEvaluateData(chart) {
  for (const { node, chain } of g2mDataNodes(chart._opts)) {
    if (G2M_EVALUATED.has(node)) continue;
    try {
      const raw = await g2mSource(node, chain);
      if (raw === undefined) continue;
      const [rows, upto] = g2mApply(raw, node.transform);
      if (upto < 0) continue;
      const value = g2mPlainRows(rows);
      if (JSON.stringify(value).length > 8e6) continue;
      G2M_EVALUATED.set(node, { upto, value });
      rewrite(chart);
    } catch {}
  }
}

// 一个 Chart 的捕获结果：`{init, options, camera?, light?, emit?}`。
// 正在序列化的 Chart 在 render() 时记下的局部作用域（run.mjs 注入的 __g2nextScope）。
let g2mScope = null;
function g2mChartOut(chart) {
  g2mScope = chart._scope || null;
  try { return g2mChartOutIn(chart); } finally { g2mScope = null; }
}
function g2mChartOutIn(chart) {
  g2mEvalShapes(chart._opts);
  const out = { init: ser(chart._init, new WeakSet()), options: ser(chart._opts, new WeakSet()) };
  // 3D：render().then(...) 里对 canvas.getCamera() 的调用、canvas.appendChild(光源)。
  if (chart._camera) { const { calls, ...rest } = chart._camera.state; out.camera = ser({ ...rest, calls }, new WeakSet()); }
  if (chart._lights.length) out.light = ser(chart._lights.length === 1 ? chart._lights[0] : chart._lights, new WeakSet());
  // afterrender 里 chart.emit(...) 的初始状态（tooltip:show 等）。
  if (chart._emits && chart._emits.length) out.emit = ser(chart._emits, new WeakSet());
  return out;
}
// 示例里所有 render() 过的 Chart（k-and-column、focus-context 各有两个）：只有一个时写成
// `{init, options, …}`，多个时写成 `{charts: [{init, options, …}, …]}`，由 resolve.mjs 组合。
const G2M_CHARTS = [];
function write() {
  const file = process.env.SPEC_OUT;
  if (!file) return;
  try {
    const charts = G2M_CHARTS.filter((c) => c._renderCalled);
    const out = charts.length === 1 ? g2mChartOut(charts[0]) : { charts: charts.map(g2mChartOut) };
    // 捕获不到的命令式效果（mocks/stub.cjs 记录，如 lottie）。
    if (globalThis.__g2lost && globalThis.__g2lost.length) out.lost = globalThis.__g2lost;
    // register('data.x' / 'mark.x' / 'shape.interval.x' …) 注册的名字，按前缀分组。
    if (G2M_REGISTRY.size) {
      out.registered = {};
      for (const key of G2M_REGISTRY.keys()) {
        const i = key.indexOf('.');
        (out.registered[key.slice(0, i)] ||= []).push(key.slice(i + 1));
      }
    }
    fs.writeFileSync(file, JSON.stringify(out));
  } catch (e) {
    fs.writeFileSync(file + '.err', String(e && e.stack || e));
  }
}
// render 之后异步发生的、捕获不到的效果（lottie 在 await fetch 之后加载）：退出前再写一次。
process.on('exit', () => { if (globalThis.__g2lost && globalThis.__g2lost.length && G2M_CHARTS.some((c) => c._renderCalled)) write(); });
// render 之后的修改（相机、光源、emit）：合并到下一个宏任务再重写一次文件。
let g2mRewrite = null;
function rewrite(chart) {
  if (!chart._rendered || g2mRewrite) return;
  g2mRewrite = setTimeout(() => { g2mRewrite = null; write(); }, 0);
}

// G 相机记录器：setPerspective / setOrthographic / setType 记录最后一次，rotate / dolly / pan 累加；
// calls 按顺序保留每次调用（G 的 rotate / dolly 是相对量，结果依赖调用顺序与当时的相机类型）。
const CAMERA_SETTERS = { setPosition: 'position', setFocalPoint: 'focalPoint', setDistance: 'distance', setZoom: 'zoom', setFov: 'fov', setNear: 'near', setFar: 'far', setAspect: 'aspect', setRoll: 'roll', setElevation: 'elevation', setAzimuth: 'azimuth', setUpVector: 'up', setEnableUpdate: null, setViewOffset: 'viewOffset' };
function camera(chart) {
  const state = {};
  const add = (k, v) => { state[k] = (state[k] || 0) + v; };
  const methods = {
    setType(t) { state.type = typeof t === 'number' ? ['orbiting', 'exploring', 'tracking'][t] ?? t : t; },
    setProjectionMode(m) { state.projection = m === 1 || m === 'orthographic' ? 'orthographic' : 'perspective'; },
    setPerspective(near, far, fov, aspect) { Object.assign(state, { projection: 'perspective', near, far, fov, aspect }); },
    setOrthographic(left, right, top, bottom, near, far) { Object.assign(state, { projection: 'orthographic', left, right, top, bottom, near, far }); },
    rotate(azimuth = 0, elevation = 0, roll = 0) { const r = state.rotate || [0, 0, 0]; state.rotate = [r[0] + azimuth, r[1] + elevation, r[2] + roll]; },
    dolly(v = 0) { add('dolly', v); },
    pan(tx = 0, ty = 0) { const p = state.pan || [0, 0]; state.pan = [p[0] + tx, p[1] + ty]; },
    createLandmark(name, params = {}) { (state.landmarks ||= []).push({ name, ...params }); },
    gotoLandmark(name, options) { (state.gotoLandmark ||= []).push(options === undefined ? { name } : { name, options }); },
  };
  const api = new Proxy({}, {
    get(_, k) {
      if (typeof k === 'symbol' || k === 'then' || k === 'toJSON') return undefined;
      if (/^get|^is/.test(k)) return () => undefined;
      return (...a) => {
        (state.calls ||= []).push([k, ...a]);
        if (k in methods) methods[k](...a);
        else if (CAMERA_SETTERS[k]) state[CAMERA_SETTERS[k]] = a.length > 1 ? a : a[0];
        rewrite(chart);
        return api;
      };
    },
  });
  return { state, api };
}

// G 的 document：createElement(type, {style}) 记录成 `{type, style, children}` 树
// （custom-pattern-with-g-api 用它画 pattern）。方法不可枚举，序列化只剩数据。
function g2mGNode(type, cfg = {}) {
  const n = { type, style: { ...(cfg.style || {}) } };
  const hidden = {
    appendChild(c) { (n.children ||= []).push(c); return c; },
    append(...cs) { for (const c of cs) hidden.appendChild(c); },
    removeChild(c) { if (n.children) n.children = n.children.filter((x) => x !== c); return c; },
    setAttribute(k, v) { n.style[k] = v; },
    getAttribute(k) { return n.style[k]; },
    attr(k, v) { if (typeof k === 'object') Object.assign(n.style, k); else n.style[k] = v; return n; },
    addEventListener() {}, removeEventListener() {},
    setPosition() {}, translate() {}, translateLocal() {}, setLocalPosition() {}, rotate() {}, scale() {},
    getBounds: () => ({ min: [0, 0], max: [0, 0] }), getRenderBounds: () => ({ min: [0, 0], max: [0, 0] }),
  };
  for (const [k, f] of Object.entries(hidden)) Object.defineProperty(n, k, { value: f, enumerable: false });
  return n;
}
function g2mGDocument() {
  return {
    createElement: (type, cfg) => g2mGNode(type, cfg),
    documentElement: g2mGNode('g'),
    getElementsByClassName: () => [],
    getElementById: () => null,
    querySelector: () => null,
    querySelectorAll: () => [],
  };
}

// API 风格（chart.text().style(...)）：节点方法改写成 options 字段。
const MARKS = ['interval', 'rect', 'point', 'area', 'line', 'vector', 'link', 'polygon', 'image', 'text', 'box', 'boxplot', 'shape', 'lineX', 'lineY', 'range', 'rangeX', 'rangeY', 'connector', 'cell', 'path', 'density', 'heatmap', 'wordCloud', 'gauge', 'liquid'];
const OBJECT_PROPS = ['encode', 'scale', 'style', 'axis', 'legend', 'interaction', 'state', 'animate', 'theme', 'attr'];
function node(o) {
  const n = {};
  for (const m of MARKS) n[m] = () => node(addChild(o, { type: m }));
  for (const p of OBJECT_PROPS) n[p] = (k, v) => { if (typeof k === 'string') (o[p] ||= {})[k] = v; else o[p] = k; return n; };
  n.transform = (t) => { (o.transform ||= []).push(t); return n; };
  n.label = (l) => { (o.labels ||= []).push(l); return n; };
  return new Proxy(n, { get: (t, k) => (k in t ? t[k] : typeof k === 'symbol' || k === 'then' ? undefined : (v) => { o[k] = v; return t; }) });
}
function addChild(parent, child) {
  if (!parent.children) { parent.type ??= 'view'; parent.children = []; }
  parent.children.push(child);
  return child;
}

export class Chart {
  constructor(init = {}) {
    this._init = init; this._opts = {}; this._lights = []; globalThis.__g2chart = this;
    G2M_CHARTS.push(this);
    for (const m of MARKS) this[m] = () => node(addChild(this._opts, { type: m }));
  }
  options(o) { if (o === undefined) return this._opts; this._opts = o; return this; }
  render() {
    // beforerender 里常常创建 pattern 等闭包对象（custom-pattern-with-g-api）。
    for (const fn of (this._handlers && this._handlers.beforerender) || []) { try { fn(); } catch {} }
    this._renderCalled = true;
    this._scope = globalThis.__g2nextScope; globalThis.__g2nextScope = undefined;
    write();
    this._rendered = true;
    g2mEvaluateData(this);
    g2mExpandComposites(this);
    // afterrender：示例常在这里 emit 初始状态（auto-tooltip 的 tooltip:show）。G2 的 render 是异步的，
    // render() 之后才注册的 afterrender 回调也会执行，所以放到下一个宏任务。
    setTimeout(() => { for (const fn of (this._handlers && this._handlers.afterrender) || []) { try { fn(); } catch {} } }, 0);
    return Promise.resolve(this);
  }
  call(fn, ...args) { fn(this, ...args); return this; }
  on(event, fn) { if (typeof fn === 'function') ((this._handlers ||= {})[event] ||= []).push(fn); return this; }
  off() { return this; } once() { return this; }
  emit(event, payload) {
    // 只记录 render 之后直接执行到的 emit（afterrender 回调、render().then）；其他事件回调在这里不会运行。
    if (this._rendered && typeof event === 'string') { (this._emits ||= []).push(payload === undefined ? [event] : [event, payload]); rewrite(this); }
    return this;
  }
  forceFit() { return this; } changeSize() { return this; } clear() { return this; } destroy() { return this; }
  getContainer() { return globalThis.document.createElement('div'); }
  getContext() {
    const chart = this;
    this._canvas ||= {
      getCamera: () => (chart._camera ||= camera(chart)).api,
      appendChild(c) { if (c && c.__light) { chart._lights.push(c.__light); rewrite(chart); } return c; },
      removeChild(c) { return c; },
      addEventListener() {}, removeEventListener() {},
      getConfig: () => ({}),
      document: g2mGDocument(),
    };
    return { canvas: this._canvas };
  }
  // 自定义图例等读取 scale：domain 未知，给空值。
  getScale() { return new Proxy({}, { get: () => ({ getOptions: () => ({ domain: [], range: [] }), map: () => undefined, invert: () => undefined, getTicks: () => [] }) }); }
  getScaleByChannel() { return { getOptions: () => ({ domain: [], range: [] }), map: () => undefined, invert: () => undefined, getTicks: () => [] }; }
  getNodesByType() { return []; } getNodeByKey() { return undefined; }
  getDataByXY() { return []; }
}
export const Runtime = Chart;
export function extend() { return Chart; }
export const corelib = () => ({});
export const stdlib = () => ({});
export const plotlib = () => ({});
export const geolib = () => ({});
export const graphlib = () => ({});
export const register = (key, value) => { if (typeof key === 'string') G2M_REGISTRY.set(key, value); };
// G2 的 ChartEvent：AFTER_RENDER → 'afterrender' 等（全小写、去掉下划线）。
export const ChartEvent = new Proxy({}, { get: (_, k) => String(k).replace(/_/g, '').toLowerCase() });
export const MASK_CLASS_NAME = 'mask';
export const typeSymbolFactor = () => () => {};
export default { Chart };
