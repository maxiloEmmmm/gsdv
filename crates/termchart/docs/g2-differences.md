# 与 G2 的差异

termchart 的 spec 字段、组合方式、变换、比例尺推断、坐标系变换顺序都按 G2 v5 源码移植（G2 MIT 许可）。下面列出有意的差异与终端限制。

## 写法

| 方面 | G2 | termchart |
|---|---|---|
| 回调函数 | JS 函数 | 表达式字符串或 `{"expr": "..."}`：`d.a.b`、`d.x[0]`、`d.date.getUTCMonth()`、`x.toFixed(2)`、`Math.*`、三元、`['a','b'][i]`；变量 `d`（数据行，标量数据时为值）、`i`（行号）、`value`（格式化时的值）。Rust 侧可以直接放闭包（`Opt::Func`） |
| 返回对象的回调 | `(d) => ({...d, k: …})` | `{"__object": {"k": {"expr": "…"}}, "spread": true}`（转换工具自动生成），用于 `data.transform` 的 `map`、tooltip 的 `title` / `items` |
| 日期 | `Date` 对象 | JSON 没有 Date：ISO 8601 字符串列自动识别为时间 |
| 嵌套数据 | 对象任意嵌套 | 载入时展开成点路径列：`{properties: {name}}` → `properties.name`，标量数组 → `x.0`、`x.1` |
| 远程数据 `data: {type: 'fetch'}` | 库内请求 | 不做：数据由宿主加载（终端程序的 IO 应在后台线程） |
| `Math.random()` | 随机 | 固定 0.5，保证同一 spec 渲染结果可重复 |
| 终端专有选项 | — | `terminal` 命名空间：`terminal.resolution`（`braille`/`halfblock`/`quadrant`/`sextant`/`eighths`/`cell`）、`terminal.sample: false`（关闭自动降采样）、`terminal.padding`（格，数字或 `[上, 右, 下, 左]`）、`terminal.bandStep`（每个类别最多占几格；排行榜一行一项用 1，默认铺满） |

## 默认值

| 方面 | G2 | termchart | 原因 |
|---|---|---|---|
| 位置比例尺 `nice` | `false` | `true`（显式 domain 时为 false） | 终端分辨率粗，最高的柱子贴边时没有刻度可读 |
| 刻度数 | 固定 `tickCount: 5` | 按可用格数（纵向约每 3 行、横向按标签宽度）；显式 `tickCount` 优先 | 不同终端尺寸差别很大 |
| 刻度标签 | `String(prettyNumber(d))` | 相同（不加千分位）；超过 7 位的大数用 SI 前缀 | 省横向空间 |
| 坐标轴标签重叠 | 旋转 / 省略 / 隐藏 | 不旋转（终端无法旋转文字）：按步长隐藏、截断 | |
| 图元裁剪 | 默认不裁剪 | 子像素图形裁剪到绘图区（`clip: false` 关闭），文字不裁剪 | 避免压住坐标轴标签 |
| 分类颜色 | 每次按出现顺序 | `Chart` 跨数据更新记住颜色分配（`set_stable_colors(false)` 关闭） | 实时数据排名变化时颜色不跳 |
| px 单位 | 像素 | 换算成格：横向约 8px 一格、纵向约 16px 一行；点半径按 8px 一格（interval 的 `size`、`maxWidth` / `minWidth` / `minHeight` 同样换算） | |
| 带比例尺（柱、热力格） | 连续像素位置 | 每根柱同宽（整数格）、起点在整格；步长不是整数时相邻间距相差一格。有内边距且步长 ≥ 2 格时至少留一格空隙。只有设置 `terminal.bandStep` 或浪费很少（一般 ≤ 1/10，步长很小时 ≤ 1/4）时才把绘图区收缩成整数步长 × 类别数。无内边距、步长不是整数的带（热力格）按边取整，相邻带不留缝 | 半格的柱宽、半格的空隙在字符网格上画不出来；宽度不一致比间距不一致显眼 |
| 分组柱（dodgeX） | 子柱按比例铺满组宽 | 子柱同宽（整数格）、整组在带内居中 | 同上 |
| 点（point） | 任意半径的符号 | 半径不足约一格时画字形，按半径分三档（`·` / `•` / `●`，空心 `◦` / `○`，方块 `▪` / `■`）；更大时按形状画：`line` / `tick` / `hyphen` / `plus` 用制表符（`│` `─` `┼`），多边形符号（square、diamond、triangle…）用子像素多边形，圆用子像素椭圆。恰好在 y 最小值 / x 最大值上的点画在绘图区最后一行 / 列 | 一格里放不下小圆；子像素细线画的竖线读不出来 |
| 数据标签位置 | `top` / `left` / `right` 锚在图元边界内侧，靠 textAlign / textBaseline 调整 | 默认放在图元外侧、隔一格（top 在上一行，left / right 在左右）；显式写了与默认不同的 textAlign 时按 G2 以图元该侧的边为锚点对齐；`x` / `y`（px 或百分比）相对包围盒左上角。`\n` 拆成多行。超出视图的标签收进来：纵向同一图元的标签整体平移，横向超出不多时平移、超出很多时截断（`…`）。压在实心色块上的标签用色块颜色作底、对比色写字 | 一行文字占一整行，放在图元内侧会盖住柱顶；画布外的文字在终端里直接丢失 |
| 图层覆盖 | 后画的盖住先画的 | 同上，但后画的细线（盲文分辨率）不覆盖已有字形（点、符号、文字）所在的格 | 一个盲文格只有几个点，盖住 `●` 等于把点删掉 |
| 颜色透明度 | alpha | 已知背景色时与背景混合；背景透明时 <0.5 用弱化属性 | 终端没有 alpha |

## 不支持 / 降级

- 动画片质感的动画（逐帧精细补间、缓动堆叠）；支持终端可表达的 enter（growIn / pathIn / waveIn / fadeIn / zoomIn）与数据更新 morph、keyframe 过渡。
- 3D（`cartesian3D`、z 通道、`@antv/g-plugin-3d`）。
- HTML 渲染：`labelRender`、`tooltip.render`、`style.render`、自定义 shape 的绘制函数（转换时标为 `__unsupported_fn`，渲染时跳过）。
- 渐变、图案（pattern）填充；`image` mark 不下载图片，显示占位。
- 依赖完整 JS 运行时的回调：多语句函数、`reduce` / `map` 等数组方法、闭包变量（例如 `channel.y[i]`、外部常量表）。

## 官方示例覆盖

用 `tools/g2-examples` 转换 G2 仓库 `site/examples` 的 429 个示例，再用 `examples/gallery.rs` 在 100×30 画布上渲染（2026-11-22）：

| 结果 | 数量 | 说明 |
|---|---|---|
| 提取成功 | 399 / 429 | 未提取的 30 个：3D / 渲染器示例、依赖扩展包的 sunburst、调用 G2 内部 API 的示例 |
| 渲染出图元 | 377 | |
| 只有组件、没有图元 | 10 | 例如单独的坐标轴、图例示例，属于正常结果 |
| 不支持 | 12 | AVA 智能扩展（auto / insight）10 个；hexjson 六边形网格 1 个；依赖无法执行的 JS 回调 1 个 |
| 崩溃 | 0 | |

全部 mark 均已实现（含层级、关系、地理、仪表、水波、词云、蜂群、小提琴、热力、单元图）；组合含 timingKeyframe、facetCircle、geoView、geoPath。
