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
- 布局与细分也可以放到后台（场景，`docs/eguichart-gpu-design.md` §2.7）：`Chart::show_scene` 只画已有场景
  （`Arc` 克隆 + `painter.add`）；场景过期时，估计耗时在同步预算内（默认 800 µs）的小图同帧构建，大图给出
  `ChartResponse::build`（`SceneJob`），宿主 `begin_build` 后在后台 `SceneJob::build(&ctx)`，结果经事件交回
  `accept_scene`（O(1)，过期代数丢弃）。数据在后台 prepare 的宿主用 `Chart::scene_params` +
  `SceneParams::job(prepared)` 在同一个后台任务里接着构建。图元词汇是 `scene::Sink`：`TessSink`（CPU 细分，
  原 `Canvas`）与 `SceneSink`（记录成 `SceneIr`，GPU 后端从 P2 起消费）。
- feature `gpu`：`gpu::ChartGpu`（= 共用的 `vizgpu::VizGpu` + 图表自己的缓存；pipeline、实例格式、颜料表、交互状态
  格式、动画插值、层缓存预算都在 `crates/vizgpu`，见 `docs/vizgpu-design.md`；`from_render_state` 与 egui-wgpu 共用，
  或 `headless()`）。`Chart::set_gpu(Some(gpu))` 后场景在后台编译成 GPU buffer（`gpu::scene`：点标记 SDF、
  实例化线段、圆角矩形 SDF（interval / cell / rect）、扇形 SDF（饼、环、玫瑰、径向柱）、其余几何（面积带状三角化、
  多边形 earcut + 1 px 羽化）的网格；文字仍是 egui 形状），`show_scene` 每个 GPU 层只加一个 egui-wgpu paint 回调，
  滚动 / resize 拉伸只改 32 B 的视图统一变量；超过 2 万实例的层画进层缓存纹理（场景到达时在后台分配，
  所有图合计 64 MB，效果图集也计在内，超出按最近使用回收层缓存或效果图集，回收的图集下次画时重画），静止帧只贴图。
  效果（P4）也在 shader 里逐像素算：渐变 LUT（G2 `l(…)` / `r(…)`、CSS linear / radial / conic，含渐变描边）、
  程序化图案（dots / lines / squares、自定义图形树、`p(a)url` 图片图案）、阴影（矩形 / 圆的解析式模糊；其余形状与文字走
  离屏遮罩 + 两遍可分离高斯模糊）、透明组（`opacity` 作用于填充 + 描边整体）。CPU 路径照旧（图案画代表色、不画阴影），
  没有效果的图不多任何 pass。点标记（含 5 万行以内的列式点）的渐变 / 图案填充按标记轮廓逐像素着色，5 万行以上的列式点按点中心的相对颜料在单独的着色点 pipeline 里着色（没有颜料的点代价不变）；trail 的整条按颜料逐像素着色；文字的渐变 / conic 填充按字形覆盖率 × 颜料逐像素着色（§2.24，CPU 路径画代表色）；渐变色标按 canvas 的未预乘插值（透明色标不发灰）；颜料乘实例的
  不透明度，所以交互状态的透明度、动画的淡入淡出也作用在渐变 / 图案上。
  像素场（P5）：过绘严重的散点（≥ 10 万点且点的总面积 ≥ 绘图区 4 倍，或 `style.density: true`）画成密度图——计算着色器
  把每个点计入物理像素计数，再按圆盘核 + log（`style.densityScale: "linear"` 为线性）传递函数着色；G2 heatmap mark 按
  `HeatmapRenderer` 的径向模板 + 色带画。CPU 路径在后台算出同样的图像贴成纹理（`field::rasterize`，也是 GPU 对照的参照）；
  CPU 路径网格超过 64 MB 的大图在后台光栅化成一张图片，文字仍是矢量。`Chart::release_gpu` 释放滚远的图的 GPU 侧（保留布局），
  `SceneJob::build_progressive` 对 ≥ 200 万行的点 / 柱 / 格先交一个抽样的粗略场景。
  动画（P6）：数据更新 / 第一次显示 / 退场时，后台把这一段动画编译成"起点 / 终点"图元对（`animate::AnimIr`：G2 的
  fadeIn / fadeOut、scaleInX / scaleInY / scaleOutX / scaleOutY、zoomIn / zoomOut、growInX / growInY、waveIn、pathIn、
  morphing，含形状不同时按轮廓重采样的 morph、split / merge；延迟、时长、缓动按 termchart `timing`，默认 `cubicInOut`），
  GPU 路径上传成 from / to 实例 + 缓动 LUT，UI 线程每帧只带上毫秒数（计算着色器插值，与数据量无关，10 万点以上的图也动画）；
  CPU 路径每帧只插值、细分（不重新布局）。新数据在过渡中到达时从画面上此刻的样子接着走。
  数值标签按 termchart `tween_text` 过渡（后台把要显示的每个数值预排成 galley，UI 线程每帧只换 `Arc<Galley>`）；
  渐变 / 图案图元一起 morph，渐变与图案原点每帧按当前包围盒重算（计算着色器写颜料表，§2.22），颜料不同时片元按进度混合两种颜料；阴影 / 透明组动画期间照常画，组员在不同动画槽、pathIn 的线 / 面积也一样（§2.24）；效果组里的文字（标签、liquid / gauge 文字的阴影）画成带动画数据的字形，平移、淡入淡出、数值过渡文字都在 GPU 上插值，阴影遮罩跟着动（§2.25）（效果图集在每次插值后
  于同一个 encoder 里重画）；密度 / heatmap 的像素场换数据时新旧两个场交叉淡化（§2.19）。`EGUICHART_ANIM_SLOW=<倍数>`
  放慢动画（截图），`Chart::pin_animation` 钉住时钟（测试）。
  交互（P7）：GPU 场景按普通状态编译一次，高亮 / 选中 / 图例高亮 / 框选高亮是 GPU 上的状态 buffer（每个实例记所属图元，
  每个图元一个状态字节，shader 按 mark 的 G2 状态样式改透明度、填充、描边、线宽），UI 线程只在副本里记下变化的字、
  不调 `write_buffer`、不重建场景，paint 回调的 `prepare` 经共用的 `StagingBelt`（映射好的块复用）录进 egui 的 encoder，
  `paint` 确认（跳过的帧下一帧重录；§2.21）；
  图例过滤先按颜色类隐藏、后台再重新布局；缩放 / slider / scrollbar 先改定义域窗口仿射、后台再重新布局。框选高亮是区域
  （`ChartState::active_region`，按外框中心），大图上每帧 O(1)。像素场、效果组的图退回烘焙状态（`Chart::state_baked`）；着色文字的字形逐顶点带图元号，不烘焙（§2.25）。
  悬停这类小高亮集合（≤ 8 个图元）是全局统一变量里的"热集合"（悬停移动只写 64 B）；走层缓存的层（≥ 2 万实例）底图里
  热集合不算高亮、悬停移动不重画整层，悬停的图元在贴图之后的覆盖层里画：上传时记下每种实例按图元号的连续段，覆盖层
  只画热集合那几个图元的实例区间（§2.21；之前对全部实例跑顶点着色再剔除，100 万点约 14 ms）。
  内容相同（只差平移）的离屏阴影块共用图集的一块（实例、裁剪、渐变 / 图案记录按块原点换算后作键），重复的带阴影的
  渐变柱只占一块（12 根：1.19 MB → 158 KB）。动画中的着色文字按同样的字形插值、带着颜料画（§2.25）。
  tooltip 按视图主题树的 `tooltip` 着色：深色主题用 G2 `dark.ts` 的 #1f1f1f × 0.95 底、#A6A6A6 文字、白色十字线。
  没有 `ChartGpu` 时走 CPU 路径（和以前逐字节相同）。设计与数字见 `docs/eguichart-gpu-design.md` §2.8～§2.21。
- 悬停 / 点击拾取：图元超过 2000 时布局结束顺带建空间索引（`index::SpatialIndex`，后台），拾取与线性扫描结果相同；
  区域查询 `interact::brushed`（框选）同样走索引。粗线按画出来的宽度命中。
- 交互关卡（GPU 路径，`cargo test -p eguichart --release --features gpu --test interact_perf_gates -- --nocapture`）：
  100 万点散点 / 10 万根柱上悬停（tooltip + 高亮）、框选、滚轮缩放时 UI 线程每帧 p50 约 47～50 / 5～13 / 4～9 µs、
  14～20 / 13～23 / 11～15 µs；p99 悬停 156～260 / 97～146 µs（§2.21）；§2.22 起 tooltip 的数字串按字符拼（不交给 egui 排版）、阴影网格缓存，
  同负载交替对照 p50 36～57 → 19～32 µs、p99 89～152 → 82～107 µs，框选、缩放 5～45 µs（关卡 p50 ≤ 80 µs，p99 悬停 ≤ 200 µs、框选 / 缩放 ≤ 100 µs；`prepare` 里录状态
  p50 ≈ 1.4 µs）；100 万点悬停移动后一帧的 GPU 墙钟约 0.9～1.3 ms（覆盖层 < 1 ms，之前约 15 ms；整层重画约 105 ms）；
  两条路径的交互对照 `--features gpu,offscreen --test interact`。
- 健壮性（设计文档 §2.20）：后台构建用 `SceneJob::try_build_progressive`（捕获 panic），失败的图退避重试，3 次后
  GPU 退回 CPU、CPU 画错误；`ChartGpu::check_capabilities` 在启用 GPU 后端前查顶点 storage / 计算着色器 / storage 上限，
  `gpu::adapter_rank` 是共用的选卡排序（原生硬件 → 硬件 GL → 软件）；buffer 超过设备上限的场景退回 CPU（`Chart::gpu_fallback`），
  超过 storage 绑定或 256 MiB 预算的动画不在 GPU 上播；`ChartGpu::on_device_lost` 后持有它的图表改走 CPU；
  层缓存不回收这一帧 / 上一帧画过的（预算满时直接画），效果图集每张图 ≤ 96 MiB；图片解码 2 个线程、LRU 256 张；
  后台释放队列有界（`build::flush_background_drops` 供基准在测量前等待）。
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

同一个基准接着按阶段分列（场景构建，960×540，ppp 2，p50，2026-11-23，load 约 2.7；上传需要 `--features gpu`，
这台机器是 Intel Iris Plus / Metal）：

| 场景 | prepare | layout | 场景构建（IR） | 细分 | egui 细分 | 上传 | 上传字节 | 顶点 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 300 柱 | 0.25 ms | 1.00 ms | 0.17 ms | 0.28 ms | 0.07 ms | 1.20 ms | 403 KB | 11.7 k |
| Top 20（300 行） | 0.57 ms | 0.18 ms | 0.04 ms | 0.09 ms | 0.02 ms | 0.74 ms | 130 KB | 4.0 k |
| iperf3 流（300 行） | 0.38 ms | 0.43 ms | 0.04 ms | 0.28 ms | 0.07 ms | 1.10 ms | 372 KB | 10.6 k |
| 1 万点散点 | 3.6 ms | 21.8 ms | 4.0 ms | 17.7 ms | 18.0 ms | 29.5 ms | 26.1 MB | 688 k |
| 1 万点面积 | 3.6 ms | 4.0 ms | 0.06 ms | 1.21 ms | 0.21 ms | 1.83 ms | 961 KB | 27.1 k |
| 10 万点面积 | 4.6 ms | 6.5 ms | 0.09 ms | 1.42 ms | 0.20 ms | 1.35 ms | 987 KB | 27.9 k |
| 100 万点折线 | 12.5 ms | 18.5 ms | 0.04 ms | 0.96 ms | 0.13 ms | 1.23 ms | 565 KB | 15.3 k |

场景在后台构建时 UI 线程上 `show_scene` 的成本（ppp 1，p50 / p99）。之前同样的重新布局（layout + 细分）
全部在 UI 线程上：300 柱约 1.3 ms、1 万点散点约 40 ms、10 万点面积约 8 ms、100 万点折线约 20 ms。

| 场景 | 重新布局帧 | 场景到达后第一帧（含 `accept_scene`） | 静止帧 |
|---|---:|---:|---:|
| 300 柱 | 6.6 / 16.9 µs | 10.8 / 18.2 µs | 6.6 / 8.4 µs |
| iperf3 流 | 3.2 / 5.1 µs | 7.6 / 47.5 µs | 2.9 / 3.7 µs |
| 1 万点散点 | 3.1 / 3.5 µs | 17.4 / 50.2 µs | 2.0 / 2.2 µs |
| 10 万点面积 | 3.0 / 3.3 µs | 16.4 / 18.4 µs | 2.0 / 2.2 µs |
| 100 万点折线 | 3.2 / 3.5 µs | 18.8 / 53.4 µs | 1.9 / 2.2 µs |

GPU 路径（`cargo test -p eguichart --release --features gpu --test gpu_perf_gates -- --nocapture`；
Intel Iris Plus / Metal，960×540，ppp 2）：

| 100 万点散点 | 数字 |
|---|---:|
| 静止帧 UI 线程（`show_scene`）p50 / p99 | 2.0 / 2.3 µs（关卡 p50 ≤ 80 µs） |
| 场景到达后第一帧（`accept_scene` + `show_scene`） | 77 µs |
| 后台构建合计（关卡 ≤ 0.5 s） | 0.20 s（P2：3.39 s） |
| 后台构建：layout / 记录 IR / 编译实例 / 上传 | 81 ms / 45 ms / 39 ms / 35 ms（P2：2.92 s / 0.40 s / 30 ms / 34 ms；GPU buffer 28 MB） |
| GPU 全量重画（层缓存失效那一帧） | 约 90 ms（P5 起 100 万点散点自动走密度：后台 0.12 s、GPU buffer 4.1 MB，缓存失效帧是累积 + 着色） |
| GPU 静止帧（层缓存贴图） | 约 0.6～1.1 ms |

1000 万点（P5，`gpu_ten_million_points_density_and_line`；关卡：后台 ≤ 1.5 s、静止帧 UI p99 ≤ 80 µs、密度 pass ≤ 25 ms、换入 + 第一帧 5 张新图的中位数 < 400 µs）：

| 1000 万点 | 散点（密度） | 折线 | 面积 |
|---|---:|---:|---:|
| prepare（termchart，关卡外） | 189 ms | 122 ms | 161 ms |
| 后台构建合计（关卡 ≤ 1.5 s） | 0.97 s | 0.20 s | 0.27 s |
| 其中 layout / 记录 / 编译 / 上传 | 625 / 117 / 0.1 / 51 ms | 187 / 0.3 / 0.4 / 0.8 ms | 255 / 0.2 / 3.4 / 1.5 ms |
| 渐进绘制：粗略场景（抽样 50 万点） | 0.17 s | —（M4） | —（M4） |
| GPU buffer | 40 MB | 0.2 MB | 0.7 MB |
| 静止帧 UI 线程 p50 / p99（关卡 p99 ≤ 80 µs） | 2.0 / 2.7 µs | 2.5 / 3.7 µs | 1.6 / 1.8 µs |
| 场景到达后第一帧（`accept_scene` + `show_scene`） | 24 µs | 24 µs | 20 µs |
| GPU 密度 pass（缓存失效那一帧，10 次的最小值；关卡 25 ms） | 16.7～18.8 ms（§2.22，之前 19.6～30），p50 17.5～21 ms | — | — |
| GPU 静止帧（层缓存贴图） | 0.65 ms | 0.87 ms | 0.70 ms |

**列式快路径**：≥ 1 万行、形状 / 样式与行无关的 point / interval / cell 不逐行建 `Element`
（`termchart::layout::build_columns` → `Plan::columns`），每项只存坐标、大小与视觉类；tooltip 按行现算，拾取走空间索引的
列式段，绘制与逐行路径逐字节相同（`tests/columns.rs`）。以前 100 万点散点的后台构建有 2.9 s 花在建 100 万个 `Element` 上。
30 万格热力图 layout 1.26 s → 0.13 s。设计与适用条件见 `docs/eguichart-gpu-design.md` §2.11。

GPU 与 CPU 的图像对照：
`cargo test -p eguichart --features gpu,offscreen --test gpu_parity -- --nocapture`（点的 12 种 shape、散点、
折线 / 虚线 / 粗线、混合图，以及柱 / 堆叠 / 分组 / 热力 / 直方、饼 / 环 / 玫瑰 / 径向柱、面积、多边形、箱线、漏斗、
link、vector、桑基、弦图、带洞的地图；trail；层缓存与显存预算；P4 的渐变 / 图案 / 阴影 / 透明组——CPU 画不出的效果用测试里的
逐像素参照；P5 的密度（单类别 / 多类别 / 线性）、heatmap、CPU 路径的超大图光栅、释放后重建；容差分 ≤ 0.01、严格分 ≤ 0.12）。

性能关卡 `cargo test -p eguichart --release --test perf_gates --test scene_perf_gates`（上限与实测的余量见 `tests/perf_gates.rs` 开头：约 3 倍以上；关卡互斥、测量前 `perf::settle`，并行与 `--test-threads=1` 都稳定）：
100 万点 < 75 ms 且点数与宽度成正比、10 万点面积 < 20 ms 且点数与宽度成正比、Top 20 < 12 ms、流式追加 < 12 ms、悬停 p99 < 1.5 ms 且 p50 < 0.5 ms；
100 万点散点 layout < 300 ms 且走列式、30 万格热力图 layout < 400 ms、20 万点散点悬停拾取 p99 < 25 µs；
（`scene_perf_gates`，单独的进程）后台构建场景时 UI 线程的重新布局帧 / 场景到达后第一帧 / 静止帧 p99 < 200 µs（300 柱、iperf3 流、1 万点面积、1 万点散点、
100 万点折线）；小图（3 行）的估计耗时在同步预算内、10 万点面积超出。

多边形用 earcut 三角化（凸多边形直接扇形）：世界地图 choropleth 从 36 s 降到 1 s 以内（含软件光栅）。
面积图的多边形是 x 单调的长条，earcut 在上面接近平方级（10 万点约 15 s），所以 256 点以上的 x 单调多边形
按竖条切成梯形（O(n)，上下边交叉处拆开，不重叠）；面积在像素后端按像素列对上下两条边做 M4 降采样（与折线一致）。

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

350 张能渲染的快照（另有 2 张没有 spec；空图按 0.5 计）：

| | 容差分均值 | 中位数 | p90 | <0.1 | 0.1–0.2 | 0.2–0.3 | 0.3–0.5 | ≥0.5 | 严格分均值 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 第 4 轮之前（master 79b3df1） | 0.119 | 0.053 | 0.322 | 218 | 53 | 36 | 35 | 4 | 0.411 |
| 第 4 轮之后 | 0.116 | 0.052 | 0.322 | 222 | 53 | 32 | 35 | 4 | 0.407 |
| 第 5 轮之前（master 89c820d，344 张，不计错误）| 0.105 | 0.052 | 0.315 | 222 | 53 | 32 | 35 | 2 | 0.397 |
| 第 5 轮之后（同口径） | 0.085 | 0.037 | 0.257 | 244 | 51 | 23 | 26 | 0 | 0.363 |
| 第 6 轮之后（用 acorn 重新提取 / 转换 spec） | 0.072 | 0.035 | 0.204 | 256 | 53 | 23 | 12 | 0 | — |
| 第 7 轮之前（P4 之后，344 张） | 0.072 | 0.035 | 0.199 | 258 | 51 | 24 | 11 | 0 | 0.337 |
| 第 7 轮之后（同 344 张） | 0.066 | 0.030 | 0.180 | — | — | — | — | 0 | 0.325 |
| 第 7 轮之后（350 张，含 6 张原来报错的 HOM / 闭包示例） | 0.065 | 0.029 | 0.182 | 273 | 48 | 21 | 8 | 0 | 0.321 |
| 第 8 轮之前（master 94e3da3，旧 spec） | 0.064 | 0.029 | 0.182 | 277 | 43 | 22 | 8 | 0 | 0.319 |
| 第 8 轮之后（旧 spec） | 0.063 | 0.029 | 0.180 | 278 | 43 | 22 | 7 | 0 | 0.317 |
| 第 8 轮之后（`extract.mjs` 带闭包变量重新提取） | 0.059 | 0.028 | 0.173 | 283 | 42 | 20 | 5 | 0 | 0.311 |
| 第 9 轮之后 | 0.051 | 0.025 | 0.128 | 297 | 40 | 9 | 4 | 0 | 0.298 |
| 第 9 轮之后，不计有意偏差（346 张） | 0.047 | 0.025 | 0.121 | 297 | 40 | 9 | 0 | 0 | 0.291 |

第 9 轮（布局 / 几何，按可读性判断）：`compare` 报告加了类别列、按类别汇总、严格分的中位数 / p90、`scores.tsv`，
以及"有意偏差"列（`DEVIATIONS`：时区、node-canvas 字体、坐标轴标题取第一个有字段的 mark），汇总另给一行不计它们的分数。
修正：exceedAdjust 的 `bounds: 'main'` 与 offsetX / offsetY；树没有节点标签时深度方向不留白（`flareTreeDefault`
0.272 → 0.001）；只有连续透明度时画透明度色带图例（终端同样）；颜色按 ≤ 10 个日期时按类别配色；venn 的 `padding`；
sample 变换按整列推断定义域（G2 只改 `I`）；折线类图例默认横短线；area 的 maybeZeroPadding（离散 x 铺满）；复合 mark
（boxplot 等）展开时先做数据变换（`morleyBox1D` 的 filter）；kde 按 G2 的 pdfast（三角核、范围放宽、尖尾），density
填充 0.4 透明 + 描边；雷达的维度轴画在各自角度上（之前全挤在顶上）；对数轴 `tickCount: -1` 每个数量级一个刻度、log10
精确取幂；`labelAutoRotate.optionalAngles`；`tickLength` 回调；`rotate(-90)` 的 x 标签挂在轴下（之前写进绘图区）；
connector 画 G2 的括号折线；表达式写的 `custom` 数据回调（返回对象数组）按整份数据求值。

第 4 轮修正：深色宿主背景用 G2 深色 token；sankey 的 G2 像素默认（节点描边、边 0.5 透明、标签在节点外侧、
字号 10）；forceGraph 的多体力改用与 d3 相同的 Barnes-Hut 四叉树（布局与 G2 逐点一致）；facetCircle
分面放进各自扇形；G 图形树（shape `render`、`<mark>.<shape>` 闭包、仪表盘指针、图例符号）。

第 5 轮修正：图片纹理（image mark、图形树 `image`、图例图片标记，后台解码 + 缓存，SVG 用 resvg）；
liquid；仪表盘中心文字与默认指针；slider `handleIconShape`（并把窗口外的线裁到绘图区）；框选手柄；
图例 `itemMarker` 回调 / 表达式 / 图形树；大小图例刻度与重叠隐藏；图例 `layout.justifyContent`；
facetCircle 扇形（y band 0.05–0.95，与 G2 逐像素一致）与分面图例的空标题行；桑基图节点顺序（先全部源、
再全部目标）；rangeX / rangeY 的数组数据；y 方向 slider / scrollbar 的值是屏幕比例；标量 `[x, y]` 数据覆盖
继承的 encode；G2 刻度策略下的单值定义域；像素后端的 G2 pack；提取脚本按 TSV 解析 `.tsv`。

第 6 轮修正：gsdv 宿主的图表图片加载（Markdown 预览、Live Panel：本地路径后台读取、按文档缓存；远程地址跳过）；
连续图例刻度线横穿色带；文字 `lineHeight`；面积 `style.gradient`（沿 x 每个数据点一个色标）；trail 起点圆头；
G2 策略下时间比例尺用 d3-time 间隔（两年跨度按季度，标签随之旋转）；termchart 共享核心：groupN 字段名
（`sum of count`，颜色 / 大小图例因此分开）、比例尺标题只取第一个有字段的 mark、G2 sample 分帧取点、离散定义域
保留 null 类别、boxplot 按 series 分组；转换脚本里只有插值的模板字符串保持为字符串。
G2 快照里多行文字的行距是 1.8 倍字号：那是 G `measureFont` 在 node-canvas 里像素扫描退化的结果
（行高 = 2 × ceil(width('M'))），浏览器里约 1.15～1.2 倍，这里按浏览器保持 1.2 倍，并支持显式 `lineHeight`。

第 7 轮修正：pack / chord 按 G2 的粗略绘图区尺寸布局（`computeRoughPlotSize`，prepare 记在复合 mark 的
`_roughSize`；pack 没有 `value` 时 `count()` 不排序、y 翻转，像素后端直接映射定义域；圆内标签按直径截断——标签的
G `wordWrap` / `maxLines` / `textOverflow`；chord 外半径 (短边 − 20) / 短边、标签 10px）；helix 坐标系按 @antv/coord
（r = a + b·θ，含反变换）；G2 不认数组 `padding`（按自动留白）；图例成组按 G2 groupComponents（组名、最大厚度、
成员 padding：分类 12 / 连续 20、`justifyContent`，放不下时拆成独立组件）；视图坐标系合并时靠前的 mark 优先
（bubbleOptions）；大小图例色带在没有颜色比例尺时用主题色、同字段有透明度时按透明度渐变；termchart
`Registry::register_composite`（高阶 mark 的 Rust 闭包）与 `geo::topojson_features`。`compare` 用
`examples/support/g2_closures.rs` 把快照 spec 里的 JS 函数换成 Rust 闭包：5 个 HOM、`style.shape` 三角形、
4 个 `custom` 数据回调（TopoJSON 点图、两个瀑布图、miserable 力导向图）。

两个后端（`compare -- --backend cpu|gpu`，需要 `--features offscreen,gpu`；GPU 后端走和应用相同的 egui-wgpu 路径，
headless 渲染后读回）：

```text
cpu all: rendered 350 | tolerant mean 0.051 median 0.025 p90 0.128 | <0.1 297 0.1-0.2 40 0.2-0.3 9 0.3-0.5 4 >=0.5 0 | strict mean 0.298 median 0.194 p90 0.738
gpu all: rendered 350 | tolerant mean 0.050 median 0.025 p90 0.126 | <0.1 297 0.1-0.2 42 0.2-0.3 7 0.3-0.5 4 >=0.5 0 | strict mean 0.296 median 0.190 p90 0.744
（不计有意偏差，346 张：CPU 0.047 / 0.025 / 0.121 / 严格 0.291，GPU 0.046 / 0.024 / 0.120 / 0.289。
第 9 轮之前：CPU 0.059 / 0.028 / 0.173 / 严格 0.311（中位数 0.203、p90 0.779），GPU 0.058 / 0.028 / 0.172 / 0.310。）
```

（第 8 轮之前同一份新 spec：CPU 0.061 / 0.028 / 0.179 / 严格 0.316，GPU 0.060 / 0.028 / 0.180 / 0.314；旧 spec 上
master CPU 0.064 / 0.029 / 0.182，GPU 0.063 / 0.028 / 0.181。）

第 8 轮修正：`tools/g2-tests/extract.mjs` 像官网示例的转换一样捕获回调的闭包变量（`{__fn, __env}`）：测试函数里的
局部辅助函数 / 常量（`floatTimestamp`、`keyDelta`、`distanceName`、`colors`）在 `return` 前取值，辅助函数每次调用的
参数（`line(symbol)` 里的 `d.Symbol === symbol`）由包在函数字面量外的 `__g2fn` 取值、序列化时去掉包装；14 个快照的 spec
因此变化（`indicesLinePointScaleKey` 0.479 → 0.027、`intervalPointBulletDatas` 0.293 → 0.019、`tranLineMultiAxes`
0.274 → 0.152）。termchart 分面的 G2 `inferColor` 支持回调 / 表达式的颜色编码（整份数据求值，有数取范围），各格共用
定义域、框架视图画一个图例（`barleyLineTrail` 0.382 → 0.029，官网 `line-var-size-facet` 同样有了图例）。G2 5.x 的
`dark` / `classicDark` 主题 `colorBackground: 'transparent'`，视图不铺底色（之前铺 #141414），视图区域底色也读主题树的
`view.viewFill` 等（官网 `scene/*` 四个示例的深色底、`style/theme/dark` 的 #141414）：
`githubStarIntervalDarkThemeTransparent` 0.440 → 0.016。

（第 7 轮之前，344 张：CPU 0.072 / 0.035 / 0.201 / 严格 0.337，GPU 0.071 / 0.033 / 0.199 / 0.336。
P4 修正 CPU `fill_polygon` 的羽化法线之前：CPU 0.073 / 0.035 / 0.204 / 严格 0.341，GPU 0.072 / 0.034 / 0.200 / 0.337。）

最差的剩余类别（第 9 轮之后；前四个是有意偏差，compare 报告的"有意偏差"列）：
- `mockLineSmallInterval`（0.497）：G2 测试在 `TZ=Asia/Shanghai` 下跑，`new Date('2023-06-28 03:30:33.900123')` 按本地时间解析，
  比 termchart 的"本地 = UTC"（渲染可重复）早 8 小时，3 ms 宽的定义域里一根柱都不在。把定义域平移 8 小时后 0.006，
  亚毫秒时间比例尺本身没问题。不改：结果不应依赖运行机器的时区。
- `paragraphTextVis`（0.377）与其他文字段落：G2 快照里 node-canvas 没有所写字体时退回衬线字体、行距 1.8 倍字号（见上），
  按浏览器的量法不改。
- `incomeLinkAnnotation`（0.364）、`browserImageTrending`（0.306）：坐标轴标题取第一个有字段的 mark（G2 只看第一个 mark，
  常量参考线在前时没有标题），后者的快照环境还不加载图片；读起来有标题更清楚，不改（termchart `docs/g2-differences.md`）。
- `flareTreeCustom`（0.284）：带标签的树按标签留白、G2 靠用户的 margin；`labelExceedAdjustBoundsMain`（0.109，以前 0.272）：日期字符串
  在这里是时间轴（G2 是分类轴，`tickFilter` 按序号取首尾），面积的 CSS 渐变（透明白色到蓝）以前画成灰色，GPU 设计文档 §2.23 起按 canvas 的未预乘插值（0.661 → 0.411）。
- `nbaLineRadar` / `cars3LineRadar`（0.258 / 0.168）：雷达轴已按维度角度画（第 9 轮之前全挤在顶上），半径仍比 G2 小约 20%。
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
