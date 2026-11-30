// 统计 resolved/ 中用到的 G2 能力，与 termchart 已支持的集合对比。
import fs from 'node:fs';
const WORK = process.env.WORK || `${process.env.HOME}/.cache/gsdv-work/g2/harness`;
const TOOLS = new URL('.', import.meta.url).pathname.replace(/\/mocks\/$/, '').replace(/\/$/, '');
const supported = {
  mark: 'interval line area point text lineX lineY rect range rangeX rangeY cell link vector polygon box boxplot'.split(' '),
  composition: 'view spaceLayer spaceFlex facetRect repeatMatrix'.split(' '),
  transform: 'stackY normalizeY dodgeX groupX groupY group groupColor groupN binX bin sortX sortY sortColor sort filter select selectX selectY symmetryY diffY jitter jitterX jitterY sample flexX stackEnter'.split(' '),
  coordinate: 'cartesian polar theta radial radar helix transpose fisheye parallel'.split(' '),
  data: 'filter slice sortBy sort pick rename fold map ema kde log custom inline fetch'.split(' '),
  labelTransform: 'overlapHide overlapDodgeY exceedAdjust overflowHide contrastReverse'.split(' '),
  interaction: 'tooltip legendFilter legendHighlight elementHighlight elementHighlightByColor elementHighlightByX elementSelect elementSelectByColor elementSelectByX brushXFilter brushYFilter brushFilter brushHighlight brushXHighlight brushYHighlight sliderWheel'.split(' '),
};
const used = {}; const where = {};
const add = (kind, name, id) => { if (!name || typeof name !== 'string') return; used[kind] ??= {}; used[kind][name] = (used[kind][name] || 0) + 1; where[kind + ':' + name] ??= id; };
const marks = new Set(supported.mark.concat('interval line area point text lineX lineY rect range rangeX rangeY cell link vector polygon box boxplot shape image density heatmap gauge liquid wordCloud sankey chord treemap pack partition tree forceGraph beeswarm connector path'.split(' ')));
function walk(v, id, ctx) {
  if (Array.isArray(v)) return v.forEach((x) => walk(x, id, ctx));
  if (!v || typeof v !== 'object') return;
  if (typeof v.type === 'string') {
    if (ctx === 'transform') add('transform', v.type, id);
    else if (ctx === 'coordinate') add('coordinate', v.type, id);
    else if (ctx === 'data') add('data', v.type, id);
    else if (ctx === 'labelTransform') add('labelTransform', v.type, id);
    else if (ctx === 'node') (marks.has(v.type) ? add('mark', v.type, id) : add('composition', v.type, id));
  }
  for (const [k, x] of Object.entries(v)) {
    if (k === 'children') walk(x, id, 'node');
    else if (k === 'transform') walk(x, id, ctx === 'coordinate' ? 'coordinate' : ctx === 'data' ? 'data' : ctx === 'labels' ? 'labelTransform' : 'transform');
    else if (k === 'coordinate') walk(x, id, 'coordinate');
    else if (k === 'data' && x && !Array.isArray(x)) walk(x, id, 'data');
    else if (k === 'labels') walk(x, id, 'labels');
    else if (k === 'labelTransform') walk(x, id, 'labelTransform');
    else if (k === 'interaction' && x && typeof x === 'object') Object.keys(x).forEach((n) => add('interaction', n, id));
    else if (k === 'value' && ctx === 'data') {}
    else if (!['encode', 'style', 'scale', 'axis', 'legend', 'tooltip', 'value'].includes(k)) walk(x, id, ctx === 'labels' ? 'labels' : 'other');
  }
}
for (const f of fs.readdirSync(`${WORK}/resolved`)) {
  const spec = JSON.parse(fs.readFileSync(`${WORK}/resolved/` + f, 'utf8'));
  walk(spec, f, 'node');
}
for (const [kind, names] of Object.entries(used)) {
  const missing = Object.entries(names).filter(([n]) => !(supported[kind] || []).includes(n)).sort((a, b) => b[1] - a[1]);
  console.log(`== ${kind}: ${Object.keys(names).length} 种，缺 ${missing.length} 种`);
  if (missing.length) console.log('   缺：' + missing.map(([n, c]) => `${n}×${c}`).join('  '));
}
