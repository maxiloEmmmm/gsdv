// Replacement for G6's `__tests__/utils` (`@@/utils`). Graphs are created like utils/create.ts does
// (`{animation: false, container: <500×500 canvas>, theme: 'light', ...context}`), but on a marker
// canvas: the recording Graph (mocks/g6.js) turns it into `width` / `height`.
import { Graph } from '@antv/g6';
import { g6mTaint } from './g6.js';

export { createDeterministicRandom } from '@@/utils/random';

// Marker canvas: `__g6mCanvas` carries the size, everything else is a stub.
export function createGraphCanvas(dom, width = 500, height = 500) {
  const stub = g6mTaint('canvas');
  return new Proxy({ __g6mCanvas: { width, height } }, { get: (t, k) => (k in t ? t[k] : k === 'then' ? undefined : stub[k]) });
}

export async function createDemoGraph(demo, context) {
  const g = globalThis.__g6m;
  g.demo = (demo && demo.name) || '?';
  try {
    return await demo({ animation: false, container: createGraphCanvas(), theme: 'light', ...context });
  } finally {
    g.demo = null;
  }
}

export function createGraph(options) {
  return new Graph({ container: createGraphCanvas(), animation: false, theme: 'light', ...options });
}

export function createEdgeNode() {
  return g6mTaint('edgeNode');
}

// Synthetic canvas events change element state: a mutation of the graph.
export function dispatchCanvasEvent(graph) {
  if (graph && graph.__g6mRec) graph.__g6mRec.mutations.push('dispatchCanvasEvent');
}

export function sleep() {
  return new Promise((r) => setTimeout(r, 0));
}
