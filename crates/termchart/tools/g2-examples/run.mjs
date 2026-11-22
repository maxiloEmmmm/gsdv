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
// 函数里（fetch(...).then(data => { … chart.render(); })）的局部变量模块作用域的 eval 取不到：在缩进的
// `xxx.render(` 语句前插入 `globalThis.__g2nextScope = (n) => { switch (n) { case 'a': return a; … } }`
// （文件里出现过的所有标识符；不是变量的名字执行到时抛 ReferenceError，由 mocks/g2.js 忽略）。
// 不用直接 eval：那会让 esbuild 把模块当成 CommonJS 包装，顶层 await 失效。
// mocks/g2.js 在 render() 时记下这个作用域，捕获回调的闭包变量时优先用它。插入后打包失败时退回原文。
const RESERVED = new Set('break case catch class const continue debugger default delete do else export extends finally for function if import in instanceof new return super switch this throw try typeof var void while with yield let static enum await implements package protected interface private public null true false undefined NaN Infinity eval arguments as from of type readonly declare keyof infer is any number string boolean object unknown never symbol bigint'.split(' '));
function scopeAccessor(src) {
  const code = src.replace(/\/\/[^\n]*|\/\*[\s\S]*?\*\/|'(?:[^'\\\n]|\\.)*'|"(?:[^"\\\n]|\\.)*"/g, ' ');
  const names = [...new Set(code.match(/(?<![\w$.])[A-Za-z_$][\w$]*/g) || [])].filter((n) => !RESERVED.has(n));
  return `globalThis.__g2nextScope = (n) => { switch (n) { ${names.map((n) => `case ${JSON.stringify(n)}: return ${n};`).join(' ')} } };`;
}
const scopeInject = (file) => ({
  name: 'scope',
  setup(b) {
    b.onLoad({ filter: /.*/ }, (a) => {
      if (fs.realpathSync(a.path) !== fs.realpathSync(file)) return undefined;
      const src = fs.readFileSync(file, 'utf8');
      const lines = src.split('\n');
      let accessor = null;
      for (let i = 0; i < lines.length; i++) {
        const m = lines[i].match(/^(\s+)([A-Za-z_$][\w$]*)\.render\(/);
        if (!m) continue;
        let j = i - 1;
        while (j >= 0 && !lines[j].trim()) j--;
        if (j >= 0 && !/[;{}]\s*$|^\s*\/\//.test(lines[j])) continue;
        accessor ??= scopeAccessor(src);
        lines[i] = `${m[1]}${accessor}\n${lines[i]}`;
      }
      return { contents: lines.join('\n'), loader: file.endsWith('.ts') ? 'ts' : 'js' };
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
