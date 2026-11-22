// 只记录、不渲染的 G2：捕获 chart.options(...)，render() 时写出 JSON。
import fs from 'node:fs';
function ser(v, seen) {
  if (typeof v === 'function') return { __fn: v.toString() };
  if (v === null || typeof v !== 'object') return typeof v === 'number' && !Number.isFinite(v) ? null : v;
  if (v instanceof Date) return v.toISOString();
  if (ArrayBuffer.isView(v)) return Array.from(v);
  if (seen.has(v)) return { __cycle: true };
  seen.add(v);
  let out;
  if (Array.isArray(v)) out = v.map((x) => ser(x, seen));
  else {
    const proto = Object.getPrototypeOf(v);
    if (proto && proto !== Object.prototype && !Array.isArray(v) && proto.constructor && proto.constructor.name && !['Object'].includes(proto.constructor.name) && typeof v.toJSON !== 'function') {
      // 第三方对象（DataSet View、G 图形等）：尽量取可枚举字段。
      out = { __obj: proto.constructor.name };
      if (Array.isArray(v.rows)) out.rows = ser(v.rows, seen);
    } else {
      out = {};
      for (const k of Object.keys(v)) out[k] = ser(v[k], seen);
    }
  }
  seen.delete(v);
  return out;
}
function write(chart) {
  const file = process.env.SPEC_OUT;
  if (!file) return;
  try {
    const out = { init: ser(chart._init, new WeakSet()), options: ser(chart._opts, new WeakSet()) };
    // 3D：render().then(...) 里对 canvas.getCamera() 的调用、canvas.appendChild(光源)。
    if (chart._camera) { const { calls, ...rest } = chart._camera.state; out.camera = ser({ ...rest, calls }, new WeakSet()); }
    if (chart._lights.length) out.light = ser(chart._lights.length === 1 ? chart._lights[0] : chart._lights, new WeakSet());
    fs.writeFileSync(file, JSON.stringify(out));
  } catch (e) {
    fs.writeFileSync(file + '.err', String(e && e.stack || e));
  }
}
// render 之后的修改（相机、光源）：合并到下一个宏任务再重写一次文件。
function rewrite(chart) {
  if (!chart._rendered || chart._rewrite) return;
  chart._rewrite = setTimeout(() => { chart._rewrite = null; write(chart); }, 0);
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
    for (const m of MARKS) this[m] = () => node(addChild(this._opts, { type: m }));
  }
  options(o) { if (o === undefined) return this._opts; this._opts = o; return this; }
  render() { write(this); this._rendered = true; return Promise.resolve(this); }
  call(fn, ...args) { fn(this, ...args); return this; }
  on() { return this; } off() { return this; } once() { return this; } emit() { return this; }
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
      document: globalThis.document,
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
export const register = () => {};
export const ChartEvent = new Proxy({}, { get: (_, k) => String(k) });
export const MASK_CLASS_NAME = 'mask';
export const typeSymbolFactor = () => () => {};
export default { Chart };
