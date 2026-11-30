// Reference renders for the compare harness (crates/eguidiagram/examples/compare.rs).
//
// usage: node render.mjs <out-dir> <file.mmd>...      (run through render-refs.sh)
//
// For every input it writes, next to each other in <out-dir>:
//   NAME.png   mermaid-cli's own PNG (renderMermaid(browser, src, "png")), deviceScaleFactor 1,
//              default theme, useMaxWidth off so 1 SVG unit = 1 pixel (no shrink-to-800px).
//   NAME.svg   mermaid-cli's SVG for the same diagram.
//   NAME.json  structure extracted from that SVG in the same Chromium (pixel coordinates of the PNG):
//              { ok, error?, width, height, boxes:[{kind,x,y,w,h}], lines:[{kind,points:[[x,y]..]}],
//                texts:[{text,x,y,w,h}] }
// Errors (diagrams mermaid rejects) give NAME.json with ok=false and no PNG.
// Already rendered files are skipped (delete the outputs to re-render).
import { renderMermaid } from '@mermaid-js/mermaid-cli';
import puppeteer from 'puppeteer';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';

const [outDir, ...files] = process.argv.slice(2);
fs.mkdirSync(outDir, { recursive: true });

// Chromium: $CHROME, else a Playwright-cached Chromium, else puppeteer's own download.
function chrome() {
  if (process.env.CHROME) return process.env.CHROME;
  const cache = path.join(os.homedir(), 'Library/Caches/ms-playwright');
  if (fs.existsSync(cache)) {
    const dir = fs.readdirSync(cache).filter((d) => /^chromium-\d+$/.test(d)).sort().pop();
    if (dir) {
      for (const rel of [
        'chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing',
        'chrome-mac/Chromium.app/Contents/MacOS/Chromium',
        'chrome-mac-x64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing',
        'chrome-linux/chrome',
      ]) {
        const p = path.join(cache, dir, rel);
        if (fs.existsSync(p)) return p;
      }
    }
  }
  return undefined;
}

const browser = await puppeteer.launch({ headless: true, executablePath: chrome() });
const mermaidConfig = {
  theme: 'default',
  flowchart: { useMaxWidth: false },
  sequence: { useMaxWidth: false },
};
const opts = { mermaidConfig, viewport: { width: 800, height: 600, deviceScaleFactor: 1 } };
const probe = await browser.newPage();

// Runs in the page: structure of the SVG in the page's CSS pixels relative to the SVG's top-left.
function extract() {
  const svg = document.querySelector('svg');
  const o = svg.getBoundingClientRect();
  const r = (b) => ({ x: b.left - o.left, y: b.top - o.top, w: b.width, h: b.height });
  const boxes = [];
  const lines = [];
  const texts = [];
  const box = (kind, el) => {
    const b = el.getBoundingClientRect();
    if (b.width > 0 || b.height > 0) boxes.push({ kind, ...r(b) });
  };
  const pathPts = (kind, el) => {
    const len = el.getTotalLength ? el.getTotalLength() : 0;
    const m = el.getScreenCTM();
    if (!m || !(len > 0)) return;
    const n = Math.max(2, Math.min(200, Math.ceil(len / 4)));
    const pts = [];
    for (let i = 0; i <= n; i++) {
      const p = el.getPointAtLength((len * i) / n);
      const q = new DOMPoint(p.x, p.y).matrixTransform(m);
      pts.push([q.x - o.left, q.y - o.top]);
    }
    lines.push({ kind, points: pts });
  };
  const has = (el, ...cls) => cls.some((c) => el.classList.contains(c));
  // flowchart
  svg.querySelectorAll('g.node').forEach((g) => {
    const shape = g.querySelector(':scope > rect, :scope > path, :scope > polygon, :scope > circle, :scope > ellipse, :scope > g.basic, :scope > g');
    box('node', shape || g);
  });
  svg.querySelectorAll('g.cluster').forEach((g) => {
    const rect = g.querySelector(':scope > rect, :scope > path');
    if (rect) box('cluster', rect);
  });
  svg.querySelectorAll('path.flowchart-link, .edgePaths path').forEach((p) => {
    if (!p.closest('marker')) pathPts('edge', p);
  });
  // sequence
  svg.querySelectorAll('rect.actor, rect.actor-top, rect.actor-bottom').forEach((el) => box('actor', el));
  svg.querySelectorAll('g.actor-man, g[class*="actor-man"]').forEach((el) => box('actor', el));
  svg.querySelectorAll('rect.note').forEach((el) => box('note', el));
  svg.querySelectorAll('rect[class*="activation"]').forEach((el) => box('activation', el));
  svg.querySelectorAll('polygon.labelBox').forEach((el) => box('fragment-tab', el));
  svg.querySelectorAll('g').forEach((g) => {
    const loops = g.querySelectorAll(':scope > line.loopLine');
    if (loops.length >= 4) box('fragment', g);
  });
  svg.querySelectorAll('line.messageLine0, line.messageLine1, path.messageLine0, path.messageLine1').forEach((el) => {
    if (el.tagName === 'line') {
      const m = el.getScreenCTM();
      const a = new DOMPoint(el.x1.baseVal.value, el.y1.baseVal.value).matrixTransform(m);
      const b = new DOMPoint(el.x2.baseVal.value, el.y2.baseVal.value).matrixTransform(m);
      lines.push({ kind: 'message', points: [[a.x - o.left, a.y - o.top], [b.x - o.left, b.y - o.top]] });
    } else pathPts('message', el);
  });
  svg.querySelectorAll('line.actor-line, line[class*="actor-line"]').forEach((el) => {
    const m = el.getScreenCTM();
    const a = new DOMPoint(el.x1.baseVal.value, el.y1.baseVal.value).matrixTransform(m);
    const b = new DOMPoint(el.x2.baseVal.value, el.y2.baseVal.value).matrixTransform(m);
    lines.push({ kind: 'lifeline', points: [[a.x - o.left, a.y - o.top], [b.x - o.left, b.y - o.top]] });
  });
  // texts: every label container (foreignObject HTML label or SVG <text>), measured by its glyph range
  const seen = new Set();
  const addText = (el) => {
    const t = (el.textContent || '').replace(/\s+/g, ' ').trim();
    if (!t) return;
    const range = document.createRange();
    range.selectNodeContents(el);
    const b = range.getBoundingClientRect();
    if (b.width <= 0 || b.height <= 0) return;
    texts.push({ text: t, ...r(b) });
  };
  svg.querySelectorAll('foreignObject').forEach((fo) => {
    seen.add(fo);
    addText(fo);
  });
  svg.querySelectorAll('text').forEach((el) => {
    if (el.closest('foreignObject') || el.closest('marker')) return;
    if (has(el, 'sequenceNumber')) return;
    addText(el);
  });
  return { width: o.width, height: o.height, boxes, lines, texts };
}

for (const f of files) {
  const name = path.basename(f, '.mmd');
  const jsonPath = path.join(outDir, name + '.json');
  if (fs.existsSync(jsonPath)) continue;
  const src = fs.readFileSync(f, 'utf8');
  try {
    const png = await renderMermaid(browser, src, 'png', opts);
    fs.writeFileSync(path.join(outDir, name + '.png'), png.data);
    const svg = await renderMermaid(browser, src, 'svg', opts);
    const text = new TextDecoder().decode(svg.data);
    fs.writeFileSync(path.join(outDir, name + '.svg'), text);
    await probe.setContent(`<!doctype html><html><body style="margin:0;background:#fff">${text}</body></html>`);
    const s = await probe.evaluate(extract);
    fs.writeFileSync(jsonPath, JSON.stringify({ ok: true, ...s }));
    console.log(name, 'ok');
  } catch (e) {
    const msg = String(e && e.message ? e.message : e).split('\n')[0];
    fs.writeFileSync(jsonPath, JSON.stringify({ ok: false, error: msg }));
    console.log(name, 'error', msg);
  }
}
await browser.close();
