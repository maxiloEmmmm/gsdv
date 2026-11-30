# G2 官方示例 → termchart spec

把 G2 仓库 `site/examples/*/*/demo/*.ts` 的示例转换成 termchart 能直接渲染的 JSON，用于验收。

语料不进 git，由 `regen.sh` 按需生成到持久目录 `~/.cache/gsdv-work/g2`（`GSDV_G2_WORK` 可改；macOS 会清理
`/tmp`，不要放那里）。G2 固定在 `v5` 分支的 commit `3c36eefd2a15dd8b8603e8b545f1eb001c9ac0b5`（2026-11-25，
`@antv/g2` 5.4.8，MIT 许可证），AVA 扩展 `@antv/g2-extension-ava@0.2.0`。已有输出的步骤跳过，`--force` 重做，
`--help` 列出步骤：

```sh
crates/termchart/tools/g2-examples/regen.sh            # 补齐缺的步骤
crates/termchart/tools/g2-examples/regen.sh --force resolve   # 改了转换工具后：重做 resolve 及其后续
cd crates/termchart && TERMCHART_IMAGE_CACHE=~/.cache/gsdv-work/g2/images \
  cargo run --release --example gallery -- ~/.cache/gsdv-work/g2/harness/resolved ~/.cache/gsdv-work/g2/out/tc 100 30
```

| 输出 | 路径（`~/.cache/gsdv-work/g2/` 下） |
|---|---|
| 官网示例 spec（429 个）、`unsupported.json` | `harness/resolved/`、`harness/unsupported.json` |
| 能力统计（`inventory.mjs`） | `inventory.txt` |
| G2 集成测试 spec（376 个，eguichart `compare` 用） | `g2-tests/resolved/` |
| G2 集成测试快照 | `g2/__tests__/integration/snapshots/static/` |
| spec 引用的远程图片（`TERMCHART_IMAGE_CACHE`） | `images/` |
| 工具副本与 npm 依赖、fetch 缓存 | `harness/`、`harness/data/`、`g2-ava/` |

脚本按下面的方式调用各个 node 脚本（工具副本放在 `harness/`，与 `node_modules` 在一起）：

```sh
G2W=~/.cache/gsdv-work/g2; cd $G2W/harness
G2_REPO=$G2W/g2 G2_AVA=$G2W/g2-ava WORK=$G2W/harness node run.mjs   # esbuild 打包每个示例，用只记录不渲染的 Chart 捕获 chart.options(...)
WORK=$G2W/harness node run.mjs threed   # 第三个参数：只跑 id 含该子串的示例
WORK=$G2W/harness node resolve.mjs      # 内联远程数据（data: {type: 'fetch'}，缓存在 WORK/data），把 JS 回调转成表达式
WORK=$G2W/harness node inventory.mjs    # 统计用到的 mark / 变换 / 坐标系等，与已支持的集合对比
```

- `mocks/g2.js`：替代 `@antv/g2` 的记录器；`render()` 时把 options 写成 JSON，函数保存为源码。
  `chart.call(fn, ...)`、`chart.text().style(...)` 这类 API 调用会并入 options 的 children。
  3D：`chart.getContext().canvas.getCamera()` 上的调用记录为根字段 `camera`（`type` / `projection` /
  `near` / `far` / `fov` / `aspect`，`rotate`、`dolly` 累加，`landmarks`，`calls` 保留原始调用顺序），
  `canvas.appendChild(new DirectionalLight({ style }))` 记录为 `light`；`render()` 之后的这些调用会重写 JSON。
  回调引用的闭包变量（模块里的常量、辅助函数、pattern 对象、Map / Set → `{__map}` / `{__set}`）记在
  `{__fn, __env}`：run.mjs 在打包结果开头注入模块作用域的 `eval`，按 `jsfree.mjs` 算出的自由变量名取值；
  `fetch().then(data => { … chart.render(); })` 这类函数里的局部变量，run.mjs 在缩进的 `xxx.render(`
  前插入按名字取值的访问器（`__g2nextScope`），render() 时记下。Chart 实例记成 `{__chart: true}`。
  示例在 `TZ=UTC` 下运行，本地时间字面量序列化后不随本机时区偏移。
  页面上有多个 Chart（k-and-column、focus-context）时写成 `{charts: [{init, options, …}, …]}`。
  `chart.on('beforerender')` 的回调在写出前执行，`afterrender` 的在 render 之后执行；其中的
  `chart.emit(事件, 参数)` 记为 `emit`。`canvas.document.createElement` 记录成 G 树。
  shape mark 的 `style.render`、liquid 的 `style.shape` 在捕获时按 termchart 的约定（挂载点 0,0；liquid
  单位半径）调用，结果只随挂载点平移时记为 `__tree`（静态 G 图形树）。d3-regression 回归函数的
  `.domain()` / `.order()` / `.bandwidth()` 记为 `__regression`。lottie 等捕获不到的效果记在 `lost`。
  数据变换里的 custom / map / filter 回调在捕获时执行一遍，结果记在 data 节点的 `__evaluated`。
  `register('data.<名字>', fn)` 注册的数据变换同样在捕获时执行；所有 register 的名字按前缀记在根字段
  `registered`（resolve 用它判断哪些变换要换成算好的数据，feature / mesh 由 termchart 原生处理）。
  `@antv/g2-extension-ava` 的复合 mark（Auto / Insight / Trend …）：设置 `G2_AVA=<装了该扩展的目录>`
  时，捕获阶段按 G2 的方式（继承外层 data / encode，数据解包成数组）调用真正的扩展，展开出的 mark
  替换原节点，原选项留在每个 mark 的 `__composite: {mark, part, options}`。扩展在单独目录安装：
  `regen.sh` 的 `deps` 步骤装在 `~/.cache/gsdv-work/g2/g2-ava`。
- `mocks/stub.cjs`：渲染器、G 插件、3D、字体等与 spec 无关的依赖；run.mjs 为每个包生成虚拟模块，
  命名导出由 `make(pkg)` 给出（esbuild 只拷贝自有属性，未列出的名字仍是 undefined）。
  `@antv/g-pattern` 的 `dots(cfg)` 返回 `{type: 'dots', ...cfg}`。
- `setup.mjs`：最小 DOM、带磁盘缓存的 fetch、超时退出、固定种子的 `Math.random`；
  `<canvas>` 的 2D 上下文记录 fillRect / fill / stroke，序列化成 G 树。
- `resolve.mjs`：`new Chart({...})` 里除 container / renderer / autoFit 等运行时字段外的选项（width、height、
  depth、padding*、margin*、inset*、theme …）与 G2 一样并进根节点，补上 `camera` / `light`；多个 Chart
  按页面上下排列组合成 `spaceFlex`（`direction: 'col'`，`ratio` 取各自的 height）；`__tree` 换成图形树，
  `groupTransform` 认出 G2 示例的 `syncTicksOfDomainsFromZero` 换成 termchart 内置名，d3-regression 换成
  `{type: 'regression', method, domain, order, bandwidth}`；`emit` 留在 `__emit`，与 register 的自定义实现、
  `lost` 一起列进 `unsupported.json`；回调转换规则见文件内注释（箭头函数单返回值、模板字符串、`Math.*`、`toFixed`、
  解构参数、返回对象字面量 → `__object`）；转换不了或引用了闭包变量时改用 `convert.mjs`
  （acorn 解析：多语句 / if / switch → 三元，闭包常量内联，辅助函数展开，正则 → `replaceRegex` 等，
  `data => data.map(…)` → map / filter 数据变换，html 回调只留文本）；数据变换回调仍转换不了时
  用 `__evaluated` 的结果当内联数据。剩下的保留为 `__unsupported_fn`（原因写在 `WORK/unsupported.json`），
  渲染时跳过。
