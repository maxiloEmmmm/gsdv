# G2 官方示例 → termchart spec

把 G2 仓库 `site/examples/*/*/demo/*.ts` 的示例转换成 termchart 能直接渲染的 JSON，用于验收。

```sh
git clone --depth 1 https://github.com/antvis/G2 /tmp/g2          # G2 源码（示例）
cd crates/termchart/tools/g2-examples && npm install
G2_AVA=/tmp/g2-ava WORK=/tmp/g2-harness node run.mjs   # esbuild 打包每个示例，用只记录不渲染的 Chart 捕获 chart.options(...)
WORK=/tmp/g2-harness node run.mjs threed   # 第三个参数：只跑 id 含该子串的示例
WORK=/tmp/g2-harness node resolve.mjs      # 内联远程数据（data: {type: 'fetch'}），把 JS 回调转成表达式
WORK=/tmp/g2-harness node inventory.mjs    # 统计用到的 mark / 变换 / 坐标系等，与已支持的集合对比
cargo run --release -p termchart --example gallery -- /tmp/g2-harness/resolved /tmp/g2-out 100 30
```

- `mocks/g2.js`：替代 `@antv/g2` 的记录器；`render()` 时把 options 写成 JSON，函数保存为源码。
  `chart.call(fn, ...)`、`chart.text().style(...)` 这类 API 调用会并入 options 的 children。
  3D：`chart.getContext().canvas.getCamera()` 上的调用记录为根字段 `camera`（`type` / `projection` /
  `near` / `far` / `fov` / `aspect`，`rotate`、`dolly` 累加，`landmarks`，`calls` 保留原始调用顺序），
  `canvas.appendChild(new DirectionalLight({ style }))` 记录为 `light`；`render()` 之后的这些调用会重写 JSON。
  回调引用的闭包变量（模块里的常量、辅助函数、pattern 对象）记在 `{__fn, __env}`：run.mjs 在
  打包结果开头注入模块作用域的 `eval`，按 `jsfree.mjs` 算出的自由变量名取值。
  `chart.on('beforerender')` 的回调在写出前执行；`canvas.document.createElement` 记录成 G 树。
  数据变换里的 custom / map / filter 回调在捕获时执行一遍，结果记在 data 节点的 `__evaluated`。
  `register('data.<名字>', fn)` 注册的数据变换同样在捕获时执行；所有 register 的名字按前缀记在根字段
  `registered`（resolve 用它判断哪些变换要换成算好的数据，feature / mesh 由 termchart 原生处理）。
  `@antv/g2-extension-ava` 的复合 mark（Auto / Insight / Trend …）：设置 `G2_AVA=<装了该扩展的目录>`
  时，捕获阶段按 G2 的方式（继承外层 data / encode，数据解包成数组）调用真正的扩展，展开出的 mark
  替换原节点，原选项留在每个 mark 的 `__composite: {mark, part, options}`。扩展在单独目录安装：
  `mkdir /tmp/g2-ava && cd /tmp/g2-ava && npm init -y && npm install --ignore-scripts @antv/g2-extension-ava`。
- `mocks/stub.cjs`：渲染器、G 插件、3D、字体等与 spec 无关的依赖；run.mjs 为每个包生成虚拟模块，
  命名导出由 `make(pkg)` 给出（esbuild 只拷贝自有属性，未列出的名字仍是 undefined）。
  `@antv/g-pattern` 的 `dots(cfg)` 返回 `{type: 'dots', ...cfg}`。
- `setup.mjs`：最小 DOM、带磁盘缓存的 fetch、超时退出、固定种子的 `Math.random`；
  `<canvas>` 的 2D 上下文记录 fillRect / fill / stroke，序列化成 G 树。
- `resolve.mjs`：根节点补上 `new Chart({ width, height, depth })` 以及 `camera` / `light`；回调转换规则见文件内注释（箭头函数单返回值、模板字符串、`Math.*`、`toFixed`、
  解构参数、返回对象字面量 → `__object`）；转换不了或引用了闭包变量时改用 `convert.mjs`
  （acorn 解析：多语句 / if / switch → 三元，闭包常量内联，辅助函数展开，正则 → `replaceRegex` 等，
  `data => data.map(…)` → map / filter 数据变换，html 回调只留文本）；数据变换回调仍转换不了时
  用 `__evaluated` 的结果当内联数据。剩下的保留为 `__unsupported_fn`（原因写在 `WORK/unsupported.json`），
  渲染时跳过。
