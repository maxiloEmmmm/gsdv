// Raw captures (run.mjs) → final option files.
//
//   WORK=<harness> OUT=<g6 work dir> G6_REPO=<G6 clone> node resolve.mjs
//
// site:  WORK/site-raw/<id>.json  → OUT/site/<id>.json, OUT/site-unsupported.json
// tests: WORK/tests-raw/<id>.json → OUT/tests/<snapshot name>.json (status `initial` only),
//        OUT/tests/index.tsv (every SVG snapshot under packages/g6/__tests__/snapshots)
//
// Callbacks `{__fn, __env}` become `{expr}` (termchart expression, `d` = datum, `i` = index) via
// termchart's convert.mjs; comparators and anything it cannot express stay `{__fn: source}`.
import fs from 'node:fs';
import path from 'node:path';
import { convert } from './convert.mjs';
import { parseFn } from './jsfree.mjs';

const WORK = process.env.WORK || `${process.env.HOME}/.cache/gsdv-work/g6/harness`;
const OUT = process.env.OUT || path.dirname(WORK);
const REPO = process.env.G6_REPO || `${OUT}/G6`;
const G6PKG = `${REPO}/packages/g6`;
const SNAPSHOTS = `${G6PKG}/__tests__/snapshots`;

// ---- callbacks ----
const stats = { expr: 0, fn: 0, fnReasons: {} };
let fnLog = [];
let current = '';

function keepFn(src, where, reason) {
  stats.fn++;
  stats.fnReasons[reason] = (stats.fnReasons[reason] || 0) + 1;
  fnLog.push({ id: current, path: where, reason });
  return { __fn: src };
}

// Plain JSON value (no callback markers left inside)?
const plainValue = (v) => v === null || typeof v !== 'object' || (Array.isArray(v) ? v.every(plainValue) : !Object.keys(v).some((k) => k.startsWith('__')) && Object.values(v).every(plainValue));

// One callback → `{expr}` / object of `{expr}` (whole-style callbacks) / `{__fn}`.
function callback(v, key, where) {
  const src = v.__fn;
  if (v.__native !== undefined) return keepFn(src, where, 'native function');
  const node = parseFn(src);
  if (!node) return keepFn(src, where, 'unparsable');
  // Comparators (`sortBy: (a, b) => …`): two data items, not datum + index.
  if (node.params.length >= 2 && /sort|compar/i.test(key)) return keepFn(src, where, 'comparator');
  if (node.async || node.generator) return keepFn(src, where, 'async / generator');
  const r = convert(src, v.__env || {}, {});
  if (!r.ok) return keepFn(src, where, r.reason);
  const out = r.value;
  // G6 passes only the datum: a third (data array) parameter has no meaning here.
  if (/__data|__rows/.test(JSON.stringify(out))) return keepFn(src, where, 'uses the data-array parameter');
  if (out && typeof out.expr === 'string' && Object.keys(out).length === 1) {
    stats.expr++;
    return out;
  }
  // `style: (d) => ({fill: …, size: …})` ≡ `style: {fill: (d) => …, size: (d) => …}` in G6
  // (computeElementCallbackStyle): split into per-key expressions.
  if (out && out.__object && !out.spread && key === 'style') {
    const fields = {};
    for (const [k, x] of Object.entries(out.__object)) {
      if (x && typeof x.expr === 'string' && Object.keys(x).length === 1) fields[k] = x;
      else if (plainValue(x)) fields[k] = x;
      else return keepFn(src, where, 'style object with non-expression field');
    }
    stats.expr++;
    return fields;
  }
  return keepFn(src, where, out && out.__object ? 'returns an object' : 'result is not a single expression');
}

function walk(v, key, where) {
  if (Array.isArray(v)) return v.map((x, i) => walk(x, key, `${where}[${i}]`));
  if (!v || typeof v !== 'object') return v;
  if (typeof v.__fn === 'string') return callback(v, key, where);
  const out = {};
  for (const [k, x] of Object.entries(v)) out[k] = walk(x, k, `${where}.${k}`);
  return out;
}

// Calls recorded after construction: `{method, args}`; callbacks in args converted the same way.
const calls = (list, where) => list.map((c, i) => ({ method: c.method, args: walk(c.args || [], c.method, `${where}[${i}].${c.method}`) }));

const write = (file, value) => {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, JSON.stringify(value));
};
const firstLine = (s) => String(s || '').split('\n').map((l) => l.trim()).find((l) => /error|Error|failed|timeout|ERROR/.test(l)) || String(s || '').split('\n')[0].trim();

// ---- site ----
{
  const raw = `${WORK}/site-raw`;
  const failed = [];
  let ok = 0;
  const ids = new Set(fs.readdirSync(raw).map((f) => f.replace(/\.json(\.err)?$/, '')));
  for (const id of [...ids].sort()) {
    current = id;
    const file = `${raw}/${id}.json`;
    const err = fs.existsSync(file + '.err') ? fs.readFileSync(file + '.err', 'utf8') : '';
    if (!fs.existsSync(file)) { failed.push({ id, reason: firstLine(err).slice(0, 300), detail: err.slice(0, 1500) }); continue; }
    const cap = JSON.parse(fs.readFileSync(file, 'utf8'));
    const graphs = cap.graphs.filter((g) => g.rendered);
    if (!graphs.length) {
      const why = cap.graphs.length ? 'Graph constructed but render() never called' : 'no Graph constructed';
      failed.push({ id, reason: `${why}${err ? `; ${firstLine(err)}` : ''}`.slice(0, 300), errors: cap.errors, detail: err.slice(0, 1500) || undefined });
      continue;
    }
    const g = graphs[0];
    const spec = walk(g.options, '', '$');
    // draw() renders without running the layout.
    if (g.via === 'draw') spec.__render = 'draw';
    if (cap.registered.length) spec.__registered = [...new Set(cap.registered)];
    if (g.calls.some((c) => c.method !== 'render' && c.method !== 'draw')) spec.__calls = calls(g.calls, '$.__calls');
    if (g.callsDropped) spec.__callsDropped = g.callsDropped;
    if (cap.graphs.length > 1) spec.__graphs = cap.graphs.length;
    write(`${OUT}/site/${id}.json`, spec);
    ok++;
  }
  fs.writeFileSync(`${OUT}/site-unsupported.json`, JSON.stringify({ failed, callbacks: fnLog }, null, 1));
  console.log(`site: written=${ok} failed=${failed.length} callbacks expr=${stats.expr} __fn=${stats.fn}`);
}

// ---- tests ----
{
  const siteStats = { expr: stats.expr, fn: stats.fn };
  fnLog = [];
  // Demo export name → demos/<file>.ts.
  const demoFile = {};
  const index = fs.readFileSync(`${G6PKG}/__tests__/demos/index.ts`, 'utf8');
  for (const m of index.matchAll(/export\s*\{([^}]*)\}\s*from\s*'\.\/([^']+)'/g)) {
    for (const part of m[1].split(',')) {
      const [orig, alias] = part.split(/\s+as\s+/).map((s) => s.trim());
      if (orig) demoFile[alias || orig] = `demos/${m[2]}.ts`;
    }
  }
  // utils/dir.ts getSnapshotDir + `${dir}/${detail}.svg`, relative to snapshots/, without `.svg`.
  const snapName = (dir, detail) => {
    const slices = dir.replace(G6PKG, '').split('/');
    const t = slices.indexOf('__tests__');
    if (t !== -1) slices[t] = '';
    const u = slices.indexOf('unit');
    if (u !== -1) slices[u] = '';
    return path.join(...slices.filter(Boolean)).replace('.spec.ts', '') + '/' + detail;
  };
  const svgs = [];
  const walkDir = (d) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const p = path.join(d, e.name); if (e.isDirectory()) walkDir(p); else if (e.name.endsWith('.svg')) svgs.push(path.relative(SNAPSHOTS, p).replace(/\.svg$/, '')); } };
  walkDir(SNAPSHOTS);

  const rows = new Map(); // name → {demo, status, reason, options}
  const specState = {}; // spec raw id → {err, errors}
  const raw = `${WORK}/tests-raw`;
  for (const f of fs.readdirSync(raw).filter((f) => f.endsWith('.json') || f.endsWith('.json.err'))) {
    const id = f.replace(/\.json(\.err)?$/, '');
    specState[id] ||= {};
    if (f.endsWith('.err')) { specState[id].err = fs.readFileSync(`${raw}/${f}`, 'utf8'); continue; }
    const cap = JSON.parse(fs.readFileSync(`${raw}/${f}`, 'utf8'));
    specState[id].errors = cap.errors;
    specState[id].done = cap.done;
    const specRel = id.replace(/__/g, '/') + '.spec.ts';
    for (const h of cap.snapshots) {
      const name = snapName(h.dir, h.detail);
      const g = h.graph === null ? null : cap.graphs[h.graph];
      let row;
      if (!g) row = { demo: '', status: 'no-demo', reason: 'snapshot subject is not a recorded Graph' };
      else {
        const demo = g.demo ? `${demoFile[g.demo] || '?'}#${g.demo}` : `inline:${specRel}`;
        const before = g.calls.slice(0, h.calls).map((c) => c.method).filter((m) => m !== 'render' && m !== 'draw');
        if (!h.rendered || !g.options) row = { demo, status: 'failed', reason: 'graph not rendered when the snapshot was taken' };
        else if (h.animation) row = { demo, status: 'mutated', reason: `toMatchAnimation frame (after operation: ${[...new Set(g.mutations)].slice(0, 3).join(', ') || 'animation'})` };
        else if (before.length || h.mutations > 0) {
          const what = [...new Set([...before, ...g.mutations.slice(0, Math.min(h.mutations, 5))])].slice(0, 4);
          row = { demo, status: 'mutated', reason: `after ${what.join(', ')}` };
        } else {
          current = name;
          const spec = walk(g.options, '', '$');
          // draw() renders without running the layout.
          if (g.via === 'draw') spec.__render = 'draw';
          // A spec bundle evaluates every demo module (`@@/demos` index), so registrations of other
          // demos show up too: keep the ones whose name the options mention.
          const text = JSON.stringify(spec);
          const used = [...new Set(cap.registered)].filter((r) => text.includes(JSON.stringify(r.slice(r.indexOf(':') + 1))));
          if (used.length) spec.__registered = used;
          row = { demo, status: 'initial', reason: '', options: spec };
        }
      }
      // Same snapshot taken several times: initial only if every take is.
      const prev = rows.get(name);
      if (prev && prev.status !== 'initial') continue;
      if (prev && row.status === 'initial') continue;
      rows.set(name, row);
    }
  }
  // Snapshots no recorded take produced: spec failed / not reached, or no spec at all.
  const specFor = (name) => {
    const dir = path.dirname(name);
    for (const rel of [`unit/${dir}`, dir]) if (fs.existsSync(`${G6PKG}/__tests__/${rel}.spec.ts`)) return rel.replace(/\//g, '__');
    return null;
  };
  const lines = ['name\tsvg\tdemo\tstatus\treason'];
  const counts = {};
  const clean = (s) => String(s || '').replace(/[\t\n\r]+/g, ' ').slice(0, 300);
  for (const name of svgs.sort()) {
    let row = rows.get(name);
    if (!row) {
      const sid = specFor(name);
      const st = sid && specState[sid];
      if (!sid) row = { demo: '', status: 'no-demo', reason: 'no spec file produces this snapshot (stale or taken under another name)' };
      else if (!st || (!st.errors && st.err)) row = { demo: '', status: 'failed', reason: `spec ${st && st.err ? firstLine(st.err) : 'not captured'}` };
      else {
        const e = (st.errors || [])[0];
        row = { demo: '', status: 'failed', reason: `snapshot not reached in spec run${e ? `: ${e.where}: ${firstLine(e.error)}` : st.done ? ' (name built at runtime differently?)' : ' (spec run did not finish)'}` };
      }
    }
    counts[row.status] = (counts[row.status] || 0) + 1;
    if (row.status === 'initial') write(`${OUT}/tests/${name}.json`, row.options);
    lines.push([name, `${SNAPSHOTS}/${name}.svg`, row.demo, row.status, clean(row.reason)].join('\t'));
  }
  fs.mkdirSync(`${OUT}/tests`, { recursive: true });
  fs.writeFileSync(`${OUT}/tests/index.tsv`, lines.join('\n') + '\n');
  fs.writeFileSync(`${WORK}/tests-callbacks.json`, JSON.stringify(fnLog, null, 1));
  const extra = [...rows.keys()].filter((n) => !fs.existsSync(`${SNAPSHOTS}/${n}.svg`));
  console.log(`tests: ${Object.entries(counts).map(([k, v]) => `${k}=${v}`).join(' ')} callbacks expr=${stats.expr - siteStats.expr} __fn=${stats.fn - siteStats.fn}; takes without an svg: ${extra.length}`);
}
