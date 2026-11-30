// 批量：esbuild 打包每个示例 → 子进程运行 → specs/<分类>__<子类>__<名字>.json
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import * as esbuild from 'esbuild';
import * as acorn from 'acorn';
import { patternNames } from './jsfree.mjs';
const WORK = process.env.WORK || `${process.env.HOME}/.cache/gsdv-work/g2/harness`;
const TOOLS = new URL('.', import.meta.url).pathname.replace(/\/mocks\/$/, '').replace(/\/$/, '');
const root = (process.env.G2_REPO || `${process.env.HOME}/.cache/gsdv-work/g2/g2`) + '/site/examples';
for (const d of ['build', 'specs', 'data', 'resolved']) fs.mkdirSync(`${WORK}/${d}`, { recursive: true });
const only = process.argv[2];
// 示例在 UTC 时区里运行：`new Date('2023-06-28 03:30')` 这类本地时间字面量序列化（toISOString）后
// 仍是写的那个时刻，不随本机时区偏移（bar-range-micro 在 +8 区会差 8 小时）；termchart 把没有时区的
// 时间字符串当 UTC，两边一致。
const files = [];
for (const cat of fs.readdirSync(root)) for (const sub of fs.readdirSync(path.join(root, cat))) {
  const demo = path.join(root, cat, sub, 'demo');
  if (!fs.existsSync(demo)) continue;
  for (const f of fs.readdirSync(demo)) if (f.endsWith('.ts') || f.endsWith('.js')) files.push([cat, sub, f, path.join(demo, f)]);
}
// 渲染器、G 插件、G2 扩展、字体加载器：每个包生成一个虚拟 CJS 模块，命名导出见 mocks/stub.cjs 的 make()。
const stub = {
  name: 'stub',
  setup(b) {
    b.onResolve({ filter: /^(@antv\/g$|@antv\/g-|@antv\/g2-extension|webfontloader|@antv\/g-lottie)/ }, (a) => ({ path: a.path, namespace: 'g2stub' }));
    b.onLoad({ filter: /.*/, namespace: 'g2stub' }, (a) => ({ contents: `module.exports = require(${JSON.stringify(`${TOOLS}/mocks/stub.cjs`)}).make(${JSON.stringify(a.path)});`, loader: 'js', resolveDir: `${TOOLS}/mocks` }));
  },
};
// 函数里（fetch(...).then(data => { … chart.render(); })）的局部变量模块作用域的 eval 取不到：先用 esbuild
// 把示例转成 JS，acorn 找出函数里的 `xxx.render(…)` 语句，在它前面插入
// `globalThis.__g2nextScope = (n) => { switch (n) { case 'a': return a; … } }`，名字是这条语句所在的
// 各层作用域里声明的变量与参数（只列确实绑定的名字：引用没绑定的名字会让 esbuild 给同名局部变量改名）。
// 不用直接 eval：那会让 esbuild 把模块当成 CommonJS 包装，顶层 await 失效。
// mocks/g2.js 在 render() 时记下这个作用域，捕获回调的闭包变量时优先用它。插入失败时用原文。
function blockNames(body, out) {
  for (const st of body) {
    const d = st.type === 'ExportNamedDeclaration' ? st.declaration : st;
    if (!d) continue;
    if (d.type === 'VariableDeclaration') for (const x of d.declarations) patternNames(x.id, out);
    else if ((d.type === 'FunctionDeclaration' || d.type === 'ClassDeclaration') && d.id) out.push(d.id.name);
    else if (d.type === 'ImportDeclaration') for (const x of d.specifiers) out.push(x.local.name);
  }
}
function isRender(e) {
  // xxx.render(…) / xxx.render().then(…)
  while (e && e.type === 'CallExpression' && e.callee.type === 'MemberExpression') {
    if (!e.callee.computed && e.callee.property.name === 'render' && e.callee.object.type === 'Identifier') return true;
    e = e.callee.object;
  }
  return false;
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
      if (inFn) for (const st of node.body) if (st.type === 'ExpressionStatement' && isRender(st.expression)) inserts.push([st.start, here.flat()]);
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
    out = `${out.slice(0, at)}globalThis.__g2nextScope = (n) => { switch (n) { ${names.map((n) => `case ${JSON.stringify(n)}: return ${n};`).join(' ')} } };\n${out.slice(at)}`;
  }
  return inserts.length ? out : null;
}
const scopeInject = (file) => ({
  name: 'scope',
  setup(b) {
    b.onLoad({ filter: /.*/ }, async (a) => {
      if (fs.realpathSync(a.path) !== fs.realpathSync(file)) return undefined;
      const src = fs.readFileSync(file, 'utf8');
      const { code } = await esbuild.transform(src, { loader: file.endsWith('.ts') ? 'ts' : 'js', format: 'esm', target: 'esnext' });
      const js = injectScopes(code);
      // 没有要插入的地方：按原文件加载（与以前的打包结果完全一样）。
      return js ? { contents: js, loader: 'js', resolveDir: path.dirname(file) } : undefined;
    });
  },
});
let ok = 0, fail = 0;
for (const [cat, sub, f, file] of files) {
  const id = `${cat}__${sub}__${f.replace(/\.(ts|js)$/, '')}`;
  if (only && !id.includes(only)) continue;
  const out = `${WORK}/build/${id}.mjs`;
  const spec = `${WORK}/specs/${id}.json`;
  for (const f of [spec, spec + '.err']) fs.rmSync(f, { force: true });
  try {
    // banner：模块作用域里的 eval，mocks/g2.js 用它按名字取回调引用的闭包变量（写进 `__env`）。
    const opts = { entryPoints: [file], bundle: true, platform: 'node', format: 'esm', outfile: out, alias: { '@antv/g2': `${TOOLS}/mocks/g2.js` }, logLevel: 'silent', nodePaths: [`${TOOLS}/node_modules`], loader: { '.ts': 'ts' }, banner: { js: 'globalThis.__g2scope = (n) => eval(n);' } };
    try { await esbuild.build({ ...opts, plugins: [stub, scopeInject(file)] }); } catch { await esbuild.build({ ...opts, plugins: [stub] }); }
  } catch (e) { fs.writeFileSync(spec + '.err', 'build: ' + e.message); fail++; continue; }
  const r = spawnSync('node', ['--import', `${TOOLS}/setup.mjs`, out], { env: { ...process.env, TZ: 'UTC', SPEC_OUT: spec, RUN_MS: '6000', G2_TOOLS: TOOLS }, timeout: 20000, encoding: 'utf8' });
  if (fs.existsSync(spec)) ok++; else { fs.writeFileSync(spec + '.err', 'run: ' + (r.stderr || '').slice(0, 2000)); fail++; }
}
console.log(`ok=${ok} fail=${fail}`);
