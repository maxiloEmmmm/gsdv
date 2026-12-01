// Feature counts across OUT/site/*.json and OUT/tests/**/*.json (what the Rust g6 front-end must parse).
//
//   OUT=~/.cache/gsdv-work/g6 node inventory.mjs > inventory.txt
//
// Each line `name  count` counts option files using the feature (not occurrences), except the
// callback totals, which count every callback.
import fs from 'node:fs';
import path from 'node:path';

const OUT = process.env.OUT || `${process.env.HOME}/.cache/gsdv-work/g6`;

const files = [];
const collect = (d) => {
  if (!fs.existsSync(d)) return;
  for (const e of fs.readdirSync(d, { withFileTypes: true })) {
    const p = path.join(d, e.name);
    if (e.isDirectory()) collect(p);
    else if (e.name.endsWith('.json')) files.push(p);
  }
};
collect(`${OUT}/site`);
const nSite = files.length;
collect(`${OUT}/tests`);

const tables = {};
const add = (table, key, file) => {
  const t = (tables[table] ||= new Map());
  if (!t.has(key)) t.set(key, new Set());
  t.get(key).add(file);
};
const cb = { expr: 0, fn: 0, styleSplit: 0 };
const isExpr = (v) => v && typeof v === 'object' && typeof v.expr === 'string';
const label = (v) => (typeof v === 'string' ? v : isExpr(v) ? '<expr>' : v && v.__fn ? '<__fn>' : v && v.__class ? `<class ${v.__class}>` : typeof v);
const items = (v) => (Array.isArray(v) ? v : v === undefined ? [] : [v]);

// `'spectral'` / `['#f00', …]` / `{type, field, color, invert}` → short label.
function paletteLabel(p) {
  if (typeof p === 'string') return p;
  if (Array.isArray(p)) return `[${p.length} colors]`;
  if (!p || typeof p !== 'object') return label(p);
  const color = typeof p.color === 'string' ? p.color : Array.isArray(p.color) ? `[${p.color.length} colors]` : p.color === undefined ? '(default)' : label(p.color);
  return `type=${p.type || '(default group)'} color=${color}${p.field === undefined ? '' : isExpr(p.field) ? ' field=<expr>' : ' field'}${p.invert ? ' invert' : ''}`;
}

// Every callback marker in a value.
function countCallbacks(v) {
  if (Array.isArray(v)) return v.forEach(countCallbacks);
  if (!v || typeof v !== 'object') return;
  if (isExpr(v) && Object.keys(v).length === 1) { cb.expr++; return; }
  if (typeof v.__fn === 'string') { cb.fn++; return; }
  Object.values(v).forEach(countCallbacks);
}

for (const file of files) {
  const corpus = file.startsWith(`${OUT}/site/`) ? 'site' : 'tests';
  const o = JSON.parse(fs.readFileSync(file, 'utf8'));
  const f = `${corpus}:${file}`;
  countCallbacks(o);
  const data = o.data && typeof o.data === 'object' ? o.data : {};
  for (const [kind, list] of [['node', 'nodes'], ['edge', 'edges'], ['combo', 'combos']]) {
    const opt = o[kind] || {};
    const hasItems = Array.isArray(data[list]) && data[list].length > 0;
    if (opt.type !== undefined) add(`${kind} types (${kind}.type)`, label(opt.type), f);
    else if (hasItems) add(`${kind} types (${kind}.type)`, '(unset: G6 default)', f);
    for (const d of Array.isArray(data[list]) ? data[list] : []) if (d && d.type !== undefined) add(`${kind} types (data.${list}[].type)`, label(d.type), f);
    if (hasItems) add('data', `${list}`, f);
    for (const k of Object.keys((opt.style && typeof opt.style === 'object' && !isExpr(opt.style) && opt.style) || {})) add(`${kind}.style keys`, k, f);
    if (opt.palette !== undefined) add('palette', `${kind}: ${paletteLabel(opt.palette)}`, f);
    for (const k of Object.keys(opt.state || {})) add('element states', `${kind}.${k}`, f);
    if (opt.animation !== undefined) add('element animation', `${kind}`, f);
  }
  if (o.layout === undefined) add('layout types', '(none)', f);
  for (const l of items(o.layout)) {
    if (!l || typeof l !== 'object') { add('layout types', label(l), f); continue; }
    const t = label(l.type);
    add('layout types', t, f);
    for (const k of Object.keys(l)) if (k !== 'type') add('layout options', `${t}.${k}${isExpr(l[k]) ? ' <expr>' : l[k] && l[k].__fn ? ' <__fn>' : ''}`, f);
  }
  for (const [table, key] of [['behaviors', 'behaviors'], ['plugins', 'plugins'], ['transforms', 'transforms']]) {
    for (const b of items(o[key])) add(table, typeof b === 'string' ? b : b && b.type !== undefined ? label(b.type) : label(b), f);
  }
  if (o.theme !== undefined) add('theme', label(o.theme), f);
  for (const k of Object.keys(o)) add('root keys', k, f);
  for (const r of o.__registered || []) add('registered (custom extensions)', r.replace(/:.*/, ':*'), f);
  for (const c of o.__calls || []) add('__calls methods', c.method, f);
}

const lines = [];
lines.push(`files: ${files.length} (site ${nSite}, tests ${files.length - nSite})`);
lines.push(`callbacks: converted to {expr} ${cb.expr}, kept as {__fn} ${cb.fn}`);
const order = ['node types (node.type)', 'node types (data.nodes[].type)', 'edge types (edge.type)', 'edge types (data.edges[].type)', 'combo types (combo.type)', 'combo types (data.combos[].type)', 'layout types', 'layout options', 'behaviors', 'plugins', 'transforms', 'palette', 'theme'];
for (const t of [...order, ...Object.keys(tables).filter((t) => !order.includes(t)).sort()]) {
  const m = tables[t];
  if (!m) continue;
  lines.push('', `## ${t}`);
  for (const [k, set] of [...m].sort((a, b) => b[1].size - a[1].size || String(a[0]).localeCompare(String(b[0])))) {
    const site = [...set].filter((x) => x.startsWith('site:')).length;
    lines.push(`${String(set.size).padStart(5)}  ${k}  (site ${site}, tests ${set.size - site})`);
  }
}
console.log(lines.join('\n'));
