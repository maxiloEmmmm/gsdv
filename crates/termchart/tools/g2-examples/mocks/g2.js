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
    fs.writeFileSync(file, JSON.stringify({ init: ser(chart._init, new WeakSet()), options: ser(chart._opts, new WeakSet()) }));
  } catch (e) {
    fs.writeFileSync(file + '.err', String(e && e.stack || e));
  }
}
export class Chart {
  constructor(init = {}) { this._init = init; this._opts = {}; globalThis.__g2chart = this; }
  options(o) { if (o === undefined) return this._opts; this._opts = o; return this; }
  render() { write(this); return Promise.resolve(this); }
  on() { return this; } off() { return this; } once() { return this; } emit() { return this; }
  forceFit() { return this; } changeSize() { return this; } clear() { return this; } destroy() { return this; }
  getContainer() { return globalThis.document.createElement('div'); } getContext() { return {}; }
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
