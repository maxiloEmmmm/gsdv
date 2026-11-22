// 运行环境：最小 DOM、带磁盘缓存的 fetch、定时退出。
import fs from 'node:fs';
import crypto from 'node:crypto';
const WORK = process.env.WORK || '/tmp/g2-harness';
const TOOLS = new URL('.', import.meta.url).pathname.replace(/\/mocks\/$/, '').replace(/\/$/, '');
const el = () => new Proxy({ style: {}, dataset: {}, classList: { add() {}, remove() {} }, children: [], getContext: () => null, getBoundingClientRect: () => ({ width: 640, height: 480, left: 0, top: 0 }), appendChild(c) { return c; }, append() {}, prepend() {}, remove() {}, setAttribute() {}, addEventListener() {}, removeEventListener() {}, querySelector: () => el(), querySelectorAll: () => [], insertBefore(c) { return c; } }, { get: (t, k) => (k in t ? t[k] : k === 'clientWidth' ? 640 : k === 'clientHeight' ? 480 : k === 'childNodes' ? [] : undefined), set: (t, k, v) => { t[k] = v; return true; } });
// <canvas>：getContext('2d') 返回吞掉所有调用的 2D 上下文（自定义 pattern 示例在 options 之前作画）。
const ctx2d = () => new Proxy({}, { get: (t, k) => (k in t ? t[k] : typeof k === 'symbol' ? undefined : () => undefined), set: (t, k, v) => { t[k] = v; return true; } });
const canvasEl = () => { const c = el(); c.tagName = 'CANVAS'; const ctx = ctx2d(); c.getContext = () => ctx; c.toDataURL = () => 'data:,'; return c; };
globalThis.document = { getElementById: () => el(), createElement: (tag) => (String(tag).toLowerCase() === 'canvas' ? canvasEl() : el()), createElementNS: () => el(), querySelector: () => el(), querySelectorAll: () => [], body: el(), head: el(), documentElement: el(), addEventListener() {} };
globalThis.window = globalThis;
globalThis.requestAnimationFrame = (f) => setTimeout(() => f(Date.now()), 16);
globalThis.cancelAnimationFrame = (id) => clearTimeout(id);
globalThis.devicePixelRatio = 1;
globalThis.Path2D ??= class { constructor(d) { this.d = d; } };
globalThis.Image = class { set src(v) { setTimeout(() => this.onload && this.onload(), 0); } };
const realFetch = globalThis.fetch;
globalThis.fetch = async (url, opts) => {
  const key = crypto.createHash('sha1').update(String(url)).digest('hex');
  const file = `${WORK}/data/${key}`;
  let body;
  if (fs.existsSync(file)) body = fs.readFileSync(file);
  else {
    const res = await realFetch(url, opts);
    body = Buffer.from(await res.arrayBuffer());
    fs.writeFileSync(file, body);
    fs.writeFileSync(file + '.url', String(url));
  }
  return new Response(body, { status: 200 });
};
setTimeout(() => process.exit(0), Number(process.env.RUN_MS || 8000)).unref?.();
