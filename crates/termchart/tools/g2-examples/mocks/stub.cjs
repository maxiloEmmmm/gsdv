// 渲染器 / 3D / 字体等与图表 spec 无关的依赖：任意属性都返回可调用、可 new 的桩。
function stub() { return new Proxy(function () {}, { get: (_, k) => (k === Symbol.toPrimitive ? () => '' : k === 'then' ? undefined : stub()), apply: () => stub(), construct: () => stub() }); }
module.exports = stub();
