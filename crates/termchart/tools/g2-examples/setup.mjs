// 运行环境：最小 DOM、带磁盘缓存的 fetch、定时退出。
import fs from 'node:fs';
import crypto from 'node:crypto';
const WORK = process.env.WORK || `${process.env.HOME}/.cache/gsdv-work/g2/harness`;
const TOOLS = new URL('.', import.meta.url).pathname.replace(/\/mocks\/$/, '').replace(/\/$/, '');
const el = () => new Proxy({ style: {}, dataset: {}, classList: { add() {}, remove() {} }, children: [], getContext: () => null, getBoundingClientRect: () => ({ width: 640, height: 480, left: 0, top: 0 }), appendChild(c) { return c; }, append() {}, prepend() {}, remove() {}, setAttribute() {}, addEventListener() {}, removeEventListener() {}, querySelector: () => el(), querySelectorAll: () => [], insertBefore(c) { return c; } }, { get: (t, k) => (k in t ? t[k] : k === 'clientWidth' ? 640 : k === 'clientHeight' ? 480 : k === 'childNodes' ? [] : undefined), set: (t, k, v) => { t[k] = v; return true; } });
// <canvas>：getContext('2d') 记录 fillRect / fill / stroke（自定义 pattern 示例在 options 之前作画），
// 序列化时（mocks/g2.js 的 `__gtree`）写成 G 树：`{type:'rect', style:{width, height, fill}, children:[path…]}`。
const ctx2d = (shapes) => {
  const st = { fillStyle: '#000', strokeStyle: '#000', lineWidth: 1, globalAlpha: 1 };
  let path = '';
  const num = (x) => Math.round(x * 1000) / 1000;
  const paint = (kind, p) => {
    const d = p && p.d !== undefined ? p.d : path;
    const style = kind === 'fill' ? { d, fill: st.fillStyle } : { d, stroke: st.strokeStyle, lineWidth: st.lineWidth };
    const alpha = st[kind === 'fill' ? 'fillOpacity' : 'strokeOpacity'] ?? st.globalAlpha;
    if (alpha !== 1) style[kind === 'fill' ? 'fillOpacity' : 'strokeOpacity'] = alpha;
    shapes.push({ type: 'path', style });
  };
  const api = {
    fillRect(x, y, w, h) { const style = { x, y, width: w, height: h, fill: st.fillStyle }; if ((st.fillOpacity ?? st.globalAlpha) !== 1) style.fillOpacity = st.fillOpacity ?? st.globalAlpha; shapes.push({ type: 'rect', style }); },
    strokeRect(x, y, w, h) { shapes.push({ type: 'rect', style: { x, y, width: w, height: h, stroke: st.strokeStyle, lineWidth: st.lineWidth } }); },
    clearRect() {},
    beginPath() { path = ''; },
    moveTo(x, y) { path += `M ${num(x)} ${num(y)} `; },
    lineTo(x, y) { path += `L ${num(x)} ${num(y)} `; },
    closePath() { path += 'Z '; },
    rect(x, y, w, h) { path += `M ${num(x)} ${num(y)} h ${num(w)} v ${num(h)} h ${num(-w)} Z `; },
    arc(x, y, r) { path += `M ${num(x - r)} ${num(y)} A ${num(r)} ${num(r)} 0 1 0 ${num(x + r)} ${num(y)} A ${num(r)} ${num(r)} 0 1 0 ${num(x - r)} ${num(y)} Z `; },
    fill(p) { paint('fill', p); },
    stroke(p) { paint('stroke', p); },
    scale(sx, sy) { st.sx = sx; st.sy = sy; },
  };
  return new Proxy(st, { get: (t, k) => (k in api ? api[k] : k in t ? t[k] : typeof k === 'symbol' ? undefined : () => undefined), set: (t, k, v) => { t[k] = v; return true; } });
};
const canvasEl = () => {
  const c = el();
  c.tagName = 'CANVAS';
  const shapes = [];
  const ctx = ctx2d(shapes);
  c.getContext = () => ctx;
  c.toDataURL = () => 'data:,';
  c.__gtree = () => {
    const sx = ctx.sx || 1, sy = ctx.sy || 1;
    const width = (c.width ?? 300) / sx, height = (c.height ?? 150) / sy;
    const children = shapes.map((s) => ({ type: s.type, style: { ...s.style } }));
    const root = { type: 'rect', style: { width, height } };
    // 铺满整块画布的第一个 fillRect 当背景。
    const bg = children.findIndex((s) => s.type === 'rect' && !s.style.x && !s.style.y && s.style.width >= width && s.style.height >= height && s.style.fill);
    if (bg >= 0) {
      const [b] = children.splice(bg, 1);
      root.style.fill = b.style.fill;
      if (b.style.fillOpacity !== undefined) root.style.fillOpacity = b.style.fillOpacity;
    }
    if (children.length) root.children = children;
    return root;
  };
  return c;
};
globalThis.document = { getElementById: () => el(), createElement: (tag) => (String(tag).toLowerCase() === 'canvas' ? canvasEl() : el()), createElementNS: () => el(), querySelector: () => el(), querySelectorAll: () => [], body: el(), head: el(), documentElement: el(), addEventListener() {} };
globalThis.window = globalThis;
globalThis.requestAnimationFrame = (f) => setTimeout(() => f(Date.now()), 16);
globalThis.cancelAnimationFrame = (id) => clearTimeout(id);
globalThis.devicePixelRatio = 1;
// 可重复的随机数（mulberry32，固定种子）：示例里随机生成的数据每次捕获都一样。
{
  let seed = 0x9e3779b9;
  Math.random = () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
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
