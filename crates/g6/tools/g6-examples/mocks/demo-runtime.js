// Replacement for the site's `/demo-runtime.ts`: no control panel; `createGraph` sizes the graph
// like the site does (container max-width = size.width || 600, height = size.height || 400).
import { Graph } from '@antv/g6';

export function addPanel() {}

export async function createGraph(options, size = {}) {
  const width = size.width || 600;
  const height = size.height || 400;
  const container = globalThis.__g6mElement ? globalThis.__g6mElement() : {};
  const graph = new Graph({ ...size, ...options, width, height, container, autoResize: true });
  await graph.render();
  return container;
}
