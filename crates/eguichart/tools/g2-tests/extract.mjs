// 从 G2 集成测试（__tests__/plots/<分类>/*.ts）提取 spec：
//   HARNESS=/tmp/g2-harness G2_REPO=/tmp/g2 WORK=/tmp/g2-tests node extract.mjs [分类=static]
// 每个导出函数调用一次，返回值（函数序列化成 {__fn}，本地数据 data/*.csv|json 内联）写到
// $WORK/specs/<函数名>.json（{options, init}，与 termchart/tools/g2-examples 的中间格式相同），
// 之后用同目录的 resolve.mjs（termchart 转换工具）把回调转成表达式：
//   WORK=/tmp/g2-tests node ../../../termchart/tools/g2-examples/resolve.mjs
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const HARNESS = process.env.HARNESS || '/tmp/g2-harness';
const G2 = process.env.G2_REPO || '/tmp/g2';
const WORK = process.env.WORK || '/tmp/g2-tests';
const category = process.argv[2] || 'static';
const esbuild = await import(pathToFileURL(`${HARNESS}/node_modules/esbuild/lib/main.js`).href);
const { csvParse, tsvParse, autoType } = await import(pathToFileURL(`${HARNESS}/node_modules/d3-dsv/dist/d3-dsv.mjs`).href);
const TOOLS = path.dirname(new URL(import.meta.url).pathname);
for (const d of ['build', 'specs', 'resolved']) fs.mkdirSync(`${WORK}/${d}`, { recursive: true });

const plots = `${G2}/__tests__/plots/${category}`;
const dataDir = `${G2}/__tests__/data`;
// 测试里直接 fetch('data/…') 的本地文件。
const realFetch = globalThis.fetch;
globalThis.fetch = async (u, o) => {
  const s = String(u);
  if (!/^https?:/.test(s)) return new Response(fs.readFileSync(`${dataDir}/${s.replace(/^.*data\//, '')}`));
  return realFetch(u, o);
};

// 模块替身：G2 源码（只用类型与少量工具）、@antv/g、d3-fetch（读本地文件）。
fs.writeFileSync(`${WORK}/stub-src.mjs`, `
const noop = () => {};
const handler = { get: (_, k) => (k === '__esModule' ? true : k === 'default' ? proxy : proxy) , apply: () => proxy, construct: () => ({}) };
const proxy = new Proxy(function () {}, handler);
export default proxy;
export const register = noop, Chart = class { constructor() {} options() { return this; } render() { return Promise.resolve(this); } on() { return this; } };
export const stdlib = () => ({}), corelib = () => ({}), plotlib = () => ({}), geolib = () => ({}), graphlib = () => ({});
export const Mark = proxy, Runtime = Chart, extend = () => Chart, ChartEvent = new Proxy({}, { get: (_, k) => String(k) });
export const PLOT_CLASS_NAME = 'plot', ELEMENT_CLASS_NAME = 'element', MASK_CLASS_NAME = 'mask', LABEL_CLASS_NAME = 'label';
export const createDatumof = noop, selectG2Elements = () => [], selectPlotArea = noop, select = () => proxy, renderToMountedElement = noop;
export const Text = class {}, Path = class {}, Rect = class {}, Circle = class {}, Group = class {}, Line = class {}, Polygon = class {}, Image = class {}, HTML = class {}, Polyline = class {};
export const Canvas = class {}, CustomElement = class {}, DisplayObject = class {};
export const register2 = noop;
`);
fs.writeFileSync(`${WORK}/stub-fetch.mjs`, `
import fs from 'node:fs';
import { csvParse, tsvParse, autoType } from ${JSON.stringify(`${HARNESS}/node_modules/d3-dsv/dist/d3-dsv.mjs`)};
const local = (u) => ${JSON.stringify(dataDir)} + '/' + String(u).replace(/^.*data\\//, '');
export async function csv(u, row) { return csvParse(fs.readFileSync(local(u), 'utf8'), row); }
export async function json(u) { return JSON.parse(fs.readFileSync(local(u), 'utf8')); }
export async function text(u) { return fs.readFileSync(local(u), 'utf8'); }
export async function tsv(u, row) { return tsvParse(fs.readFileSync(local(u), 'utf8'), row); }
`);
fs.writeFileSync(`${WORK}/stub-fecha.mjs`, `export const format = (d, f) => String(d); export default { format };`);

const plugin = {
  name: 'stubs',
  setup(b) {
    b.onResolve({ filter: /\.\.\/\.\.\/\.\.\/src(\/.*)?$/ }, () => ({ path: `${WORK}/stub-src.mjs` }));
    b.onResolve({ filter: /^@antv\/g($|-)/ }, () => ({ path: `${WORK}/stub-src.mjs` }));
    b.onResolve({ filter: /^@antv\/g2-extension/ }, () => ({ path: `${WORK}/stub-src.mjs` }));
    b.onResolve({ filter: /^@antv\/vendor\/d3-fetch$/ }, () => ({ path: `${WORK}/stub-fetch.mjs` }));
    b.onResolve({ filter: /^d3-fetch$/ }, () => ({ path: `${WORK}/stub-fetch.mjs` }));
    b.onResolve({ filter: /^fecha$/ }, () => ({ path: `${WORK}/stub-fecha.mjs` }));
    b.onResolve({ filter: /^@antv\/vendor\/(.*)$/ }, (args) => {
      const name = args.path.replace('@antv/vendor/', '');
      return { path: require_resolve(name) };
    });
    b.onResolve({ filter: /^@antv\/expr$/ }, () => ({ path: `${WORK}/stub-src.mjs` }));
  },
};
function require_resolve(name) {
  const pkg = JSON.parse(fs.readFileSync(`${HARNESS}/node_modules/${name}/package.json`, 'utf8'));
  const entry = pkg.module || (pkg.exports && pkg.exports['.'] && (pkg.exports['.'].import || pkg.exports['.'].module)) || pkg.main || 'index.js';
  return path.join(`${HARNESS}/node_modules/${name}`, typeof entry === 'string' ? entry : 'index.js');
}

function ser(v, seen = new WeakSet()) {
  if (typeof v === 'function') return { __fn: v.toString() };
  if (v === null || typeof v !== 'object') return typeof v === 'number' && !Number.isFinite(v) ? null : v;
  if (v instanceof Date) return v.toISOString();
  if (ArrayBuffer.isView(v)) return Array.from(v);
  if (seen.has(v)) return { __cycle: true };
  seen.add(v);
  let out;
  if (Array.isArray(v)) out = v.map((x) => ser(x, seen));
  else {
    out = {};
    for (const k of Object.keys(v)) out[k] = ser(v[k], seen);
  }
  seen.delete(v);
  return out;
}

// 本地 fetch 数据内联。
function inlineData(spec) {
  const walk = (v) => {
    if (Array.isArray(v)) return v.map(walk);
    if (v && typeof v === 'object') {
      const out = {};
      for (const [k, x] of Object.entries(v)) out[k] = walk(x);
      if (out.type === 'fetch' && typeof out.value === 'string' && !/^https?:/.test(out.value)) {
        const file = `${dataDir}/${out.value.replace(/^.*data\//, '')}`;
        if (fs.existsSync(file)) {
          const text = fs.readFileSync(file, 'utf8');
          const fmt = out.format || (file.endsWith('.csv') ? 'csv' : file.endsWith('.tsv') ? 'tsv' : 'json');
          const parse = { csv: csvParse, tsv: tsvParse }[fmt];
          const value = parse ? parse(text, autoType).map((r) => ({ ...r })) : JSON.parse(text);
          const { value: _, format: __, ...rest } = out;
          return { ...rest, type: 'inline', value: ser(value), source: out.value };
        }
      }
      return out;
    }
    return v;
  };
  return walk(spec);
}

let ok = 0, fail = 0;
const files = fs.readdirSync(plots).filter((f) => f.endsWith('.ts') && f !== 'index.ts');
for (const f of files) {
  const out = `${WORK}/build/${f.replace(/\.ts$/, '.mjs')}`;
  try {
    await esbuild.build({
      entryPoints: [path.join(plots, f)], bundle: true, platform: 'node', format: 'esm', outfile: out,
      plugins: [plugin], logLevel: 'silent', nodePaths: [`${HARNESS}/node_modules`], loader: { '.ts': 'ts' },
    });
    const mod = await import(pathToFileURL(out).href + `?t=${Date.now()}`);
    for (const [name, fn] of Object.entries(mod)) {
      if (typeof fn !== 'function') continue;
      try {
        let spec = await Promise.race([fn({}), new Promise((_, r) => setTimeout(() => r(new Error('timeout')), 5000))]);
        if (!spec || typeof spec !== 'object') continue;
        spec = ser(spec);
        const { width = 640, height = 480 } = spec;
        spec = inlineData({ ...spec, width, height });
        fs.writeFileSync(`${WORK}/specs/${name}.json`, JSON.stringify({ options: spec, init: { width, height } }));
        ok++;
      } catch (e) {
        fs.writeFileSync(`${WORK}/specs/${name}.json.err`, String(e && e.stack || e).slice(0, 2000));
        fail++;
      }
    }
  } catch (e) {
    fs.writeFileSync(`${WORK}/build/${f}.err`, String(e && e.stack || e).slice(0, 2000));
    fail++;
  }
}
console.log(`ok=${ok} fail=${fail}`);
