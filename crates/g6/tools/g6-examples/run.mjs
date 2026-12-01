// Capture: esbuild-bundle every site demo / G6 spec file against the recording Graph (mocks/g6.js),
// run each bundle in its own node process, write the raw capture JSON.
//
//   WORK=… G6_REPO=… node run.mjs site  [filter]   → WORK/site-raw/<category>-<section>-<name>.json
//   WORK=… G6_REPO=… node run.mjs tests [filter]   → WORK/tests-raw/<spec path with / → __>.json
//
// A failed build / run leaves `<out>.err`. Bundles are deleted after a successful run (each one
// inlines the real @antv/g6, a few MB).
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import * as esbuild from 'esbuild';
import * as acorn from 'acorn';
import { patternNames } from './jsfree.mjs';

const WORK = process.env.WORK || `${process.env.HOME}/.cache/gsdv-work/g6/harness`;
const REPO = process.env.G6_REPO || `${process.env.HOME}/.cache/gsdv-work/g6/G6`;
const TOOLS = path.dirname(new URL(import.meta.url).pathname);
const G6PKG = `${REPO}/packages/g6`;
const REAL_G6 = `${TOOLS}/node_modules/@antv/g6/esm/index.js`;
const [mode, only] = process.argv.slice(2);
if (mode !== 'site' && mode !== 'tests') {
  console.error('usage: node run.mjs site|tests [filter]');
  process.exit(2);
}
const JOBS = Number(process.env.JOBS || Math.max(2, Math.min(8, os.cpus().length - 2)));

// ---- module resolution ----
// Packages replaced by inert stubs even when installed: renderers and UI frameworks (the capture
// never draws anything).
const FORCE_STUB = /^(@antv\/g-(svg|webgl|canvas|plugin-[\w-]+)|@antv\/g6-extension-[\w-]+|@antv\/g2|@antv\/layout-gpu|@antv\/vendor\/.*|react|react-dom(\/.*)?|antd|@ant-design\/.*|styled-components|lil-gui|jest-canvas-mock|chalk|html2canvas)$/;

// Named imports an importer takes from `pkg` (the stub's named exports; a default export always exists).
function importedNames(importer, pkg) {
  let src = '';
  try { src = fs.readFileSync(importer, 'utf8'); } catch { return { names: [] }; }
  const names = new Set();
  const esc = pkg.replace(/[.*+?^${}()|[\]\\/]/g, '\\$&');
  const re = new RegExp(`(?:import|export)\\s+(?:type\\s+)?((?:(?!\\bimport\\b|\\bfrom\\b)[^;])*?)\\s+from\\s+['"]${esc}['"]`, 'g');
  for (const m of src.matchAll(re)) {
    const braces = m[1].match(/\{([\s\S]*)\}/);
    if (!braces) continue;
    for (const part of braces[1].split(',')) {
      const n = part.replace(/^\s*type\s+/, '').split(/\s+as\s+/)[0].trim();
      if (/^[A-Za-z_$][\w$]*$/.test(n) && n !== 'default') names.add(n);
    }
  }
  return { names: [...names] };
}

const STUB_RUNTIME = `
const stub = (path) => new Proxy(function () {}, {
  get: (_, k) => (k === 'then' || typeof k === 'symbol' ? undefined : k === 'prototype' ? {} : stub(path + '.' + String(k))),
  apply: () => stub(path + '()'),
  construct: () => stub('new ' + path),
});
// Extendable base class: \`class X extends Stubbed {}\` must work.
const base = (path) => new Proxy(class {}, { get: (t, k) => (k in t ? t[k] : k === 'then' || typeof k === 'symbol' ? undefined : stub(path + '.' + String(k))) });
`;

const plugins = (extra = []) => [
  {
    name: 'g6-resolve',
    setup(b) {
      // @antv/g6 (and the tests' `@/src`): real G6 with Graph / register replaced.
      b.onResolve({ filter: /^(@antv\/g6|@\/src)$/ }, () => ({ path: 'g6', namespace: 'g6mock' }));
      b.onLoad({ filter: /.*/, namespace: 'g6mock' }, () => ({
        contents: `export * from ${JSON.stringify(REAL_G6)};\nexport { Graph, register } from ${JSON.stringify(`${TOOLS}/mocks/g6.js`)};\n`,
        resolveDir: TOOLS,
        loader: 'js',
      }));
      b.onResolve({ filter: /^\/demo-runtime(\.ts)?$/ }, () => ({ path: `${TOOLS}/mocks/demo-runtime.js` }));
      b.onResolve({ filter: /^@@\/utils$/ }, () => ({ path: `${TOOLS}/mocks/test-utils.js` }));
      // Same module imported relatively (`../../utils`).
      b.onResolve({ filter: /^\.\.?\/.*utils(\/index)?$/ }, (a) => (path.resolve(a.resolveDir, a.path).replace(/\/index$/, '') === `${G6PKG}/__tests__/utils` ? { path: `${TOOLS}/mocks/test-utils.js` } : undefined));
      b.onResolve({ filter: /^@@\// }, (a) => b.resolve(`./${a.path.slice(3)}`, { resolveDir: `${G6PKG}/__tests__`, kind: a.kind }));
      b.onResolve({ filter: /^@\// }, (a) => b.resolve(`./${a.path.slice(2)}`, { resolveDir: G6PKG, kind: a.kind }));
      // Bare packages: forced stubs, or anything that does not resolve.
      b.onResolve({ filter: /^[^./]/ }, async (a) => {
        if (a.pluginData === 'g6-inner' || a.namespace === 'stub') return undefined;
        const pkg = a.path;
        if (!FORCE_STUB.test(pkg)) {
          const r = await b.resolve(pkg, { resolveDir: a.resolveDir, kind: a.kind, importer: a.importer, pluginData: 'g6-inner' });
          if (!r.errors.length) return r;
        }
        // The name set is part of the path: esbuild loads a path once per bundle, importers differ.
        return { path: `${pkg}#${importedNames(a.importer, pkg).names.sort().join(',')}`, namespace: 'stub' };
      });
      b.onLoad({ filter: /.*/, namespace: 'stub' }, (a) => {
        // The automatic JSX runtime is imported by esbuild itself, not by the source.
        const [pkg, list] = a.path.split('#');
        const names = pkg === 'react/jsx-runtime' ? ['jsx', 'jsxs', 'Fragment'] : list.split(',').filter(Boolean);
        const lines = names.map((n) => `export const ${n} = ${/^[A-Z]/.test(n) ? 'base' : 'stub'}(${JSON.stringify(`${pkg}.${n}`)});`);
        return { contents: `${STUB_RUNTIME}\n${lines.join('\n')}\nexport default stub(${JSON.stringify(pkg)});\n`, loader: 'js' };
      });
      // Assets: jest maps them to `{}`.
      b.onLoad({ filter: /\.(svg|css|less|png)$/ }, () => ({ contents: 'export default {};', loader: 'js' }));
    },
  },
  ...extra,
];

// ---- closure scopes ----
// Callbacks often reference locals of the function that builds the graph (`fetch().then(data => {…})`,
// test demos `async (context) => {…}`); the module-scope eval banner cannot see those. Before every
// statement inside a function that renders (`x.render(…)`, `createGraph(…)`), insert
// `globalThis.__g6nextScope = (n) => { switch (n) { case 'a': return a; … } }` over the names bound in
// the enclosing scopes. mocks/g6.js reads it when serialising at first render. Same technique as
// termchart/tools/g2-examples/run.mjs.
function blockNames(body, out) {
  for (const st of body) {
    const d = st.type === 'ExportNamedDeclaration' ? st.declaration : st;
    if (!d) continue;
    if (d.type === 'VariableDeclaration') for (const x of d.declarations) patternNames(x.id, out);
    else if ((d.type === 'FunctionDeclaration' || d.type === 'ClassDeclaration') && d.id) out.push(d.id.name);
    else if (d.type === 'ImportDeclaration') for (const x of d.specifiers) out.push(x.local.name);
  }
}
// Does the statement (outside nested functions) call `x.render(…)` / `createGraph(…)`?
function rendersIn(node) {
  let hit = false;
  const visit = (n) => {
    if (hit || !n || typeof n.type !== 'string') return;
    if (/Function/.test(n.type)) return;
    if (n.type === 'CallExpression') {
      const c = n.callee;
      if (c.type === 'MemberExpression' && !c.computed && (c.property.name === 'render' || c.property.name === 'draw')) hit = true;
      if (c.type === 'Identifier' && /^create(Demo)?Graph$/.test(c.name)) hit = true;
    }
    for (const [k, v] of Object.entries(n)) {
      if (k === 'type' || k === 'start' || k === 'end') continue;
      if (Array.isArray(v)) v.forEach((x) => x && typeof x === 'object' && visit(x));
      else if (v && typeof v === 'object') visit(v);
    }
  };
  visit(node);
  return hit;
}
function injectScopes(js) {
  const ast = acorn.parse(js, { ecmaVersion: 'latest', sourceType: 'module', allowAwaitOutsideFunction: true });
  const inserts = [];
  const walk = (node, scopes, inFn) => {
    if (!node || typeof node.type !== 'string') return;
    let here = scopes;
    if (/Function/.test(node.type)) {
      const names = [];
      for (const p of node.params) patternNames(p, names);
      if (node.type === 'FunctionExpression' && node.id) names.push(node.id.name);
      here = [...scopes, names];
      inFn = true;
    }
    if ((node.type === 'BlockStatement' || node.type === 'Program') && Array.isArray(node.body)) {
      const names = [];
      blockNames(node.body, names);
      here = [...here, names];
      if (inFn) for (const st of node.body) if (/Statement|Declaration/.test(st.type) && !/Function|Class/.test(st.type) && rendersIn(st)) inserts.push([st.start, here.flat()]);
    }
    for (const [k, v] of Object.entries(node)) {
      if (k === 'type' || k === 'start' || k === 'end') continue;
      if (Array.isArray(v)) v.forEach((x) => x && typeof x === 'object' && walk(x, here, inFn));
      else if (v && typeof v === 'object') walk(v, here, inFn);
    }
  };
  walk(ast, [], false);
  let out = js;
  for (const [at, list] of inserts.sort((x, y) => y[0] - x[0])) {
    const names = [...new Set(list)].filter((n) => n !== 'arguments');
    out = `${out.slice(0, at)}globalThis.__g6nextScope = (n) => { switch (n) { ${names.map((n) => `case ${JSON.stringify(n)}: return ${n};`).join(' ')} } };\n${out.slice(at)}`;
  }
  return inserts.length ? out : null;
}
const scopeInject = (test) => ({
  name: 'scope',
  setup(b) {
    b.onLoad({ filter: /\.(ts|js)$/ }, async (a) => {
      if (a.namespace !== 'file' || a.path.includes('/node_modules/') || !test(a.path)) return undefined;
      const src = fs.readFileSync(a.path, 'utf8');
      try {
        const { code } = await esbuild.transform(src, { loader: a.path.endsWith('.ts') ? 'ts' : 'jsx', jsx: 'automatic', format: 'esm', target: 'esnext', tsconfigRaw: { compilerOptions: { experimentalDecorators: true } } });
        const js = injectScopes(code);
        return js ? { contents: js, loader: 'js', resolveDir: path.dirname(a.path) } : undefined;
      } catch {
        return undefined;
      }
    });
  },
});

// ---- jobs ----
const BASE = {
  bundle: true,
  platform: 'node',
  format: 'esm',
  target: 'node20',
  keepNames: true,
  logLevel: 'silent',
  nodePaths: [`${TOOLS}/node_modules`],
  loader: { '.ts': 'ts', '.js': 'jsx', '.json': 'json' },
  jsx: 'automatic',
  banner: { js: 'globalThis.__g6scope = (n) => eval(n);' },
  tsconfigRaw: { compilerOptions: { experimentalDecorators: true } },
};

const jobs = [];
if (mode === 'site') {
  const root = `${REPO}/packages/site/examples`;
  for (const cat of fs.readdirSync(root).sort()) {
    if (!fs.statSync(path.join(root, cat)).isDirectory()) continue;
    for (const sub of fs.readdirSync(path.join(root, cat)).sort()) {
      const demo = path.join(root, cat, sub, 'demo');
      if (!fs.existsSync(demo)) continue;
      for (const f of fs.readdirSync(demo).sort()) {
        if (!/\.(js|ts)$/.test(f)) continue;
        const file = path.join(demo, f);
        const id = `${cat}-${sub}-${f.replace(/\.(js|ts)$/, '')}`;
        jobs.push({ id, file, build: { entryPoints: [file], plugins: plugins([scopeInject((p) => p === file)]) }, runMs: 4000 });
      }
    }
  }
} else {
  const testsDir = `${G6PKG}/__tests__`;
  const walk = (d) => fs.readdirSync(d, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(d, e.name)) : e.name.endsWith('.spec.ts') ? [path.join(d, e.name)] : []));
  for (const sub of ['unit', 'bugs']) {
    for (const file of walk(path.join(testsDir, sub)).sort()) {
      const rel = path.relative(testsDir, file);
      const id = rel.replace(/\.spec\.ts$/, '').replace(/\//g, '__');
      const entry = `import ${JSON.stringify(`${TOOLS}/mocks/jest.js`)};\nimport ${JSON.stringify(file)};\nawait globalThis.__g6RunTests();\nprocess.exit(0);\n`;
      jobs.push({
        id,
        file,
        build: {
          stdin: { contents: entry, resolveDir: path.dirname(file), sourcefile: `${id}.entry.js`, loader: 'js' },
          define: { __filename: JSON.stringify(file), __dirname: JSON.stringify(path.dirname(file)) },
          plugins: plugins([scopeInject((p) => p === file || p.startsWith(`${testsDir}/demos/`))]),
        },
        runMs: 60000,
      });
    }
  }
}

const rawDir = `${WORK}/${mode}-raw`;
const buildDir = `${WORK}/build/${mode}`;
for (const d of [rawDir, buildDir, `${WORK}/data`]) fs.mkdirSync(d, { recursive: true });

function runNode(out, spec, runMs) {
  return new Promise((resolve) => {
    const child = spawn('node', ['--import', `${TOOLS}/setup.mjs`, out], {
      env: { ...process.env, TZ: 'UTC', SPEC_OUT: spec, RUN_MS: String(runMs), G6_TOOLS: TOOLS, WORK },
      stdio: ['ignore', 'ignore', 'pipe'],
    });
    let stderr = '';
    child.stderr.on('data', (c) => { if (stderr.length < 4000) stderr += c; });
    const timer = setTimeout(() => child.kill('SIGKILL'), runMs + 15000);
    child.on('close', (code, signal) => { clearTimeout(timer); resolve({ code, signal, stderr }); });
  });
}

let ok = 0, fail = 0;
async function one(job) {
  const out = `${buildDir}/${job.id}.mjs`;
  const spec = `${rawDir}/${job.id}.json`;
  for (const f of [spec, spec + '.err']) fs.rmSync(f, { force: true });
  try {
    await esbuild.build({ ...BASE, ...job.build, outfile: out });
  } catch (e) {
    fs.writeFileSync(spec + '.err', 'build: ' + String(e.message).slice(0, 3000));
    fail++;
    return;
  }
  const r = await runNode(out, spec, job.runMs);
  if (fs.existsSync(spec)) {
    ok++;
    fs.rmSync(out, { force: true });
    if (r.code || r.signal) fs.writeFileSync(spec + '.err', `run (exit ${r.code ?? r.signal}, partial capture kept): ${r.stderr.slice(0, 2000)}`);
  } else {
    fs.writeFileSync(spec + '.err', `run (exit ${r.code ?? r.signal}): ${r.stderr.slice(0, 3000) || 'no graph rendered'}`);
    fail++;
  }
}

const queue = jobs.filter((j) => !only || j.id.includes(only));
let next = 0;
await Promise.all(Array.from({ length: JOBS }, async () => {
  while (next < queue.length) await one(queue[next++]);
}));
console.log(`${mode}: captured=${ok} failed=${fail}`);
