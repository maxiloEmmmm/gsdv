// 渲染器 / 3D / 字体等与图表 spec 无关的依赖。
// run.mjs 为每个被替换的包生成 `module.exports = require(stub.cjs).make(pkg)`：
// esbuild 的 __toESM 只拷贝自有属性，所以命名导出必须是普通对象上的真实字段。
// 只提供示例实际用到的名字；其余保持 undefined（例如 g2-extension-ava 的 `Auto` 作为
// `type` 时会被忽略，与之前的捕获一致）。

// 任意属性都返回可调用、可 new 的桩。
function stub() { return new Proxy(function () {}, { get: (_, k) => (k === Symbol.toPrimitive ? () => '' : k === 'then' ? undefined : stub()), apply: () => stub(), construct: () => stub() }); }

// 可 new 的通用桩：实例上任意方法都可调用并返回自身。
function ctor(name) {
  const C = { [name]: class { constructor(options) { this.options = options; } } }[name];
  return new Proxy(C, {
    construct(T, args) {
      const inst = Reflect.construct(T, args);
      return new Proxy(inst, { get: (t, k) => (k in t || typeof k === 'symbol' || k === 'toJSON' || k === 'then' ? t[k] : () => t) });
    },
  });
}

// @antv/g-plugin-3d 的光源：记录 style，canvas.appendChild 时由 mocks/g2.js 写入根字段 light。
function light(type) {
  return class {
    constructor(cfg = {}) { this.__light = { type, ...(cfg.style || {}) }; this.style = cfg.style || {}; }
    setAttribute(k, v) { this.__light[k] = v; this.style[k] = v; }
  };
}

const lib = () => ({});
const G_SHAPES = ['Path', 'Circle', 'Group', 'Rect', 'Text', 'Line', 'Polyline', 'Polygon', 'Image', 'Ellipse', 'HTML', 'CustomElement', 'DisplayObject'];

function make(pkg) {
  const m = { __esModule: true };
  if (pkg === 'webfontloader') {
    const load = (opts = {}) => { setTimeout(() => { opts.loading && opts.loading(); opts.active && opts.active(); }, 0); };
    m.default = { load };
    m.load = load;
    return m;
  }
  if (pkg === '@antv/g') {
    m.CameraType = { ORBITING: 'orbiting', EXPLORING: 'exploring', TRACKING: 'tracking' };
    m.CanvasEvent = new Proxy({}, { get: (_, k) => String(k) });
    for (const n of G_SHAPES) m[n] = ctor(n);
    m.Canvas = ctor('Canvas');
    return m;
  }
  if (/^@antv\/g-(canvas|svg|webgl|webgpu|mobile)/.test(pkg)) { m.Renderer = ctor('Renderer'); return m; }
  if (/^@antv\/g-plugin-/.test(pkg)) {
    m.Plugin = ctor('Plugin');
    if (pkg === '@antv/g-plugin-3d') {
      m.DirectionalLight = light('directional');
      m.PointLight = light('point');
      m.AmbientLight = light('ambient');
      for (const n of ['MeshBasicMaterial', 'MeshLambertMaterial', 'MeshPhongMaterial', 'Mesh', 'CubeGeometry', 'SphereGeometry', 'PlaneGeometry', 'CylinderGeometry', 'ConeGeometry', 'TorusGeometry', 'BufferGeometry']) m[n] = ctor(n);
    }
    return m;
  }
  if (pkg === '@antv/g2-extension-3d') { m.threedlib = lib; return m; }
  if (pkg === '@antv/g2-extension-plot') { m.plotlib = lib; return m; }
  if (pkg === '@antv/g2-extension-ava') {
    // 复合 mark 的占位：mocks/g2.js 按 `__composite` 名字调用真正的扩展展开（G2_AVA）。
    for (const n of ['Auto', 'Insight', 'Trend', 'TimeSeriesOutlier', 'ChangePoint', 'LowVariance', 'CategoryOutlier', 'Correlation']) {
      m[n] = Object.assign(() => [], { __composite: n, props: { composite: true } });
    }
    m.autolib = lib;
    return m;
  }
  if (pkg === '@antv/g-pattern') {
    // `dots(cfg)` → `{type: 'dots', ...cfg}`（termchart 的 pattern 纹理）；`__pattern` 让 g2.js 捕获闭包时认出来。
    for (const n of ['lines', 'dots', 'squares']) m[n] = Object.assign((cfg = {}) => ({ type: n, ...cfg }), { __pattern: n });
    return m;
  }
  if (pkg === '@antv/g-lottie-player') {
    // lottie 动画叠加在画布上：termchart 没有对应能力，记到 `lost`（mocks/g2.js 写出，resolve.mjs 列进 unsupported）。
    m.loadAnimation = () => { (globalThis.__g2lost ||= []).push({ what: 'lottie', reason: '@antv/g-lottie-player 叠加的 lottie 动画（canvas 命令式绘制）' }); return stub(); };
    return m;
  }
  return m;
}

module.exports = { make, stub };
