// 批量：esbuild 打包每个示例 → 子进程运行 → specs/<分类>__<子类>__<名字>.json
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import * as esbuild from 'esbuild';
const WORK = process.env.WORK || '/tmp/g2-harness';
const TOOLS = new URL('.', import.meta.url).pathname.replace(/\/mocks\/$/, '').replace(/\/$/, '');
const root = (process.env.G2_REPO || '/tmp/g2') + '/site/examples';
for (const d of ['build', 'specs', 'data', 'resolved']) fs.mkdirSync(`${WORK}/${d}`, { recursive: true });
const only = process.argv[2];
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
let ok = 0, fail = 0;
for (const [cat, sub, f, file] of files) {
  const id = `${cat}__${sub}__${f.replace(/\.(ts|js)$/, '')}`;
  if (only && !id.includes(only)) continue;
  const out = `${WORK}/build/${id}.mjs`;
  const spec = `${WORK}/specs/${id}.json`;
  for (const f of [spec, spec + '.err']) fs.rmSync(f, { force: true });
  try {
    // banner：模块作用域里的 eval，mocks/g2.js 用它按名字取回调引用的闭包变量（写进 `__env`）。
    await esbuild.build({ entryPoints: [file], bundle: true, platform: 'node', format: 'esm', outfile: out, alias: { '@antv/g2': `${TOOLS}/mocks/g2.js` }, plugins: [stub], logLevel: 'silent', nodePaths: [`${TOOLS}/node_modules`], loader: { '.ts': 'ts' }, banner: { js: 'globalThis.__g2scope = (n) => eval(n);' } });
  } catch (e) { fs.writeFileSync(spec + '.err', 'build: ' + e.message); fail++; continue; }
  const r = spawnSync('node', ['--import', `${TOOLS}/setup.mjs`, out], { env: { ...process.env, SPEC_OUT: spec, RUN_MS: '6000', G2_TOOLS: TOOLS }, timeout: 20000, encoding: 'utf8' });
  if (fs.existsSync(spec)) ok++; else { fs.writeFileSync(spec + '.err', 'run: ' + (r.stderr || '').slice(0, 2000)); fail++; }
}
console.log(`ok=${ok} fail=${fail}`);
