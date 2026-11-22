// JS 回调 → termchart 表达式（resolve.mjs 里正则转换失败、或引用了闭包常量时使用）。
//
// 用 acorn 解析回调，按“符号执行”把函数体化成一个值：
// - 多语句：`const` 绑定代入；`if … return` / `switch` 变成三元；只赋值的 if 合并成 `c ? a : b`；
// - 闭包常量（mocks/g2.js 捕获的 `__env`）内联成字面量；闭包里的函数按参数代入展开；
// - 常量子表达式直接在 JS 里算出来；
// - 正则字面量写成 `replaceRegex` / `splitRegex` / `testRegex`；
// - 返回对象 → `{__object}`，在几个常量对象里选一个 → `{__pick}`；
// - 数据变换 `data => data.map(…)` / `.filter(…)` → `map` / `filter` 数据变换；
// - html 模式：模板字符串去掉标签，只留可见文本。
//
// 回调参数按位置：第一个 → `d`（数据行或值），第二个 → `i`，第三个（数据数组）→ `__data`
// （`.length` → `__rows`，`arr[k].f` → `__data[k].f`）。调用方可以给 `params` 覆盖。
import { parseFn } from './jsfree.mjs';

class Unsupported extends Error {}
const fail = (msg) => { throw new Unsupported(msg); };

// ---- 值（IR） ----
// {k:'expr', s, atom}：表达式文本；atom 为 true 时可以直接接 `.x` / `[i]`。
// {k:'const', v}：已知常量（字面量、闭包常量、折叠结果）。
// {k:'obj', fields: Map, spread: bool}：对象字面量（spread：展开了当前数据行 d）。
// {k:'arr', items}：含非常量元素的数组字面量。
// {k:'cond', c, a, b}：分支值不能写成表达式（对象）时的条件。
// {k:'pick', i, of}：按下标表达式在常量里选。
// {k:'fn', node, vars, env}：函数值（调用时展开）。
// {k:'global', name}：Math / Number / Date 等。
// {k:'data'}：数据数组参数；{k:'rowref', i}：`data[i]`；{k:'dops', ops}：`data.map/filter` 链。
// {k:'regex', source, flags}。
const E = (s, atom = false) => ({ k: 'expr', s, atom });
const C = (v) => ({ k: 'const', v });
const UNDEF = C(undefined);
const isC = (x) => x.k === 'const';

const IDENT = /^[A-Za-z_$][\w$]*$/;
const quote = (s) => `'${String(s).replace(/\\/g, '\\\\').replace(/'/g, "\\'").replace(/\n/g, '\\n').replace(/\r/g, '\\r').replace(/\t/g, '\\t')}'`;
const plain = (v) => v !== null && typeof v === 'object' && (Object.getPrototypeOf(v) === Object.prototype || Object.getPrototypeOf(v) === null);

// 常量 → 表达式字面量；不能写成字面量时返回 null。
function literal(v, depth = 0) {
  if (depth > 6) return null;
  if (v === undefined || v === null) return 'null';
  if (typeof v === 'boolean') return String(v);
  if (typeof v === 'number') {
    if (Number.isNaN(v)) return 'NaN';
    if (!Number.isFinite(v)) return v > 0 ? 'Infinity' : '(-Infinity)';
    return v < 0 || Object.is(v, -0) ? `(${v})` : String(v);
  }
  if (typeof v === 'string') return quote(v);
  if (Array.isArray(v)) {
    const items = v.map((x) => literal(x, depth + 1));
    return items.includes(null) ? null : `[${items.join(', ')}]`;
  }
  if (plain(v) && !v.__fn && !v.__pattern && !v.__obj) {
    const parts = [];
    for (const [k, x] of Object.entries(v)) {
      const l = literal(x, depth + 1);
      if (l === null) return null;
      parts.push(`${IDENT.test(k) ? k : quote(k)}: ${l}`);
    }
    return `{${parts.join(', ')}}`;
  }
  return null;
}

// IR → 表达式 IR（不能表示时失败）。
function toE(x) {
  switch (x.k) {
    case 'expr': return x;
    case 'const': {
      const l = literal(x.v);
      if (l === null) fail('常量不能写成表达式');
      // 数字字面量后面直接接 `.` 会被当成小数点：取属性时加括号，二元运算里不用。
      const out = E(l, typeof x.v !== 'number');
      out.prec = 100;
      return out;
    }
    case 'arr': return E(`[${x.items.map((i) => toE(i).s).join(', ')}]`, true);
    case 'obj': {
      if (x.spread) fail('展开对象不能写成表达式');
      return E(`{${[...x.fields].map(([k, v]) => `${IDENT.test(k) ? k : quote(k)}: ${toE(v).s}`).join(', ')}}`, true);
    }
    case 'cond': return E(`${paren(toE(x.c), 2)} ? ${toE(x.a).s} : ${toE(x.b).s}`);
    case 'rowref': fail('整行数据不能写成表达式');
    case 'gnode': {
      // 文字模式（坐标轴 labelFormatter 返回 G 图形，如 medal(i)）：只留可见文字（各 text 节点的 style.text）。
      if (!GTEXT) fail('G 图形不能写成表达式');
      const texts = [];
      const walk = (n) => {
        if (n.k !== 'gnode') return;
        if (n.type === 'text') texts.push(member(n.style, 'text'));
        n.children.forEach(walk);
      };
      walk(x);
      if (!texts.length) return toE(C(''));
      return texts.slice(1).reduce((acc, t) => toE(binary('+', acc, t)), toE(texts[0]));
    }
  }
  fail(`${x.k} 不能写成表达式`);
}
const atom = (x) => { const e = toE(x); return e.atom ? e.s : `(${e.s})`; };
const paren = (e) => (e.atom ? e.s : `(${e.s})`);

const truthy = (v) => !!v;

// ---- 作用域 ----
class Ctx {
  constructor(opts) {
    this.opts = opts;
    this.depth = 0;
  }
}

function envValue(v, ctx) {
  if (v && typeof v === 'object' && !Array.isArray(v)) {
    if (typeof v.__fn === 'string') {
      const node = parseFn(v.__fn);
      if (!node) fail('闭包函数无法解析');
      return { k: 'fn', node, vars: new Map(), env: v.__env || {} };
    }
    // Chart 实例（mocks/g2.js 只留标记）：`chart.getContext().canvas.document` 都当成 G 的 document。
    if (v.__chart) return { k: 'gdoc' };
    // mocks/g2.js 序列化的 Map / Set。
    if (Array.isArray(v.__map)) return C(new Map(v.__map));
    if (Array.isArray(v.__set)) return C(new Set(v.__set));
  }
  return C(v);
}

const GLOBALS = new Set(['Math', 'Number', 'String', 'Date', 'JSON', 'Object', 'Array', 'Boolean', 'parseInt', 'parseFloat', 'isNaN', 'isFinite', 'console', 'Intl']);

function lookup(name, vars, env, ctx) {
  if (vars.has(name)) return vars.get(name);
  if (env && Object.prototype.hasOwnProperty.call(env, name)) return envValue(env[name], ctx);
  if (name === 'undefined') return UNDEF;
  if (name === 'NaN') return C(NaN);
  if (name === 'Infinity') return C(Infinity);
  if (GLOBALS.has(name)) return { k: 'global', name };
  fail(`自由变量 ${name}`);
}

// ---- 表达式 ----
const MATH_FNS = new Set(['abs', 'sign', 'atan2', 'hypot', 'sin', 'cos', 'tan', 'atan', 'trunc', 'log2', 'cbrt', 'floor', 'ceil', 'sqrt', 'exp', 'log', 'log10', 'pow', 'min', 'max']);
const STR_METHODS = new Set(['toFixed', 'toPrecision', 'toUpperCase', 'toLowerCase', 'trim', 'padStart', 'padEnd', 'slice', 'substring', 'substr', 'includes', 'startsWith', 'endsWith', 'indexOf', 'charAt', 'toString', 'toLocaleString', 'toLocaleDateString', 'toISOString', 'toUTCString', 'replaceAll', 'join', 'getTime', 'valueOf',
  'getFullYear', 'getMonth', 'getDate', 'getDay', 'getHours', 'getMinutes', 'getSeconds', 'getMilliseconds', 'getUTCFullYear', 'getUTCMonth', 'getUTCDate', 'getUTCDay', 'getUTCHours', 'getUTCMinutes', 'getUTCSeconds', 'getUTCMilliseconds']);
// 常量折叠时允许直接调用的方法（不修改对象）。
const FOLD_METHODS = new Set([...STR_METHODS, 'split', 'replace', 'concat', 'at', 'map', 'filter', 'reduce', 'some', 'every', 'find', 'findIndex', 'lastIndexOf', 'repeat', 'trimStart', 'trimEnd', 'flat', 'keys', 'values', 'test', 'match', 'codePointAt', 'charCodeAt', 'localeCompare', 'normalize']);
const BIN = { '===': '==', '!==': '!=', '==': '==', '!=': '!=', '<': '<', '<=': '<=', '>': '>', '>=': '>=', '+': '+', '-': '-', '*': '*', '/': '/', '%': '%', '**': '**', '|': '|', '&': '&', '<<': '<<', '>>': '>>', '>>>': '>>>' };
const PREC = { '||': 1, '&&': 2, '==': 3, '!=': 3, '|': 3, '&': 3, '<': 4, '<=': 4, '>': 4, '>=': 4, '+': 5, '-': 5, '<<': 5, '>>': 5, '>>>': 5, '*': 6, '/': 6, '%': 6, '**': 7 };

function foldBinary(op, a, b) {
  switch (op) {
    case '+': return a + b; case '-': return a - b; case '*': return a * b; case '/': return a / b; case '%': return a % b; case '**': return a ** b;
    case '==': return a == b; case '!=': return a != b; case '===': return a === b; case '!==': return a !== b;
    case '<': return a < b; case '<=': return a <= b; case '>': return a > b; case '>=': return a >= b;
    case '|': return a | b; case '&': return a & b; case '<<': return a << b; case '>>': return a >> b; case '>>>': return a >>> b;
  }
  fail(`运算符 ${op}`);
}

function binary(op, l, r) {
  if (isC(l) && isC(r)) return C(foldBinary(op, l.v, r.v));
  const o = BIN[op];
  if (!o) fail(`运算符 ${op}`);
  const p = PREC[o];
  const wrap = (x, right) => {
    const e = toE(x);
    if (e.atom) return e.s;
    const q = e.prec ?? 0;
    return q > p || (q === p && !right && o !== '**') ? e.s : `(${e.s})`;
  };
  const out = E(`${wrap(l, false)} ${o} ${wrap(r, true)}`);
  out.prec = p;
  return out;
}

function member(obj, prop, ctx) {
  // prop：IR（计算属性）或字符串。
  const key = typeof prop === 'string' ? C(prop) : prop;
  switch (obj.k) {
    case 'const': {
      if (isC(key)) {
        const v = obj.v;
        if (v && typeof v === 'object' && v.__fn) fail('闭包函数的属性');
        if (v === null || v === undefined) fail('读取空值的属性');
        const r = v[key.v];
        if (typeof r === 'function') return { k: 'method', obj, name: key.v };
        return C(r);
      }
      if (Array.isArray(obj.v) && literal(obj.v) === null) return { k: 'pick', i: toE(key), of: obj.v.map(C) };
      const l = literal(obj.v);
      if (l === null) fail('常量对象不能写成表达式');
      return E(`${l}[${toE(key).s}]`, true);
    }
    case 'obj': {
      if (!isC(key)) return member(toE(obj), key, ctx);
      if (obj.fields.has(String(key.v))) return obj.fields.get(String(key.v));
      if (obj.spread) return member(E('d', true), key, ctx);
      return UNDEF;
    }
    case 'arr': {
      if (isC(key) && key.v === 'length') return C(obj.items.length);
      if (isC(key) && Number.isInteger(key.v)) return obj.items[key.v] ?? UNDEF;
      return E(`${toE(obj).s}[${toE(key).s}]`, true);
    }
    case 'cond': return mkCond(obj.c, member(obj.a, prop, ctx), member(obj.b, prop, ctx));
    case 'global': {
      if (!isC(key)) fail('全局对象的计算属性');
      if (obj.name === 'Math' && typeof Math[key.v] === 'number') return C(Math[key.v]);
      if (obj.name === 'Number' && typeof Number[key.v] === 'number') return C(Number[key.v]);
      return { k: 'method', obj, name: key.v };
    }
    case 'data': {
      if (isC(key) && key.v === 'length') return E('__rows', true);
      if (isC(key) && typeof key.v === 'string' && !/^\d+$/.test(key.v)) return { k: 'method', obj, name: key.v };
      return { k: 'rowref', i: toE(key) };
    }
    case 'rowref': {
      if (isC(key) && IDENT.test(String(key.v))) return E(`__data[${obj.i.s}].${key.v}`, true);
      return E(`__data[${obj.i.s}][${toE(key).s}]`, true);
    }
    case 'regex': return { k: 'method', obj, name: isC(key) ? key.v : fail('正则的计算属性') };
    case 'fn': fail('函数的属性');
    // G：chart / context / canvas / document 不区分，只认 createElement 等方法；图形节点只能调方法。
    case 'gdoc': return isC(key) && ['createElement', 'getContext'].includes(key.v) ? { k: 'method', obj, name: key.v } : obj;
    case 'gnode': {
      if (isC(key) && ['appendChild', 'append', 'setAttribute', 'attr'].includes(key.v)) return { k: 'method', obj, name: key.v };
      if (isC(key) && key.v === 'style') return obj.style;
      fail('G 图形的属性');
    }
  }
  // 表达式。
  if (isC(key) && key.v === 'length' && obj.k === 'expr') return E(`${atom(obj)}.length`, true);
  if (isC(key) && typeof key.v === 'string' && IDENT.test(key.v)) {
    if (STR_METHODS.has(key.v) || ['split', 'replace', 'pop', 'shift', 'at', 'map', 'filter', 'reduce', 'test', 'concat', 'match'].includes(key.v)) return { k: 'method', obj, name: key.v };
    return E(`${atom(obj)}.${key.v}`, true);
  }
  return E(`${atom(obj)}[${toE(key).s}]`, true);
}

// 对象值：表达式里的对象字面量只能取下标，不能当结果，分支是对象时用 {__pick}。
const objLike = (x) => x.k === 'obj' || x.k === 'cond' || (isC(x) && x.v !== null && typeof x.v === 'object' && !Array.isArray(x.v));

function mkCond(c, a, b) {
  if (isC(c)) return truthy(c.v) ? a : b;
  if (a === b) return a;
  if (objLike(a) || objLike(b)) return { k: 'cond', c: toE(c), a, b };
  try {
    const ea = toE(a), eb = toE(b);
    if (ea.s === eb.s) return ea;
    const out = E(`${paren(toE(c))} ? ${ea.s} : ${eb.s}`);
    out.prec = 0;
    return out;
  } catch (e) {
    if (!(e instanceof Unsupported)) throw e;
    return { k: 'cond', c: toE(c), a, b };
  }
}

function regexArgs(re) {
  return `${quote(re.source)}, ${quote(re.flags)}`;
}
const escapeRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

function callMethod(m, args, ctx, vars, env) {
  const { obj, name } = m;
  // 全局函数。
  if (obj.k === 'global') {
    const g = obj.name;
    if (args.every(isC) && ['Math', 'Number', 'String', 'Date', 'JSON', 'Object', 'Array'].includes(g)) {
      if (g === 'Date' && name === 'now') return E('Date.now()', true);
      if (!(g === 'Math' && name === 'random')) {
        const f = globalThis[g][name];
        if (typeof f === 'function') return C(f.apply(globalThis[g], args.map((a) => a.v)));
      }
    }
    if (g === 'Math' && (MATH_FNS.has(name) || name === 'round' || name === 'random')) {
      if (name === 'round' && args.length !== 1) fail('Math.round 参数');
      return E(`${name}(${args.map((a) => toE(a).s).join(', ')})`, true);
    }
    if (g === 'Number' && ['isNaN', 'isFinite', 'parseFloat', 'parseInt'].includes(name)) return E(`${name}(${args.map((a) => toE(a).s).join(', ')})`, true);
    if (g === 'Date' && ['UTC', 'parse', 'now'].includes(name)) return E(`Date.${name}(${args.map((a) => toE(a).s).join(', ')})`, true);
    if (g === 'Object' && name === 'assign') return objectAssign(args);
    if (g === 'console') return UNDEF;
    fail(`${g}.${name}`);
  }
  if (obj.k === 'regex') {
    if (name === 'test') return E(`${atom(args[0])}.testRegex(${regexArgs(obj)})`, true);
    fail(`正则方法 ${name}`);
  }
  if (obj.k === 'gdoc') {
    if (name === 'getContext') return obj;
    // document.createElement(type, {style})：记录成可变的图形节点（appendChild 往里加子节点）。
    const type = args[0] && isC(args[0]) && typeof args[0].v === 'string' ? args[0].v : fail('createElement 的类型');
    const cfg = args[1] || C({});
    const style = isC(cfg) && cfg.v === undefined ? C({}) : member(cfg, 'style', ctx);
    return { k: 'gnode', type, style: isC(style) && style.v === undefined ? C({}) : style, children: [] };
  }
  if (obj.k === 'gnode') {
    if (name === 'appendChild' || name === 'append') { obj.children.push(...args); return args[0] ?? UNDEF; }
    fail(`G 图形的方法 ${name}`);
  }
  if (obj.k === 'data') return dataMethod(name, args, ctx);
  if (obj.k === 'dops') return dataOps(obj, name, args, ctx);
  // 常量 Map / Set：键是常量时直接取；否则写成对象字面量取下标 / 数组 includes。
  if (isC(obj) && (obj.v instanceof Map || obj.v instanceof Set) && ['get', 'has'].includes(name) && !(name === 'get' && obj.v instanceof Set)) {
    const m = obj.v;
    if (isC(args[0])) return C(name === 'get' ? m.get(args[0].v) : m.has(args[0].v));
    const keys = [...m.keys()];
    if (!keys.every((k) => typeof k === 'string' || typeof k === 'number')) fail('Map 的键不是字符串 / 数字');
    if (name === 'has') return E(`${literal(keys)}.includes(${toE(args[0]).s})`, true);
    const l = literal(Object.fromEntries(m));
    if (l === null) fail('Map 的值不能写成字面量');
    return E(`${l}[${toE(args[0]).s}]`, true);
  }
  // 常量上的方法：直接算。
  if (isC(obj) && args.every((a) => isC(a) || a.k === 'regex') && FOLD_METHODS.has(name)) {
    const v = obj.v;
    if (v !== null && v !== undefined && typeof v[name] === 'function') {
      const real = args.map((a) => (a.k === 'regex' ? new RegExp(a.source, a.flags) : a.v));
      return C(v[name](...real));
    }
  }
  if (isC(obj) && Array.isArray(obj.v) && ['map', 'filter', 'some', 'every', 'find', 'findIndex', 'reduce'].includes(name) && args[0] && args[0].k === 'fn') {
    // 常量数组上的高阶方法：回调只依赖常量时逐项展开计算。
    const items = obj.v;
    const call = (...xs) => applyFn(args[0], xs.map(C), ctx);
    if (name === 'map') return arrOf(items.map((x, i) => call(x, i)));
    if (name === 'reduce' && args.length > 1) {
      let acc = args[1];
      items.forEach((x, i) => { acc = applyFn(args[0], [acc, C(x), C(i)], ctx); });
      return acc;
    }
    const r = items.map((x, i) => call(x, i));
    if (!r.every(isC)) fail(`常量数组 ${name} 依赖数据`);
    const t = r.map((x) => truthy(x.v));
    if (name === 'filter') return C(items.filter((_, i) => t[i]));
    if (name === 'some') return C(t.some(Boolean));
    if (name === 'every') return C(t.every(Boolean));
    if (name === 'find') return C(items.find((_, i) => t[i]));
    if (name === 'findIndex') return C(t.indexOf(true));
  }
  const self = obj.k === 'expr' || isC(obj) || obj.k === 'arr' ? obj : fail(`${obj.k} 上的方法 ${name}`);
  const a = (i) => toE(args[i]).s;
  switch (name) {
    case 'replace':
    case 'replaceAll': {
      const [p, w] = args;
      if (w && w.k === 'fn') fail('replace 的函数参数');
      if (p.k === 'regex') {
        const flags = name === 'replaceAll' ? p.flags + (p.flags.includes('g') ? '' : 'g') : p.flags;
        return E(`${atom(self)}.replaceRegex(${quote(p.source)}, ${quote(flags)}, ${a(1)})`, true);
      }
      if (name === 'replaceAll') return E(`${atom(self)}.replaceAll(${a(0)}, ${a(1)})`, true);
      if (isC(p)) return E(`${atom(self)}.replaceRegex(${quote(escapeRe(String(p.v)))}, '', ${a(1)})`, true);
      fail('replace 的动态参数');
    }
    case 'split': {
      const [p] = args;
      const s = p && p.k === 'regex' ? `${atom(self)}.splitRegex(${regexArgs(p)})` : `${atom(self)}.split(${p ? a(0) : "''"})`;
      return { k: 'list', s };
    }
    case 'match': {
      const [p] = args;
      if (p && p.k === 'regex' && !p.flags.includes('g')) return E(`${atom(self)}.testRegex(${regexArgs(p)})`, true);
      fail('match');
    }
    case 'concat': return args.reduce((acc, x) => binary('+', acc, x), self);
    case 'at': return member(self, args[0], ctx);
    case 'pop': case 'shift': fail(`${name} 只支持 split 的结果`);
  }
  if (STR_METHODS.has(name)) return E(`${atom(self)}.${name}(${args.map((x) => toE(x).s).join(', ')})`, true);
  fail(`方法 ${name}`);
}

const arrOf = (items) => (items.every(isC) ? C(items.map((x) => x.v)) : { k: 'arr', items });

function objectAssign(args) {
  // Object.assign({}, d, {...}) / Object.assign(d, {...})：合并成对象。
  const fields = new Map();
  let spread = false;
  for (const a of args) {
    if (a.k === 'expr' && a.s === 'd') spread = true;
    else if (a.k === 'obj') { spread ||= a.spread; for (const [k, v] of a.fields) fields.set(k, v); }
    else if (isC(a) && plain(a.v)) for (const [k, v] of Object.entries(a.v)) fields.set(k, C(v));
    else fail('Object.assign 参数');
  }
  return { k: 'obj', fields, spread };
}

// split(...) 的结果只能接下标 / length / pop。
function listMember(l, key) {
  if (isC(key) && key.v === 'length') return E(`${l.s}.length`, true);
  return E(`${l.s}[${toE(key).s}]`, true);
}

// ---- 数据数组（数据变换的 custom 回调） ----
function dataMethod(name, args, ctx) {
  if (name === 'map' || name === 'filter') return { k: 'dops', ops: [{ op: name, fn: args[0] }] };
  fail(`数据数组方法 ${name}`);
}
function dataOps(d, name, args) {
  if (name === 'map' || name === 'filter') return { k: 'dops', ops: [...d.ops, { op: name, fn: args[0] }] };
  fail(`数据数组方法 ${name}`);
}

// ---- 函数调用 ----
function applyFn(f, args, ctx) {
  if (f.k !== 'fn') fail('调用的不是函数');
  if (++ctx.depth > 12) fail('函数展开太深');
  try {
    const vars = new Map(f.vars);
    bindParams(f.node.params, args, vars, f.env, ctx);
    return body(f.node, vars, f.env, ctx);
  } finally {
    ctx.depth--;
  }
}

function bindParams(params, args, vars, env, ctx) {
  params.forEach((p, i) => {
    if (p.type === 'RestElement') return bind(p.argument, arrOf(args.slice(i)), vars, env, ctx);
    bind(p, args[i] ?? UNDEF, vars, env, ctx);
  });
}

function bind(p, v, vars, env, ctx) {
  switch (p.type) {
    case 'Identifier': vars.set(p.name, v); return;
    case 'AssignmentPattern': {
      if (isC(v) && v.v === undefined) return bind(p.left, conv(p.right, vars, env, ctx), vars, env, ctx);
      if (isC(v)) return bind(p.left, v, vars, env, ctx);
      const def = conv(p.right, vars, env, ctx);
      // 动态值：缺省时用默认值。
      return bind(p.left, isC(def) && def.v === undefined ? v : mkCond(binary('!=', v, C(null)), v, def), vars, env, ctx);
    }
    case 'ObjectPattern': {
      const used = [];
      for (const q of p.properties) {
        if (q.type === 'RestElement') {
          if (v.k === 'expr' && v.s === 'd') bind(q.argument, v, vars, env, ctx);
          else if (v.k === 'obj' || (isC(v) && plain(v.v))) {
            const src = v.k === 'obj' ? v : objectAssign([v]);
            const fields = new Map([...src.fields].filter(([k]) => !used.includes(k)));
            bind(q.argument, { k: 'obj', fields, spread: src.spread }, vars, env, ctx);
          } else fail('剩余属性');
          continue;
        }
        const key = q.computed ? conv(q.key, vars, env, ctx) : C(q.key.type === 'Identifier' ? q.key.name : q.key.value);
        if (isC(key)) used.push(String(key.v));
        bind(q.value, member(v, key, ctx), vars, env, ctx);
      }
      return;
    }
    case 'ArrayPattern':
      p.elements.forEach((q, i) => {
        if (!q) return;
        if (q.type === 'RestElement') fail('数组剩余元素');
        bind(q, member(v, C(i), ctx), vars, env, ctx);
      });
      return;
  }
  fail(`参数模式 ${p.type}`);
}

function call(n, vars, env, ctx) {
  let callee = n.callee;
  while (callee.type === 'SequenceExpression') callee = callee.expressions[callee.expressions.length - 1];
  if (callee.type === 'ChainExpression') callee = callee.expression;
  const args = n.arguments.map((a) => (a.type === 'SpreadElement' ? fail('展开参数') : conv(a, vars, env, ctx)));
  const f = conv(callee, vars, env, ctx);
  if (f.k === 'method') return callMethod(f, args, ctx, vars, env);
  if (f.k === 'list-method') return f.apply(args);
  if (f.k === 'fn') return applyFn(f, args, ctx);
  if (isC(f) && f.v && f.v.__pattern) {
    // @antv/g-pattern 的 dots / lines / squares(cfg) → {type, ...cfg}。
    const cfg = args[0] || C({});
    const fields = new Map([['type', C(f.v.__pattern)]]);
    const src = cfg.k === 'obj' ? cfg.fields : isC(cfg) && plain(cfg.v) ? new Map(Object.entries(cfg.v).map(([k, x]) => [k, C(x)])) : fail('pattern 配置');
    for (const [k, x] of src) fields.set(k, x);
    return finishObj({ k: 'obj', fields, spread: false });
  }
  if (f.k === 'global') {
    const g = f.name;
    const a = args.map((x) => toE(x).s);
    if (args.every(isC) && ['Number', 'String', 'Boolean', 'parseInt', 'parseFloat', 'isNaN', 'isFinite'].includes(g)) return C(globalThis[g](...args.map((x) => x.v)));
    if (['Number', 'String', 'parseInt', 'parseFloat', 'isNaN', 'isFinite'].includes(g)) return E(`${g}(${a.join(', ')})`, true);
    if (g === 'Boolean') return E(`!!${atom(args[0])}`);
    if (g === 'Date') return E(`Date(${a.join(', ')})`, true);
    fail(`全局函数 ${g}`);
  }
  fail(`调用 ${f.k}`);
}

// 对象字段全是常量时折叠成常量对象。
function finishObj(o) {
  if (!o.spread && [...o.fields.values()].every(isC)) return C(Object.fromEntries([...o.fields].map(([k, v]) => [k, v.v])));
  return o;
}

// html 模式：模板各段去掉标签（`${}` 落在标签里的也丢掉），压缩空白。
function htmlText(parts) {
  let inTag = false;
  const out = [];
  for (const p of parts) {
    if (p.text !== undefined) {
      let buf = '';
      for (const ch of p.text) {
        if (inTag) { if (ch === '>') inTag = false; continue; }
        if (ch === '<') { inTag = true; continue; }
        buf += ch;
      }
      out.push({ text: buf.replace(/&nbsp;/g, ' ').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&') });
    } else if (!inTag) out.push(p);
  }
  // 压缩空白；首尾去掉。
  for (const p of out) if (p.text !== undefined) p.text = p.text.replace(/\s+/g, ' ');
  if (out.length && out[0].text !== undefined) out[0].text = out[0].text.trimStart();
  const last = out[out.length - 1];
  if (last && last.text !== undefined) last.text = last.text.trimEnd();
  return out;
}

function concatParts(parts) {
  let acc = null;
  for (const p of parts) {
    const ir = p.text !== undefined ? C(p.text) : p.ir;
    if (p.text === '') continue;
    acc = acc === null ? (isC(ir) ? C(String(ir.v)) : binary('+', C(''), ir)) : binary('+', acc, ir);
  }
  return acc ?? C('');
}

function conv(n, vars, env, ctx) {
  switch (n.type) {
    case 'Literal':
      if (n.regex) return { k: 'regex', source: n.regex.pattern, flags: n.regex.flags };
      if (typeof n.value === 'string' && ctx.opts.html && n.value.includes('<')) return C(htmlText([{ text: n.value }]).map((p) => p.text).join(''));
      return C(n.value);
    case 'TemplateLiteral': {
      let parts = [];
      n.quasis.forEach((q, i) => {
        parts.push({ text: q.value.cooked ?? q.value.raw });
        if (i < n.expressions.length) parts.push({ ir: conv(n.expressions[i], vars, env, ctx) });
      });
      if (ctx.opts.html) parts = htmlText(parts);
      return concatParts(parts);
    }
    case 'Identifier': return lookup(n.name, vars, env, ctx);
    case 'ThisExpression': fail('this');
    case 'ChainExpression': return conv(n.expression, vars, env, ctx);
    case 'MemberExpression': {
      const obj = conv(n.object, vars, env, ctx);
      const key = n.computed ? conv(n.property, vars, env, ctx) : n.property.name;
      if (obj.k === 'list') {
        if (!n.computed && n.property.name !== 'length') {
          if (['pop', 'shift', 'at'].includes(n.property.name)) return { k: 'list-method', apply: (args) => listMethod(obj, n.property.name, args) };
          fail(`列表方法 ${n.property.name}`);
        }
        return listMember(obj, typeof key === 'string' ? C(key) : key);
      }
      return member(obj, key, ctx);
    }
    case 'CallExpression': return call(n, vars, env, ctx);
    case 'NewExpression': {
      if (n.callee.type === 'Identifier' && n.callee.name === 'Date') {
        const args = n.arguments.map((a) => conv(a, vars, env, ctx));
        return E(`Date(${args.map((a) => toE(a).s).join(', ')})`, true);
      }
      fail('new');
    }
    case 'ConditionalExpression': {
      const c = conv(n.test, vars, env, ctx);
      if (isC(c)) return conv(truthy(c.v) ? n.consequent : n.alternate, vars, env, ctx);
      return mkCond(c, conv(n.consequent, vars, env, ctx), conv(n.alternate, vars, env, ctx));
    }
    case 'LogicalExpression': {
      const l = conv(n.left, vars, env, ctx);
      if (isC(l)) {
        if (n.operator === '&&') return truthy(l.v) ? conv(n.right, vars, env, ctx) : l;
        if (n.operator === '||') return truthy(l.v) ? l : conv(n.right, vars, env, ctx);
        return l.v !== null && l.v !== undefined ? l : conv(n.right, vars, env, ctx);
      }
      const r = conv(n.right, vars, env, ctx);
      if (n.operator === '??') return mkCond(binary('!=', l, C(null)), l, r);
      try {
        const out = E(`${wrapLogic(l, n.operator)} ${n.operator} ${wrapLogic(r, n.operator, true)}`);
        out.prec = n.operator === '||' ? 1 : 2;
        return out;
      } catch (e) {
        if (!(e instanceof Unsupported)) throw e;
        // 右边是对象：`a || {…}` → a ? a : {…}。
        return n.operator === '||' ? mkCond(l, l, r) : mkCond(l, r, l);
      }
    }
    case 'BinaryExpression': return binary(n.operator, conv(n.left, vars, env, ctx), conv(n.right, vars, env, ctx));
    case 'UnaryExpression': {
      const a = conv(n.argument, vars, env, ctx);
      if (isC(a)) {
        switch (n.operator) {
          case '!': return C(!a.v); case '-': return C(-a.v); case '+': return C(+a.v);
          case 'typeof': return C(typeof a.v); case 'void': return UNDEF; case '~': return C(~a.v);
        }
      }
      if (n.operator === 'void') return UNDEF;
      if (['!', '-', '+'].includes(n.operator)) {
        const out = E(`${n.operator}${atom(a)}`);
        out.prec = 8;
        return out;
      }
      fail(`一元运算 ${n.operator}`);
    }
    case 'ArrayExpression': return arrOf(n.elements.map((x) => (!x || x.type === 'SpreadElement' ? fail('数组展开') : conv(x, vars, env, ctx))));
    case 'ObjectExpression': {
      const fields = new Map();
      let spread = false;
      for (const p of n.properties) {
        if (p.type === 'SpreadElement') {
          const s = conv(p.argument, vars, env, ctx);
          if (s.k === 'expr' && s.s === 'd') { spread = true; fields.clear(); continue; }
          const o = s.k === 'obj' ? s : isC(s) && plain(s.v) ? objectAssign([s]) : fail('对象展开');
          spread ||= o.spread;
          for (const [k, v] of o.fields) fields.set(k, v);
          continue;
        }
        if (p.kind !== 'init' || p.method) fail('对象方法');
        const key = p.computed ? conv(p.key, vars, env, ctx) : C(p.key.type === 'Identifier' ? p.key.name : p.key.value);
        if (!isC(key)) fail('对象的计算键');
        fields.set(String(key.v), conv(p.value, vars, env, ctx));
      }
      return finishObj({ k: 'obj', fields, spread });
    }
    case 'ArrowFunctionExpression':
    case 'FunctionExpression': return { k: 'fn', node: n, vars: new Map(vars), env };
    case 'SequenceExpression': return conv(n.expressions[n.expressions.length - 1], vars, env, ctx);
  }
  fail(`语法 ${n.type}`);
}

function wrapLogic(x, op, right) {
  const e = toE(x);
  if (e.atom) return e.s;
  const p = op === '||' ? 1 : 2;
  return (e.prec ?? 0) > p || ((e.prec ?? 0) === p && !right) ? e.s : `(${e.s})`;
}

function listMethod(l, name, args) {
  if (name === 'pop') return E(`${l.s}[${l.s}.length - 1]`, true);
  if (name === 'shift') return E(`${l.s}[0]`, true);
  if (name === 'at') {
    const [k] = args;
    if (isC(k) && k.v < 0) return E(`${l.s}[${l.s}.length - ${-k.v}]`, true);
    return E(`${l.s}[${toE(k).s}]`, true);
  }
  fail(name);
}

// ---- 语句 ----
function hasKind(node, kinds) {
  let found = false;
  const visit = (n) => {
    if (found || !n || typeof n !== 'object') return;
    if (Array.isArray(n)) return n.forEach(visit);
    if (/Function/.test(n.type || '')) return;
    if (kinds.includes(n.type)) { found = true; return; }
    for (const k of Object.keys(n)) if (k !== 'type' && k !== 'start' && k !== 'end') visit(n[k]);
  };
  visit(node);
  return found;
}

function switchToIf(s) {
  const cases = s.cases;
  const bodyFrom = (j) => {
    const out = [];
    for (let m = j; m < cases.length; m++) {
      for (const st of cases[m].consequent) {
        if (st.type === 'BreakStatement') return out;
        if (hasKind(st, ['BreakStatement'])) fail('switch 里嵌套的 break');
        out.push(st);
      }
    }
    return out;
  };
  const block = (body) => ({ type: 'BlockStatement', body });
  const def = cases.findIndex((c) => !c.test);
  let chain = def >= 0 ? block(bodyFrom(def)) : null;
  for (let j = cases.length - 1; j >= 0; j--) {
    if (!cases[j].test) continue;
    chain = { type: 'IfStatement', test: { type: 'BinaryExpression', operator: '===', left: s.discriminant, right: cases[j].test }, consequent: block(bodyFrom(j)), alternate: chain };
  }
  return chain || { type: 'EmptyStatement' };
}

// 执行语句列表：遇到 return 返回 {ret}；走完返回 null（vars 原地更新）。
function run(list, vars, env, ctx) {
  for (let i = 0; i < list.length; i++) {
    const s = list[i];
    switch (s.type) {
      case 'EmptyStatement': continue;
      case 'BlockStatement': return run([...s.body, ...list.slice(i + 1)], vars, env, ctx);
      case 'VariableDeclaration':
        for (const d of s.declarations) bind(d.id, d.init ? conv(d.init, vars, env, ctx) : UNDEF, vars, env, ctx);
        continue;
      case 'FunctionDeclaration': vars.set(s.id.name, { k: 'fn', node: s, vars, env }); continue;
      case 'ReturnStatement': return { ret: s.argument ? conv(s.argument, vars, env, ctx) : UNDEF };
      case 'ThrowStatement': return { ret: UNDEF };
      case 'SwitchStatement': return run([switchToIf(s), ...list.slice(i + 1)], vars, env, ctx);
      case 'IfStatement': {
        const c = conv(s.test, vars, env, ctx);
        const rest = list.slice(i + 1);
        const thenL = [s.consequent];
        const elseL = s.alternate ? [s.alternate] : [];
        if (isC(c)) return run([...(truthy(c.v) ? thenL : elseL), ...rest], vars, env, ctx);
        const returns = hasKind(s, ['ReturnStatement', 'ThrowStatement']);
        const tv = new Map(vars);
        const ev = new Map(vars);
        if (!returns) {
          run(thenL, tv, env, ctx);
          run(elseL, ev, env, ctx);
          for (const k of vars.keys()) if (tv.get(k) !== ev.get(k)) vars.set(k, mkCond(c, tv.get(k), ev.get(k)));
          continue;
        }
        const a = run([...thenL, ...rest], tv, env, ctx);
        const b = run([...elseL, ...rest], ev, env, ctx);
        return { ret: mkCond(c, a ? a.ret : UNDEF, b ? b.ret : UNDEF) };
      }
      case 'ExpressionStatement': {
        const e = s.expression;
        if (e.type === 'AssignmentExpression') { assign(e, vars, env, ctx); continue; }
        if (e.type === 'UpdateExpression' && e.argument.type === 'Identifier' && vars.has(e.argument.name)) {
          vars.set(e.argument.name, binary(e.operator === '++' ? '+' : '-', vars.get(e.argument.name), C(1)));
          continue;
        }
        if (e.type === 'CallExpression' && e.callee.type === 'MemberExpression' && e.callee.object.type === 'Identifier' && e.callee.object.name === 'console') continue;
        if (e.type === 'Literal') continue; // 'use strict'
        if (e.type === 'CallExpression' && e.callee.type === 'MemberExpression') {
          const target = conv(e.callee.object, vars, env, ctx);
          if (target.k === 'gnode') { call(e, vars, env, ctx); continue; }
        }
        fail(`语句 ${e.type}`);
      }
    }
    fail(`语句 ${s.type}`);
  }
  return null;
}

function assign(e, vars, env, ctx) {
  const rhs = conv(e.right, vars, env, ctx);
  const op = e.operator.slice(0, -1);
  if (e.left.type === 'Identifier') {
    if (!vars.has(e.left.name)) fail(`给外部变量赋值 ${e.left.name}`);
    vars.set(e.left.name, op ? binary(op, vars.get(e.left.name), rhs) : rhs);
    return;
  }
  if (e.left.type === 'MemberExpression' && e.left.object.type === 'Identifier' && vars.has(e.left.object.name)) {
    const o = vars.get(e.left.object.name);
    const key = e.left.computed ? conv(e.left.property, vars, env, ctx) : C(e.left.property.name);
    if (!isC(key)) fail('计算属性赋值');
    const base = o.k === 'obj' ? o : isC(o) && plain(o.v) ? objectAssign([o]) : fail('属性赋值');
    const fields = new Map(base.fields);
    fields.set(String(key.v), op ? binary(op, member(base, key, ctx), rhs) : rhs);
    vars.set(e.left.object.name, { k: 'obj', fields, spread: base.spread });
    return;
  }
  fail('赋值');
}

function body(fn, vars, env, ctx) {
  if (fn.body.type !== 'BlockStatement') return conv(fn.body, vars, env, ctx);
  const r = run(fn.body.body, vars, env, ctx);
  return r ? r.ret : UNDEF;
}

// ---- 输出 ----
// IR → spec 值。top：回调本身的返回值（常量也写成 {expr}，与旧转换一致）。
function toSpec(x, top) {
  switch (x.k) {
    case 'expr': return { expr: x.s };
    case 'gnode': return { expr: toE(x).s };
    case 'const': {
      const l = literal(x.v);
      if (plain(x.v) && l !== null && top) return toSpec({ k: 'obj', fields: new Map(Object.entries(x.v).map(([k, v]) => [k, C(v)])), spread: false }, true);
      if (l !== null && (top || !(Array.isArray(x.v) || plain(x.v)))) return { expr: l };
      if (x.v === undefined) return { expr: 'null' };
      return x.v;
    }
    case 'obj': {
      const fields = {};
      for (const [k, v] of x.fields) fields[k] = toSpec(v, false);
      return top ? { __object: fields, spread: x.spread } : x.spread ? { __object: fields, spread: true } : { __object: fields };
    }
    case 'arr': return { expr: toE(x).s };
    case 'pick': return { __pick: { expr: x.i.s }, of: x.of.map((o) => toSpec(o, false)) };
    case 'cond': {
      // 叶子不能写成表达式：在叶子里选（下标是嵌套三元）。
      const leaves = [];
      const index = (n) => {
        if (n.k === 'cond') return `${paren(n.c)} ? ${index(n.a)} : ${index(n.b)}`;
        leaves.push(n);
        return String(leaves.length - 1);
      };
      const i = index(x);
      return { __pick: { expr: i }, of: leaves.map((l) => toSpec(l, false)) };
    }
    case 'list': fail('列表不能作为结果');
  }
  fail(`${x.k} 不能作为结果`);
}

/**
 * 转换回调源码。
 * @param {string} src 函数源码
 * @param {object} env 闭包常量（mocks/g2.js 的 `__env`）
 * @param {object} opts {mode: 'row' | 'data', html: bool, params: [IR…]}
 * @returns {{ok: true, value} | {ok: false, reason}}
 */
// 文字模式：返回的 G 图形只留文字（opts.gtext）。
let GTEXT = false;
export function convert(src, env = {}, opts = {}) {
  const node = parseFn(src);
  if (!node) return { ok: false, reason: '无法解析' };
  const ctx = new Ctx(opts);
  GTEXT = !!opts.gtext;
  try {
    const vars = new Map();
    const params = opts.params || (opts.mode === 'data' ? [{ k: 'data' }] : [E('d', true), E('i', true), { k: 'data' }]);
    node.params.forEach((p, i) => {
      if (p.type === 'RestElement') fail('剩余参数');
      const v = params[i] ?? { k: 'unknown' };
      if (v.k === 'unknown') {
        if (p.type !== 'Identifier' && p.type !== 'AssignmentPattern') fail(`第 ${i + 1} 个参数不支持`);
        vars.set(p.type === 'Identifier' ? p.name : p.left.name, { k: 'unknown-param' });
        return;
      }
      bind(p, v, vars, env, ctx);
    });
    for (const [k, v] of vars) if (v.k === 'unknown-param') vars.set(k, { k: 'param', name: k });
    let out = body(node, vars, env, ctx);
    // 柯里化的回调（`(view) => (d) => d.type`）：外层参数用不到时转换内层函数。
    if (out.k === 'fn' && opts.mode !== 'data') out = applyFn(out, [E('d', true), E('i', true), { k: 'data' }], ctx);
    if (opts.mode === 'data') return { ok: true, value: dataTransforms(out, ctx) };
    return { ok: true, value: toSpec(out, true) };
  } catch (e) {
    if (e instanceof Unsupported) return { ok: false, reason: e.message };
    if (e instanceof RangeError || e instanceof TypeError) return { ok: false, reason: String(e.message || e) };
    throw e;
  }
}

// data => data.map(…).filter(…) → G2 数据变换列表。
function dataTransforms(out, ctx) {
  if (out.k === 'data') return [];
  if (out.k !== 'dops') fail('custom 数据变换的结果不是 data.map / filter');
  return out.ops.map(({ op, fn }, j) => {
    if (!fn || fn.k !== 'fn') fail(`${op} 的参数不是函数`);
    const r = applyFn(fn, [E('d', true), E('i', true), { k: 'data' }], ctx);
    if (op === 'filter') return { type: 'filter', callback: toSpec(r, true) };
    if (j > 0 && /__data|__rows/.test(JSON.stringify(toSpec(r, true)))) fail('filter 之后引用整个数据数组');
    if (r.k !== 'obj' && !(isC(r) && plain(r.v))) fail('map 的结果不是对象');
    // map 变换的字段是标量列：数组值（`x: [a, b]`）存不进去，交给捕获时算好的数据。
    const vals = r.k === 'obj' ? [...r.fields.values()] : Object.values(r.v).map(C);
    if (vals.some((x) => x.k === 'arr' || (isC(x) && Array.isArray(x.v)))) fail('map 的字段是数组');
    return { type: 'map', callback: toSpec(r, true) };
  });
}

export { Unsupported };

// 调用方自定义参数用的值。
export const IR = {
  expr: (s) => E(s, IDENT.test(s)),
  obj: (fields) => ({ k: 'obj', fields: new Map(Object.entries(fields)), spread: false }),
  data: () => ({ k: 'data' }),
};
