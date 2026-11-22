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
| px 单位 | 像素 | 换算成格：横向约 8px 一格、纵向约 16px 一行；点半径按 8px 一格 | |
| 颜色透明度 | alpha | 子像素画布合成时与格子里已经能看到的颜色混合（下层图元，或主题背景色）；同一 mark 内半透明图元互相叠加（over 运算）；什么都不知道时（`terminal` 主题、透明背景）前景用弱化属性（不透明度 < 0.8），作背景色时按半亮度近似 | 终端没有 alpha；一格只有前景、背景两种颜色 |
| 半透明填充下的线 | 线照常可见 | 半透明填充盖满一格、下面是线或文字时保留下层字形并整体染色 | 不擦掉下层 |
| 填充 + 描边同一盲文格 | 两者叠加 | 盖满的格子里像素最多的填充色作背景、描边画成点；纯描边（密集折线）保持单色点阵 | 每格一个前景色 |
| 极坐标网格 | 每个刻度一圈、每个类别一条辐射线 | 辐射线从相邻间距约两格处开始、过密时隔几条画一条；与上一圈相距不到一行的环跳过 | 否则圆心附近挤成一团点阵 |
| 扇形 `stroke` | 完整轮廓 | 只画两条径向边作分隔线；不满一圈（仪表）时起止边不画 | G2 的白色描边本意是"缝"，深色终端上一圈白边反而突兀 |
| 线的渐变 `style.gradient` | 连续渐变 | 逐段换色（`gradientColor`：start / end / between 在两点中间换色） | 一格一个前景色 |
| 渐变填充字符串 | 线性 / 径向渐变 | 取最后一个色标作纯色 | 一格画不出渐变 |
| 雷达坐标轴 | 每个维度一条轴，刻度标签全显示 | 每个维度一条轴；刻度标签与已有文字重叠时不画 | 格子少 |

## 不支持 / 降级

- 动画片质感的动画（逐帧精细补间、缓动堆叠）；支持终端可表达的 enter（growIn / pathIn / waveIn / fadeIn / zoomIn）与数据更新 morph、keyframe 过渡。
- 3D（`cartesian3D`、z 通道、`@antv/g-plugin-3d`）。
- HTML 渲染：`labelRender`、`tooltip.render`、`style.render`、自定义 shape 的绘制函数（转换时标为 `__unsupported_fn`，渲染时跳过）。
- 渐变（降级为纯色，见上表）、图案（pattern）填充（无法解析的填充用编码颜色或主题色，不会退到描边色）；`image` mark 不下载图片，显示占位。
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
