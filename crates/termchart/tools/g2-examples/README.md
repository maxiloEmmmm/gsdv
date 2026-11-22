# G2 官方示例 → termchart spec

把 G2 仓库 `site/examples/*/*/demo/*.ts` 的示例转换成 termchart 能直接渲染的 JSON，用于验收。

```sh
git clone --depth 1 https://github.com/antvis/G2 /tmp/g2          # G2 源码（示例）
cd crates/termchart/tools/g2-examples && npm install
WORK=/tmp/g2-harness node run.mjs          # esbuild 打包每个示例，用只记录不渲染的 Chart 捕获 chart.options(...)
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
- `mocks/stub.cjs`：渲染器、G 插件、3D、字体等与 spec 无关的依赖；run.mjs 为每个包生成虚拟模块，
  命名导出由 `make(pkg)` 给出（esbuild 只拷贝自有属性，未列出的名字仍是 undefined）。
- `setup.mjs`：最小 DOM、带磁盘缓存的 fetch、超时退出。
- `resolve.mjs`：根节点补上 `new Chart({ width, height, depth })` 以及 `camera` / `light`；回调转换规则见文件内注释（箭头函数单返回值、模板字符串、`Math.*`、`toFixed`、
  解构参数、返回对象字面量 → `__object`）；无法转换的回调保留为 `__unsupported_fn`，渲染时跳过。
