# termchart

按 AntV G2 v5 图形语法实现的终端图表库。spec 写法与 G2 兼容（G2 官网示例的 JSON 大多能直接渲染），输出字符格画布，适合任何终端程序；自带 termframe 适配器。

设计见仓库 `docs/termchart-design.md`，调研见 `docs/termchart-research.md`，与 G2 的差异见 [`docs/g2-differences.md`](docs/g2-differences.md)，常见场景的完整做法见 [`docs/recipes.md`](docs/recipes.md)。

## 快速上手

```rust
use termchart::{Chart, ChartState};

let mut chart = Chart::from_json(r#"{
  "type": "interval",
  "data": [{"genre": "Sports", "sold": 275}, {"genre": "Strategy", "sold": 115}, {"genre": "Action", "sold": 120}],
  "encode": {"x": "genre", "y": "sold", "color": "genre"},
  "title": "Game sales"
}"#)?;
let raster = chart.render(60, 14, &ChartState::default(), std::time::Instant::now());
print!("{}", raster.to_ansi(termchart::color::ColorDepth::TrueColor));
```

```text
Game sales
               ■ Sports  ■ Strategy  ■ Action
sold
300 ┤┄┄▃▃▃▃▃▃▃▃▃▃▃▃▃▃▃┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄
    │  ███████████████
    │  ███████████████
    │  ███████████████
    │  ███████████████  ▁▁▁▁▁▁▁▁▁▁▁▁▁▁▁  ▂▂▂▂▂▂▂▂▂▂▂▂▂▂▂
    │  ███████████████  ███████████████  ███████████████
    │  ███████████████  ███████████████  ███████████████
  0 ┤  ███████████████  ███████████████  ███████████████
    └─────────┬────────────────┬────────────────┬─────────
           Sports          Strategy          Action
                                                     genre
```

不用 JSON 时直接构造 spec 树：`Chart::new(opt!{"type" => "line", "encode" => opt!{"x" => "t", "y" => "v"}})`，数据用 `chart.set_data(Table)` / `chart.push_rows(...)`。闭包可以放进 spec（`Opt::Func`），此时 spec 不能序列化。

## 流程

```text
spec ──prepare（与尺寸无关，可在后台线程）──▶ Prepared ──layout（按尺寸）──▶ Plan ──render──▶ Raster（字符格 + 命中表）
```

- `Chart` 按 spec 版本、数据版本、尺寸、影响布局的交互状态缓存各阶段；只改悬停状态时只重跑 render。
- 交互状态 `ChartState` 归宿主所有：`chart.handle(&state, input)` 返回动作，宿主 `state.apply(action)` 后重绘（符合 uiloop "处理函数只改状态" 的规则）。
- 动画（G2 的全部类型：fadeIn / fadeOut、scaleIn / Out X / Y、growInX / Y、zoomIn / Out、pathIn、waveIn、morphing；`enterDelay` 等通道逐图元错开）由 `chart.next_frame(now)` 告诉宿主下一帧时间，交给 uiloop 的 `wake_at`。
- 图片（image mark）：`data:` URI 与 PNG 由库解码，远程 / 本地图片由宿主读取后 `chart.provide_image(src, bytes)`（`chart.image_sources()` 列出缺的）；字符格里按半块画，`adapter::ImageLayer` 在支持的终端用 kitty / iTerm2 / Sixel 画原图。

## 能力

| 类别 | 支持 |
|---|---|
| mark | interval line area point text lineX lineY rect range rangeX rangeY cell link vector polygon box boxplot image sunburst，3D 的 point3D line3D interval3D surface3D（层级、关系、地理、仪表等见 `docs/g2-differences.md` 的覆盖表） |
| 变换 | stackY normalizeY dodgeX groupX groupY group groupColor groupN binX bin sortX sortY sortColor sort filter select selectX selectY symmetryY diffY jitter jitterX jitterY sample flexX，以及 G2 的 maybe* 推断变换 |
| 数据变换 | filter slice sort sortBy pick rename fold map ema kde join venn regression；数据连接器 inline、column（`fetch` 由宿主负责） |
| 比例尺 | linear log pow sqrt time band point ordinal identity sequential quantize quantile threshold；Extended Wilkinson 刻度、日历时间刻度、d3-format / strftime |
| 坐标系 | cartesian transpose polar theta radial radar helix fisheye cartesian3D（相机、拖动旋转） |
| 填充 | 纯色、渐变（`l(…)` / `r(…)` / CSS gradient）、图案（g-pattern 的 dots / lines / squares 或 G 图形树）、`viewStyle` 区域样式、阴影与光晕（`shadowColor` / `filter: blur()`）、rough 手绘抖动 |
| 自定义图形 | G 图形树（spec 里的 JSON）或 Rust 注册闭包（`termchart::shape::register`）：shape mark `render`、图元形状 `<mark>.<shape>`、仪表盘指针 / 轴心、liquid 形状、slider 手柄、图例符号、框选手柄；比例尺组变换（`syncTicks`）与 `tickMethod` 也可以注册。`examples/custom_effects.rs` 重现 G2 示例里全部 JS 回调的效果 |
| 文字 | `fontSize` ≥ 24 放大两倍（块字体；终端支持时适配器用 kitty 文字尺寸协议或 DEC 双宽双高行画真正的大字）、旋转 ±90° 竖排 |
| 组合 | view spaceLayer spaceFlex facetRect repeatMatrix |
| 组件 | 坐标轴（标签自动隐藏/截断，`labelTransform: rotate(±90)` 竖排；断轴 `breaks`；独立 y 比例尺的副轴画在右侧）、分类与连续图例（上 / 下 / 左右竖排）、slider 与 scrollbar（一行的轨道，控制视口）、标题、数据标签（overlapHide / overlapDodgeY / exceedAdjust / overflowHide / contrastReverse）、tooltip + 十字线 |
| 交互 | tooltip、legendFilter、legendHighlight、elementHighlight(ByColor/ByX)、elementSelect(ByColor/ByX)、brushX/Y/XY Filter 与 Highlight、滚轮缩放、键盘导航 |
| 表达式 | 代替 JS 回调：`d.a.b`、`d.x[0]`、日期/数字/字符串方法、`Math.*`、三元、数组字面量 |

## 终端渲染

每个 mark 可以选子像素分辨率（`terminal.resolution`）：`braille`（2×4，折线、散点默认）、`halfblock`（1×2，面积）、`quadrant`、`sextant`、`eighths`（柱、条端部 1/8 格精度）、`cell`（热力格）。同一格多个图元按优先级（z 序、交互状态）决定颜色；需要两色的字形取占比最多的两种颜色。半透明图元与格子里已有的颜色（下层图元或主题背景）混合；背景未知时用弱化属性近似。宿主若知道终端背景色，设置主题 `background` 可得到准确的混合。

## 与 termframe 集成

开启 feature `termframe`：`termchart::adapter::draw(raster, &mut frame, x, y)` 把画布画进帧（之后可选
`ImageLayer::detect(&caps).draw(...)` 画图片、`TextLayer::detect(&caps).draw(...)` 画放大的文字）；`termchart::adapter::input(&event, x, y)` 把 crossterm 事件转成图表输入。完整示例：

```sh
cargo run -p termchart --features termframe --example iperf3_live -- --demo   # 多流实时折线
cargo run -p termchart --features termframe --example top_live -- --demo      # 实时 Top 20 柱状图
```

## 性能（release，160×48 画布，`cargo run --release -p termchart --example bench`）

| 场景 | p50 | p99 |
|---|---|---|
| 5 条线 × 60 秒窗口：追加一个区间 + 渲染 | 0.85ms | 1.2ms |
| 悬停移动（tooltip + 十字线，布局缓存命中） | 0.23ms | 0.45ms |
| Top 20：替换 300 行 + 汇总排序 + 渲染 | 0.97ms | 1.2ms |
| 100 万点折线：layout + render（自动 M4 降采样） | 19ms | 24ms |

上限固化在 `tests/perf_gates.rs`（`cargo test -p termchart --release --test perf_gates`）。

## 写 spec：指南、Schema 与检查

- 作图指南（写给 LLM agent，20 多个验证过的模式）：仓库 `docs/chart-authoring.md`。
- JSON Schema：[`schema/spec.schema.json`](schema/spec.schema.json)（draft 2020-12；`tests/schema.rs` 保证与注册表、`termchart::check` 的名字表一致，并校验文档与 G2 示例语料）。
- spec 错误带 JSON 路径、期望写法和"是不是 …"建议（`termchart::check`）。
- 检查 Markdown 里的 ```` ```chart ```` 块或 spec 文件：`cargo run -q -p termchart --example validate -- file.md --render`（JSON 语法 → prepare → Schema → 按 gsdv 预览尺寸渲染）。

## G2 官方示例验收

`examples/gallery.rs` 批量渲染 G2 官网示例转换出来的 JSON（转换工具见 `docs/g2-differences.md`），生成每个示例的文本快照与报告。

## 许可证

MIT OR Apache-2.0。部分算法移植自 AntV G2（MIT）与 malevich（MIT OR Apache-2.0），见各文件头部说明。
