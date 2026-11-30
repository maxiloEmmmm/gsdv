// 把捕获的 G2 options 转成 termchart spec：内联远程数据，把回调函数转成表达式。
import fs from 'node:fs';
import crypto from 'node:crypto';
import { csvParse, autoType } from 'd3-dsv';
import { convert, IR } from './convert.mjs';
const WORK = process.env.WORK || `${process.env.HOME}/.cache/gsdv-work/g2/harness`;
// 与 run.mjs 一样按 UTC 解析时间（d3-dsv autoType 把没有时区的日期时间当本地时间）。
process.env.TZ = 'UTC';
const TOOLS = new URL('.', import.meta.url).pathname.replace(/\/mocks\/$/, '').replace(/\/$/, '');

async function fetchCached(url) {
  const key = crypto.createHash('sha1').update(String(url)).digest('hex');
  const file = `${WORK}/data/${key}`;
  if (!fs.existsSync(file)) {
    const res = await fetch(url);
    fs.writeFileSync(file, Buffer.from(await res.arrayBuffer()));
  }
  return fs.readFileSync(file, 'utf8');
}

let stats = { fn: 0, fnOk: 0, fetch: 0, fetchFail: 0, object: 0 };

// 按顶层逗号切分（忽略括号、引号内的逗号）。
function splitTop(s) {
  const out = []; let depth = 0, quote = null, start = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (quote) { if (c === quote && s[i - 1] !== '\\') quote = null; continue; }
    if (c === '"' || c === "'" || c === '`') quote = c;
    else if ('([{'.includes(c)) depth++;
    else if (')]}'.includes(c)) depth--;
    else if (c === ',' && depth === 0) { out.push(s.slice(start, i)); start = i + 1; }
  }
  out.push(s.slice(start));
  return out.map((x) => x.trim()).filter(Boolean);
}

// `{ ...d, a: E1, b: E2 }` → { __object: { a: {expr}, b: {expr} }, spread: true }
function objectLiteral(inner) {
  const fields = {}; let spread = false;
  for (const part of splitTop(inner)) {
    if (part.startsWith('...')) { spread = true; continue; }
    const m = part.match(/^(?:"([^"]+)"|'([^']+)'|([A-Za-z_$\u0080-\uffff][\w$\u0080-\uffff]*))\s*:\s*([\s\S]+)$/);
    if (m) {
      const e = fnToExpr(`(d) => ${m[4]}`);
      if (e === null || typeof e !== 'string') return null;
      stats.fnOk--; stats.fn--;
      fields[m[1] || m[2] || m[3]] = { expr: e };
    } else if (/^[A-Za-z_$][\w$]*$/.test(part)) {
      fields[part] = { expr: part === 'd' ? 'd' : `d.${part}` };
    } else return null;
  }
  stats.object++;
  return { __object: fields, spread };
}

// 按顶层逗号切参数：`{u, v}, i` → ['{u, v}', 'i']。
function splitParams(src) {
  const out = [];
  let depth = 0;
  let cur = '';
  for (const ch of src) {
    if ('{[('.includes(ch)) depth++;
    if ('}])'.includes(ch)) depth--;
    if (ch === ',' && depth === 0) { out.push(cur.trim()); cur = ''; } else cur += ch;
  }
  out.push(cur.trim());
  return out.filter(Boolean);
}

// 函数源码 → 表达式。支持：箭头函数 / function 单返回值；模板字符串；Math.*；toFixed；参数改名为 d。
function fnToExpr(src) {
  stats.fn++;
  let s = src.trim();
  let params = [];
  let body;
  let m = s.match(/^(?:async\s*)?\(([^)]*)\)\s*=>\s*([\s\S]*)$/) || s.match(/^(?:async\s*)?([A-Za-z_$][\w$]*)\s*=>\s*([\s\S]*)$/);
  if (m) { params = splitParams(m[1]); body = m[2].trim(); }
  else if ((m = s.match(/^function\s*[\w$]*\s*\(([^)]*)\)\s*\{([\s\S]*)\}$/))) { params = splitParams(m[1]); body = `{${m[2]}}`; }
  else return null;
  if (body.startsWith('{')) {
    const r = body.match(/^\{\s*return\s+([\s\S]*?);?\s*\}$/);
    if (!r) return null;
    body = r[1];
  }
  if (body.startsWith('(') && body.endsWith(')')) body = body.slice(1, -1).trim();
  // 第二个参数是行号：改名为 i。
  const second = params[1];
  if (second && /^[A-Za-z_$][\w$]*$/.test(second) && second !== 'i') {
    body = body.replace(new RegExp(`(?<![\\w$.'"])${second.replace(/[$]/g, '\\$')}(?![\\w$])`, 'g'), 'i');
  }
  // 解构参数 ({ value }) => value：把字段名改写成 d.field。
  const first = params[0] || 'd';
  if (first.startsWith('[')) return null;
  if (!/^[\w${][\w$\s,:{}]*$/.test(first)) return null;
  if (first.startsWith('{')) {
    const parts = first.replace(/[{}]/g, '').split(',').map((f) => f.trim()).filter(Boolean);
    for (const part of parts) {
      if (part.startsWith('...')) {
        const rest = part.slice(3).trim();
        if (rest !== 'd') body = body.replace(new RegExp(`(?<![\\w$.'"])${rest}(?![\\w$])`, 'g'), 'd');
        continue;
      }
      const [field, alias] = part.split(':').map((x) => x.trim());
      const name = alias || field;
      body = body.replace(new RegExp(`(?<![\\w$.'"])${name}(?![\\w$])`, 'g'), `d.${field}`);
    }
  } else if (first !== 'd') {
    const esc = first.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    body = body.replace(new RegExp(`(?<![\\w$.'"])${esc}(?![\\w$])`, 'g'), 'd');
  }
  if (body.startsWith('{') && body.endsWith('}')) return objectLiteral(body.slice(1, -1));
  // 模板字符串 → 拼接。
  body = body.replace(/`([^`]*)`/g, (_, inner) => {
    const parts = inner.split(/\$\{([^}]*)\}/);
    const out = parts.map((p, i) => (i % 2 ? `(${p})` : `'${p.replace(/'/g, "\\'")}'`)).filter((p) => p !== "''");
    // 只有插值（`${d.year}`）时结果仍是字符串：前面拼 ''（否则数值字段变成连续比例尺）。
    if (out.length > 0 && out.every((p, i) => !p.startsWith("'"))) out.unshift("''");
    return '(' + out.join(' + ') + ')';
  });
  body = body
    .replace(/Math\.(abs|round|floor|ceil|sqrt|pow|log10|log|exp|min|max)\(/g, '$1(')
    .replace(/\(([^()]+)\)\.toFixed\((\d+)\)/g, "format($1, '.$2f')")
    .replace(/([\w$.]+)\.toFixed\((\d+)\)/g, "format($1, '.$2f')")
    .replace(/\bnew Date\(/g, 'Date(')
    .replace(/\+\s*d\b/g, '+d')
    .replace(/Number\(([^()]*)\)/g, 'number($1)')
    .replace(/String\(([^()]*)\)/g, 'string($1)');
  body = body.replace(/\?\./g, '.');
  // 正则字面量（/\W/ 等）不支持。
  if (/(^|[(,=:\s])\/[^/*\s][^/]*\/[gimsuy]*/.test(body)) return null;
  // 表达式引擎已支持 .length / .split / .slice / .includes / d[0]；多语句、箭头、数组高阶方法仍不支持。
  if (/[;{}]|=>|\bfunction\b|\.map\(|\.filter\(|\.reduce\(|\.forEach\(|\bnew\b/.test(body)) return null;
  stats.fnOk++;
  return body;
}

// 旧转换的结果是否引用了闭包常量（mocks/g2.js 捕获的 `__env`）：引用了就改用 convert.mjs 内联。
function usesEnv(e, env) {
  if (!env) return false;
  // `{__object}` 结果：逐个字段的表达式文本（JSON 文本里名字前面是引号，会被当成字符串跳过）。
  const text = typeof e === 'string' ? e : e && e.__object ? Object.values(e.__object).map((x) => (x && x.expr) || '').join('\n') : JSON.stringify(e);
  return Object.keys(env).some((name) => new RegExp(`(?<![\\w$.'"])${name.replace(/[$]/g, '\\$')}(?![\\w$'"])`).test(text));
}

// 未能转换的回调（写到 WORK/unsupported.json，供统计）。
const unsupported = [];
let currentFile = '';

function convertFn(v, path, opts) {
  const r = convert(v.__fn, v.__env || {}, opts);
  if (r.ok) { stats.fnNew = (stats.fnNew || 0) + 1; return r.value; }
  unsupported.push({ file: currentFile, path, reason: r.reason });
  return null;
}

// html 回调（终端画不了 html）：只留可见文本。返回 {key: 新值} 或 null。
// - 坐标轴 `labelRender(datum)` → `labelFormatter`（datum.label / datum.value → 刻度值 d）；
// - 标签 `render(text, datum, i, data)` → 标签的 `text`；
// - tooltip `render` → 不转换（用默认 tooltip）。
// 原回调保留在 `{__html: 源码}`。
function htmlRender(v, k, path) {
  const fn = v[k];
  if (!fn || typeof fn !== 'object' || fn.__fn === undefined) return null;
  const html = { __html: fn.__fn };
  if (k === 'render' && /\.tooltip$/.test(path)) return { [k]: html };
  if (k === 'labelRender') {
    const datum = IR.obj({ label: IR.expr('d'), value: IR.expr('d'), id: IR.expr('i') });
    const r = convertFn(fn, `${path}.${k}`, { html: true, params: [datum, IR.expr('i'), IR.data()] });
    if (!r || !r.expr) return null;
    return v.labelFormatter === undefined ? { [k]: html, labelFormatter: r } : { [k]: html };
  }
  if (k === 'render' && /\.labels\[\d+\]$/.test(path)) {
    const text = typeof v.text === 'string' ? IR.expr(/^[A-Za-z_$][\w$]*$/.test(v.text) ? `d.${v.text}` : `d[${JSON.stringify(v.text)}]`) : IR.expr('d');
    const r = convertFn(fn, `${path}.${k}`, { html: true, params: [text, IR.expr('d'), IR.expr('i'), IR.data()] });
    if (!r || !r.expr) return null;
    return { [k]: html, text: r };
  }
  return null;
}

// 回调转换：旧的正则转换优先（结果保持不变）；失败或引用了闭包常量时用 convert.mjs。
function fnValue(v, path) {
  // 自定义图形回调在捕获时执行出的静态 G 图形树（mocks/g2.js 的 g2mEvalShapes）。
  if (v.__tree && !v.__tree.__tree_error) { stats.tree = (stats.tree || 0) + 1; return v.__tree; }
  const r = fnValueInner(v, path);
  if (v.__tree && r && r.__unsupported_fn !== undefined) {
    const u = unsupported.findLast((x) => x.file === currentFile && x.path === path);
    if (u) u.reason += `；执行成图形树失败：${v.__tree.__tree_error}`;
  }
  return r;
}
// 比例尺组变换回调（`scale.y.groupTransform`）：认出 G2 示例里的实现，换成 termchart 内置的同名变换
// （termchart/src/scale.rs 的 sync_ticks_from_zero 就是 multi-line-sync 示例 syncTicksOfDomainsFromZero 的移植）。
const GROUP_TRANSFORMS = [
  {
    name: 'syncTicksOfDomainsFromZero',
    // 先 nice，再按 10 的幂把上限归一，放大到最大的归一值。
    test: (src) => /scale\.update\(\{nice:(true|!0)\}\)/.test(src) && /Math\.pow\(10,Math\.ceil\(Math\.log\(\w+\)\/Math\.LN10\)\)/.test(src) && /Math\.max\(\.\.\.\w+\)/.test(src) && /domain:\[\w+\[0\],\w+\]/.test(src),
  },
];
function groupTransformName(src) {
  const compact = src.replace(/\s+/g, '');
  const hit = GROUP_TRANSFORMS.find((g) => g.test(compact));
  return hit ? hit.name : null;
}

function fnValueInner(v, path) {
  if (/\.groupTransform$/.test(path)) {
    const name = groupTransformName(v.__fn);
    if (name) { stats.groupTransform = (stats.groupTransform || 0) + 1; return name; }
  }
  // d3-interpolate 的颜色插值函数（interpolateHcl 等）：换成名字。
  if (/\.interpolate$/.test(path)) {
    const m = v.__fn.match(/\(start = (hcl|lab|hsl|cubehelix|rgb)\(start\)\)/);
    if (m) return m[1];
  }
  // 数据标签的 formatter(text, datum, i, data)：termchart 里单独的 `d` 是文字、`d.x` 是数据行字段，
  // 所以前两个参数都绑到 `d`。
  if (/\.labels\[\d+\]\.formatter$/.test(path) && /^\s*(function\s*\w*\s*)?\(\s*\w+\s*,\s*\w+/.test(v.__fn)) {
    const d = IR.expr('d');
    const r = convertFn(v, path, { params: [d, d, IR.expr('i'), IR.data()] });
    if (r !== null) return r;
  }
  const e = fnToExpr(v.__fn);
  if (e !== null && !usesEnv(e, v.__env)) return typeof e === 'object' ? e : { expr: e };
  // 坐标轴 / 图例的文字回调返回 G 图形（axis 的 medal(i)）：终端只画文字，图形里只留 text 节点的文字。
  const r = convertFn(v, path, /\.(labelFormatter|itemLabelText|formatter)$/.test(path) ? { gtext: true } : {});
  if (r !== null) return r;
  if (e !== null) return typeof e === 'object' ? e : { expr: e };
  return { __unsupported_fn: v.__fn };
}

// 数据变换里的回调能否转换（决定是否改用 mocks/g2.js 捕获时算好的数据）。
// 示例自己 register('data.<名字>') 的数据变换（mocks/g2.js 记在根字段 registered）；
// termchart 原生支持的（feature / mesh）照旧，其余用捕获时算好的数据。
let registeredData = [];
const NATIVE_DATA_TRANSFORMS = new Set(['feature', 'mesh']);

function transformConvertible(t) {
  if (!t || typeof t !== 'object') return true;
  if (registeredData.includes(t.type) && !NATIVE_DATA_TRANSFORMS.has(t.type)) return false;
  const cb = t.callback;
  if (!cb || cb.__fn === undefined) return true;
  if (t.type === 'custom' && /^function\s+(linear|exponential|logarithmic|polynomial|quadratic|power|loess)\s*\(/.test(cb.__fn)) return true;
  // 旧转换能处理的保持原样（例如 sankey 的 `data => ({links: data})`）。
  const old = fnToExpr(cb.__fn);
  if (old !== null && !usesEnv(old, cb.__env)) return true;
  return convert(cb.__fn, cb.__env || {}, t.type === 'custom' ? { mode: 'data' } : {}).ok;
}

async function walk(v, path) {
  if (Array.isArray(v)) {
    const items = await Promise.all(v.map((x, i) => walk(x, `${path}[${i}]`)));
    // custom 数据变换：`data => data.map(…)` 换成 map / filter 变换。
    if (/\.data\.transform$/.test(path)) {
      const out = [];
      items.forEach((t, i) => {
        const cb = v[i] && v[i].type === 'custom' && v[i].callback;
        if (cb && cb.__fn !== undefined && t.type === 'custom') {
          const old = fnToExpr(cb.__fn);
          if (old === null || usesEnv(old, cb.__env)) {
            const at = `${path}[${i}].callback`;
            const r = convertFn(cb, at, { mode: 'data' });
            if (r) {
              for (let j = unsupported.length - 1; j >= 0; j--) if (unsupported[j].file === currentFile && unsupported[j].path === at) unsupported.splice(j, 1);
              out.push(...r);
              return;
            }
          }
        }
        out.push(t);
      });
      return out;
    }
    return items;
  }
  if (v && typeof v === 'object') {
    // d3-regression 的回归函数：换成原生的 regression 数据变换。
    if (v.type === 'custom' && v.callback && v.callback.__fn) {
      const m = v.callback.__fn.match(/^function\s+(linear|exponential|logarithmic|polynomial|quadratic|power|loess)\s*\(/);
      if (m) {
        // d3-regression 的 .domain([min, max])（mocks/g2.js 读出的 __regression）：拟合曲线画在这个 x 区间上。
        // .order() 只对多项式有意义；.bandwidth() 只对 loess 有意义。
        const reg = v.callback.__regression || {};
        const out = { type: 'regression', method: m[1] };
        if (Array.isArray(reg.domain) && reg.domain.length === 2) out.domain = reg.domain;
        if (m[1] === 'polynomial' && typeof reg.order === 'number') out.order = reg.order;
        if (m[1] === 'loess' && typeof reg.bandwidth === 'number') out.bandwidth = reg.bandwidth;
        return out;
      }
    }
    // sort 数据变换的比较函数 `(a, b) => a.x - b.x`：两个参数是数据行，写成 `__data[a].x - __data[b].x`。
    if (v.type === 'sort' && v.callback && v.callback.__fn !== undefined) {
      const rowref = (name) => ({ k: 'rowref', i: IR.expr(name) });
      const r = convertFn(v.callback, `${path}.callback`, { params: [rowref('a'), rowref('b')] });
      if (r !== null) {
        const { callback, ...rest } = v;
        return { ...rest, callback: r };
      }
    }
    if (v.__fn !== undefined) return fnValue(v, path);
    // 捕获时算好的数据（mocks/g2.js 执行了数据变换里的回调）：回调转换不了时直接用。
    if (v.__evaluated && Array.isArray(v.transform)) {
      const upto = v.__evaluated.upto;
      if (!v.transform.slice(0, upto + 1).every(transformConvertible)) {
        stats.evaluated = (stats.evaluated || 0) + 1;
        const { __evaluated, transform, value, format, type, ...rest } = v;
        const out = {};
        for (const [k, x] of Object.entries(rest)) out[k] = await walk(x, `${path}.${k}`);
        out.type = 'inline';
        out.value = __evaluated.value;
        const left = transform.slice(upto + 1);
        if (left.length) out.transform = await walk(left, `${path}.transform`);
        if (type === 'fetch' && typeof value === 'string') out.source = value;
        return out;
      }
    }
    const out = {};
    const html = [];
    for (const [k, x] of Object.entries(v)) {
      if (k === '__evaluated') continue;
      // 只处理旧转换失败的（返回纯文本的 render 维持原样）。
      if ((k === 'render' || k === 'labelRender') && x && x.__fn !== undefined && fnToExpr(x.__fn) === null) {
        const h = htmlRender(v, k, path);
        if (h) { out[k] = null; html.push(h); continue; }
      }
      out[k] = await walk(x, `${path}.${k}`);
    }
    for (const h of html) Object.assign(out, h);
    // 远程数据：下载并内联。
    if (k_is_data(path) && out.type === 'fetch' && typeof out.value === 'string') {
      stats.fetch++;
      try {
        const text = await fetchCached(out.value);
        const fmt = out.format || (out.value.endsWith('.csv') ? 'csv' : 'json');
        const value = fmt === 'csv' ? csvParse(text, autoType) : JSON.parse(text);
        return { ...out, type: 'inline', value: Array.isArray(value) ? value.map((r) => (r instanceof Object ? { ...r } : r)) : value, source: out.value };
      } catch (e) {
        stats.fetchFail++;
        return { ...out, __fetch_error: String(e) };
      }
    }
    return out;
  }
  return v;
}
function k_is_data(path) { return /\.data$/.test(path); }

// new Chart({...}) 里只给 G2 运行时（容器、渲染器）用的字段；其余字段 G2 并进根节点（Runtime 构造函数）。
const INIT_RUNTIME = new Set(['container', 'canvas', 'renderer', 'plugins', 'lib', 'createCanvas', 'autoFit']);

// 一个 Chart 的捕获结果 → spec。
async function resolveChart(raw, path) {
  const spec = await walk(raw.options || {}, path);
  // new Chart({ width, height, padding*, margin*, inset*, theme, depth … })：G2 把这些并进根节点
  // （chart.options 里写了的优先）。px 位置（spaceLayer 子节点、text 的 x / y）按 width / height 换算；
  // 3D：depth 是 cartesian3D 的 z 方向像素深度。
  for (const [k, v] of Object.entries(raw.init || {})) {
    if (INIT_RUNTIME.has(k) || spec[k] !== undefined || v === undefined || v === null) continue;
    spec[k] = await walk(v, `${path}.${k}`);
  }
  // 3D：mocks/g2.js 记录的 canvas.getCamera() 调用与 DirectionalLight。
  for (const k of ['camera', 'light']) if (raw[k] !== undefined && spec[k] === undefined) spec[k] = raw[k];
  // afterrender 里 chart.emit(...)：termchart 的 spec 没有初始交互状态，原样留在 `__emit`（渲染时忽略）。
  if (raw.emit !== undefined) {
    spec.__emit = raw.emit;
    for (const [event] of raw.emit) unsupported.push({ file: currentFile, path: `${path}.emit(${event})`, reason: 'chart.emit 初始交互状态：spec 没有对应选项' });
  }
  return spec;
}

// 页面上的多个 Chart（每个一个 div，上下排列）→ spaceFlex（direction: 'col'），按各自的 height
// （没写时 G2 默认 480）分配高度；每个子节点保留自己的 padding / height 等。
function stackCharts(specs) {
  const heights = specs.map((s) => (typeof s.height === 'number' ? s.height : 480));
  const out = { type: 'spaceFlex', direction: 'col', ratio: heights, children: specs, height: heights.reduce((a, b) => a + b, 0) };
  const widths = specs.map((s) => s.width).filter((w) => typeof w === 'number');
  if (widths.length) out.width = Math.max(...widths);
  return out;
}

for (const f of fs.readdirSync(`${WORK}/specs`).filter((f) => f.endsWith('.json'))) {
  currentFile = f;
  try {
    const raw = JSON.parse(fs.readFileSync(`${WORK}/specs/${f}`, 'utf8'));
    registeredData = (raw.registered && raw.registered.data) || [];
    // 示例 register 的自定义图形 / mark 等（数据变换以外）：JS 实现，spec 里只剩名字。
    for (const [kind, names] of Object.entries(raw.registered || {})) {
      if (kind === 'data') continue;
      for (const name of names) unsupported.push({ file: f, path: `register('${kind}.${name}')`, reason: '示例注册的自定义实现（JS）：spec 只引用名字，termchart 没有同名实现时按默认画' });
    }
    for (const x of raw.lost || []) unsupported.push({ file: f, path: x.what, reason: x.reason });
    const spec = Array.isArray(raw.charts)
      ? stackCharts(await Promise.all(raw.charts.map((c, i) => resolveChart(c, `$.children[${i}]`))))
      : await resolveChart(raw, '$');
    fs.writeFileSync(`${WORK}/resolved/${f}`, JSON.stringify(spec));
  } catch (e) {
    stats.error = (stats.error || 0) + 1;
    console.error(f, String(e).slice(0, 200));
  }
}
fs.writeFileSync(`${WORK}/unsupported.json`, JSON.stringify(unsupported, null, 1));
console.log(JSON.stringify(stats));
