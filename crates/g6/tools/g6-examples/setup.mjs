// Runtime for one captured bundle (`node --import setup.mjs build/<id>.mjs`): minimal DOM, disk-cached
// fetch, fixed-seed Math.random, exit timer. Adapted from termchart/tools/g2-examples/setup.mjs.
import fs from 'node:fs';
import crypto from 'node:crypto';

const WORK = process.env.WORK || `${process.env.HOME}/.cache/gsdv-work/g6/harness`;

// Any DOM element: every property access returns something harmless.
const el = () =>
  new Proxy(
    {
      style: {},
      dataset: {},
      classList: { add() {}, remove() {}, toggle() {}, contains: () => false },
      children: [],
      childNodes: [],
      getContext: () => null,
      getBoundingClientRect: () => ({ width: 640, height: 480, left: 0, top: 0, right: 640, bottom: 480, x: 0, y: 0 }),
      appendChild(c) { return c; },
      append() {},
      prepend() {},
      remove() {},
      removeChild(c) { return c; },
      replaceChildren() {},
      setAttribute() {},
      getAttribute: () => null,
      addEventListener() {},
      removeEventListener() {},
      querySelector: () => el(),
      querySelectorAll: () => [],
      insertBefore(c) { return c; },
      cloneNode: () => el(),
    },
    {
      get: (t, k) => (k in t ? t[k] : /^(client|offset|scroll)Width$/.test(k) ? 640 : /^(client|offset|scroll)Height$/.test(k) ? 480 : k === 'ownerDocument' ? globalThis.document : undefined),
      set: (t, k, v) => { t[k] = v; return true; },
    },
  );
globalThis.__g6mElement = el;
globalThis.document = {
  getElementById: () => el(),
  createElement: () => el(),
  createElementNS: () => el(),
  createTextNode: () => el(),
  querySelector: () => el(),
  querySelectorAll: () => [],
  body: el(),
  head: el(),
  documentElement: el(),
  addEventListener() {},
  removeEventListener() {},
};
globalThis.window = globalThis;
globalThis.location ??= { href: 'http://localhost/', origin: 'http://localhost', protocol: 'http:', host: 'localhost', hostname: 'localhost', pathname: '/', search: '', hash: '' };
globalThis.addEventListener ??= () => {};
globalThis.removeEventListener ??= () => {};
globalThis.getComputedStyle = () => new Proxy({}, { get: () => '' });
globalThis.requestAnimationFrame = (f) => setTimeout(() => f(Date.now()), 16);
globalThis.cancelAnimationFrame = (id) => clearTimeout(id);
globalThis.devicePixelRatio = 1;
globalThis.ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} };
globalThis.MutationObserver ??= class { observe() {} disconnect() {} };
globalThis.HTMLElement ??= class {};
for (const n of ['UIEvent', 'MouseEvent', 'PointerEvent', 'WheelEvent', 'KeyboardEvent', 'FocusEvent', 'TouchEvent', 'DragEvent']) {
  globalThis[n] ??= class extends Event { constructor(type, init = {}) { super(type, init); Object.assign(this, init); } };
}
globalThis.Image = class { set src(v) { setTimeout(() => this.onload && this.onload(), 0); } };
globalThis.Path2D ??= class { constructor(d) { this.d = d; } };
globalThis.alert = () => {};
globalThis.localStorage ??= { getItem: () => null, setItem() {}, removeItem() {} };

// Reproducible randomness (mulberry32, fixed seed): random demo data is identical on every capture.
{
  let seed = 0x9e3779b9;
  Math.random = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

// fetch with a disk cache under WORK/data (key = sha1(url)); `<key>.url` records the source.
const realFetch = globalThis.fetch;
globalThis.fetch = async (url, opts) => {
  const key = crypto.createHash('sha1').update(String(url)).digest('hex');
  const file = `${WORK}/data/${key}`;
  let body;
  if (fs.existsSync(file)) body = fs.readFileSync(file);
  else {
    const res = await realFetch(url, opts);
    if (!res.ok) throw new Error(`fetch ${url}: HTTP ${res.status}`);
    body = Buffer.from(await res.arrayBuffer());
    fs.mkdirSync(`${WORK}/data`, { recursive: true });
    fs.writeFileSync(file, body);
    fs.writeFileSync(file + '.url', String(url));
  }
  return new Response(body, { status: 200 });
};

// Demos with timers / animations never finish on their own.
setTimeout(() => process.exit(0), Number(process.env.RUN_MS || 4000)).unref?.();
