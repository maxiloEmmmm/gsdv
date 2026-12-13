# eguichart

egui 图表：[termchart](../termchart) 的像素后端，按 AntV G2 v5 的语义与默认外观绘制。
spec 与 termchart 相同（G2 兼容 JSON 或 `opt!`），数据变换、比例尺、坐标系、mark 几何、视觉映射、
交互状态都来自 termchart 的共享核心；这里负责 G2 的像素布局（`computeLayout` / `placeComponents`
移植）、组件与图元绘制（egui `Shape` / `Mesh`，抗锯齿、真实 alpha、渐变）、动画与交互。
设计见 [`docs/eguichart-design.md`](../../docs/eguichart-design.md)。

```rust,no_run
# fn demo(ui: &mut egui::Ui, state: &mut eguichart::ChartState) {
let mut chart = eguichart::Chart::from_json(r#"{
  "type": "interval",
  "data": [{"genre": "Sports", "sold": 275}, {"genre": "Strategy", "sold": 115}],
  "encode": {"x": "genre", "y": "sold", "color": "genre"}
}"#).unwrap();
let r = chart.show(ui, egui::vec2(640.0, 480.0), state);
for a in r.actions {
    state.apply(a); // 宿主里应作为事件投递（gsdv：AppEvent）
}
// r.next_frame：动画的下一帧时间，交给 request_repaint_after。
# }
```

- 库不修改状态：`show` 返回动作，宿主应用。后台线程可以先 `core_mut().prepare()`，再用
  `Chart::from_core` 包进 UI 线程（gsdv 的 Markdown 预览就是这样）。
- 布局与细分可以放到后台（场景）：`Chart::show_scene` 只画已有场景（`Arc` 克隆 + `painter.add`）；场景过期时，估计耗时在
  同步预算内（默认 800 µs）的小图同帧构建，大图给出 `ChartResponse::build`（`SceneJob`），宿主 `begin_build` 后在后台
  `SceneJob::try_build(&ctx)`，结果经事件交回 `accept_scene`（O(1)，过期代数丢弃）。数据在后台 prepare 的宿主用
  `Chart::scene_params` + `SceneParams::job(prepared)` 在同一个后台任务里接着构建。图元词汇是 `scene::Sink`：`TessSink`
  （CPU 细分）与 `SceneSink`（记录成 `SceneIr`，GPU 后端消费）。构建失败退避重试，3 次后 GPU 退回 CPU、CPU 画错误。
- feature `gpu`：`gpu::ChartGpu`（= 共用的 `vizgpu::VizGpu` + 图表自己的缓存；pipeline、实例格式、颜料表、交互状态格式、
  动画插值、层缓存预算都在 `crates/vizgpu`，见 `docs/vizgpu-design.md`；`from_render_state` 与 egui-wgpu 共用，或 `headless()`）。
  `Chart::set_gpu(Some(gpu))` 后场景在后台编译成常驻 GPU buffer：点 / 线段 / 圆角矩形 / 扇形 / trail 的 SDF、三角化网格、
  字形；渐变、图案、阴影、透明组、密度与 heatmap 像素场、全部 G2 动画类型（计算着色器插值）、交互状态（高亮、选中、
  图例过滤、框选、缩放不重建场景）都在 GPU 上。UI 线程每帧只录命令，与数据量无关。没有 `ChartGpu`、adapter 能力不够或
  场景超过设备上限时走 CPU 路径（CPU 路径不画阴影，图案等只有 GPU 能画的颜料画代表色）。机制、取舍与当前数字见
  [`docs/eguichart-gpu-design.md`](../../docs/eguichart-gpu-design.md) §2.6。
- 悬停 / 点击拾取：图元超过 2000 时布局结束顺带建空间索引（`index::SpatialIndex`，后台），结果与线性扫描相同；粗线按画出来的
  宽度命中。框选高亮是区域（`ChartState::active_region`，绘制时按外框中心判断），不查索引。
- 调试：`EGUICHART_ANIM_SLOW=<倍数>` 放慢动画（截图看中间帧）。
- 布局按（prepare 结果、尺寸、影响布局的状态）缓存，网格按（布局、样式状态、原点）缓存；
  egui 一帧多次调用 `show` 不会重建。悬停只重画 tooltip 浮层。
- slider 手柄文字：`labelFormatter`（d3-format 串或表达式）优先；否则数值按刻度间隔取精度（d3 `precisionFixed`，
  多一位、去掉末尾的 0：`48539.82176108565` → `48540`），时间显示 `YYYY/M/D`。G2 本身显示 `String(value)`。
- 滚轮缩放（`sliderWheel` / `zoom` 交互）只在图表有焦点或按住 Ctrl / ⌘ 时生效，其余滚轮留给外层滚动区。
- 焦点（键盘模式）只经右上角的 `keys` 徽标取得 / 让出（egui-kit `helper::keys_badge`，与 eguidiagram 共用）：
  点 / 拖图表只交互，不改焦点，键盘留给宿主原来的输入目标。键盘模式里方向键移动 tooltip、Enter 选中、`+` / `-`
  缩放，Esc 清掉焦点、选中与视口并退出（按键被吃掉，宿主看不到）。

## 性能

`cargo run --release -p eguichart --example bench`：960×540 逻辑像素，一次迭代 = 数据更新 → layout →
画到 egui `Shape` → egui 细分（`Context::tessellate`，上传 GPU 前的最后一步）。
Intel i7-1068NG7（4 核，测量时机器负载约 5，数字偏保守）：

| 场景 | p50 | p99 |
|---|---:|---:|
| 100 万点折线 layout + 画 + 细分（M4 降采样后 2064 点） | 19–29 ms | 25–38 ms |
| 10 万点面积 layout + 画 + 细分（上下边 M4 后约 3400 点，竖条三角化） | 5.7–6.6 ms | 6–7.6 ms |
| Top 20 替换（约 300 行，groupX + sortX + 标签）+ 整帧 | 0.9–2.0 ms | 4–6.5 ms |
| 流式追加（iperf3 5 系列，60 s 窗口）+ 整帧 | 1.0–2.6 ms | 3.7–5.9 ms |
| 悬停：命中 + tooltip + 整帧细分 | 65–280 µs | 1.6–3.6 ms |

GPU 路径（Intel Iris Plus / Metal，960×540，ppp 2）：任意数据量的静止帧 UI 线程 p50 约 2～3 µs；100 万点散点悬停 p50 约 50 µs；
1000 万点散点（密度）/ 折线 / 面积的后台构建 0.97 / 0.20 / 0.27 s，密度 pass 15～21 ms。完整的数字表与关卡见设计文档 §2.6.11。

```sh
cargo test -p eguichart --release --test perf_gates --test scene_perf_gates          # CPU 路径与后台构建
cargo test -p eguichart --release --features gpu --test gpu_perf_gates --test anim_perf_gates --test interact_perf_gates -- --nocapture
cargo test -p eguichart --features gpu,offscreen --test gpu_parity --test animate --test interact   # GPU 对 CPU 的图像对照
```

CPU 关卡（上限与实测的余量见 `tests/perf_gates.rs` 开头）：100 万点折线 < 75 ms、10 万点面积 < 20 ms（且点数与宽度成正比）、
Top 20 < 12 ms、流式追加 < 12 ms、悬停 p99 < 1.5 ms；100 万点散点 layout < 300 ms 且走列式、30 万格热力图 layout < 400 ms、
20 万点散点悬停拾取 p99 < 25 µs；`scene_perf_gates`（单独的进程）后台构建时 UI 线程各帧 p99 < 200 µs。

多边形用 earcut 三角化（凸多边形直接扇形）；256 点以上的 x 单调多边形（面积）按竖条切成梯形（O(n)）；面积在像素后端按
像素列对上下两条边做 M4 降采样（与折线一致）。

## 验收

两套画廊，都通过本库自己的 API 渲染（不执行 JS）。语料不进 git：spec、G2 快照与图片缓存由
`crates/termchart/tools/g2-examples/regen.sh` 生成到 `~/.cache/gsdv-work/g2`（固定的 G2 commit 与输出路径见那里的 README）：

```sh
crates/termchart/tools/g2-examples/regen.sh   # 已有缓存时什么都不做
cd crates/eguichart
# G2 官网示例（429 个，termchart/tools/g2-examples 转换）→ PNG + report.md + index.html
TERMCHART_IMAGE_CACHE=~/.cache/gsdv-work/g2/images cargo run --release --features offscreen \
  --example gallery -- ~/.cache/gsdv-work/g2/harness/resolved ~/.cache/gsdv-work/g2/out/eg-site
# G2 集成测试快照（tools/g2-tests/extract.mjs 提取 spec）：左 G2（resvg 渲染 SVG）、中 egui、右叠加
cargo run --release --features offscreen --example compare -- --backend cpu \
  ~/.cache/gsdv-work/g2/g2-tests/resolved ~/.cache/gsdv-work/g2/g2/__tests__/integration/snapshots/static \
  ~/.cache/gsdv-work/g2/out/eg-cmp
```

官网示例：429 个全部渲染，0 错误 0 崩溃；报告里 5 个 `components`（没有图元、画面上有东西）是单独的坐标轴 / 图例组件示例与
`mouse-heatmap`（`data: []` 由浏览器鼠标事件填入，静态时只有视图底色），与 G2 相同，见 termchart `docs/g2-differences.md`；
真正的空图 0 个。

快照对照有两个分数：**严格分** = 逐像素灰度差 / 墨迹量；**容差分** = 2px 邻域内找不到对应墨迹的比例
（不计 1～2px 位移与抗锯齿差异，只反映结构差异，报告按它排序）。两者都是越小越好，0.5 / 1.0 = 完全不同。
G2 快照用 node-canvas 的字体度量生成，文字宽度与系统 Arial 不同，所以严格分对细线图（折线、散点）偏高。


当前分数（`compare -- --backend cpu|gpu`，GPU 后端需要 `--features offscreen,gpu`，走和应用相同的 egui-wgpu 路径、headless
渲染后读回；350 张能渲染的快照，另有 2 张没有 spec）：

```text
cpu all: rendered 350 | tolerant mean 0.051 median 0.025 p90 0.128 | <0.1 297 0.1-0.2 40 0.2-0.3 9 0.3-0.5 4 >=0.5 0 | strict mean 0.298 median 0.194 p90 0.738
gpu all: rendered 350 | tolerant mean 0.050 median 0.025 p90 0.126 | <0.1 297 0.1-0.2 42 0.2-0.3 7 0.3-0.5 4 >=0.5 0 | strict mean 0.296 median 0.190 p90 0.744
```

不计有意偏差（`compare` 报告的"有意偏差"列 `DEVIATIONS`：时区、node-canvas 字体、坐标轴标题取第一个有字段的 mark；346 张）：
CPU 0.047 / 0.025 / 0.121 / 严格 0.291，GPU 0.046 / 0.024 / 0.120 / 0.289。各轮的修正与分数变化见 git 历史。

最差的剩余类别（前四个是有意偏差）：
- `mockLineSmallInterval`（0.497）：G2 测试在 `TZ=Asia/Shanghai` 下跑，`new Date('2023-06-28 03:30:33.900123')` 按本地时间解析，
  比 termchart 的"本地 = UTC"（渲染可重复）早 8 小时，3 ms 宽的定义域里一根柱都不在。把定义域平移 8 小时后 0.006，
  亚毫秒时间比例尺本身没问题。不改：结果不应依赖运行机器的时区。
- `paragraphTextVis`（0.377）与其他文字段落：G2 快照里 node-canvas 没有所写字体时退回衬线字体、行距 1.8 倍字号（见上），
  按浏览器的量法不改。
- `incomeLinkAnnotation`（0.364）、`browserImageTrending`（0.306）：坐标轴标题取第一个有字段的 mark（G2 只看第一个 mark，
  常量参考线在前时没有标题），后者的快照环境还不加载图片；读起来有标题更清楚，不改（termchart `docs/g2-differences.md`）。
- `flareTreeCustom`（0.284）：带标签的树按标签留白、G2 靠用户的 margin；`labelExceedAdjustBoundsMain`（0.109，以前 0.272）：日期字符串
  在这里是时间轴（G2 是分类轴，`tickFilter` 按序号取首尾），面积的 CSS 渐变（透明白色到蓝）按 canvas 的未预乘插值，不再发灰。
- `nbaLineRadar` / `cars3LineRadar`（0.258 / 0.168）：雷达轴按维度角度画，半径仍比 G2 小约 20%。
- `weatherLineMultiSlider`（0.253）：G2 每个独立 y 比例尺一个 slider（三个），这里一个视图一个；`titanicPointPackNested`
  （0.237）：嵌套分面的 `shareSize`（按数量分宽高）只在最外层生效；`aaplLineScrollbar*` / `aaplLineSlider*`：窗口内定义域按
  数据重算（G2 sliderFilter）的细小偏移。
- 图例长度里 G2 测试环境量文字比画出来宽约 0.5px / 字（`countriesBubbleLegendSize` 的大小图例因此偏左 16px，按浏览器的量法不改）；
  `acmeCropIncomeIntervalConnector` 的 connector 标签按两端点的中点放，G2 放在括号顶上。

## 深色主题

宿主背景是深色时（gsdv 暗色模式注入 `theme: {type: "gsdv", background}`），自动换成 G2 深色 token；
`cargo run --release -p eguichart --features offscreen --example theme_modes -- /tmp/eg-theme` 把折线、面积、
带标签的柱、带图例的环图画在浅色与深色底上。坐标轴 / 图例文字与背景的 WCAG 对比度在两种模式下都 ≥ 3
（`theme::tests`）。元素高亮 / 选中的默认描边（G2 写死 `#000`）跟主题：浅色 `#000`（与 G2 相同），深色 `#fff`
（G2 dark 的 `colorBlack`；主题树的 `stateStroke`）。

## 自定义图形

`cargo run --release -p eguichart --features offscreen --example custom_effects -- /tmp/eg-effects` 用 termchart
`examples/custom_effects.rs` 的同一组 spec 与注册闭包画 PNG。

## 待做

- **远程图片（http/https）**：termchart / eguichart 不发网络请求，图片由宿主通过 `Chart::provide_image` 提供；
  gsdv 目前只加载本地文件与 `data:`，图表里的网络图片显示占位（`crates/gsdv-gui/src/workspace/chart_image.rs`）。
  打开文档就对外请求涉及隐私与安全，实现时应默认关闭、由用户开启（或按文档 / 域名确认），在后台下载并缓存。
