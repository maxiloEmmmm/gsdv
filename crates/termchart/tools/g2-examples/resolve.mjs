// 把捕获的 G2 options 转成 termchart spec：内联远程数据，把回调函数转成表达式。
import fs from 'node:fs';
import crypto from 'node:crypto';
import { csvParse, autoType } from 'd3-dsv';
const WORK = process.env.WORK || '/tmp/g2-harness';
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
    return '(' + parts.map((p, i) => (i % 2 ? `(${p})` : `'${p.replace(/'/g, "\\'")}'`)).filter((p) => p !== "''").join(' + ') + ')';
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

async function walk(v, path) {
  if (Array.isArray(v)) return Promise.all(v.map((x, i) => walk(x, `${path}[${i}]`)));
  if (v && typeof v === 'object') {
    // d3-regression 的回归函数：换成原生的 regression 数据变换。
    if (v.type === 'custom' && v.callback && v.callback.__fn) {
      const m = v.callback.__fn.match(/^function\s+(linear|exponential|logarithmic|polynomial|quadratic|power|loess)\s*\(/);
      if (m) return { type: 'regression', method: m[1] };
    }
    if (v.__fn !== undefined) {
      const e = fnToExpr(v.__fn);
      if (e && typeof e === 'object') return e;
      return e === null ? { __unsupported_fn: v.__fn } : { expr: e };
    }
    const out = {};
    for (const [k, x] of Object.entries(v)) out[k] = await walk(x, `${path}.${k}`);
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

for (const f of fs.readdirSync(`${WORK}/specs`).filter((f) => f.endsWith('.json'))) {
  try {
    const raw = JSON.parse(fs.readFileSync(`${WORK}/specs/${f}`, 'utf8'));
    const spec = await walk(raw.options || {}, '$');
    if (raw.init && raw.init.theme && !spec.theme) spec.theme = raw.init.theme;
    // G2 把 new Chart({width, height}) 并进根节点：px 位置（spaceLayer 子节点、text 的 x / y）按它换算。
    // 3D：new Chart({ depth }) 是 cartesian3D 的 z 方向像素深度。
    for (const k of ['width', 'height', 'depth']) {
      if (raw.init && typeof raw.init[k] === 'number' && spec[k] === undefined) spec[k] = raw.init[k];
    }
    // 3D：mocks/g2.js 记录的 canvas.getCamera() 调用与 DirectionalLight。
    for (const k of ['camera', 'light']) if (raw[k] !== undefined && spec[k] === undefined) spec[k] = raw[k];
    fs.writeFileSync(`${WORK}/resolved/${f}`, JSON.stringify(spec));
  } catch (e) {
    stats.error = (stats.error || 0) + 1;
    console.error(f, String(e).slice(0, 200));
  }
}
console.log(JSON.stringify(stats));
