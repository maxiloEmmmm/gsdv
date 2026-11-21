# G2 官方示例 → termchart spec

把 G2 仓库 `site/examples/*/*/demo/*.ts` 的示例转换成 termchart 能直接渲染的 JSON，用于验收。

```sh
git clone --depth 1 https://github.com/antvis/G2 /tmp/g2          # G2 源码（示例）
cd crates/termchart/tools/g2-examples && npm install
WORK=/tmp/g2-harness node run.mjs          # esbuild 打包每个示例，用只记录不渲染的 Chart 捕获 chart.options(...)
WORK=/tmp/g2-harness node resolve.mjs      # 内联远程数据（data: {type: 'fetch'}），把 JS 回调转成表达式
WORK=/tmp/g2-harness node inventory.mjs    # 统计用到的 mark / 变换 / 坐标系等，与已支持的集合对比
cargo run --release -p termchart --example gallery -- /tmp/g2-harness/resolved /tmp/g2-out 100 30
```

- `mocks/g2.js`：替代 `@antv/g2` 的记录器；`render()` 时把 options 写成 JSON，函数保存为源码。
- `mocks/stub.cjs`：渲染器、3D、字体等与 spec 无关的依赖。
- `setup.mjs`：最小 DOM、带磁盘缓存的 fetch、超时退出。
- `resolve.mjs`：回调转换规则见文件内注释（箭头函数单返回值、模板字符串、`Math.*`、`toFixed`、
  解构参数、返回对象字面量 → `__object`）；无法转换的回调保留为 `__unsupported_fn`，渲染时跳过。
