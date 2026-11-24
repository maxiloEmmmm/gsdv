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
// 回调引用的闭包变量（测试函数里的局部辅助函数、常量）：termchart 转换工具的 jsfree.mjs 找自由变量，
// 测试函数的每个 `return` 前插入作用域取值函数，值写进 `{__fn, __env}`（resolve.mjs / convert.mjs 内联）。
// 工具目录可以是仓库里的（termchart/tools/g2-examples 在 ../../../termchart/…），也可以是拷到 HARNESS 下的一份。
const jsfreePath = [`${TOOLS}/jsfree.mjs`, `${TOOLS}/../../../termchart/tools/g2-examples/jsfree.mjs`].find((p) => fs.existsSync(p));
const jsfree = jsfreePath ? await import(pathToFileURL(jsfreePath).href) : null;
const acorn = await import(pathToFileURL(`${HARNESS}/node_modules/acorn/dist/acorn.mjs`).href).catch(() => null);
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

// 测试函数（顶层的 `function x() { … return {…}; }`）里每个 `return` 前插入
// `globalThis.__g2scope = (n) => { switch (n) { case 'a': return a; … } }`：名字是模块顶层与函数体顶层
// 声明的变量、函数与参数（不含导入）。只插在块语句里的 return 前（`if (x) return y;` 这种不插）。
function blockNames(body, out) {
  for (const st of body) {
    const d = st.type === 'ExportNamedDeclaration' ? st.declaration : st;
    if (!d) continue;
    if (d.type === 'VariableDeclaration') for (const x of d.declarations) jsfree.patternNames(x.id, out);
    else if ((d.type === 'FunctionDeclaration' || d.type === 'ClassDeclaration') && d.id) out.push(d.id.name);
  }
}
function injectScopes(js) {
  const ast = acorn.parse(js, { ecmaVersion: 'latest', sourceType: 'module', allowAwaitOutsideFunction: true });
  // 导入的名字（G2 / 工具库的函数，打包时换成了替身）不列：只内联测试文件自己定义的辅助函数与常量。
  const top = [];
  blockNames(ast.body, top);
  // esbuild 转换后 `export function x` 变成顶层函数加末尾的 `export { x }`：只在导出的测试函数里插入。
  const exported = new Set();
  for (const st of ast.body) {
    if (st.type !== 'ExportNamedDeclaration') continue;
    if (st.declaration && st.declaration.id) exported.add(st.declaration.id.name);
    for (const x of st.specifiers || []) exported.add(x.local.name);
  }
  const inserts = [];
  for (const st of ast.body) {
    const fn = st.type === 'ExportNamedDeclaration' ? st.declaration : st;
    if (!fn || fn.type !== 'FunctionDeclaration' || !fn.id || !exported.has(fn.id.name) || fn.body.type !== 'BlockStatement') continue;
    const names = [...top];
    for (const p of fn.params) jsfree.patternNames(p, names);
    blockNames(fn.body.body, names);
    const walk = (node) => {
      if (!node || typeof node.type !== 'string' || /Function/.test(node.type)) return;
      if (node.type === 'BlockStatement' || node.type === 'SwitchCase') {
        for (const x of node.body || node.consequent) if (x.type === 'ReturnStatement') inserts.push([x.start, names]);
      }
      for (const [k, v] of Object.entries(node)) {
        if (k === 'type' || k === 'start' || k === 'end') continue;
        if (Array.isArray(v)) v.forEach((x) => x && typeof x === 'object' && walk(x));
        else if (v && typeof v === 'object') walk(v);
      }
    };
    fn.body.body.forEach(walk);
    for (const x of fn.body.body) if (x.type === 'ReturnStatement') inserts.push([x.start, names]);
  }
  if (!inserts.length) return null;
  let out = js;
  const seen = new Set();
  for (const [at, list] of inserts.sort((x, y) => y[0] - x[0])) {
    if (seen.has(at)) continue;
    seen.add(at);
    const names = [...new Set(list)].filter((n) => n !== 'arguments');
    out = `${out.slice(0, at)}globalThis.__g2scope = (n) => { switch (n) { ${names.map((n) => `case ${JSON.stringify(n)}: return ${n};`).join(' ')} } };\n${out.slice(at)}`;
  }
  return out;
}

const plugin = {
  name: 'stubs',
  setup(b) {
    if (jsfree && acorn) {
      b.onLoad({ filter: /\.ts$/ }, async (a) => {
        if (path.dirname(fs.realpathSync(a.path)) !== fs.realpathSync(plots)) return undefined;
        const src = fs.readFileSync(a.path, 'utf8');
        const { code } = await esbuild.transform(src, { loader: 'ts', format: 'esm', target: 'esnext' });
        let js = null;
        try { js = injectScopes(code); } catch { js = null; }
        return js ? { contents: js, loader: 'js', resolveDir: path.dirname(a.path) } : undefined;
      });
    }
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

// 当前测试函数的作用域（`__g2scope`，导出函数返回后取下）。
let scope = null;
function envOf(src, depth) {
  if (!scope || !jsfree || depth > 3) return undefined;
  const node = jsfree.parseFn(src);
  if (!node) return undefined;
  const env = {};
  for (const name of jsfree.freeVars(node)) {
    if (name in globalThis || name === 'arguments') continue;
    let value;
    try { value = scope(name); } catch { continue; }
    if (value === undefined) continue;
    const s = ser(value, new WeakSet(), depth + 1);
    // 太大的值（整份数据等）不内联。
    if (s !== undefined && JSON.stringify(s ?? null).length <= 200000) env[name] = s;
  }
  return Object.keys(env).length ? env : undefined;
}

// 去掉插入的作用域取值语句（导出的测试函数本身也会被序列化，例如 HOM 的 mark 函数）。
function stripScope(src) {
  const tag = 'globalThis.__g2scope = ';
  for (let at = src.indexOf(tag); at >= 0; at = src.indexOf(tag)) {
    let i = src.indexOf('{', at);
    for (let depth = 0; i < src.length; i++) {
      if (src[i] === '{') depth++;
      else if (src[i] === '}' && --depth === 0) break;
    }
    let end = i + 1;
    if (src[end] === ';') end++;
    while (src[end] === '\n' || src[end] === ' ') end++;
    src = src.slice(0, at) + src.slice(end);
  }
  return src;
}

function ser(v, seen = new WeakSet(), depth = 0) {
  if (typeof v === 'function') {
    const src = stripScope(v.toString());
    if (src.includes('[native code]')) return depth > 0 ? undefined : { __fn: src };
    const env = envOf(src, depth);
    return env ? { __fn: src, __env: env } : { __fn: src };
  }
  if (v instanceof Map) return { __map: [...v.entries()].map((e) => ser(e, seen, depth)) };
  if (v instanceof Set) return { __set: [...v].map((x) => ser(x, seen, depth)) };
  if (v === null || typeof v !== 'object') return typeof v === 'number' && !Number.isFinite(v) ? null : v;
  if (v instanceof Date) return v.toISOString();
  if (ArrayBuffer.isView(v)) return Array.from(v);
  if (seen.has(v)) return { __cycle: true };
  seen.add(v);
  let out;
  if (Array.isArray(v)) out = v.map((x) => ser(x, seen, depth));
  else {
    out = {};
    for (const k of Object.keys(v)) out[k] = ser(v[k], seen, depth);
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
        globalThis.__g2scope = undefined;
        let spec = await Promise.race([fn({}), new Promise((_, r) => setTimeout(() => r(new Error('timeout')), 5000))]);
        scope = globalThis.__g2scope || null;
        if (!spec || typeof spec !== 'object') continue;
        spec = ser(spec);
        scope = null;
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
