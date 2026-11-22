# 与 G2 的差异

termchart 的 spec 字段、组合方式、变换、比例尺推断、坐标系变换顺序都按 G2 v5 源码移植（G2 MIT 许可）。下面列出有意的差异与终端限制。

## 写法

| 方面 | G2 | termchart |
|---|---|---|
| 回调函数 | JS 函数 | 表达式字符串或 `{"expr": "..."}`：`d.a.b`、`d.x[0]`、`d.date.getUTCMonth()`、`x.toFixed(2)`、`Math.*`、三元、`['a','b'][i]`；变量 `d`（数据行，标量数据时为值）、`i`（行号）、`value`（格式化时的值）。Rust 侧可以直接放闭包（`Opt::Func`） |
| spec 模式模板 `'{a.value > 10 ? 1 : 0}'` | `style` / `encode` / `labels`（及 `children`）下以 `{` 开头、`}` 结尾的字符串按 `@antv/expr` 求值，参数按位置叫 a、b、c… | 相同位置的字符串换成表达式：`a` → `d`（数据行）、`b` → `i`（行号）、`c.length` → 数据行数；其余语法按 termchart 表达式 |
| 返回对象的回调 | `(d) => ({...d, k: …})` | `{"__object": {"k": {"expr": "…"}}, "spread": true}`（转换工具自动生成），用于 `data.transform` 的 `map`、tooltip 的 `title` / `items` |
| 日期 | `Date` 对象 | JSON 没有 Date：ISO 8601 字符串列自动识别为时间 |
| 嵌套数据 | 对象任意嵌套 | 载入时展开成点路径列：`{properties: {name}}` → `properties.name`，标量数组 → `x.0`、`x.1` |
| 远程数据 `data: {type: 'fetch'}` | 库内请求 | 不做：数据由宿主加载（终端程序的 IO 应在后台线程） |
| `Math.random()` | 随机 | 固定 0.5，保证同一 spec 渲染结果可重复 |
| 终端专有选项 | — | `terminal` 命名空间：`terminal.resolution`（`braille`/`halfblock`/`quadrant`/`sextant`/`eighths`/`cell`）、`terminal.sample: false`（关闭自动降采样）、`terminal.padding`（格，数字或 `[上, 右, 下, 左]`）、`terminal.bandStep`（每个类别最多占几格；排行榜一行一项用 1，默认铺满）、`terminal.overflow: "squeeze"`（类别比格子多时按小数位置挤在一起，不滚动） |

## 默认值

| 方面 | G2 | termchart | 原因 |
|---|---|---|---|
| 位置比例尺 `nice` | `false` | 只对 y（数值轴）默认 `true`；x 连续轴（序号、时间）、对数轴、theta / radial 的角度、显式 `domain` 不取整；只给 `domainMin` 或 `domainMax` 时那一端保持原值、只取整另一端 | 终端分辨率粗，最高的柱子贴边时没有刻度可读；x 取整会在右侧留出大片空白，对数轴取整到 10 的幂会让数据只占一半高度，角度取整会让饼图合不拢 |
| 常量定义域（所有值相同） | 归一化到 0.5 | 相同：定义域两侧各扩一半（带 `zero` 的全零取 [0, 1]） | |
| 独立 y 比例尺（`scale.y.independent` / `scale.y.key`） | 各自一条坐标轴，默认都在左侧 | 各自一条坐标轴；没写 `position` 时第一条在左、其余在右，多条右侧轴并排；全部独立时第一个当主比例尺 | 左侧叠两条轴在终端里读不出属于谁 |
| mark 级 `axis` / `legend` | 写进该 mark 各通道比例尺的 guide，同 key 比例尺按 mark 顺序 deepMix | 相同（按通道合并，`false` / `null` 关闭、后面的对象重新打开）；只影响该 mark 自己有的通道 | |
| 分面（facetRect / repeatMatrix） | 每格一个视图，像素布局 | 整组先量出每格四边留白（坐标轴、行列标题），每列取左右最大、每行取上下最大，剩下的宽高按权重（`shareSize`）分给各格（取整余下的行列平分到网格两侧，整组居中），绘图区上下左右对齐；内部格子的坐标轴只留网格线；行标题横排在右侧（G2 竖排）；没有数据的格子不画坐标轴 | 竖排的字一行只有一个，长标题占满整列也读不完；逐格各留各的边会错位 |
| spaceLayer 子节点的 `x` / `y` / `width` / `height` | 像素 | 按父节点像素尺寸（`width` / `height`，默认 G2 画布 640×480）换算成比例 | 终端尺寸各不相同，按比例放比按每格像素数稳定 |
| slider / scrollbar | 带缩略图的拖动条 | 坐标轴下面一行（y 方向为右侧一列）的轨道，窗口用主题色加粗，slider 两端有手柄、窗口够宽时写两端的值；点击 / 拖动轨道平移窗口，在手柄附近只移动那一端，滚轮缩放。`values` / `ratio` / `value` 是初始视口，交互状态里的视口优先；离散比例尺取类别的连续子集 | 没有缩略图的空间 |
| 标题 `align` / `titleFill` / `subtitleFill` / `titleFontSize` | 对齐、颜色、字号 | 相同（`left` / `center` / `right`）；`titleFontSize` ≥ 24 时放大两倍（占两行，见下"字号"）；字体（`fontFamily`）由终端决定 | |
| 图例 `position: right / left` | 竖排图例 | 相同：每项一行，宽度取最长标签（最多三分之一宽），垂直居中 | |
| 分段颜色比例尺（quantize / quantile / threshold）的图例 | 连续色块图例 | 每段一项：`< a`、`a–b`、`≥ b` | 一行写得下，读数直接 |
| 带 / 序数比例尺里的时间值 | `String(date)` 之类 | 按类别之间的间隔和跨度选格式（`%Y`、`%Y-%m`、`%m-%d`、`%H:%M`…） | |
| 默认分箱数 | `min(200, thresholdScott)` | 同 G2（之前用 Sturges，箱数少 3–5 倍） | |
| binX 输出顺序 | 按数据里首次出现的分箱 | 按分箱从小到大 | 数据无序时直方图（带比例尺）不乱序 |
| sortX / sortY 的排序依据 | `by` 默认是通道自己 | `by`，其次 `channel`；都没有时，通道本身是数值 / 时间（星期几、小时）就按自身排（同 G2），是文字类别时按另一个位置通道（数值）排；聚合值相同的按类别自身的值排 | G2 示例对文字类别几乎总是想按数值排 |
| `labelFormatter`、`data.transform` 的 `map` 求值失败 | JS 运行时不会失败 | 标签退回默认格式；`map` 的某个字段整列求值失败时保留原列 | 转换工具没能还原的 JS（未知变量、外部函数）不该清空数据 |
| update 动画 | 默认缓动 `ease`，几何按像素插值，旧图元默认淡出 | 默认 `cubicInOut`（`animate.update.easing` 可改）；直角坐标在格空间插值（绘图区变化时不动的图元不晃）；跨行 / 跨列移动的条用半格分辨率画，位置连续滑动；类别轴标签跟着条移动；数值标签从旧值数到新值；消失的图元默认按 enter 的逆过程退场（条缩回、其余淡出；`animate.exit.type` 显式指定时按它）；动画中途来新数据时从当前画面继续 | 终端按格变化，缓出曲线会把位移挤在前几帧，看起来像跳；整格取整会让换位的条互相重叠、空出行 |
| `custom` 数据变换 | 执行回调 | 不执行（任意 JS），数据原样传递；位置通道引用的字段在数据里不存在、或 mark 是 polygon（顶点来自 voronoi / hexbin 等布局）时不画该 mark | 原样画出来是错误的图 |
| 刻度数 | 固定 `tickCount: 5` | 按可用格数（纵向约每 3 行、横向按标签宽度）；显式 `tickCount` 优先。比例尺的定点格式（`.0%`、`.1f`）显示不出的步长换成更少的刻度（2.5% 换成 5%） | 不同终端尺寸差别很大；`.0%` 下 2.5% 的步长显示成 3%、8% |
| 刻度标签 | `String(prettyNumber(d))` | 相同（不加千分位）；超过 7 位的大数用 SI 前缀 | 省横向空间 |
| 坐标轴标签重叠 | 旋转 / 省略 / 隐藏 | 不自动旋转：按步长隐藏、截断；显式 `labelTransform: rotate(±90)` 时竖排（见下"文字旋转"） | 竖排的标签一个字一行，自动旋转会把一半高度给标签 |
| 没有数据的比例尺的图例 | 画出定义域 [0, 1] 的图例 | 不画（显式 `domain` 除外） | 无意义 |
| slider 的自适应（`sliderFilter` adaptiveMode） | 只有 x slider 时按窗口过滤数据，y 重新取定义域 | 相同（y 没有显式定义域时，按窗口内的值重取） | |
| 数据标签的范围 | 画布内 | 直角坐标收进绘图区（左边不压 y 轴标签、上边不压标题图例、下边不压 x 轴；右侧可用到视图边），overlapDodgeY 推到 x 轴那一行时从下往上收；极坐标收进视图 | 终端里文字压住坐标轴标签就读不出来 |
| 图元裁剪 | 默认不裁剪 | 子像素图形裁剪到绘图区（`clip: false` 关闭），文字不裁剪 | 避免压住坐标轴标签 |
| 分类颜色 | 每次按出现顺序 | `Chart` 跨数据更新记住颜色分配（`set_stable_colors(false)` 关闭） | 实时数据排名变化时颜色不跳 |
| px 单位 | 像素 | 换算成格：横向约 8px 一格、纵向约 16px 一行；点半径按 8px 一格（interval 的 `size`、`maxWidth` / `minWidth` / `minHeight` 同样换算） | |
| 标签 / 文字的 px 偏移（`dx` / `dy`） | 像素 | 换算成格后与锚点一起四舍五入；锚点已经是整格（例如散点标签放在点的上一行）时，≥ 4px 的偏移至少挪一格，< 4px 当作微调忽略；偏移把标签挪到自己的点上时再沿偏移方向跨过那一格 | G2 常见的几 px 偏移换算后不到半格，四舍五入成 0 时标签压在自己的点上（point-range） |
| text mark 的 px（`style.x` / `y`、`dx` / `dy`、`wordWrapWidth`） | 像素 | 按 G2 画布尺寸（根节点 `width` / `height`，默认 640×480，与 spaceLayer 相同）折算成绘图区的比例 | 文字的绝对位置、段落宽度和图表大小绑定；固定 8px 一格时大终端上文字挤在左上角 |
| text mark 默认对齐 | `textAlign: start`、`textBaseline: middle` | 默认居中（`center`）；`wordWrap` 的段落按 G2 的 `start` 排 | 字符比像素粗，居中更不容易压住旁边的图元；段落的 `dx` 通常按左边写 |
| 文字 `wordWrap` / `connector` / `startMarker` / `background` | 按像素宽折行；引线、端点标记、圆角底框 | 按显示宽度折行（空格处、中文字之间可断，超长词硬断）；`connector` 从文字块边上连到数据点（盲文细线），`startMarker` / `endMarker` 是文字一端 / 数据点上的 `•`；`background` 把整个文字块铺成元素色底 | |
| 带比例尺（柱、热力格） | 连续像素位置 | 每根柱同宽（整数格）、起点在整格；步长不是整数时相邻间距相差一格。有内边距且步长 ≥ 2 格时至少留一格空隙。只有设置 `terminal.bandStep` 或浪费很少（一般 ≤ 1/10，步长很小时 ≤ 1/4）时才把绘图区收缩成整数步长 × 类别数；收缩空出的行列平分到图表两侧（整体居中，底部图例紧贴坐标轴），设置 `terminal.bandStep` 时贴着上边 / 左边。无内边距、步长不是整数的带（热力格）按边取整，相邻带不留缝 | 半格的柱宽、半格的空隙在字符网格上画不出来；宽度不一致比间距不一致显眼 |
| 类别比格子多（x / y 的带、点比例尺） | 按像素挤压，柱子变细 | 一格一类：只显示放得下的连续一段类别，自动加一条滚动条（竖向占右侧两列、横向占坐标轴下一行），交互状态的视口决定从哪一类开始；分面格子里不加滚动条，各格显示同样多的类别，坐标轴标题注明显示了哪几类（`variety 1–3/10 ↓`）。`terminal.overflow: "squeeze"` 恢复按小数位置挤压 | 一行放两类时只能画出一类（另一类被盖住、标签互相覆盖），读出来是错的 |
| 分组柱（dodgeX） | 子柱按比例铺满组宽 | 子柱同宽（整数格）、整组在带内居中 | 同上 |
| 点（point） | 任意半径的符号 | 半径不足约一格时画字形，按半径分三档（`·` / `•` / `●`，空心 `◦` / `○`，方块 `▪` / `■`）；更大时按形状画：`line` / `tick` / `hyphen` / `plus` 用制表符（`│` `─` `┼`），多边形符号（square、diamond、triangle…）用子像素多边形，圆用子像素椭圆。恰好在 y 最小值 / x 最大值上的点画在绘图区最后一行 / 列 | 一格里放不下小圆；子像素细线画的竖线读不出来 |
| 数据标签位置 | `top` / `left` / `right` 锚在图元边界内侧，靠 textAlign / textBaseline 调整 | 默认放在图元外侧、隔一格（top 在上一行，left / right 在左右）；显式写了与默认不同的 textAlign 时按 G2 以图元该侧的边为锚点对齐；`x` / `y`（px 或百分比）相对包围盒左上角。`\n` 拆成多行。超出视图的标签收进来：纵向同一图元的标签整体平移，横向超出不多时平移、超出很多时截断（`…`）。压在实心色块上的标签用色块颜色作底、对比色写字 | 一行文字占一整行，放在图元内侧会盖住柱顶；画布外的文字在终端里直接丢失 |
| 单点图元（散点、折线上的点）的标签 | `top` 以点的包围盒顶边为锚点 | 上方 / 下方的标签放在点所在行的上一行 / 下一行（按整行，不随点在格内的位置落到点那一行）；显式 `textAlign: start` / `end`，或没写对齐但有向右的 `dx`（G2 默认 start）时放在点旁边、与点同一行 | 标签在点那一行会把点盖掉 |
| 面积标签 `position: 'area'` | 面积最厚处的中线上，按切线旋转 | 同一位置，水平写；那里不到一行厚时不画（文字只会压住相邻系列）；每个系列只放一个 | 字只能正立或竖排（见下"文字旋转"），切线方向的小角度就近取水平 |
| 显式 `overlapHide` | 只比较标签之间 | 标签之间，另外压在折线、散点字形上的标签也隐藏（没有显式写时只比较标签之间） | 文字整格盖掉线和点 |
| 饼图 `position: 'spider'` | 左右两列 + hideAndDodgeY | 相同：两列在圆外两格处对齐，一列里放不下的标签从最上面开始隐藏，其余按行避让；引线从扇形外端经拐点直线连到文字行 | |
| 横条末端的标签挪进条内 | — | 写到条尾最后一个有墨的格（含 `▉` 之类的半格字形），后面不留残片 | |
| 图层覆盖 | 后画的盖住先画的 | 同上，但后画的细线（盲文分辨率）不覆盖已有字形（点、符号、文字）所在的格 | 一个盲文格只有几个点，盖住 `●` 等于把点删掉 |
| 线宽可变的线（`trail`） | 按 size 逐点变化线宽 | 同样逐点变化，画成沿法线偏移的填充多边形（px 先换算成格）；极坐标下按普通折线画 | |
| 箱线图 `violin` 形状 | 细箱 + 中位点叠在 density 上 | 相同：中线贯穿须线、q1..q3 约 1 格宽的窄条、中位数一个背景色点 | 整宽箱体会把一两格宽的小提琴完全盖住 |
| 颜色透明度 | alpha | 子像素画布合成时与格子里已经能看到的颜色混合（下层图元，或主题背景色）；同一 mark 内半透明图元互相叠加（over 运算）；什么都不知道时（`terminal` 主题、透明背景）前景用弱化属性（不透明度 < 0.8），作背景色时按半亮度近似 | 终端没有 alpha；一格只有前景、背景两种颜色 |
| 半透明填充下的线 | 线照常可见 | 半透明填充盖满一格、下面是图元的线或文字时保留下层字形并整体染色；下面是网格线（没有图元的线条字形）且背景未知时按盖在空白上画，网格线不透出来 | 不擦掉数据；背景未知时染色格只能用半亮度背景，和旁边用弱化前景的填充格亮度不同，填充会在网格行出条纹 |
| 填充 + 描边同一盲文格 | 两者叠加 | 盖满的格子里像素最多的填充色作背景、描边画成点；纯描边（密集折线）保持单色点阵 | 每格一个前景色 |
| 极坐标网格 | 每个刻度一圈、每个类别一条辐射线 | 由外向内画环，与上一个保留的环相距不到约两行（4 个视觉格）的跳过，最外圈总保留；辐射线在外圈上相隔不到 6 格时隔几条画一条，从相邻两条相距约两行的半径开始画 | 一行一圈的环、满格的辐射线在终端里是一片点阵，盖过数据 |
| 极坐标 interval 的分辨率 | 矢量扇形 | 默认 quadrant；多数图元在带方向上不到一格厚（细径向条，如 `size: 5`）时整个 mark 改用盲文画成线；扇形 / 径向条不到两个子像素宽的部分沿中线补一条填充色的线 | 按像素中心填充时细的部分只取到零星像素，碎成 `▗▖▘▝` |
| 极坐标带间距（padding） | 按比例的细缝 | 屏幕上不到一个子像素的缝：沿半径排列的带（radial）两侧有同色图元、加宽后仍够厚时加宽到一个子像素，否则合上；扇形之间的缝只合上 | 亚像素的缝取样后成了满环的小洞；扇形间的缝越往圆心越窄，加宽也只有外圈连续 |
| 扇形 `stroke` | 完整轮廓 | 只画两条径向边作分隔线；不满一圈（仪表）时起止边不画 | G2 的白色描边本意是"缝"，深色终端上一圈白边反而突兀 |
| 线的渐变 `style.gradient` | 连续渐变 | 逐段换色（`gradientColor`：start / end / between 在两点中间换色） | 一格一个前景色 |
| 缺失值连接 `style.connect` | 折线用 connectStroke / connectLineDash 连接；面积用 connectFill / connectFillOpacity 补一块 | 相同；渐变线同样连接；`connectLineDash` 画成按格隔一格的虚线（不按 px 复现划线长度） | |
| link 的 `lineWidth` | 像素线宽 | 每段沿与它垂直的方向多画几遍；比 1px 粗的线至少两个子像素宽 | 盲文一个子像素已是半格：按比例换算时 4px 的 K 线实体和 1px 的影线一样细 |
| rect 的 `style.stroke`（直方图的白色描边） | 描边 | 沿相邻方向（竖条的右边、横条的下边）收一个子像素当作缝；不足 3 个子像素宽的矩形不收 | 一格一个前景色，描边画不出来；白色描边本意是缝 |
| 没有 dodgeX 的分组子柱（多个 interval 各用常量 series） | series 带默认 0.1 内边距 | 整格对齐后子柱不足两格、而组内步长够两格时，子柱占满整个步长 | 整格对齐的内边距至少一格，2–3 格的步长里子柱只剩 1 格 |
| 渐变填充（`l(…)` / `r(…)` / CSS `linear-gradient` / `radial-gradient`，含 `scale.color.range` 与文字的 `fill`） | 按像素连续插值，坐标相对图元包围盒 | 同样按包围盒取色；半块分辨率逐子像素采样，其余分辨率每格取格中心一次（一格只有前景、背景两色，逐像素取色会被两色量化丢掉一部分，边缘出锯齿）；半透明渐变在背景未知时也按格采样；文字每个字按位置取色。G 旧格式 `r(x, y, r)` 与 G 一样忽略参数（圆心居中、半径到最远角），CSS 角度与 G 一样直接当 G 的角度 | 背景未知时一格里两种半透明颜色只能分别用"弱化前景"和"半亮度背景"近似，亮度不同会出横纹 |
| 图案填充（`style.fill: {image, repetition, transform}`；`image` 是 `@antv/g-pattern` 的 `dots` / `lines` / `squares` 配置，或 G 图形树） | 平铺图片 | 按像素（4px 的盲文子像素）取样图案单元，支持 `rotate(…)` 与 `repeat-x / -y / no-repeat`；整个 mark 改用盲文分辨率：盖满的格子用图案底色作背景、图案的点线画成前景点；比子像素还细的线、点至少一个子像素；背景未知时半透明底色直接压暗成不透明色 | 块字形一格只有一两个像素，画不出图案；同色的半透明底与不透明点在合成时会并成一种颜色 |
| 带宽权重（flexX、`scale.x.flex`） | 按权重的像素带宽 | 相同（`@antv/scale` 的 computeFlexBandState）；每条带的两条边各自取整到格（相邻带共用的边落在同一格），`paddingInner` > 0 时每两条带之间都留一格 | G2 的细缝取整后有的 0 格、有的 1 格，像分组 |
| rough 渲染器（G 插件）的 `fillStyle` / `roughness` | 手绘：抖动轮廓 + 阴影线 | `hachure` / `cross-hatch` / `zigzag` / `dots` / `dashed` / `zigzag-line` 画成 -41° 的盲文子像素纹理（线距按 rough.js 线宽 × 4，至少两个子像素）；`colorAttribute: 'fillStyle'` 时颜色通道映射出填充样式；按白色页面写的黑色线条退回主题文字色。线段（折线、描边）按 `roughness`（写了 `fillStyle` 时默认 1）沿法向抖动：每约 6 个子像素一个节点、偏移按端点取确定的噪声（每帧一样），填充的多边形 / 矩形外面补一圈抖动的轮廓 | 更密的线距在盲文里糊成实心；抖动幅度按子像素算（`roughness` × 0.6），再大就看不出原来的形状 |
| 图片（`image` mark） | 浏览器加载、绘制 | `data:` URI 由库解码；远程 URL / 本地文件由宿主读取后交给 `Chart::provide_image`（`Chart::image_sources` 列出缺的，库不做 IO）。PNG 由库解码（全部颜色类型、位深、Adam7、tRNS），按半块逐像素画（每个子像素取它覆盖区域的平均色）；画布同时记录放置，适配器 `ImageLayer` 按终端能力用 kitty（只传一次，之后只发放置）/ iTerm2 / Sixel（逐行条带，哪行重画哪行跟着重画）画原图。其他格式库不解码：iTerm2 直接显示，其余终端由宿主解码后 `provide_image_rgba`，否则占位 | |
| 3D（`cartesian3D`、point3D / line3D / interval3D / surface3D，G2 extension-3d） | WebGL + G 相机 | 相机按 spec 根节点记录的 G 相机调用（`camera.calls`：rotate / dolly / setPerspective / setOrthographic）重放，默认与 G 一样是正面正交；投影后的场景等比缩放、居中放进绘图区；画家算法（图元按到相机的距离从远到近、只画朝向相机的面），面按 Lambert 着色并描出比面暗的棱；立方体 / 圆柱 / 圆锥用面片（24 边形）画，球按屏幕上的圆做明暗；曲面按 jet 色带；三面远墙与地面画网格、外沿的棱写刻度；拖动绘图区旋转相机。interval3D 的 z 带宽用 z 比例尺（G2 源码误用 x 的带宽） | 终端没有抗锯齿和细腻的明暗：相邻的柱、同一根柱的两个面在格子里常常连成一片，描棱才分得开；光线比 G2 多一点向上分量，顶面和侧面亮度不同 |
| 动画类型与时序 | 每个图元的 Web Animations | 全部类型：fadeIn / fadeOut、scaleInX / Y、scaleOutX / Y（屏幕上以左边 / 底边为轴压扁）、growInX / Y（裁剪式展开：折线、面积在边上截断，形状用半平面裁剪）、zoomIn / zoomOut（点缩放半径）、pathIn（按长度）、waveIn（每个扇形从自己的起始角展开，非极坐标同 scaleInX）、morphing（点数不同的形状按周长重采样后插值）；`enterType` / `enterDelay` / `enterDuration` / `enterEasing`（update、exit 同理）通道与 stackEnter 变换逐图元错开；缓动支持 d3 与 G / CSS 的名字（含 bounce、elastic、cubic-bezier、steps）。默认 enter 效果按终端选择（柱从基线长出、线沿路径画出、饼扫开，G2 默认淡入） | 终端没有透明度：淡入淡出用"从背景色过渡到目标色"表示 |
| 视图区域样式（`viewStyle`、主题的 `view`） | view / plot / main / content 四层矩形 | 填充（颜色、渐变、透明度）画在视图最底层，描边（`*Radius` > 0 时圆角框线）最后画、只画在空格上；终端布局没有 G2 的 margin、inset 像素边，view 与 plot、main 与 content 重合；浅色填充上主题文字色对比不足的文字换成对比色 | 框线占整格，盖住标题就读不出来 |
| 不满一圈的极坐标（仪表盘、半圆） | 按整圆居中 | 弧与圆心的包围盒放大到填满绘图区并居中（整圆时与 G2 相同） | 270° 的仪表盘按整圆放会空出下面三分之一的行 |
| radial 的角度轴（y） | 圆弧轴，网格只覆盖轨道 | 刻度标签沿外圈（仪表盘的 0…total），不画网格（辐射线），不压住已有文字；极坐标的刻度与直角坐标同样经过 `tickFilter`（参数 `d, i, ticks`）、`labelFormatter`；坐标轴标题只画显式写出的（圆弧轴在圆下方居中，半径轴跟在最外圈刻度后面） | 穿过整个圆的辐射线会压住图形；字段名作标题在圆周旁没有对应的轴线 |
| 雷达坐标轴 | 每个维度一条轴，刻度标签全显示 | 每个维度一条轴；刻度标签与已有文字重叠时不画 | 格子少 |
| 自定义图形（G2 用 JS 回调、G API 命令式画的：`style.render`、`register('shape.*')`、仪表盘 `pointerShape` / `pinShape`、liquid `shape`、slider `handleIconShape`、图例 `itemMarker`、框选 `maskHandle*Render`） | 运行时执行回调 | 不执行 JS，同样的效果用 termchart 自己的机制组合（见 `crate::shape`）：spec 里直接写 **G 图形树** `{type, style, children}`（`g` / `rect` / `circle` / `ellipse` / `line` / `polyline` / `polygon` / `path` / `text` / `image`，px，相对挂载点，`transform` 支持 translate / rotate / scale），或者 Rust **注册闭包**（`termchart::shape::register(名字, |args| 图形树)`，参数是画布 px 的挂载点、图元顶点、坐标系中心、半径、角度、颜色、mark 的 style，同 G2 回调拿到的东西），spec 按名字引用：图元形状 `<mark>.<shape>`（`interval.petal`）、图例符号 `symbol.<名字>`、其余直接是名字。挂载点：shape mark 是 `style.x / y`（px 按 G2 画布比例换算到绘图区，与 text mark 相同）；仪表盘指针的树原点在圆心、x 轴沿指针；liquid 的树是单位半径（闭包按 `x = y = 0, r = 1` 调用）；slider 手柄、图例符号、框选手柄以它们的中心 / 所在边为原点；圆按视觉上的圆画。图例 `itemMarker` 还可以是符号名、一个字符、图片地址、按项求值的表达式；slider `handleIconShape` 可以是符号名（`handleIconFill` 着色） | 图形落在子像素画布上：不到 2×2 格的填充图形（手柄、符号）只画填充，描边会把填充整个盖住 |
| 比例尺组变换 `scale.y.groupTransform` | 回调同步多条轴的定义域 | 内置 `syncTicks`（G2 示例 `syncTicksOfDomainsFromZero`：各自取整后按 10 的幂归一、放大到同一个归一上限，多条 y 轴刻度对齐），Rust 可以 `scale::register_group_transform` 注册别的 | |
| 断轴 `axis.y.breaks` / `scale.y.breaks` | 波浪形断开带 | 移植 @antv/scale 的 `transformDomain`：d3 刻度并入断点、去掉断开区间里的刻度，断开区间收拢成 `gap`（默认 3%）放进轴的 20%–80%（`compress` 取中点 / 起点 / 终点），节点之间分段线性；断开处在绘图区画一行 `≈`（主题背景色作底，柱子在那里断开） | 波浪线画不出来，`≈` 就是断开的记号 |
| `tickMethod` | 回调返回刻度数组 | 内置名字（`linear`、`d3-ticks`、`pretty`、`d3-log`…）、Rust 注册的名字（`scale::register_tick_method`）、数组字面量表达式 `[0, 50, 100]`、或按下标求值的表达式（变量 `start` / `end` / `count` / `i`）；写在坐标轴上与写在比例尺上相同 | 数组回调写成逐项公式 |
| 坐标轴 `lineStroke` / `titleFill`、图例 `itemLabelText` | 颜色、回调 | 相同；颜色与 `labelFill` 一样做对比度检查；`itemLabelText` 是常量或表达式（`d.label` / `d.value`、`i`） | |
| `scale.color.interpolate` | d3 插值函数 | `rgb`（默认）、`lab`、`hcl`、`hcl-long`、`hsl`、`hsl-long`、`cubehelix`、`cubehelix-long`（也认 `interpolateHcl` 这类名字），按 d3-color 的公式在对应色彩空间插值 | |
| 分面子视图的 `viewStyle` | 每格一个视图 | 分面里 mark 上的 `viewStyle` 作用于它所在的每一格（框线、填充） | |
| 字号（`fontSize`、`titleFontSize`） | 像素字号 | ≥ 24px 的文字放大两倍（一个窄字符占 2 列 × 2 行）：标题、text mark（统计卡片、饼图中心的数字）；仪表盘 / 水波图中心的数值（G2 默认 20px）放得下时也放大。字符格里画可移植的替代：ASCII 用 3×5 像素的块字体（六分块，小写按大写画），中文等写在第一行；`Raster::scaled_text` 记录每一段，适配器 `TextLayer` 在支持的终端上画真正的大字：kitty 文字尺寸协议（OSC 66，`termframe::Capabilities::text_sizing` 用光标位置查询检测）可以只占一段，DEC 双宽双高行（`ESC # 3` / `ESC # 4`，按环境变量推断）作用于整行，只在图表占满整行、那两行只有这段字时用。放不下（超出视图或宽度）时按一行写；其他字号按正文画 | 字号只有一倍、两倍两档：其余倍数既没有协议支持（DEC 只有两倍），块字体也只有一种大小 |
| 文字旋转（text 的 `transform: rotate(…)` / `rotate`、坐标轴 `labelTransform` / `titleTransform`、图形树里的文字） | 任意角度 | 就近取 0 / 90 / 180 / 270：±90° 竖排（每个字正立，按阅读顺序从上往下一行一个；-90° 时锚点在末端），180° 与其他角度按水平写。竖排的坐标轴标签：下方的轴占最长标签字数那么多行（最多视图高度的三分之一），左边的轴占一列；竖排的 y 轴标题放在视图最左一列、对着绘图区居中 | 终端的字形不能转：正立竖排是唯一能读的"旋转"；倒序排（真正的 -90°）读不出来 |
| 阴影（`shadowColor` / `shadowBlur` / `shadowOffsetX` / `shadowOffsetY`） | 像素级模糊阴影 | 画完 mark 之后，按它占的格（命中表）把阴影投到偏移后的格上（px 换算成格），模糊半径内的格按距离渐淡（晕的强度约为实影的一半）；只改本体以外、不是整格色块的格的背景色（与阴影色混合）。图形树里的图形按子像素画一个偏移的半透明副本。不知道终端底色（主题没有 `background`）时只画有颜色、不太浅的阴影（发光效果）：按白色页面写的灰黑色阴影在深色底上看不见、在浅色底上按深色底算出的颜色又是一块黑 | 一格只有一个背景色：阴影最细到一格，模糊只有几档 |
| 模糊（`filter: blur(Npx)`） | 高斯模糊 | 图形本身不变，用本体自己的颜色向四周晕开（光晕） | 字形没法模糊；晕开是唯一能看出"软"的办法 |

## 终端做不到的部分

只列终端在物理上做不到的事（其余 G2 能力都已实现）：

- **HTML / CSS 渲染**（`labelRender`、`tooltip.render`、axis `labelRender`、label `render`、`style.render` 返回的 HTML）：终端只有等宽字符格，不能排版 HTML、CSS 字体与像素定位。转换工具把模板里看得见的文字取出来，换成 `labelFormatter` / `text` 表达式（原回调留在 `__html`）；tooltip 的 HTML 渲染用默认 tooltip。
- **网页控件**：示例里用 DOM 按钮、HTML 图例驱动的交互（例如 3D 相机动画的"重置相机"按钮）不属于图表，宿主可以用 `ChartState` / `Action` 做同样的事。

终端能做、但只能做到格子精度的（已实现，做法见上表）：字号只有一倍 / 两倍两档（kitty 文字尺寸协议、DEC 双宽双高行，否则块字体）；文字只能正立或竖排；阴影、模糊、透明度按格混合背景色；字体（`fontFamily`）由终端决定。

JS 回调不是终端的限制：库不内嵌 JS 引擎，G2 示例里命令式画图的回调（`style.render`、`pointerShape`、`handleIconShape`、`itemMarker`、`maskHandle*Render`、liquid `shape`、`groupTransform`）都能用上表的自定义图形、注册闭包与组件选项重现，见 `examples/custom_effects.rs`（逐个对应这 10 处回调，另外还有 `register('shape.interval.petal')`、2.5D 柱、`symbol.customSquare`）。转换工具仍把这些回调留成 `__unsupported_fn`（渲染时按默认样子画），同样的效果在 spec 里改写成图形树或注册名字即可。

## 官方示例覆盖

用 `tools/g2-examples` 转换 G2 仓库 `site/examples` 的 429 个示例（3D、sunburst、rough、渲染器示例也能提取），再用 `examples/gallery.rs` 在 100×30 画布上渲染（2026-11-22，图片由 `TERMCHART_IMAGE_CACHE` 提供）：

| 结果 | 数量 | 说明 |
|---|---|---|
| 提取成功 | 429 / 429 | |
| 渲染出图元 | 423 | 含 15 个 3D 示例、6 个 sunburst、4 个 rough、AVA 的 auto / insight 10 个（转换工具用真正的扩展展开成具体的 mark）、hexjson（用户注册的数据变换在转换时执行） |
| 只有组件、没有图元 | 6 | 例如单独的坐标轴、图例示例，属于正常结果 |
| spec 检查拒绝 | 0 | |
| 崩溃 | 0 | |
| 含 `__unsupported_fn` | 9 个文件 / 10 处 | 运行时 G API 命令式画图的回调：spec 里按默认样子画，同样的效果由 `examples/custom_effects.rs` 用注册闭包 / 图形树重现（见上） |

全部 mark 均已实现（含层级、关系、地理、仪表、水波、词云、蜂群、小提琴、热力、单元图、sunburst、3D）；组合含 timingKeyframe、facetCircle、geoView、geoPath。
