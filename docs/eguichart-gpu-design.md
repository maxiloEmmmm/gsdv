# eguichart GPU 优先设计

状态：设计（2026-11-23）；P0～P7 已实施，见 §2.6～§2.17。范围：`crates/eguichart`、`crates/termchart` 的共享核心、gsdv 宿主
（`crates/gsdv-gui/src/workspace/markdown_chart.rs`、`crates/gsdv-gui/src/workspace/live_panel.rs`、`crates/gsdv-gui/src/workspace/app.rs` 的渲染器选择、`crates/gsdv-gui/src/workspace/gpu.rs`、`crates/gsdv-gui/src/workspace/gravity_lens.rs`）。
前置文档：[`eguichart-design.md`](eguichart-design.md)、[`gui-event-architecture.md`](gui-event-architecture.md)、
`crates/gsdv-gui/src/workspace/AGENTS.md`。

## 0. 结论

用户的要求：有 GPU 就用 GPU（有独显用独显，否则用集显），只有确实没有 GPU 时才走 CPU，因为 CPU 绘制会拖慢整个应用。
egui 可以直接用 shader 和纹理，图表应当比网页版更好。

eguichart 现在把所有图元都放在 UI 线程上用 CPU 细分成 egui `Mesh`，没有自定义 shader，也没有图表专用纹理。
这是当初为了对齐 G2 外观而把性能目标放在后面造成的架构问题，本文修正它。

| 问题 | 结论 |
|---|---|
| 后端 | **gsdv 改用 wgpu，删除 glow**（egui-wgpu 0.37 / wgpu 30）。启动时枚举 adapter，一律按 `PowerPreference::HighPerformance` 选卡（不考虑电池）：独显 → 集显 → 系统软件 adapter（lavapipe / WARP，无需额外代码）。连软件 adapter 都没有时给出明确报错（不为这种极少见的情况保留第二套渲染后端）。图表在拿不到可用 GPU 能力时走 CPU 图表路径 |
| 渲染循环 | eframe 0.38 的 `App::output_hook` 在透镜标记处拆分当前帧。背景先画入 GPU 纹理，窗口 pass 画透镜和前景。普通帧走 eframe 原有路径。§2.6 记录了 0.37 的方案。 |
| 图表渲染 | 数据、布局、几何全部在后台准备，GPU 上持有常驻 buffer。UI 线程每帧只写几百字节 uniform，再记录绘制命令。比例尺映射放进 vertex shader，所以缩放、平移、窗口滑动、resize 拉伸、动画都只改 uniform |
| CPU 路径 | 现在的 `Canvas` → `Shape` / `Mesh` 渲染器保留，做没有 GPU 时的后备，也是离屏验收 PNG 的参照。两条路径消费同一份场景 IR |
| 拾取 | CPU 空间索引（后台建好）。不用 GPU ID buffer，理由见 §3.9 |
| 超大数据 | 折线：在物理像素列上做 M4（光栅化无损）+ 多级金字塔。点：GPU 实例化 SDF；过绘严重时切到 GPU 密度累积（每个点都参与，不丢点）。重层渲染进缓存纹理，或分帧渐进绘制 |
| 阶段 | P0 基础设施 → P1 场景 IR + 后台布局 → P2 点 / 线 → P3 矩形 / 面积 / 多边形 → P4 渐变 / 效果 → P5 密度 / 超大数据 → P6 动画 → P7 拾取 / 交互。每个阶段都可以单独发布。**P0～P7 已完成**（§2.6～§2.17，之后的修复轮 §2.18、效果补全轮 §2.19、复审修复 §2.20、遗留 A 轮 §2.21；列式快路径见 §2.11，渐变 / 图案 §2.12，阴影 / 透明组 §2.13，密度 / heatmap / 超大数据 §2.15，动画 §2.16，交互 §2.17） |

## 1. 现状与"之前"的实测数字

### 1.1 现在的数据流

```text
后台（gsdv background_runtime + spawn_blocking）        UI 线程（每个 ui pass）
─────────────────────────────────────────          ───────────────────────────────────────────────
spec 解析、termchart prepare                          Chart::show
  → AppEvent::MarkdownChartPrepared                     ├ layout（缓存未命中：G2 computeLayout、文字测量、
                                                        │   build_elements：每个 datum 一个 Element）
（Live Panel 追加：Chart::fork → push_rows + prepare     ├ paint：Canvas 用 epaint Tessellator 细分成 Mesh
  在后台副本上执行，AppEvent::LivePanelView 换回）       │   （缓存键 plan 指针 + 样式状态 + 原点 + ppp）
                                                        ├ 每帧把缓存的 Shape::Mesh 克隆进 painter
                                                        └ 动画帧：Anim::frame 克隆全部 Element + HashMap，
                                                            重新 paint + 细分，不缓存
egui 结束 pass：Context::tessellate → 每个 Shape::Mesh 都要 calc_bounds，再 append_ref（逐顶点拷贝）
egui_glow paint_primitives → 每个 mesh 每帧 buffer_data(STREAM_DRAW) 重新上传
```

关键事实（代码位置）：

- `crates/eguichart/src/chart.rs` `Chart::paint`：缓存的是 `Arc<Output>`（`Vec<(Rect, Shape)>`）。命中缓存时虽然不会重新细分，
  但 egui 每帧仍要拷贝全部顶点，egui_glow 每帧仍要重新上传（`egui_glow-0.37.0/src/painter.rs` `paint_mesh`，
  `STREAM_DRAW`）。
- `crates/eguichart/src/canvas.rs`：`Canvas` 内部持有 `epaint::Tessellator`，所以细分发生在 UI 线程的 layout / paint 里。
- `crates/eguichart/src/animate.rs` `Anim::frame`：动画期间每帧都克隆全部 `Element`、建 `HashMap`，然后整图重新细分。
  `next_frame` 写死为 8 ms，和显示器刷新率无关。
- `crates/eguichart/src/interact.rs`：命中测试是对元素逆序线性扫描。
- `crates/gsdv-gui/src/workspace/live_panel.rs`：流式追加原来在 `sync_chart` 里、UI 线程上做 `push_rows` + `core.prepare()`。现在（e2b37f5）用 `termchart::Chart::fork` 取一个副本，在后台追加并 prepare，结果经 `AppEvent::LivePanelView` 回来，事件处理只做 `adopt_prepared` 换入。实测事件阶段 p50 从 462 µs 降到 23 µs，后台 prepare 约 442 µs。layout / 细分仍在 UI 线程（P1 处理）。

### 1.2 探针

一次性探针放在 `/tmp/gpu-design/probe-cpu`，不进仓库。测量条件：960×540 逻辑像素，ppp 2（Retina），i7-1068NG7，
测量时机器 load 2～4。表中每格是 p50 / p99。各列的含义：

- **prep**：termchart prepare；
- **layout**：eguichart 像素布局；
- **paint**：`Canvas` 细分成 `Shape`；
- **tess**：`Context::tessellate`，也就是 egui 每帧必做的拷贝；
- **合计**：UI 线程上的总耗时；
- **每帧上传**：顶点 20 B，索引 4 B，按此估算的上传量。

| 场景 | prep | layout | paint | tess | 合计 | 顶点数 | 每帧上传 |
|---|---:|---:|---:|---:|---:|---:|---:|
| 300 根柱子，首帧 | 5.8 ms | 17.5 ms | 2.0 ms | 0.30 ms | **25.5 ms** | 11.6 k | 0.40 MB |
| 300 根柱子，静止帧（命中缓存） | — | — | 1 µs | 48 / 53 µs | **49 / 68 µs** | 11.6 k | 0.40 MB |
| iperf 5 系列折线，静止帧 | — | — | 1 µs | 36 / 107 µs | **37 / 108 µs** | 10.6 k | 0.37 MB |
| 面积图 1 万点，首帧 | 3.3 ms | 9.0 ms | **103 ms** | 1.1 ms | **117 ms** | 46.8 k | 1.68 MB |
| 面积图 1 万点，静止帧 | — | — | 1 µs | 217 / 820 µs | **218 / 825 µs** | 46.8 k | 1.68 MB |
| 悬停（命中 + tooltip + 细分） | 0.5 µs（命中） | — | 24 / 131 µs | 43 / 119 µs | **68 / 194 µs** | 11.8 k | 0.42 MB |
| 流式追加（iperf，60 s 窗口） | 0.27 ms | 0.32 ms | 0.35 ms | 0.06 ms | **1.00 / 1.35 ms** | 12.2 k | 0.43 MB |
| 动画 enter：300 柱 scaleInY，每帧 | — | — | 0.60 ms | 0.05 ms | **0.64 / 0.68 ms** | 11.6 k | 0.40 MB |
| 动画 enter：1 万点折线 pathIn，每帧 | — | — | 0.39 ms | 0.16 ms | **0.69 / 0.85 ms** | 25.5 k | 0.95 MB |
| 动画 update：300 柱 morph，每帧 | — | — | 0.62 ms | 0.05 ms | **0.67 / 0.69 ms** | 11.6 k | 0.40 MB |
| 100 万点折线（M4），重新布局 | 22 ms | 20.3 ms | 0.8 ms | 0.36 ms | **21.6 / 25.6 ms** | 30 k | 1.13 MB |
| 100 万点折线，静止帧 | | | | | **109 µs** | | |
| 1000 万点折线（M4），重新布局 | 185 ms | 146 ms | 1.2 ms | 0.38 ms | **149 / 155 ms** | 33 k | 1.22 MB |
| 10 万点散点，重新布局 | 6.2 ms | 422 ms | 179 ms | 182 ms | **758 / 835 ms** | 6.8 M | **259 MB** |
| 10 万点散点，静止帧 | | | | | **113 ms** | | 259 MB |
| 100 万点散点，重新布局 | 21 ms | 4.06 s | 1.83 s | 1.91 s | **7.86 s** | 68 M | **2.58 GB** |
| 100 万点散点，静止帧 | | | | | **1.65 s** | | 2.58 GB |

面积图首帧的 paint 随点数增长（同一探针的 `areaN` 场景）：

| 点数 | 1 千 | 3 千 | 1 万 | 3 万 |
|---|---:|---:|---:|---:|
| paint 耗时 | 2.8 ms | 12 ms | 101 ms | 635 ms |

增长接近 O(n²)：面积图不做 M4，原始点直接交给 earcut，参差的数据会产生大量凹顶点。
同样 3 万点的折线，paint 只要 0.93 ms。

从这些数字能得出几点：

1. **小图的静止帧不贵**（UI 线程 40～220 µs），**但不是零**。每帧还要重新上传 0.4～1.7 MB，而 gsdv 的 Markdown 预览
   一屏可能同时有多张图。
2. **首帧和任何重新布局都会超出帧预算**：300 根柱子 25 ms，1 万点面积图 117 ms，100 万点折线 22 ms，
   1000 万点折线 149 ms。这些都发生在 UI 线程上，违反 `crates/gsdv-gui/src/workspace/AGENTS.md` 里"派生渲染必须有界"的要求。
3. **散点图没有 LOD**。10 万点时每帧 113 ms、上传 259 MB，100 万点时每帧 1.65 s。
   这正是用户说的"CPU 让其他东西都卡"。
4. **动画成本和数据量成正比**，每帧要整图重新细分（0.6～0.9 ms，元素越多越贵），还按 8 ms 固定节拍唤醒。

### 1.3 这台机器的 GPU 能力（探针 `/tmp/gpu-design/probe-gpu`，wgpu 30 headless）

```text
adapters:  Metal IntegratedGpu 'Intel(R) Iris(TM) Plus Graphics'（只有这一块；1536 MB 动态显存，Metal 3）
request HighPerformance -> 同上；LowPower -> 同上；force_fallback_adapter -> 无（Metal 没有软件 adapter）
device 创建 286 ms；3 条 render pipeline 编译 136 ms；max_buffer_size 2048 MB
```

渲染到 1920×1080 RGBA8 离屏纹理。表中时间是 submit 加上等待 GPU 完成的墙钟时间，是 GPU 时间的上界：

| N | 上传（CPU 侧 / 含等待） | SDF 圆 r=2.5 | SDF 线段 w=1.5 | 密度累积（R16F 加法混合，1 px 点） | 录制命令（CPU） |
|---:|---:|---:|---:|---:|---:|
| 10 万 | 2 MB：0.33 / 1.27 ms | 2.9 ms | 10.8 ms | 1.4 ms | 0.2～0.3 ms |
| 100 万 | 20 MB：2.5 / 5.2 ms | 16.1 ms | 55.8 ms | 2.9 ms | 0.3 ms |
| 1000 万 | 200 MB：31 / 45 ms | 99.8 ms | 530 ms | 19.9 ms | 0.3 ms |

线段测试是刻意构造的病态情形：每个点的 y 都带 ±100 px 噪声，每段约 200 px 高，在 1920 列上严重过绘。
它说明**不能把 100 万段原始折线直接交给 GPU**，在像素列上做 M4 仍然是必须的，见 §3.10。

结论：

- 这块集显上，10 万个 SDF 圆约 3 ms，100 万个约 16 ms；100 万点的密度图约 3 ms。
- UI 线程只需要录制命令，开销与 N 无关（< 0.4 ms，含 encoder 和 submit；单个 callback 的录制是微秒级）。
- 和今天对比：10 万点散点今天每帧 113 ms（UI 线程）加 259 MB 上传，GPU 化后约 3 ms GPU 时间，UI 线程约 0。

## 2. 后端选择：glow 还是 wgpu

### 2.1 现状

`Cargo.toml` 里是 `eframe = { version = "0.37", default-features = false, features = [..., "glow", ...] }`，
`crates/gsdv-gui/src/workspace/app.rs` 的 `NativeOptions` 用的是 `renderer: eframe::Renderer::Glow`。全仓库唯一的 GL 代码是
`glow_gravity_lens.rs`（已删除；番茄钟哈基米的黑洞透镜后处理，在 `app_pomodoro.rs` 的
`paint_pomodoro_gravity_lens` 里用 `egui::Shape::Callback` + `egui_glow::CallbackFn::new` 挂进去）。
这个透镜**读取当前 framebuffer**：先用 `gl.copy_tex_sub_image_2d` 把已经画好的整屏 UI 拷进纹理，再画扭曲后的全屏四边形。

### 2.2 对比

| 维度 | glow（OpenGL / GLES） | wgpu（Metal / Vulkan / DX12，GL 兜底） |
|---|---|---|
| macOS 版本 | GL 最高 4.1 core，已弃用；Apple Silicon 上是 GL-on-Metal 转译 | Metal，原生 |
| 计算着色器、SSBO | 没有（4.1 core 不支持） | 有：compute、storage buffer、间接绘制 |
| 实例化、FBO、浮点纹理、加法混合 | 有（GL 3.3+） | 有 |
| GPU 计时 | `GL_TIME_ELAPSED` query（3.3 core） | `Features::TIMESTAMP_QUERY`（看 adapter 是否支持） |
| 在后台线程建资源和上传 | **不行**：GL context 绑在 UI 线程上，eframe 不提供共享 context；1000 万点 200 MB 的上传只能在 UI 线程分帧做 | **可以**：`wgpu::Device` / `Queue` 都是 `Send + Sync`，`queue.write_buffer`、`create_buffer`、`create_render_pipeline` 都能在后台线程调用 |
| 选卡 | 不能显式选。macOS 上 glutin CGL 带 `NSOpenGLPFAAllowOfflineRenderers`，gsdv 没有 Info.plist / `NSSupportsAutomaticGraphicsSwitching`，所以在双显卡 Mac 上一建 GL context 系统就会切到独显（隐式、不可控、无法报告）。Linux 靠 `DRI_PRIME=1` / `__NV_PRIME_RENDER_OFFLOAD` 环境变量。Windows 要导出 `NvOptimusEnablement` / `AmdPowerXpressRequestHighPerformance` 符号 | 显式选：`Instance::enumerate_adapters` 能看到所有卡，`AdapterInfo.device_type` 区分 `DiscreteGpu` / `IntegratedGpu` / `Cpu`；egui-wgpu 的 `WgpuSetupCreateNew::power_preference` 默认就是 `PowerPreference::from_env().unwrap_or(HighPerformance)`，还可以用 `native_adapter_selector` 自己排序；环境变量 `WGPU_POWER_PREF` / `WGPU_BACKEND` 可以覆盖 |
| 无 GPU | Linux 有软件 GL（Mesa llvmpipe）；Windows 没有可用的软件 GL（GDI Generic 只有 GL 1.1） | `DeviceType::Cpu` adapter（lavapipe、WARP）；egui-wgpu 默认后端是 `Backends::PRIMARY \| Backends::GL` |
| headless 测试 | 要 pbuffer、surfaceless EGL 或 CGL 离屏，平台相关，eframe 不提供 | 不需要窗口，探针已经在这台机器上跑通 |
| egui 0.37 的回调接口 | `egui_glow::CallbackFn::new(\|info, painter\| ...)`、`Painter::gl()`、`Painter::register_native_texture(glow::Texture)` | `egui_wgpu::Callback::new_paint_callback(rect, impl CallbackTrait)`；`CallbackTrait::{prepare, finish_prepare, paint}`；`prepare` 拿到 `&Device`、`&Queue` 和 egui 的 `CommandEncoder`（可以在主 pass 之前做离屏 pass）；`paint` 拿到 `&mut wgpu::RenderPass<'static>`；共享资源放在 `Renderer::callback_resources`（`type_map`）；`Renderer::register_native_texture(device, &TextureView, FilterMode)` |
| 拿到设备 | `CreationContext::gl` | `CreationContext::wgpu_render_state: Option<egui_wgpu::RenderState>`，字段有 `adapter`、`available_adapters`、`instance`、`device`、`queue`、`target_format`、`renderer: Arc<RwLock<Renderer>>` |
| 启动成本 | GL context 很快 | 这台机器上建 Metal device 要 286 ms；pipeline 每条约 45 ms，可以放到后台按需编译 |
| 体积 | 小 | wgpu + naga + Metal 后端，探针 release 二进制 5.5 MB（作为增量的上界参考） |
| 迁移成本 | 无 | 重写黑洞透镜（见 §2.4）；`Cargo.toml` 换 feature；渲染器选择和回退逻辑 |

### 2.3 "独显 → 集显 → CPU"在各平台上怎么落实

eframe 0.37 不会在渲染器之间自动回退：`run_native` 按 `NativeOptions::renderer` 分支，而 winit 的 `EventLoop`
每个进程只能建一次。所以**必须在 `run_native` 之前决定渲染器**：

```text
启动（gsdv-gui main，run_native 之前）
  instance = wgpu::Instance::new(InstanceDescriptor::new_without_display_handle())
  adapters = instance.enumerate_adapters(Backends::PRIMARY)          // 只枚举，不建 device，便宜
  选择规则（用户设置 / GSDV_GPU 环境变量可以覆盖）：
    有 DiscreteGpu            → Renderer::Wgpu，native_adapter_selector 选它
    否则有 IntegratedGpu      → Renderer::Wgpu，选它
    否则有 VirtualGpu / Other → Renderer::Wgpu
    只有 Cpu（lavapipe/WARP），或一个都没有
                              → Linux：Renderer::Glow（llvmpipe 也能把 UI 画出来）；
                                Windows：仍用 Renderer::Wgpu + WARP（没有可用的软件 GL）；
                                两种情况下 eguichart 都走 CPU 路径
  运行期：cc.wgpu_render_state 是 None，或 adapter.get_info().device_type == Cpu → eguichart 走 CPU 路径
```

- **macOS**：Metal 一定存在。双显卡 MacBook Pro 上，`HighPerformance` 会选 AMD 独显，系统自动切换显卡。
  这台机器只有 Iris Plus，两种偏好得到的都是它，所以独显分支只能在别的机器上验证。
- **Linux**：Vulkan 下 `HighPerformance` 在 PRIME 机器上选独显（需要驱动支持 render offload）。只有 llvmpipe / lavapipe 的
  虚拟机上会报告 `DeviceType::Cpu`，这时走回退。
- **Windows**：DX12 / Vulkan 按 DXGI 的 GPU 偏好选卡。没有显卡时只有 WARP，报告为 `Cpu`，走回退。
- 选中的 adapter 名称和类型写进日志，并在设置 / 关于页显示，方便用户确认"用的是哪块卡"。

### 2.4 黑洞透镜迁移（wgpu 下的成本）

egui-wgpu 的 `paint` 回调执行在绘制 surface 的那个 render pass 里面。`prepare` 和 `finish_prepare` 在这个 pass 开始之前，
那时屏幕还没画。**所以同一帧里读不到已经画好的 UI**，`copy_tex_sub_image_2d` 的做法没有直接的对应物。可选方案：

1. **只扭曲浮层自己拥有的内容**（推荐）：在 `prepare` 里用 egui 的 encoder 把哈基米贴图和一层程序化背景（星空 / 网格）
   画进离屏纹理，`paint` 里做透镜扭曲。视觉上不再扭曲底下真实的 UI 文字和线条，但没有延迟，代价也有界。
2. 延迟一帧：用 egui 的截图路径（eframe wgpu 在有截图请求时先渲染到中间纹理）拿上一帧画面。
   每帧都要请求截图并回读，代价大，不推荐。
3. 透镜保留在 glow 上：等于整个应用留在 glow，与推荐方案冲突。

这一项要用户拍板（§9 Q2）。用户选了"保留现有效果"，最终实现见 §2.6（以上三个方案都没有采用）。

### 2.5 推荐

推荐 **wgpu**。决定性的理由有四个，按重要性排列：

1. 资源可以在后台线程创建和上传，这直接满足"重活不进 UI 线程"。GL 做不到，1000 万点的 200 MB 上传在 glow 下只能占用 UI 线程。
2. 可以显式枚举和选择 adapter，在三个平台上用同一套逻辑实现"独显 → 集显 → CPU"，并且能报告选了哪块卡。
3. 有 compute 着色器（GPU M4、分箱、密度、前缀和）和 timestamp query（性能关卡可以测 GPU 时间）。
4. headless 离屏测试不用窗口，GPU 和 CPU 的对照图可以写成 `cargo test`。

代价：黑洞透镜要重新设计；启动时多约 0.3 s 建设备（可以和字体扫描并行）；二进制大约增加数 MB；
没有图表的界面（终端、编辑器）的帧时间要回归测一次，P0 的验收里包含这一项。

**用户需要决定的**：是否同意整个应用换成 wgpu（Q1），黑洞透镜的取舍（Q2），用电池时是否也坚持独显（Q3）。

### 2.6 P0 实施记录（2026-11-23）

**渲染器**：`eframe::Renderer::Wgpu`，glow / egui_glow 已删除（`glow` 只剩 wgpu-hal 在 Linux / Windows 上的 GLES 后端，
那是 llvmpipe 等软件 GL 的兜底，macOS 上不编译）。选卡在 `crates/gsdv-gui/src/workspace/gpu.rs`：`native_adapter_selector` 拿到 eframe
枚举的全部 adapter，只保留能呈现到窗口 surface 的，按 设备类型（独显 → 集显 → 虚拟 / 其他 → CPU 软件）→ 后端（Metal /
Vulkan / DX12 优先于 GL）→ 枚举顺序 排序，`PowerPreference::HighPerformance`，不看电池。一个都没有时 `run_native`
返回 `WgpuError::CustomNativeAdapterSelectionError`，gsdv 写 stderr 并弹原生错误框（`rfd`）后退出。选中的 adapter
写日志（`gsdv: GPU adapter: …`，`RUST_LOG=info` 时还列出全部候选），关于页的 "Graphics" 行显示。
这台机器：`Intel(R) Iris(TM) Plus Graphics (IntegratedGpu, Metal)`。

**同帧全屏后处理：选了 (a) 给 egui-wgpu 打小补丁，eframe 其余部分不动。** 评估过的方案：

| 方案 | 结论 |
|---|---|
| (c) 借 eframe 0.37 自带的中间纹理 | 只有截图路径会先画进 `CaptureState` 的纹理，再用 `texture_copy.wgsl` blit 到 surface，并且每帧都会做 GPU→CPU 回读；blit 没有钩子可换成透镜 shader。不可用 |
| 不打补丁、在回调里自己画 | `prepare` 拿不到本帧的 `ClippedPrimitive`，也拿不到 egui `Renderer`（`paint_and_update_textures` 持有它的写锁），没法把"透镜之前的 UI"重画一遍。不可行 |
| (b) 自己写 winit + egui-winit + egui-wgpu 循环 | 要重做 eframe 的视口、IME、剪贴板、截图、持久化、`App::logic` / `App::ui` 时序（uiloop 依赖这个时序）。风险最高 |
| **(a) vendored egui-wgpu + `[patch.crates-io]`** | 补丁约 200 行，只动 `renderer.rs`（`CallbackTrait::reads_backdrop`、`BackdropTexture`、`Renderer::render_range`）和 `winit.rs` 的 `Painter::paint_and_update_textures`。eframe、egui-winit、uiloop、IME、截图全部原样。**选这个** |

补丁的语义是"backdrop 回调"，比"整帧画完再后处理"更通用，也正好等价于 glow 版 `copy_tex_sub_image_2d` 的语义：

```text
一帧里没有 reads_backdrop 的回调 → 原来的单 pass，零额外开销（只多一次对 primitives 的线性扫描找回调）
有（取第一个，下标 k）：
  pass 1：primitives[..k] → 离屏 backdrop 纹理（与 surface 同尺寸、同格式；按视口缓存，尺寸变了才重建）
  pass 2：清空真正的目标（surface 或截图纹理）→ 回调 k 采样 backdrop 写满整个目标 → primitives[k+1..] 照常画在上面
```

所以透镜扭曲的是它之前画好的整屏真实 UI（同一帧、无延迟），之后画的哈基米和喵喵气泡不被扭曲，和 glow 版一样。
截图（`ViewportCommand::Screenshot`）走同一条路径，截到的图里也有透镜。MSAA / 深度缓冲两个 pass 都按原配置处理。
透镜本体在 `crates/gsdv-gui/src/workspace/gravity_lens.rs`：WGSL 与原 GLSL 逐行对应；坐标改成 y 向下（wgpu 纹理左上原点），
所以不再需要 glow 版的 y 翻转，切向量相应写成 `(r.y, -r.x)`，屏幕上的旋转方向不变。pipeline 在第一次进入休息时
懒创建（和 glow 版一样）。升级 egui 时要把补丁搬到新版本（`vendor/egui-wgpu/README.md` 写了步骤；
`git log -p -- vendor/egui-wgpu` 里紧跟 "pristine" 导入之后的那个提交就是全部改动）。

> 历史说明：以上 vendored egui-wgpu 补丁与 `[patch.crates-io]` 已在升级 egui / eframe 0.38 时删除。透镜现在由根窗口的官方 `App::output_hook`（`crates/gsdv-gui/src/workspace/app.rs`）把透镜之前的图形画进 GPU 纹理，再由 eframe 同帧合成（`crates/gsdv-gui/src/workspace/gravity_lens.rs`）；MSAA 采样数由宿主传入（`crates/vizgpu/src/context.rs` 的 `from_render_state(render_state, samples)`）。下文提到 vendor 补丁、`reads_backdrop`、`BackdropTexture`、`msaa_samples()` 的地方均为历史记录。

**触发透镜**：番茄钟进入休息（`PomodoroPhase::WaitingForRestQuiet` / `Resting`）时 `app_pomodoro.rs` 的
`pomodoro_cat_overlay` 调 `paint_pomodoro_gravity_lens`。最快的办法：store 里 `runtime_settings.pomodoro_enabled = true`、
`pomodoro_work_minutes = 1`，启动后等 60 秒；或者点右上角的 "Rest"（休息）按钮手动进入休息。

**帧时间**（`GSDV_FRAME_STATS=<文件>` 诊断，`crates/gsdv-gui/src/workspace/frame_stats.rs`）：

测量方法：release 构建，这台机器（i7-1068NG7 + Intel Iris Plus，Metal，macOS 15，ppp 2，窗口 1560×980 pt），
隔离的 HOME / store，诊断模式下每帧请求重绘（帧率被 gsdv 的帧上限限制在约 25 fps）。glow 与 wgpu 交替各跑 3 次，
每个视图 16 s，丢掉切换后的第一个 2 s 窗口（含截图），每格是 21 个窗口均值的平均。
"工作"= eframe 报告的整帧 CPU 时间减去 uiloop 帧闸门的等待（eframe 已扣除 vsync / present 等待）；
"渲染"= 再减去 `logic` + `ui`，即 tessellate + 渲染器自身。

| 视图 | 工作 avg / p95（glow） | 工作 avg / p95（wgpu） | 渲染 avg / p50（glow） | 渲染 avg / p50（wgpu） |
|---|---:|---:|---:|---:|
| 编辑器 | 9.26 / 10.96 ms | 9.32 / 11.21 ms | 0.94 / 0.87 ms | 1.21 / 0.93 ms |
| 终端（抽屉展开） | 12.25 / 14.54 ms | 12.13 / 14.26 ms | 2.21 / 2.15 ms | 2.28 / 2.25 ms |
| Agent | 12.10 / 14.55 ms | 11.80 / 13.92 ms | 2.17 / 2.13 ms | 2.19 / 2.30 ms |
| 预览（无图表） | 9.68 / 12.67 ms | 10.49 / 12.81 ms | 1.30 / 1.07 ms | 1.54 / 1.47 ms |

整帧工作时间在噪声范围内（各视图 ±0.8 ms，同一后端 3 次之间的波动也是这个量级；`ui` 部分与后端无关，波动同样有
0.3～0.6 ms）。渲染器本身 wgpu 多 0.05～0.3 ms（`Queue::submit` 被 eframe 算作 vsync 等待，不在数字里）。
进程 CPU 时间（每次约 70 s 的跑法）：glow 8.45 s、wgpu 7.56 s（平均）；常驻内存 glow 约 320 MB、wgpu 约 365 MB；
release 二进制 38.7 MB → 43.8 MB。

启动（`run()` 开始到第一帧画完，3 次中位数）：glow 354 ms、wgpu 319 ms（第一次 `ui`：281 / 263 ms）。
wgpu 的 Metal device 创建没有让启动变慢；GL context 的创建本来也不便宜。

透镜生效时（休息阶段，Agent 视图，2 s 窗口均值，去掉第一个）：渲染 glow 0.98～1.58 ms、wgpu 0.76～1.31 ms；
工作 glow 8.7～11.4 ms、wgpu 8.4～10.1 ms。backdrop 多出的一次全屏 pass 在 CPU 侧看不出来（GPU 侧是
3120×1960 的一次全屏采样，Iris Plus 上远小于一帧）。

### 2.7 P0 余下部分与 P1 实施记录（2026-11-23）

**P0 余下部分（eguichart）：**

- feature `gpu`（官方 `egui-wgpu` 0.38、`wgpu` 30、`bytemuck`、`pollster`；
  打开 `egui/bytemuck` 让 egui 的 `Vertex` 可以直接 `cast_slice`）。gsdv 依赖 eguichart 时打开它，所以
  `cargo test --workspace` / `clippy --workspace` 覆盖 GPU 代码。
- `crates/eguichart/src/gpu/mod.rs` 的 `ChartGpu`：device / queue（与 egui-wgpu 共用：`from_render_state`，O(1)；
  或 `headless()`：枚举 adapter，独显 → 集显 → 虚拟 / 其他 → 软件，Metal / Vulkan / DX12 优先于 GL，与 `crates/gsdv-gui/src/workspace/gpu.rs`
  同一规则）、`AdapterInfo`、目标格式、MSAA 采样数、pipeline 缓存（第一次用到时编译，之后取缓存；`warm_up` 供后台预编译）、
  `upload_mesh`、`render_meshes`（离屏画 + 读回 RGBA，headless 测试和以后的 gpu_parity 用）。P0 只有一条顶点色三角形
  pipeline（egui 顶点格式、逻辑像素坐标、与 egui-wgpu 相同的预乘 alpha 混合，gamma 空间输出），点 / 线等 SDF pipeline 从 P2 起加。
- headless 骨架 `crates/eguichart/tests/gpu_headless.rs`：画一个方块并读回（中心是图元颜色、角上是底色）、半透明叠加按
  egui 的预乘 gamma 空间混合（§7.3 "颜色空间"风险的校验）、pipeline 缓存命中。没有 adapter 时打印 `no wgpu adapter: …`
  后跳过。这台机器：`Intel(R) Iris(TM) Plus Graphics (IntegratedGpu, Metal)`，mesh pipeline 编译约 56 ms，缓存命中约 1 µs。
- 动画唤醒：`Anim::next_frame` 在动画进行中返回 `now`（"立即"），实际节奏交给宿主帧上限（gsdv 是 uiloop 的
  `max_frame_rate`，`EguiFrames::begin_ui` 等到帧时间才画），不再固定 8 ms。
- `offscreen.rs` 里过时的 egui_glow 注释改成 egui-wgpu（非 sRGB 帧缓冲上 gamma 空间混合）。
- bench 分列：`cargo run --release -p eguichart [--features gpu] --example bench` 在原来的整帧表之后输出
  prepare / layout / 场景构建（记录 IR）/ 细分 / egui 细分 / 上传（`--features gpu`）六列，以及 UI 线程 `show_scene` 表（见下）。
- 面积带状三角化在此之前已经完成（`canvas.rs` `triangulate_band`，256 点以上的 x 单调多边形按竖条切梯形），这次没有再动。
- gsdv 里还没有创建 `ChartGpu`：P1 只有 CPU 后端，没有消费者；P2 在 app 创建时 `ChartGpu::from_render_state`，
  后台 `warm_up` 后发 `ChartGpuReady`（§5.1）。

**P1（场景 IR + 后台布局）：**

- `scene.rs`：`trait Sink<'a>`（方法与原 `Canvas` 一致，另加 `fonts` / `metrics` / `images` / `alpha` / `line_height` / `clip`
  的读写与 `append_mesh`）；`TessSink`（原 `Canvas`，保留 `Canvas` 别名，CPU 路径与离屏参照）；`SceneSink` 把图元记录成
  `SceneIr`（`Prim` 列表：裁剪、不透明度、填充、多环填充、渐变、描边、圆、矩形、已定位的文字 / 图片形状、`fill_with` 的预细分网格），
  `SceneIr::replay` 可以重放到任意 `Sink`。`shape`、`paint`、`axis`、`legend`、`label`、`gtree`、`liquid`、`tooltip` 全部改成
  `&mut dyn Sink<'_>`。文字排版、图片四边形、`fill_with` 抽成两个 Sink 共用的函数，所以两条路径产出的形状一致。
- `build.rs`：`SceneJob`（`Arc<Prepared>`、尺寸、原点、交互状态、ppp、布局参数、图片仓库；`Send`，克隆便宜）→
  `SceneJob::build(fonts)`（任意线程；布局 + 细分，`with_ir(true)` 时先记录 IR 再重放细分）→ `ChartScene`（布局、
  已平移到请求原点的形状、可选 IR、缺图、各阶段耗时）。`Chart::build_scene` 是它的别名。样式变化（悬停、选中）复用布局，只重画。
- `Chart::show_scene`（UI 线程）：场景不过期时只做 `Arc` 克隆 + `painter.add`；原点变了（滚动）平移一份并按原点缓存。
  场景过期时按**混合策略**（§9 第 5 条）：估计耗时 ≤ 同步预算（`DEFAULT_SYNC_BUDGET` = 800 µs）就在同帧构建（小图 resize
  没有延迟）；否则放进 `ChartResponse::build` 交给宿主后台构建，期间继续画旧场景（大图晚 1～2 帧）。估计用这张图自己上一次
  完整构建的耗时按行数比例缩放；没有历史时按 150 µs + 4 µs / 行，第一次构建（冷缓存）的实测值不超过这个默认估计；之后变快立即采信、
  变慢按一半平滑。
- 后台协议：`Chart::begin_build`（同时只有一个；进行中时 `show_scene` 不再给任务，结果回来后按最新输入再给一次，相当于只保留最新请求）、
  `accept_scene`（O(1)；按全局递增的代数丢弃过期结果）、`abandon_build`（任务失败）。被替换的旧场景 / 旧布局在一个常驻的
  `eguichart-drop` 线程上释放：1 万点散点的旧网格有几十 MB，原来在事件处理里释放要 6.8 ms。
- `SceneParams`（`Chart::scene_params`：上一次 `show_scene` 的位置、尺寸、ppp + 交互状态）：数据在后台 prepare 的宿主在同一个
  后台任务里接着构建场景。
- 动画：数据变化的 update 动画、enter 动画只在"逐帧插值细分在同步预算内"的小图上播放；动画帧仍在 UI 线程插值细分（P6 已搬到 GPU，§2.16）。
- gsdv：`MarkdownChartCommand::BuildScene` → 处理函数 `MarkdownCharts::begin_scene` 后 `spawn_chart_scene_build`
  （`background_runtime` + `spawn_blocking`，文字排版用 egui `Context`）→ `AppEvent::ChartSceneReady { owner, generation, scene }`
  → `accept_scene`。`owner` 是 `ChartSceneOwner::{Markdown, LivePanelMarkdown, LivePanelChart}`。Live Panel 的流式图表同样
  走 `show_scene` + `LivePanelViewEvent::ChartBuildScene`；流式追加的 `AppendChart` 请求带上 `SceneParams`，后台在 push + prepare
  之后接着构建场景，`ChartAppended` 换入时一并 `accept_scene`，UI 线程不再布局。命令只在 egui 不丢弃的 pass 投递（multipass 规则不变）。

**验收：**

- CPU 路径 PNG 逐字节相同：`/tmp/g2-resolved-v4` 的 429 个 G2 示例（`gallery`，`TERMCHART_IMAGE_CACHE=/tmp/g2-images`）
  在 master（244579a）和本分支各渲染一遍，429 张 PNG 全部 `cmp` 相同（Sink 重构后和场景构建后各比一次）。另有测试
  `scene_ir_replays_byte_identical_to_direct_tessellation`（6 种图：IR 重放 == 直接细分）与
  `background_scene_matches_synchronous_paint`（后台线程构建 == 同步 `paint`）。
- termchart 终端输出不变：v4 画廊 100×30（`TERMCHART_IMAGE_CACHE=/tmp/g2-images`）master 与本分支逐字节相同（termchart 没有改动）。
- UI 线程关卡（`perf_gates.rs` `background_scene_ui_thread_first_frame_and_relayout_stay_under_200us`）：场景在后台构建时，
  重新布局那一帧、场景到达后的第一帧（`accept_scene` + `show_scene`）、静止帧 p99 都 < 200 µs；另有
  `hybrid_relayout_keeps_small_charts_synchronous`（3 行的小图估计在预算内、10 万点面积超出）。

UI 线程成本（release，960×540，`show_scene` 本身；这台机器 load 约 2.7）：

| 场景 | 之前：UI 线程上的重新布局（layout + 细分，ppp 2，p50） | 之后：重新布局帧 p50 / p99 | 之后：场景到达后第一帧 p50 / p99 | 之后：静止帧 p50 / p99 |
|---|---:|---:|---:|---:|
| 300 柱（5 色） | 1.28 ms | 6.6 / 16.9 µs | 10.8 / 18.2 µs | 6.6 / 8.4 µs |
| Top 20（300 行，groupX + sortX + 标签） | 0.27 ms（另有 prepare 0.57 ms） | 4.8 / 4.9 µs | 8.8 / 9.6 µs | 4.6 / 4.6 µs |
| iperf3 流（300 行，5 系列） | 0.71 ms | 3.2 / 5.1 µs | 7.6 / 47.5 µs | 2.9 / 3.7 µs |
| 1 万点散点 | 39.5 ms | 3.1 / 3.5 µs | 17.4 / 50.2 µs | 2.0 / 2.2 µs |
| 1 万点面积 | 5.2 ms | 2.7 / 3.3 µs | 12.0 / 18.0 µs | 1.9 / 2.1 µs |
| 10 万点面积 | 7.9 ms | 3.0 / 3.3 µs | 16.4 / 18.4 µs | 2.0 / 2.2 µs |
| 100 万点折线 | 19.5 ms | 3.2 / 3.5 µs | 18.8 / 53.4 µs | 1.9 / 2.2 µs |

"之前"一列是同一场景 layout + 细分的 p50（下表），原来都在 UI 线程上；egui 自己的细分（`Context::tessellate`，
每帧都做，与本改动无关）不在两边的数字里。

场景构建分列（后台；release，960×540，ppp 2，p50；上传 = 把 egui 细分后的网格 `create_buffer_init` 到 Iris Plus 并等完成）：

| 场景 | prepare | layout | 场景构建（IR） | 细分 | egui 细分 | 上传 | 上传字节 | 顶点 | 图元 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 300 柱 | 0.25 ms | 1.00 ms | 0.17 ms | 0.28 ms | 0.07 ms | 1.20 ms | 403 KB | 11.7 k | 680 |
| Top 20 | 0.57 ms | 0.18 ms | 0.04 ms | 0.09 ms | 0.02 ms | 0.74 ms | 130 KB | 4.0 k | 97 |
| iperf3 流 | 0.38 ms | 0.43 ms | 0.04 ms | 0.28 ms | 0.07 ms | 1.10 ms | 372 KB | 10.6 k | 53 |
| 1 万点散点 | 3.6 ms | 21.8 ms | 4.0 ms | 17.7 ms | 18.0 ms | 29.5 ms | 26.1 MB | 688 k | 10 035 |
| 1 万点面积 | 3.6 ms | 4.0 ms | 0.06 ms | 1.21 ms | 0.21 ms | 1.83 ms | 961 KB | 27.1 k | 33 |
| 10 万点面积 | 4.6 ms | 6.5 ms | 0.09 ms | 1.42 ms | 0.20 ms | 1.35 ms | 987 KB | 27.9 k | 33 |
| 100 万点折线 | 12.5 ms | 18.5 ms | 0.04 ms | 0.96 ms | 0.13 ms | 1.23 ms | 565 KB | 15.3 k | 27 |

散点那一行就是 P2 要解决的问题：1 万个圆在 ppp 2 下细分成 69 万个顶点（26 MB），layout 里每个点一个 `Element` 也要 22 ms。

**和设计的出入 / 留给后面的事：**

- CPU 路径的 `ChartScene` 直接带细分好的 `Output`（后台细分），IR 只在 `with_ir(true)` 时记录（CPU 路径不付记录的代价）。
  P2 的 GPU 后端让 gsdv 的任务打开 IR，按 `Prim` 分流到 GPU pipeline。
- 文字在 IR 里是已定位的 `Shape::Text`（galley 在后台排好，`Arc<Galley>`）；没有做"UI 线程从缓存取 galley"。
  后台用 egui `Context` 排版会和 UI 线程争 fonts 锁（§7.3），这次没有测锁等待。
- 旧场景在 UI 线程上的平移：场景按请求时的原点构建，原点不变（不滚动）时零拷贝；滚动时每个新原点平移一份（O(顶点)），
  比原来每次滚动都重新细分便宜，但大图滚动时仍随顶点数增长，GPU 路径（uniform 平移）才能真正 O(1)。
- 动画帧仍在 UI 线程插值 + 细分，只在小图上开（P6 已做，§2.16）。
- 每张图同时只有一个后台构建；没有 LRU 释放不可见图的场景（§5.2 / §6.4，P5 随层缓存一起做）。


### 2.8 P2 实施记录（2026-11-23）：点、线上 GPU

**图元分流（`crates/eguichart/src/gpu/scene.rs`）**：后台把场景 IR 编译成常驻 GPU buffer，UI 线程只录制命令。

| 图元 | 去向 |
|---|---|
| 点标记（新的 `Prim::Markers`：G2 point 的全部 shape —— circle、square、diamond、triangle、triangleDown、hexagon、bowtie、line、cross、tick、plus、hyphen 及 hollow 版）、`Prim::Circle` | 点 SDF pipeline（`points.wgsl`，实例化四边形，28 B / 点；圆走无数组的快路径） |
| `Prim::Stroke`（mark 的线、trail 以外的线类、轴线、网格线、刻度线、图例线） | 线段 pipeline（`segments.wgsl`，48 B / 段）：斜接连接，比直角更尖的接合处按 egui 的规则在凸侧切平；butt / round / square 端头；虚线在后台按 CPU 路径的 `dash_path` 切成实线段；尖角（> ~150°）断开与 CPU 共用 `split_sharp` |
| 其余几何（多边形、矩形、渐变、`fill_with` 网格；P3 起换成 SDF） | 后台用 `TessSink` 细分，网格 pipeline 画 |
| 文字、图片、宿主形状 | egui 形状，和 GPU 层按原顺序交替提交（`SceneLayer::Gpu` / `SceneLayer::Shapes`；一个 GPU 层 = 一个 paint 回调） |

`symbol_styled` 把 hollow / 线类形状解析成 `Marker`（填充 / 描边已定），经 `Sink::marker` 交给 sink：`SceneSink` 记录成
`Prim::Markers`（连续的标记合成一批），`TessSink` 不认领、照旧画多边形 / 圆 / 线段，所以 CPU 路径逐字节不变。

**ShaderCoord / ShaderScale（直角坐标）**：三条 pipeline 共用一个 32 B 的视图统一变量
`屏幕位置 = translate + 局部位置 × scale`。几何按图表局部坐标上传一次；滚动只改 `translate`（P1 的"滚动时整份平移"没有了），
大图 resize 期间旧场景按 `scale` 拉伸到新尺寸（文字晚 1～2 帧，§9 第 5 条）。直角坐标下任意单调比例尺（linear / log / pow /
sqrt / time / band）的定义域窗口变化在像素空间都是仿射的，所以缩放平移以后（P7）也只改这两个量；标记大小和线宽是屏幕尺寸，
不随 `scale` 变。和 §3.3 的出入：实例里存的是 termchart 已经映射好的局部像素坐标，不是原始数据值 —— 对直角坐标两者等价，
省掉 shader 里的比例尺分支；极坐标留给 P3。

**层缓存（§3.6，提前做了最小版本）**：一层超过 2 万实例时，`prepare` 里用 egui 的 encoder 把这一层画进图表大小的透明纹理
（物理像素），`paint` 只贴图（`blit.wgsl`，位置取整到物理像素）。预乘 alpha 的 over 满足结合律，所以和直接画等价
（`gpu_parity` 的 `scatter_30k_cached` 覆盖）。键是（像素尺寸、拉伸、ppp）；平移（滚动）不失效。没有它的话，100 万点散点
每一帧都要全量重画（Iris Plus 上约 90 ms GPU）。

**宿主（gsdv）**：启动时 `ChartGpu::from_render_state`（与 egui-wgpu 共用 device / queue），在 `background_runtime` 上
`warm_up`（四条 pipeline），完成后发 `AppEvent::ChartGpuReady`；处理函数只记下 `ChartGpu`，Markdown 预览
（`ChartRenderContext::with_gpu`）与 Live Panel 在渲染时交给图表（`Chart::set_gpu`，变化时才设），图表下一帧按 GPU 重建场景。
软件 adapter、没有 wgpu 渲染状态、`GSDV_CHART_GPU=0` 时不启用（CPU 路径，和以前一样）。`AppEvent` 带上 wgpu 句柄后，
证明它 `Send + Sync` 要越过默认的递归深度，`src/bin/gsdv-gui.rs` 设了 `recursion_limit = "256"`。

**空间索引（§3.7）**：`crates/eguichart/src/index.rs` 的 `SpatialIndex`：每个视图一张均匀网格（格边 4～64 px，按密度和
外框分位数取），小图元登记一次、查 2×2 格；中等图元登记到覆盖的格；覆盖超过网格 1/4 的（系列折线、面积、大多边形）放进
每次都测的"大"列表；每格 id 降序，多路归并后第一个命中即返回。`layout` 结束时图元超过 2000 才建（后台），存在
`Plan::index`；`interact::pick` 有索引时查索引，结果与线性扫描（`interact::pick_linear`）逐点相同（散点、折线 + 点、
堆叠柱、饼图的随机点对拍测试）。20 万点散点拾取 p50 / p99：168 µs / 16.4 ms → 1.1 / 38 µs；建索引 10 万点 9 ms、
100 万点 253 ms（读 100 万个分散在堆上的 `Element`，主要是缓存未命中；只占这张图布局时间的约 2%）。

**M4 改到物理像素列（§3.10）**：termchart `GeomCtx::pixel_ratio` / `build_elements_with(ElementOptions { pixel, pixel_ratio })`
（原 `build_elements` 保留为 ratio 1 的包装，终端路径不变）；eguichart `LayoutOptions::pixel_ratio` 由场景构建 / `paint` 按
ppp 设置，计入布局缓存键（ppp 变化会重新布局）。ppp 2 的屏幕上大折线 / 面积保留约两倍的点，光栅化无损。
`stat::M4Pyramid`（O(n) 构建，块 + 线段树，`query(x0, x1, buckets)` 与 `m4` / `m4_by` 选出的行逐行相同，随机对拍测试）
已提供，但**没有接进布局**：几何用的是随比例尺定义域变化的归一化值，按原始数据缓存的金字塔的桶边界与 `m4` 不能逐位相同；
每次布局现建一个（约 20 ms）比一次 `m4` 扫描（约 7 ms）还慢。100 万点、1920 桶：全范围查询约 0.75～1.8 ms，10% 窗口约 0.4 ms
（`m4` 扫描 7 ms / 0.8 ms）。接进去要等缩放 / 平移走 uniform（P7）时按原始数据缓存。

**验收：**

- `gpu_parity`（`crates/eguichart/tests/gpu_parity.rs`，headless：CPU = 软件光栅，GPU = 和应用同一条路径——GPU 场景的
  paint 回调 + `egui_wgpu::Renderer` 画文字，`offscreen::GpuOffscreen`）。分数口径与 `compare.rs` 相同，阈值：容差分 ≤ 0.01、
  严格分 ≤ 0.12（文字在软件光栅和 GPU 采样下本来就有差异）。这台机器（Iris Plus，Metal）：

  | 用例 | 严格分 | 容差分 | 点 / 线段实例 | GPU 层 / 层 |
  |---|---:|---:|---:|---:|
  | 12 种 shape × 实心 / hollow（ppp 2） | 0.024 | 0.0001 | 48 / 0 | 1 / 1 |
  | 同上，默认 hollow（不给 fill） | 0.025 | 0.0004 | 48 / 0 | 1 / 1 |
  | 同上，ppp 1 | 0.034 | 0.0008 | 48 / 0 | 1 / 1 |
  | 2000 点散点（3 色、半透明） | 0.034 | 0.0010 | 2003 / 546 | 5 / 10 |
  | 3 万点散点（走层缓存） | 0.012 | 0.0005 | 30003 / 602 | 5 / 10 |
  | 4 系列折线 + 虚线 + 点（ppp 2 / 1） | 0.065 / 0.015 | 0.0034 / 0.0004 | 164 / 941 | 6 / 12 |
  | 8 px 半透明粗线、尖角、圆端头 | 0.062 | 0.0087 | 0 / 603 | 2 / 4 |
  | 柱（网格）+ 折线 + 点 + 标签 | 0.019 | 0.0046 | 12 / 313 | 3 / 6 |

  剩下的差异：圆端头在 CPU 路径是另加的圆（半透明时与线身叠两次），GPU 是 SDF（不叠）；文字在两种光栅下的灰度。
- 关卡 `crates/eguichart/tests/gpu_perf_gates.rs`（release，`--features gpu`）：100 万点散点（960×540，ppp 2 计 GPU 时间）：

  | | 之前（P1，CPU 路径） | 之后（GPU） |
  |---|---:|---:|
  | 静止帧，UI 线程 `show_scene` p50 / p99 | P1 只测到 1 万点：2.0 / 2.2 µs，但 egui-wgpu 每帧还要细分、上传 26 MB / 69 万顶点的网格 | 2.0 / 2.3 µs（关卡：p50 ≤ 80 µs、p99 < 200 µs） |
  | 场景到达后的第一帧（`accept_scene` + `show_scene`） | — | 54 + 23 µs（关卡 < 400 µs） |
  | 后台构建（layout / 记录 / 编译 / 上传） | 1 万点：layout 21.8 ms + 细分 17.7 ms，69 万顶点；按比例 100 万点约 7000 万顶点、2.6 GB，不可用 | 3.2 s（2.8 s / 0.39 s / 29 ms / 33 ms），GPU buffer 28 MB |
  | GPU：全量重画（缓存失效那一帧） | — | 约 90 ms（填充率：100 万个 19 px 见方的四边形） |
  | GPU：静止帧（层缓存贴图 + 其余 1008 条线段） | — | 约 1.0 ms（提交到完成的墙钟；这块 Iris Plus 没有 `TIMESTAMP_QUERY`） |

  后台的 2.8 s 全在 100 万个 `Element` 的布局上（每个点一个带 tooltip 字符串的 `Element`）——这就是列式快路径要解决的，
  本阶段没有做（见下）。
- CPU 路径 PNG：`/tmp/g2-resolved-v4` 429 张与 master 逐字节相同（标记 IR 之后、合并空间索引与 M4 之后各比一次；
  画廊按 ppp 1 渲染，M4 桶数不变）。
- termchart v4 画廊 100×30：与 master 逐字节相同（除 `report.md` 的耗时列）。
- 应用实测（release，隔离 HOME / store，1560×980 pt 窗口，ppp 2，`GSDV_FRAME_STATS`，2 s 窗口，加载完以后）：
  文档含 30 万点散点 + 15 万点折线（12 MB Markdown）。

  | 路径 | 散点出现（从启动） | work 均值 / p95 | render 均值 / p95 |
  |---|---:|---:|---:|
  | 无图表文档（基线） | — | 7～11 / 10～13 ms | 0.7～1.6 / 1.0～2.8 ms |
  | GPU | 3.8 s | 13.5～15.7 / 16.5～17.7 ms | 0.96～1.1 / 1.1～1.9 ms |
  | CPU（`GSDV_CHART_GPU=0`） | 8.7 s | 390～530 / 410～600 ms | 386～520 / 404～590 ms |

  CPU 路径散点出现后约 2.5 fps（egui 每帧细分、上传几千万顶点）；GPU 路径 render 与无图表时相当。work 里多出的
  4～5 ms 是 `ui`（这篇 12 MB 文档的预览排版），不在图表。截图（浅色 / 深色，docs/charts.md、30 万点文档、
  1.5 万 / 3 万点对照、Live Panel showcase）在 `/tmp/gpu-p2/shots/`，逐张看过；`tests/e2e/third_party/tui_live_panel.sh` 通过。
- 画廊两个后端（G2 集成测试快照 344 张，`compare --backend cpu|gpu`）：GPU 不差于 CPU。

  | 后端 | 容差分均值 | 中位数 | p90 | <0.1 | 0.1–0.2 | 0.2–0.3 | 0.3–0.5 | ≥0.5 | 严格分均值 |
  |---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
  | CPU | 0.073 | 0.035 | 0.204 | 256 | 53 | 23 | 12 | 0 | 0.341 |
  | GPU | 0.072 | 0.034 | 0.200 | 259 | 50 | 24 | 11 | 0 | 0.338 |

  官网示例 429 个用 GPU 后端也全部渲染（0 错误 0 崩溃，5 个空图与 CPU 相同）。

**和设计的出入 / 留给后面的事：**

- （P3 已补上，见 §2.11）**termchart 列式快路径（point / line）没有做**。100 万点散点在后台的布局要 2.8 s、内存里有 100 万个 `Element`；
  UI 线程与 GPU 已经与 N 无关，但"打开文档到看见图"取决于它。做法见 §3.2 末：大 mark 不建 `Element`，tooltip 按行现算，
  拾取走空间索引的列式版本。P3 开头先做这个。
- trail（变宽线）仍是 CPU 细分的多边形（走网格 pipeline），没有用线段 pipeline 的变宽。（§2.10 已做：trail pipeline。）
- 文字和 GPU 层严格按原顺序交替，一张折线图约 6 个 GPU 层（6 个 paint 回调）；文字下沉 / 上浮合并层没有做（每个回调的 CPU 成本是
  微秒级，暂不需要）。（§2.10 已做：不相交的文字挪到后一个 GPU 层之后，GPU 层合并。）
- 层缓存在 paint 回调的 `prepare` 里分配纹理（只在尺寸、ppp、拉伸变化时），没有按 §5.2 放到后台；没有 LRU。
  缓存用自己的 encoder 画并立即提交，不录进 egui 的帧 encoder：eframe 在 `prepare` 之后还可能跳过这一帧
  （`get_current_texture` 失败，`SurfaceErrorAction::SkipFrame`），帧 encoder 被丢弃，缓存却已标成有效——
  应用里第一版就是这样整层消失的（headless 测试从不跳帧，所以没发现）。`gpu_parity` 现在有"图表不在原点 + Bgra8Unorm +
  先跳过一帧"的用例。
- 点 SDF 的四边形按 `r + 描边 + 1.5 px` 外扩，100 万点全量重画是填充率受限（约 90 ms）；过绘严重时应切密度模式（P5）。
- 软件 adapter 一律走 CPU 路径（没有做"软件 adapter 上限制实例数"的降级）。

### 2.9 P3 实施记录（2026-11-23）：矩形、扇形、面积、多边形

**图元分流（在 §2.8 的表上增加）：**

| 图元 | 去向 |
|---|---|
| `Prim::Rect`（interval / cell / rect 的直角矩形、图例与标签背景） | 圆角矩形 SDF pipeline（`rects.wgsl`，48 B / 实例）：四角半径各自独立，填充 + 描边 |
| 极坐标 interval（饼、环、玫瑰、径向柱、弧；新的 `Sink::sector` / `Prim::Sector`） | 扇形 SDF pipeline（`sectors.wgsl`，56 B / 实例）：内外半径、起止角、圆角 |
| 面积 | 不变：后台 `TessSink` 的 O(n) 带状三角化 + 1 px 羽化环（不经过 epaint 的细分器），网格 pipeline |
| 多边形（`Fill` / `FillRings`：polygon、地图、漏斗 / 金字塔、桑基 / 弦图的带、自定义 path、箱体） | 不变：后台 `canvas::fill_polygon` / `fill_rings`（凸多边形扇形、x 单调的长多边形带状、其余 mapbox earcut（`earcut` crate，已有依赖，MIT / Apache）带洞），1 px 羽化环，网格 pipeline |

- **矩形**不加 `Sink` 钩子：`Prim::Rect` 已经存在，编译时按 egui `tessellate_rect` 的规则在后台算好几何——描边盖住填充时
  改成描边色的填充；按物理像素取整（`Stroke::round_rect_to_pixel` 的奇偶规则）；Middle 描边外扩一半、非零圆角加
  `w/2 + 0.4` 且至少 `w + 0.1`、再按外框短边一半夹住——shader 只算外框与内缩 `w` 的两个圆角矩形 SDF。egui 把宽或高
  ≤ 2 个羽化宽度的无描边矩形画成线段（细于 1 像素时按宽度变淡），这种细矩形仍走 CPU 细分（直方图的细柱），保持一致。
  超大矩形（> 10⁵ px，背景）先裁到可见区附近，避免 shader 里 f32 精度不够。
- **扇形**：`shape.rs` 的极坐标分支先照旧算多边形，`shape::sector_of` 从多边形反推（圆心距离的最小 / 最大值、沿多边形展开的
  角度范围），面积与扇形公式相差超过 1% 就不是（鱼眼、螺旋），照旧画多边形；渐变填充、虚线描边也照旧。`SceneSink`
  记录成 `Prim::Sector`（同时保存多边形与线型，重放到 `TessSink` 时画多边形，所以 IR 重放仍逐字节相同），`TessSink` 不认领。
  SDF：环（|r - rm| - rw）与楔形（到两条半径射线的距离）求交，两者的边处处正交，角上取欧氏合成；圆角按 d3
  `arc().cornerRadius`：内缩 `cr` 再外扩 `cr`，`cr` 夹到环宽一半、窄扇形按内切圆。包围盒取两条半径边的端点与外弧经过的
  坐标轴方向，覆盖范围不是整个圆。
- **和设计的出入**：没有做"极坐标 uniform"，圆心放在每个实例里（8 B）——同一个场景可以有多个极坐标视图（分面、
  spaceLayer、弦图），uniform 需要每个视图一个 bind group；实例仍是图表局部像素，32 B 视图统一变量照常生效（拉伸时距离按
  平均缩放换算）。**G2 的 `radius`（圆角扇形）只在 GPU 路径生效**：CPU 路径从来没画过极坐标圆角，CPU PNG 要求逐字节不变，
  所以没有补；`inset`（d3 `padAngle`）两条路径都没做。
- 面积与多边形本来就在后台编译时用 `TessSink` 三角化（P2），这一步只核对了路由与正确性（凹多边形、带洞、MultiPolygon 的
  对照用例）。箱体、漏斗、桑基 / 弦图的带是多边形（网格 pipeline）；link / vector 是线段 pipeline。

**层缓存（§3.6、§5.2、§6.4，P2 遗留）**：实例多的层在 `GpuScene::upload`（后台，场景到达时）按图表尺寸 × ppp 分配纹理，
`prepare` 里只在内容还没画时画一次（仍用自己的 encoder 立即提交，跳帧安全）。键（尺寸、拉伸、ppp）和分配时不同
（resize 拉伸期间）就不缓存、直接画，不在回调里分配。`ChartGpu` 上有全部图共用的 `CacheBudget`：64 MB，超出时回收
最久没画的图的纹理（滚出可见区的图不再画，最先被回收）；被回收的图再被画时才在 `prepare` 里重新分配（例外）。
`ChartGpu::layer_cache_bytes` 给出当前占用。

**验收：**

- `gpu_parity` 新增用例（480×300，ppp 2 / 1；阈值同 P2：容差分 ≤ 0.01、严格分 ≤ 0.12）：

  | 用例 | 严格分 ppp 2 / 1 | 容差分 ppp 2 / 1 | 点 / 线段 / 网格顶点 / 矩形 / 扇形（ppp 2） | GPU 层 / 层 |
  |---|---:|---:|---:|---:|
  | 柱：上圆角 8 + 1.5 px 描边 + 半透明 | 0.012 / 0.001 | 0.0006 / 0.0000 | 0 / 300 / 0 / 10 / 0 | 2 / 4 |
  | 堆叠柱（radius 3） | 0.012 / 0.006 | 0.0014 / 0.0016 | 3 / 298 / 0 / 24 / 0 | 5 / 10 |
  | 分组 + 转置（白描边） | 0.023 / 0.020 | 0.0052 / 0.0066 | 3 / 148 / 0 / 24 / 0 | 5 / 10 |
  | cell 热力图（inset 1） | 0.017 / 0.014 | 0.0031 / 0.0047 | 0 / 24 / 46884 / 98 / 0 | 7 / 14 |
  | rect 直方图（binX） | 0.009 / 0.008 | 0.0022 / 0.0038 | 0 / 482 / 0 / 26 / 0 | 2 / 4 |
  | 饼（白描边） | 0.000 / 0.004 | 0.0000 / 0.0000 | 0 / 0 / 0 / 0 / 7 | 1 / 1 |
  | 环（innerRadius 0.55） | 0.011 / 0.022 | 0.0011 / 0.0020 | 0 / 0 / 0 / 0 / 7 | 1 / 1 |
  | 玫瑰（描边） | 0.021 / 0.014 | 0.0009 / 0.0007 | 0 / 403 / 0 / 0 / 10 | 2 / 4 |
  | 径向柱（半圈） | 0.081 / 0.115 | 0.0024 / 0.0029 | 0 / 15 / 0 / 0 / 10 | 2 / 4 |
  | 堆叠面积 | 0.020 / 0.016 | 0.0016 / 0.0016 | 3 / 574 / 720 / 0 / 0 | 5 / 10 |
  | 凹多边形 + 描边 | 0.005 / 0.007 | 0.0003 / 0.0005 | 2 / 446 / 22 / 0 / 0 | 4 / 8 |
  | boxplot | 0.049 / 0.007 | 0.0028 / 0.0004 | 3 / 320 / 24 / 0 / 0 | 5 / 10 |
  | 漏斗 | 0.000 / 0.000 | 0.0000 / 0.0001 | 0 / 0 / 56 / 0 / 0 | 1 / 1 |
  | link（无轴） | 0.002 / 0.006 | 0.0000 / 0.0000 | 0 / 3 / 0 / 0 / 0 | 1 / 1 |
  | vector（无轴） | 0.022 / 0.047 | 0.0000 / 0.0000 | 0 / 12 / 0 / 0 / 0 | 1 / 1 |
  | 桑基 | 0.005 / 0.003 | 0.0002 / 0.0002 | 0 / 20 / 6192 / 0 / 0 | 1 / 2 |
  | 弦图 | 0.013 / 0.001 | 0.0010 / 0.0001 | 0 / 10 / 15474 / 0 / 0 | 5 / 10 |
  | 地图：带洞 Polygon + MultiPolygon | 0.007 / 0.017 | 0.0004 / 0.0016 | 0 / 57 / 34 / 0 / 0 | 1 / 1 |

  "图表不在原点 + Bgra8Unorm + 先跳过一帧"新增：2.56 万个圆角矩形（走层缓存）0.065 / 0.0000，饼 0.0001 / 0.0000，
  带洞地图 0.007 / 0.0004，桑基 0.005 / 0.0002。显存预算：三张 1600×1000 @2x（每张缓存 25.6 MB）依次画完后占用 51.2 MB
  （最早那张被回收），它再被画时重新分配，与 CPU 对照 0.0125 / 0.0000。

  说明：link / vector 用 `axis: false`——内容只有几条线，带轴时严格分由刻度文字（软件光栅 vs GPU 采样）主导。
  径向柱严格分偏高：真实几何里相邻环之间有 0.8 px 的间隙，SDF 画出了间隙；CPU 多边形在环与环之间反而重叠约 1 px
  （半透明处偏深），差异在 CPU 一侧，没有改（CPU 要求逐字节不变）。缓存热力图用不透明填充：几个物理像素大小的半透明
  矩形在 epaint 里填充羽化与内侧描边重叠（叠两次、偏深），SDF 没有重叠。
- CPU 路径 PNG：`/tmp/g2-resolved-v4` 429 张与 master 逐字节相同。
- 官网示例 429 个用 GPU 后端：成功 424、空图 5（与 CPU 相同）、错误 0、崩溃 0。
- 画廊两个后端（G2 快照 344 张）：

  | 后端 | 容差分均值 | 中位数 | p90 | <0.1 | 0.1–0.2 | 0.2–0.3 | 0.3–0.5 | ≥0.5 | 严格分均值 |
  |---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
  | CPU | 0.073 | 0.035 | 0.204 | 256 | 53 | 23 | 12 | 0 | 0.341 |
  | GPU | 0.072 | 0.034 | 0.200 | 258 | 51 | 24 | 11 | 0 | 0.337 |

- `gpu_perf_gates`（100 万点散点）：静止帧 UI p50 / p99 2.2 / 2.3 µs，GPU 全量重画约 90 ms、静止帧（贴图）约 1.07 ms。

**留给后面的事：**

- 文字层与 GPU 层的合并（减少 paint 回调）、trail 走线段 pipeline 的变宽：没有做。（§2.10 已做。）
- 箱体、漏斗等轴对齐 / 凸的小多边形仍是网格；可以再识别成矩形 / 凸多边形 SDF。
- 极坐标 `inset`（padAngle）两条路径都没有；CPU 路径的极坐标圆角没有补。

### 2.10 P2 遗留（2026-11-23）：trail 上 GPU、合并 GPU 层

**trail（变宽线）**：新的 `Sink::trail` 钩子（与 P2 标记、P3 扇形同一模式）：`SceneSink` 记录成 `Prim::Trail`（点、每点半宽、
颜色），`TessSink` 不认领、照旧画（`shape::draw_trail`：每段一个梯形 + 段终点的圆，第一段另加起点的圆），IR 重放也走它，所以
CPU 路径与重放逐字节不变。GPU 端是单独的 trail pipeline（`trails.wgsl`，32 B / 段，没有并进线段 pipeline：线段实例按
斜接共用接合边，trail 的形状与它不同）：每段一个沿段方向的四边形，片元里算梯形（两条端边与两条侧边的有符号距离取最大）
与圆的覆盖率。CPU 把梯形与圆分别填充，半透明时重叠处叠两次 / 三次；同一颜色 C（alpha α）以覆盖率 c1、c2 依次画两次，等于以
`k = c1 + c2 - α·c1·c2` 画一次，shader 照此合成，所以叠加次数与 CPU 相同（段与段之间是两次绘制，照常混合）。

`gpu_parity::gpu_trail_matches_cpu`（480×300；size 2～14 px，含 > 90° 的尖角）：

| 用例 | 严格分 ppp 2 / 1 | 容差分 ppp 2 / 1 |
|---|---:|---:|
| 无轴，3 点（宽 4 / 30 / 8） | 0.026 / 0.052 | 0.0000 / 0.0000 |
| 单系列，不透明 | 0.070 / 0.101 | 0.0011 / 0.0001 |
| 单系列，opacity 0.55 | 0.103 / 0.139 | 0.0116 / 0.0175 |
| 3 系列，opacity 0.6 | 0.086 / 0.124 | 0.0085 / 0.0114 |

半透明用例超过通常的阈值（容差分 0.01、严格分 0.12），这个用例的阈值放宽到 0.02 / 0.15。**差异在 CPU 一侧**：
`canvas::fill_polygon` 的羽化法线朝里（`n0 = (e.y, -e.x) · -sign`，两种绕向都指向多边形内部），于是"不透明内圈"在外、
"透明外圈"在内：CPU 的填充多边形是外扩半个物理像素的硬边（没有抗锯齿），半透明时边内还有一圈叠两次的深色（逐像素看过：
不透明时边上是纯色 23，GPU 是 68 / 239 的抗锯齿；opacity 0.55 时边上 117 / 75，内部 128）。临时把符号改过来跑同一组用例：
严格分 / 容差分全部 ≤ 0.033 / 0.002（无轴用例 0.0004 / 0）。CPU 路径要求逐字节不变，所以没有改；它也影响所有走
`fill_polygon` 的填充（面积、多边形、漏斗……，GPU 上这些仍是同一份网格，所以 GPU 与 CPU 一致地"硬边"），值得单独修
（会改变 CPU PNG）。**P4 已修**（§2.14），这个用例的阈值收回到 0.01 / 0.12。

**合并 GPU 层（减少 paint 回调）**：后台编译末尾（`GpuSceneData::merge_layers`，`build.rs` 在 `ChartGpu::merge_layers`
为真时调用，默认开）按顺序扫描层：当前合并中的 GPU 层 G，之后的形状层（文字、图片）先挂起；下一个 GPU 层 G′ 的内容与挂起的
形状都不相交时，把这些形状挪到 G′ 之后，G 与 G′ 合成一层（绘制范围本来就连续）；否则依次输出 G、挂起的形状，从 G′ 重新开始。
像素不相交时谁先画结果相同，所以图像不变。包围盒是保守的：每个实例取 shader 展开的四边形（点 `r + max(描边, 1 px) + 1.5 px`、
线段按最坏的斜接 5 × (半宽 + 1 px)、矩形 / 扇形外扩 1.5 px 与半个描边、trail 最大半宽 + 1 px、网格取实际顶点）再外扩 1 逻辑
像素、与该绘制的裁剪区求交；形状取 `visual_bounding_rect` 外扩 1 逻辑像素、与它的裁剪区求交（先与形状的并集比，再逐个比）。
合并后的实例数不超过 `LAYER_CACHE_INSTANCES`：哪些层走层缓存不变（缓存层的贴图与直接画在量化上可能差 1，不能混）。UI 线程
不变（还是按 `layers` 逐层提交，只是层少了）。

- `gpu_parity::merged_gpu_layers_render_identically_with_fewer_callbacks`：24 个用例（折线 + 虚线 + 点、柱 + 线 + 标签、
  2000 点散点、粗线、trail、12 种点、P3 的全部用例）× ppp 2 / 1，合并与不合并（`merge_layers = false`）的图像逐像素相同
  （RGBA 逐字节比较，0 个不同像素）；GPU 层（paint 回调）合计 140 → 52。例：4 系列折线 6 → 1，散点 5 → 1，堆叠柱 5 → 1，
  热力图 7 → 1（ppp 1 时 2），堆叠面积 5 → 1，boxplot 5 → 1，弦图 5 → 1；径向柱 2 → 2（标签压在柱上，不能挪）。
- 官网示例 429 个 GPU 画廊：合并前后的 PNG 逐字节相同（0 / 429）；G2 快照对照的 GPU 渲染 0 / 344 不同。
- 100 万点散点（`gpu_perf_gates`）：4 层（1 个缓存层不参与合并）。
- 已知限制：resize 拉伸期间（旧场景按 `scale` 拉伸、文字晚 1～2 帧）形状与 GPU 内容的相对位置变了，挪过的文字可能与拉伸后的
  几何相交，画的先后可能与不合并时不同（只在这 1～2 帧；新场景到达后重新编译、重新判断）。

**数字（这台机器，负载 10～13 / 8 核）**：CPU 画廊 429 张 PNG 与 `/tmp/gpu-p3/base-eg` 逐字节相同；GPU 画廊成功 424、空图 5、
错误 0、崩溃 0；G2 快照对照 CPU 容差分 0.073 / 中位数 0.035 / p90 0.204 / 严格分 0.341，GPU 0.072 / 0.034 / 0.200 / 0.337
（与 P3 相同）。`gpu_perf_gates` 静止帧 UI p50 / p99 4.4 / 9.6 µs（负载下；关卡 80 / 200 µs），GPU 全量重画约 90 ms、
静止帧约 0.66 ms。`perf_gates` 在这个负载下 p99 偶尔超 5～15%（悬停、10 万点面积，每次不同的一个），4bca2ad 的同一个
测试二进制在同样负载下同样超（10 万点面积 p99 16～17 ms），与本次改动无关（只动了 GPU 路径与 `paint_trail` 的调用方式）。

### 2.11 列式快路径与"打开大文档到看见图"（2026-11-23）

**列式快路径（P2 留下的主要缺口，§3.2 / §3.10）。** 大 mark 不再逐行建 `Element`：

- termchart `layout::build_columns`（与 `build_elements_with` 共用通道映射 `channel_values` 和图例过滤
  `legend_filtered`）：point 逐行用 `mark::PointPositions`（`Point::geometry` 也改用它，算术逐位相同）算归一化位置，
  interval / cell 用 mark 自己的几何（每项 4 个点），`coord.map` 后存成 f32 的 `Columns { rows, stride, points, sizes,
  class, classes }`。每项只有数据行、坐标、大小和**视觉类**下标；视觉类按（颜色比例尺映射结果、颜色值是否缺失、透明度）
  去重，每类取一个代表行，在抽出来的小表（`Table::take`，比例尺已定，映射逐行相同）上跑一次 `build_elements_with`，
  得到完整的代表 `Element`（颜色、透明度、形状、纹理、legible 调整都是同一份代码）。
- 适用条件（`columns_eligible` + eguichart 侧）：point / interval / cell，≥ 1 万行（`LayoutOptions::columns_min`，
  测试可调低），通道只有位置 / 颜色（非视觉通道）/ 大小 / 透明度 / 系列 / key / tooltip、形状是常量，没有修饰器（pack）、
  标签、动画通道、`terminal.resolution`，样式值与行无关（常量颜色 / 数值，不是表达式、闭包、纹理），直角坐标，
  视图没开按颜色 / x 分组的高亮选中和框选交互，代表图元没有纹理 / 自定义形状 / funnel；任何一条不满足就照旧逐行建。
  折线 / 面积本来就是每个系列一个 `Element`（M4 之后点数与像素宽度成正比），不需要列式。
- eguichart：`Plan::columns: Vec<ColumnMark>`（mark 在 `ViewPlan::marks` 里的范围为空）；样式按视觉类各算一次
  （`style::resolve` 作用于代表图元）。绘制逐项复用代表图元只换坐标 / 大小，走与逐行路径相同的 `shape::paint_plain`；
  点再加一层**标记模板**：每个（视觉类，状态）在原点画一个半径 1 的探针，只产生一个标记时逐项只换圆心和半径。
  交互状态（选中 / 高亮）按行号解析一次。
- tooltip 按行现算（`layout::row_tooltip`，与逐行路径的 `tooltip_of` 同一份）；悬停时 `Plan::hit_element` 把命中项实例化成
  完整 `Element`（微秒级）。列式项的匹配 key 是 `{mark key}/#{行号}`（逐行路径是 x + 颜色去重），对应行稳定；
  动画（enter / update）不作用于列式项，键盘焦点导航也只走真实图元——大 mark 本来就不做这两件事。
- 拾取：`SpatialIndex` 的网格里存视图内按绘制顺序编的序号，按 mark 分段（真实图元段 / 列式段），归并顺序与线性扫描相同；
  `interact::pick` 返回 `Cow<Element>`，新增 `pick_hit` / `Hit`。
- 顺带：离散比例尺上的数值列按值记住映射结果（band / point 映射以前逐行构造 `Value` 并按字符串 key 查），
  列式路径的数值颜色也按值记住——两者是纯函数，终端输出不变。

| 100 万点散点（960×540，ppp 2） | 之前（P2） | 之后 |
|---|---:|---:|
| 后台构建合计 | 3.39 s | 0.20 s（关卡 ≤ 0.5 s） |
| layout / 记录 IR / 编译 / 上传 | 2.92 s / 0.40 s / 30 ms / 34 ms | 81 ms / 45 ms / 39 ms / 35 ms |
| 内存里的 `Element` | 100 万个 | 3 个视觉类代表 |

30 万格热力图（cell）：layout 1.26 s → 0.13 s（关卡 < 400 ms）；100 万点散点 layout 关卡 < 300 ms（约 85 ms）。
20 万点散点的悬停拾取（列式项 + 实例化）仍 < 200 µs。

验收：`tests/columns.rs`（8 种 point 写法 + 堆叠 / 分组 / 转置柱 + 热力格，各自在默认状态和图例隐藏状态下，列式与逐行
路径的 CPU 输出逐字节相同；400 个随机点上拾取结果、tooltip 标题 / 项相同，索引与线性扫描相同；不适用的写法退回逐行）、
`gpu_parity::gpu_columnar_marks_match_element_path`（3 万点散点、1.2 万段堆叠柱、1.21 万格热力图，ppp 2 / 1，
列式与逐行路径的 GPU 图像逐像素相同）。termchart v4 画廊 100×30 与 master 逐字节相同（858 个文件，除 `report.md`），
CPU 路径 PNG 429 张逐字节相同。

**打开大文档。** 实测发现"看见图"的大头已不在图表：

- JSON 解析（`termchart::json::parse`）：直接把 JSON 文本读成 `Opt`（不经 `serde_json::Value`），节点的 `data` /
  `data.value` 里 ≥ 256 行的扁平行对象直接建列式 `Table`（与 `table_of` 建出的逐项相同；spec 里只要有会直接读原始行的
  mark——层次 / 关系图、gauge、geo 等——就整份退回行对象）。30 万行 spec 文本 → prepare 完：0.74～0.85 s → 0.12～0.13 s；
  100 万行 2.5～2.9 s → 0.36 s（关卡 < 400 ms）。`Chart::from_json` 与 gsdv 的 `parse_chart_spec` 都改用它。
- gsdv 底栏每帧问两次 `is_dirty()`，它逐字节比较整篇文本与已保存文本：30 MB 的文档每帧多 8 ms 左右（采样里 `memcmp`
  占主线程忙碌时间的九成）。改成按两段文本的地址与长度缓存，编辑器 / 放弃修改 / 加载 / 保存处显式失效。
- `GSDV_CHART_TIMINGS=1` 时每个被接受的 Markdown 图表场景把构建耗时打到 stderr，用来测"打开到看见"。

- 应用实测（release，隔离 HOME / store，1560×980 pt 窗口，ppp 2，`GSDV_FRAME_STATS` 2 s 窗口，机器负载 3～4）：
  `big.md` 30 MB（30 万点散点 + 30 万点折线 + 30 万点面积 + 30 万根柱），`huge.md` 29 MB（100 万点散点）。
  "看见"= 从切到预览（打开文档）到该图的场景被接受（下一帧就画出来），应用本身启动约 0.65～0.72 s。

  | 文档 / 路径 | 看见散点 | 场景构建（layout / 记录 / 编译 / 上传） | work 均值 / p95 | render 均值 / p95 |
  |---|---:|---|---:|---:|
  | 无图表文档（基线） | — | — | 10.2～11.0 / 12.8～13.1 ms | 1.6 / 3.0 ms |
  | big.md，GPU（P2 时 12 MB 文档：从启动 3.8 s） | 0.71～0.78 s | 81 / 16 / 13 / 13 ms | 9.7～12.3 / 11.7～14.6 ms | 1.3～3.7 / 1.6～8.3 ms |
  | huge.md，GPU | 1.04～1.07 s | 210 / 43 / 38 / 36 ms | 9.7～12.0 / 11.7～24 ms | 1.25～3.5 / 1.6～15 ms |
  | big.md，CPU（`GSDV_CHART_GPU=0`） | 1.07 s | 70 ms + 细分 275 ms | 410～540 ms | 405～540 ms |

  修 `is_dirty` 之前 big.md 的 ui 每帧约 16 ms、看见散点 2.9 s（还在旧 JSON 路径上）。截图（浅色 / 深色：charts.md、
  chart-authoring.md、big.md 四张图、huge.md、Live Panel showcase，以及 CPU 路径对照）在 `/tmp/gpu-p3/shots/`，
  逐张看过：GPU 与 CPU 路径图像一致，没有空绘图区；`tests/e2e/third_party/tui_live_panel.sh` 通过。
- **CPU 路径的网格上限。** 实测时 CPU 路径（`GSDV_CHART_GPU=0`）在 big.md 上会退出：30 万点散点细分出 363 MB 网格，
  egui-wgpu 把一帧的网格放进一个索引 buffer（355 MB），超过设备上限 256 MB，wgpu 校验失败。现在 CPU 场景的网格超过
  64 MB（`build::CPU_MESH_BUDGET_BYTES`）时只保留文字，图中央写一行"Too large for the CPU renderer … needs the GPU
  renderer"；GPU 路径不受影响，画廊这类小图远在上限之下。
- 截图里看到、与 GPU 无关（CPU 路径同样）的小问题（P4 已修，见 §2.14）：chart-authoring 仪表盘的数值压在指针圆心上（深色主题下圆心
  是白色）；30 万个分类的柱图 x 轴刻度叠成一条粗线、深色主题下柱色有分段；Live Panel 个别值标签溢出到轴上。另有
  CPU `canvas::fill_polygon` 的抗锯齿法线朝内（§2.10），修它会改变 CPU PNG，需要单独决定。

### 2.12 P4 实施记录（2026-11-23）：渐变、图案

**图元分流（在 §2.9 的表上增加）：**

| 图元 | 去向 |
|---|---|
| 渐变填充（G2 `l(…)` / `r(…)`、CSS `linear-gradient`；`Prim::FillGradient`：面积、多边形、自定义图形树、图例色带……） | 后台三角化一次（白色 × 覆盖率的网格，1 px 羽化环），顶点 uv.x 带颜料记录号，片元逐像素查 LUT（不再按 12 px 网格的顶点色细分） |
| 矩形 / 扇形的渐变、图案填充（新的 `Sink::painted` / `Prim::Painted`） | 圆角矩形 SDF / 扇形 SDF 实例带颜料记录号（矩形用原来的 `_pad`，扇形实例 56 → 60 B），片元逐像素着色 |
| 渐变描边（line / area 的线、矩形 / 扇形的轮廓、多边形描边） | 线段 pipeline，线段实例带颜料记录号（原来的 `_pad`）；整条线一个包围盒、斜接连接 |
| 图案（G2 `dots` / `lines` / `squares`、自定义图形树、`p(a)url` 图片图案）、CSS `radial-gradient`、颜色比例尺值域里的渐变（仪表盘）、CSS `conic-gradient` | 同上三种几何，只在 GPU 路径着色；CPU 路径照旧画代表色 |

**`Sink::painted`（与 P2 标记、P3 扇形、§2.10 trail 同一模式，`crates/eguichart/src/fill.rs`）**：调用方给出 GPU 几何
（`PaintPart`：多边形 / 多环 / 圆角矩形 / 扇形 / 折线描边 + 颜料 `GpuFill` + 颜料的参照包围盒）和一个画 CPU 图元的闭包。
`TessSink` 不认领、直接执行闭包（CPU 路径逐字节不变）；`SceneSink` 把闭包画的图元录进一份空列表，存成
`Prim::Painted { parts, cpu }`，重放时重放 `cpu`（IR 重放逐字节不变；闭包里改了裁剪 / 不透明度时在后面补上状态切换，
让不重放 `cpu` 的 GPU 编译看到同样的状态）。`ElemStyle` 新增 `fill_gpu` / `stroke_gpu`：只有 GPU 能画的颜料
（termchart 的 `Element.texture` 解析出的图案 / 图片图案 / CSS 径向渐变 / 颜色比例尺里的渐变，以及 eguichart 自己解析的
`conic-gradient`），这时 `fill` 仍是 CPU 画的实色代表色；rough 渲染器的 `fillStyle`（termchart 在终端里用图案近似）不走这里。
状态样式（inactive 等）的透明度同样乘到 `fill_gpu` 上，换颜色时清掉。

**颜料表（`gpu/paint.rs`、`gpu/paint.wgsl`）**：后台编译时生成，`GpuScene::upload` 上传成四张只 `textureLoad` 的纹理，
作为 group 1 绑到除层缓存贴图外的全部 pipeline（没有颜料的场景共用一个空表）。没用存储 buffer：GL 后端（eframe 默认允许）
的片元着色器不一定支持，纹理到处都能用。

| 纹理 | 内容 |
|---|---|
| 记录表（RGBA32F，宽 1024，每条 8 texel） | 每个着色图元一条：种类（线性 / 径向 / conic / 图案 / 图片图案）、LUT 行、整体不透明度（sink 的 alpha × `fillOpacity` 等）；渐变的几何在后台按包围盒换算好（线性：`t = dot(p, d) + k`，与 `Gradient::color` 的"包围盒四角在方向上的投影"相同；径向：圆心与 1/半径；conic：圆心与起始角）；图案：原点（包围盒左上）、反向旋转、单元尺寸、重复方式、底色、单元平均色、图形范围、图集位置 |
| 图形表（RGBA32F，每个 4 texel） | 图案单元里的圆 / 矩形 / 线段（自定义路径折线化后的每段；同一条路径的线段标记成一组）：几何、描边宽、填充色、描边色（预乘 sRGB） |
| 渐变 LUT（RGBA8，256 × 行数） | 每种色标一行（相同色标共用）：`Gradient::at(stops, k / 255)` 的未预乘 sRGB；片元在相邻两格之间线性插值后预乘——与 CPU 路径 `lerp_color` 同一个颜色空间，输出仍是 gamma 空间的预乘色 |
| 图片图集（RGBA8，宽 4096 按行装箱） | 图片图案的像素（相同图片共用）；片元按单元取模，双线性（预乘后插值） |

片元的颜料坐标由 `@builtin(position)` 经视图统一变量反算成图表局部坐标，所以滚动、resize 拉伸、层缓存纹理都不需要改记录。
图案在片元里逐像素算：单元坐标取模（不重复的方向在单元外透明），底色 → 各图形依次 over（同一条路径的线段先取覆盖率的并，
不在接头处叠两次），每个图形在相邻 3 × 3 个单元的位置上各算一次（跨单元边界的图形，例如 `lines` 的上下两条线、
交错的点）；SDF 抗锯齿宽度 1 物理像素（按视图缩放换算）；单元短边小于 2 物理像素时直接用后台算好的单元平均色
（逐像素只剩摩尔纹，与 termchart 的做法一致）。旋转、`repetition`、`isStagger`、`padding`、`backgroundColor` /
`backgroundOpacity`、图形的描边都按 termchart `Pattern` 的模型（它已经解析了 G2 的图案对象与 `p(a)url`）。
图片图案的图片来自图表的图片仓库（宿主 `Chart::provide_image`），解码与装箱都在后台；还没提供时这一块改画 CPU 图元
（代表色），`SceneSink` 把缺的地址报给宿主，提供后场景重建。内容相同的图案（各图元各自解析出的纹理）共用一份图形。

**语义**：CPU 路径能画的渐变，GPU 的包围盒语义与 `Gradient::color` 相同（`r(x, y, r)` 按参数取圆心与半径，与 CPU 一致）；
只有 GPU 画的 termchart 纹理按 G 的语义（线性渐变以包围盒中心为 0.5、长度是包围盒在方向上的投影；CSS 径向渐变半径默认到
最远角）；图案的原点是图元包围盒的左上角（与 termchart 的 `texture_shader` 相同）；conic 从正上方顺时针（CSS）。

**验收：**

- `gpu_parity` 新增用例（480×300，ppp 2 / 1；阈值同前：容差分 ≤ 0.01、严格分 ≤ 0.12）。渐变用 CPU 路径做参照：

  | 用例 | 严格分 ppp 2 / 1 | 容差分 ppp 2 / 1 | 线段 / 网格顶点 / 矩形 / 扇形（ppp 2） | 颜料记录 / LUT 行 |
  |---|---:|---:|---:|---:|
  | 柱：`l(90)`，圆角 6 | 0.014 / 0.011 | 0.0007 / 0.0003 | 418 / 0 / 5 / 0 | 5 / 1 |
  | 柱：`r(0.5,0.5,1)` | 0.021 / 0.017 | 0.0011 / 0.0006 | 418 / 0 / 5 / 0 | 5 / 1 |
  | 柱：CSS `linear-gradient(-90deg, …)` | 0.011 / 0.010 | 0.0006 / 0.0004 | 418 / 0 / 5 / 0 | 5 / 1 |
  | 环：`l(0)`（扇形 SDF） | 0.003 / 0.003 | 0.0001 / 0.0001 | 0 / 0 / 0 / 4 | 4 / 1 |
  | 面积 `l(270)` 三色标 + 渐变线 | 0.020 / 0.013 | 0.0037 / 0.0027 | 669 / 24 / 0 / 0 | 2 / 2 |
  | 多边形 `l(45)` | 0.002 / 0.002 | 0.0001 / 0.0000 | 0 / 10 / 0 / 0 | 1 / 1 |
  | 折线渐变描边（5 px） | 0.043 / 0.021 | 0.0081 / 0.0057 | 518 / 0 / 0 / 0 | 1 / 1 |
  | 图表不在原点 + Bgra8Unorm + 先跳过一帧：渐变柱 | 0.014 | 0.0007 | — | — |
  | 同上：2.56 万个渐变圆角矩形（走层缓存） | 0.049 | 0.0001 | — | — |

  CPU 的 12 px 网格顶点色在这些用例里不是差异来源（都在阈值内）；剩下的差异主要是刻度文字。折线的渐变描边在 CPU 路径是每段
  按中点取一种颜色、段与段之间没有连接，GPU 是整条线逐像素、斜接连接。

  CPU 路径不画的效果（图案、图片图案、conic、矩形的渐变轮廓——CPU 按代表色画整圈）用逐像素参照：CPU 路径把这块填充
  （或描边）换成黑、白、透明各画一遍，得到每个像素的覆盖率与底色，再在像素里 4 × 4 个子样本上用 termchart
  `Texture::sample`（conic 用 `Gradient::at`）取色合成：`参照 = 覆盖率 × 颜料 + 底色 × (1 − 覆盖率 × 颜料 alpha)`。
  包围盒取自同一张图的场景 IR（`Prim::Painted`）。

  | 用例 | 严格分 ppp 2 / 1 | 容差分 ppp 2 / 1 | 着色图元 / 矩形 / 扇形 | 图案 / 图形 / 图集图片（ppp 2） |
  |---|---:|---:|---:|---:|
  | dots（交错、旋转 30°、底色）柱 | 0.004 / 0.009 | 0.0005 / 0.0009 | 5 / 5 / 0 | 1 / 2 / 0 |
  | lines（旋转 45°、半透明底色、圆角 5）柱 | 0.012 / 0.023 | 0.0007 / 0.0009 | 5 / 5 / 0 | 1 / 2 / 0 |
  | squares（不交错、无底色、旋转 15°）柱 | 0.010 / 0.025 | 0.0004 / 0.0006 | 5 / 5 / 0 | 1 / 1 / 0 |
  | dots 环（扇形 SDF） | 0.005 / 0.012 | 0.0000 / 0.0000 | 4 / 0 / 4 | 1 / 2 / 0 |
  | 自定义图形树（底色 + 圆 + 矩形 + 路径） | 0.016 / 0.031 | 0.0001 / 0.0002 | 5 / 5 / 0 | 1 / 3 / 0 |
  | 图片图案 `p(a)url`（16×16） | 0.048 / 0.044 | 0.0001 / 0.0002 | 5 / 5 / 0 | 1 / 0 / 1 |
  | 矩形的渐变轮廓（3 px） | 0.041 / 0.086 | 0.0000 / 0.0001 | 5 / 5 / 0 | — |
  | `conic-gradient(from 30deg at 50% 50%, …)` 柱 | 0.002 / 0.002 | 0.0004 / 0.0008 | 5 / 5 / 0 | — |

  图片图案的严格分偏高：参照按 termchart 的取样（一个子像素覆盖的图片像素取平均），GPU 是双线性。
- `tests/scene.rs`：IR 重放逐字节相同的用例加上图案柱、conic 柱 + 渐变轮廓、渐变饼、渐变面积 + 渐变线；
  `gradient_and_pattern_fills_are_recorded_as_painted_prims` 检查确实录成了 `Prim::Painted`。
- CPU 路径 PNG：`/tmp/g2-resolved-v4` 429 张与 59260cd 逐字节相同（0 / 429）。
- 官网示例 429 个用 GPU 后端：成功 424、空图 5、错误 0、崩溃 0。逐张看过的：`style__pattern__*`（dots / lines / squares /
  两个自定义图案）、`style__graphic__pattern`（图片图案；图片本身顶上两行是白的，所以单元之间有白缝，G2 一样）、
  `style__graphic__radial-gradient`（CPU 的网格顶点色有明显的十字形折痕，GPU 是平滑的圆）、`style__graphic__gauge`
  （颜色比例尺值域里的 `l(0):0:#37b38e 1:#D9C652`：CPU 只能画代表色，GPU 画出绿 → 黄的渐变）、`general__sunburst__sunburst-pattern`、
  `general__area__area-gradient`、`style__graphic__area`、`scene__scene__weather-forecast`、`layout__style__chart-view-style`。
- G2 快照对照（GPU 后端，344 张）：容差分均值 0.071 / 中位数 0.033 / p90 0.199 / 严格分 0.336（与改动前相同；
  只有 `stocksAreaGradient`、`labelExceedAdjustBoundsMain` 两张分数变了千分之一）。

**留给后面的事：**

- 点标记（point mark）、trail、文字的渐变 / 图案填充没有接（G2 示例里没有用到）；点标记仍画代表色。（§2.19：点标记已做，trail / 文字仍是代表色）
- G2 的 `style.gradient`（按数据点着色的线 / 面积）仍是 CPU 的逐段颜色 / 顶点色（沿 x 分段线性，本来就精确）。
- 图案的 3 × 3 邻域只覆盖不超过一个单元的图形；超出单元很多的自定义图形会被截断。不重复（`no-repeat`）方向的单元边没有抗锯齿。
- 颜料记录按图元各一条（包围盒不同），10 万个着色图元约 12.8 MB 记录表；图形与 LUT 按内容共用。

### 2.13 P4 实施记录（2026-11-23）：阴影、透明组

**IR**：新的 `Sink::begin_effect(&Effect)` / `Sink::end_effect()` 钩子（与 P2 标记、P3 扇形、trail 同一模式）：`Effect { shadow:
Option<Shadow>, opacity }`，`Shadow { color, blur, offset, fill_only }`。`SceneSink` 记录成 `Prim::Effect` … `Prim::EndEffect`
（一个图元的全部绘制；空组不记录），`TessSink` 不认领（默认实现返回 `false`、什么也不做），IR 重放到 `TessSink` 时也是空操作，
所以 CPU 路径与 IR 重放逐字节不变（CPU 继续不画阴影、`opacity` 按颜料各乘一次）。

- 谁开组：`shape::paint`（逐图元路径）与列式路径（每个视觉类 × 状态算一次）调 `shape::effect_of(st)`：G 的 `shadowColor` /
  `shadowBlur` / `shadowOffsetX/Y`（与 G 的 canvas 渲染器一样，`shadowBlur > 0` 且颜色可见才有阴影；有填充时遮罩只取填充，
  没有填充时取描边），以及填充、描边都可见且 `opacity < 1` 时的透明组（只有一种颜料时整体乘与逐颜料乘相同，不成组，不加任何东西）。
  文字阴影：liquid `contentShadow*`、gauge `textShadow*`、标签 `labelShadow*`（`shape::shadow_of(opts, prefix)`），text mark 的
  `shadow*` 走 `effect_of`。
- 没有效果的图：IR 里没有任何新图元，编译、上传、`prepare`、`paint` 都不多一个 pass（`fx_counts == [0; 4]`、`fx_renders() == 0`，
  `gpu_parity::charts_without_effects_have_no_effect_passes` 对 P3 的全部用例断言）。

**GPU 编译（`crates/eguichart/src/gpu/effects.rs`，`gpu/scene.rs` 的子模块）**：后台按组的内容选画法。

| 效果 | 组内容 | 画法 |
|---|---|---|
| 阴影 | 一个有填充的矩形 / 圆角矩形 / 圆 / 圆点 / 方点 | 解析式模糊阴影 pipeline（`shadows.wgsl`，48 B / 实例，画在图元之前）：直角矩形是 x、y 两个 erf 差的积（精确，A&S 7.1.26，误差 < 1.5e-7）；圆角（含圆）按 Evan Wallace 的做法，每行的 x 范围随圆角变，x 方向 erf 精确积分，y 方向 ±3σ 内 16 个中点；颜色 = shadowColor × 填充的 alpha |
| 阴影 | 其余（线、面积、多边形、扇形、路径、文字） | 离屏：遮罩画进效果图集的一块（σ 大时按 ⌈σ·ppp / 3⌉ 降分辨率，核不超过 ±9 像素）→ 横向、纵向两遍可分离高斯（`blur.wgsl`，块外按 0）→ `composite.wgsl` 染色合成（手算双线性），画在图元之前 |
| 透明组 | 一个点标记 / 圆 | 点 SDF 里精确合成：实例 `shape` 的高 16 位是 opacity，片元里 `s + fill·cf·(1 − s.a / opacity)`（颜色里已乘过 opacity，等于"先合成填充与描边、再整体乘"），不加 pass、实例不变大 |
| 透明组 | 一个矩形 | 不需要：SDF 矩形的描边在外框内侧、填充在内框里，二者不相交，整体乘与逐颜料乘逐像素相同 |
| 透明组 | 其余（扇形、多边形 + 描边、路径、地图） | 离屏：组内图元（颜色乘回 1 / opacity：实例经 `Compiler::a`，网格顶点在 drain 时）画进图集的一块，合成时整体乘 opacity |

- 文字（egui 形状）进不了 GPU 图集：后台从 egui 字体图集（`Fonts::with_font_atlas`，新的默认方法）按 galley 的网格把字形光栅成遮罩
  （每块几十 KB），上传时写进纹理 C，`prepare` 里复制进 A 再模糊。
- **图集**：`GpuScene::upload`（后台）把全部块架子装箱进两张图表格式的纹理 A / B（宽取 max(最宽块, √总面积)，上限
  `max_texture_dimension_2d` 与 8192；单块超过 4096 像素不做效果），每块一个视图统一变量（`translate = 块位置 / ppp − 块左上`）。
  `prepare` 里只在还没画时画一次：内容 → A、文字遮罩 C → A、横向模糊 A → B、纵向模糊 B → A（模糊 pipeline 不混合、直接替换；
  透明组的块不模糊、不被覆盖），自己的 encoder 立即提交（跳帧安全，与层缓存相同）；之后的静止帧只是合成实例的贴图。ppp 或拉伸与
  上传时不同时不画（等新场景）：这几帧阴影不画、透明组直接画内容（逐颜料，与 CPU 相同）。层缓存在 `prepare` 里排在效果图集之后，
  缓存层里的合成实例照样能贴。
- 顺序：每个图元是"它的阴影 → 它本身"，与 canvas 相同（后一个柱子的阴影压在前一个柱子上）。合成实例不合批（每个一次绘制），
  解析阴影与同类相邻实例照常合批；`merge_layers` 的包围盒口径加了这两类（`GpuSceneData::draw_bounds`）。
- 新 pipeline：`PipelineKind::Shadows` / `Composite` / `Blur`（`warm_up` 一并编译）；`Composite` / `Blur` 的 group 1 用层缓存同一个
  纹理布局（`textureLoad`，不用采样器）。

**和设计 / G2 的出入：**

- 用户要求的语义是"`opacity` 作用于整个形状"；G 的 canvas 渲染器实际是 `globalAlpha = opacity × fillOpacity`（填充）、
  `opacity × strokeOpacity`（描边）分别画，即逐颜料（CPU 路径的行为）。GPU 路径按要求做真透明组，所以与 G2 浏览器快照在
  "描边压住填充"的那一圈上会有差别（描边更实、底下的填充不透出来）。
- G 的阴影偏移 / 模糊按逻辑像素（canvas 的 `shadowBlur` 不受变换影响；这里按 DPR 1 的观感取 σ = blur / 2 逻辑像素）。
- 标签阴影的遮罩包含标签的描边圈（标签描边是 8 份偏移的文字）；图片（image mark、`contributor` 示例）没有阴影（egui 纹理进不了图集）。
- 一个块里同时有文字和几何时，复制进来的文字遮罩会盖掉几何遮罩（目前的效果组里文字总是单独成组）。
- 图集不进层缓存的 64 MB 预算（`GpuScene::bytes` 计入）。（§2.19 已计入）

**验收：**

- `gpu_parity::gpu_shadows_and_group_opacity_match_canvas_reference`（480×300，ppp 2 / 1，阈值同前：容差分 ≤ 0.01、严格分 ≤ 0.12）。
  CPU 路径不画这些效果，参照在测试里逐像素合成：每个图元单独用 CPU 画（固定的比例尺定义域）——原样、填充与描边换成黑色（内容 alpha）、
  只画黑色填充（G 的阴影遮罩）——再按 canvas 的顺序逐个合成（遮罩平移、σ = shadowBlur / 2 的可分离高斯、染色画在底下，再画图元；
  透明组是图元以 opacity 1 画出的预乘颜色整体乘 opacity），全部在 gamma 空间、预乘。"CPU（无效果）"一列是 CPU 路径的图与同一参照的分数，
  说明效果确实可见。文字用例的图元本身用 GPU 路径画（大字号时软件光栅与 GPU 采样的文字差异会主导严格分，与效果无关）。

  | 用例 | 严格分 ppp 2 / 1 | 容差分 ppp 2 / 1 | CPU（无效果）严格 / 容差（ppp 2） | 解析阴影 / 合成 / 离屏块 / 模糊块 |
  |---|---:|---:|---:|---|
  | 6 根柱，阴影偏移 (6, 6)、blur 10 | 0.003 / 0.005 | 0.0002 / 0.0003 | 0.179 / 0.076 | 6 / 0 / 0 / 0 |
  | 圆角柱（radius 10）+ 描边，阴影 blur 16 | 0.004 / 0.005 | 0.0000 / 0.0000 | 0.151 / 0.064 | 5 / 0 / 0 / 0 |
  | 圆点，阴影 blur 8 | 0.005 / 0.004 | 0.0000 / 0.0000 | 0.277 / 0.107 | 5 / 0 / 0 / 0 |
  | 折线（4 px），阴影偏移 (10, 10) | 0.011 / 0.011 | 0.0003 / 0.0002 | 0.490 / 0.219 | 0 / 1 / 1 / 1 |
  | 面积（fillOpacity 0.85），阴影 blur 12 | 0.007 / 0.003 | 0.0001 / 0.0001 | 0.234 / 0.109 | 0 / 1 / 1 / 1 |
  | 环（5 个扇形），阴影 blur 12 | 0.002 / 0.002 | 0.0000 / 0.0000 | 0.137 / 0.058 | 0 / 5 / 5 / 5 |
  | 文字阴影（30 px） | 0.028 / 0.020 | 0.0019 / 0.0000 | 0.428 / 0.098 | 0 / 3 / 3 / 3 |
  | 柱 + 3 px 描边，opacity 0.5 | 0.002 / 0.003 | 0.0006 / 0.0006 | 0.046 / 0.019 | 0 / 0 / 0 / 0（矩形不需要） |
  | 重叠的菱形 + 5 px 描边，opacity 0.5 | 0.010 / 0.010 | 0.0042 / 0.0035 | 0.073 / 0.034 | 0 / 0 / 0 / 0（点 SDF 内合成） |
  | 重叠的三角形 + 6 px 描边，opacity 0.6 | 0.008 / 0.015 | 0.0004 / 0.0001 | 0.026 / 0.012 | 0 / 3 / 3 / 0 |
  | 饼 + 6 px 白描边，opacity 0.6 | 0.008 / 0.015 | 0.0012 / 0.0013 | 0.041 / 0.013 | 0 / 5 / 5 / 0 |

  每个用例还断言：第二帧图像相同、效果图集只画一次（`fx_renders()` 为 1，没有离屏块时为 0）。
  `charts_without_effects_have_no_effect_passes`：P3 的全部用例 `fx_counts == [0; 4]`、`fx_renders() == 0`。
- trail（`opacity` 0.55 / 0.6 的半透明用例）：单个只有一种颜料的图元（trail、一条线、一块填充）不成组，P2 / P3 的 trail 对照不变。
- CPU 路径 PNG：`/tmp/g2-resolved-v4` 429 张与 59260cd（`/tmp/gpu-p4/eg-fp`）逐字节相同（效果提交之后、与渐变 / 图案分支合并之后各比一次）；
  IR 重放（`tests/scene.rs`）逐字节相同。没有改 termchart。
- GPU 画廊 429 个：成功 424、空图 5、错误 0、崩溃 0。逐张看过带阴影的示例（`style__graphic__mark`、`general__interval__interval-style`、
  `general__point__point-style`、`general__line__line-style`、`style__graphic__line`、`general__radial__apple-activity`、
  `style__graphic__text`（liquid 文字阴影）、`general__gauge__gauge-custom-style`（文字的粉色光晕）、`style__pattern__custom-pattern-with-g-api`
  （图案 + 阴影））。`composition__facet__rect-ring` 的 `shadowColor: "color"` 不是合法颜色，canvas 也不画。
- G2 快照对照（GPU 后端，344 张）：容差分 0.071 / 中位数 0.033 / p90 0.199 / 严格分 0.336，与合并前相同（快照里几乎没有阴影）。
- `gpu_perf_gates`（100 万点散点，没有效果）：静止帧 UI p50 / p99 2.8 / 3.7 µs，全量重画约 77 ms，静止帧约 0.56 ms，4 层——没有多出 pass。

### 2.14 P4 顺带（2026-11-23）：CPU `fill_polygon` 抗锯齿法线、截图里的小问题

**`canvas::fill_polygon` / `feather_ring` 的羽化法线（用户授权改 CPU PNG）。** 法线 `vec2(e.y, -e.x) · -sign` 在两种绕向下都朝里
（§2.10），于是"不透明内圈"在外、"透明外圈"在内：CPU 的每个多边形填充（面积、多边形、漏斗、地图、扇形的 CPU 多边形、渐变填充、
图例方块……）都是外扩半个物理像素的硬边，半透明时边内还有一圈叠两次的深色；带洞环的洞同样。改成 `· sign`（两处），加了
`fill_polygon_feather_straddles_the_edge_for_both_windings`。内缩之后，尖刺面积最左端的内圈会自交成"8"字形（三角化本身正确），
`dense_spiky_area_fill_has_no_overlapping_interior_triangles` 原来用鞋带面积作参照，在那里偏小，改成逐列检查三角形竖直截面不重叠。

- CPU 画廊：429 张里 248 张变了（只有边缘像素）。逐张放大看过样本：图例方块、`area-basic` 的下沿、`rect-pie` 的扇形边——
  原来是阶梯状硬边、半透明面积底边有一条深色带，现在是正常的抗锯齿边。
- G2 快照对照（344 张，CPU 后端）：容差分均值 0.073 → **0.072**，中位数 0.035 → 0.035，p90 0.204 → **0.201**，<0.1 的 256 → **258**，
  严格分均值 0.341 → **0.337**（GPU 后端 0.072 / 0.034 / 0.200 / 0.337 → 0.071 / 0.033 / 0.199 / 0.336：GPU 上的网格填充也走这段代码）。
- trail 对照的阈值收回到通常的 0.01 / 0.12（§2.10 放宽到 0.02 / 0.15 的唯一用例）：严格分 / 容差分最大 0.033 / 0.0019。
  其余用例本来就是通常阈值，没有因为这个放宽过的。

**截图里的三个小问题（§2.11 末）。** 都在两条路径共用的 eguichart 代码里修，termchart 没有改（终端输出逐字节不变）。

1. **仪表盘的数值压在指针圆心上。** G2 gauge 的文字放在绘图区 (50%, 60%)，按默认 640×480 设计（文字离圆心约 45 px）；文档里
   208 px 高的仪表盘，60% 只比圆心低 10 px，正好压在半径 10、描边 4 的圆心上。G2 写死 `pinFill: '#fff'`，深色下白色圆心上的灰字更难读。
   - `shape::paint_gauge_text`：没有 `textY`、默认圆心会碰到 60% 处的文字时，把文字块推到"圆心下沿 + 2 px + 半个块高"（多行文字按
     整块：G2 示例 `得分：…\n占比：…`）；够高的仪表盘（G2 画廊、G2 快照）位置不变。
   - `theme::view_theme` 加 `gauge.pinFill` = 纸色（主题底色 > 宿主背景 > #fff），默认圆心用它：浅色仍是白色（与 G2 相同），
     深色是背景色（空心圆）。
2. **30 万个分类的柱图**：
   - **刻度**：G2 / @antv/component 对离散轴的每个分类都画刻度（`labelAutoHide` 只隐藏文字），30 万根刻度叠成一条实心粗线。
     `axis::finish_linear` 先算刻度像素位置，相邻刻度不到 2 px（像素网格分不开）时按 1 / 2 / 5 × 10ⁿ 的步长抽到间距 ≥ 4 px
     （30 万 → 步长 2000，约 150 根、间距约 6 px），抽掉的刻度连同标签 / 网格线都不建（也省掉 30 万次文字测量）；
     不那么密的轴与 G2 一样全画（画廊的 K 线图约 2.5 px 一根，不变）。
   - **深色下的色带**：每根柱约 0.003 px 宽，几百次极低覆盖率的混合既到不了柱色，8 位帧缓冲逐次取整又让 R / G / B 停在不同的值上，
     CPU（网格）和 GPU（矩形 SDF）都一样。`paint.rs` 的 `BarColumn`：直角坐标、普通实色矩形柱（无描边 / 圆角 / 内缩 / minWidth）
     沿带方向窄于 1 像素时，同一像素列里连续、同样式的柱合成一根（带方向取并集，值方向取外包络——与折线 / 面积的按像素列 M4 一致），
     逐图元路径和列式快路径都接上。结果是实心的柱色，30 万个矩形降到约 900 个。代价：列内取最高的柱，数据噪声大时峰间的谷底看起来更尖。
3. **Live Panel 的值标签"压在轴上"**：showcase 的 endpoints 横向条形图，`overflowHide` 标签贴条尾右对齐；标签宽度刚好等于条长时
   （"141" 在 20 px 的条里）左端顶到 y 轴，读起来像 "/api/pay -141"。`label::transforms` 的 overflowHide 对直角坐标的矩形图元
   再要求标签离"没贴着的边"至少 2 px，放不下就隐藏（G2 只做包含判断，这里比 G2 稍严）。

CPU 画廊（对修完 `fill_polygon` 的 59260cd）因此变了 2 张：`component__label__overflowHide`（E 柱的 "13%" 被隐藏；G2 自己的快照
`alphabetIntervalLabelOverflowHide` 同样隐藏这一个）、`style__graphic__gauge`（两行文字移到圆心下面）。测试：
`shape::tests::gauge_text_moves_below_the_pin_only_when_g2_position_overlaps_it`、`theme::tests::gauge_pin_fill_follows_the_paper_colour`、
`axis::tests::*`、`label::tests::overflow_hide_keeps_clear_of_the_bar_start_for_end_anchored_labels`、`tests/subpixel_bars.rs`。

**P4 验收汇总（合并后）**：

- termchart v4 画廊 100×30（`TERMCHART_IMAGE_CACHE=/tmp/g2-images`）与 master 逐字节相同（0 / 858，除 `report.md`）。
- CPU 画廊 PNG 与 master 相比的变化只来自 `fill_polygon` 与上面的修正（见上）；渐变 / 图案 / 阴影 / 透明组不改 CPU 输出。
- GPU 画廊 429 个：成功 424、空图 5、错误 0、崩溃 0。
- G2 快照对照：CPU 0.072 / 0.035 / 0.201 / 严格 0.337，GPU 0.071 / 0.033 / 0.199 / 严格 0.336（GPU ≤ CPU；快照里几乎没有渐变 / 图案 / 阴影，
  所以这一版的效果主要靠 §2.12 / §2.13 的专项对照和画廊目测）。
- 检查：`cargo test --workspace`（只有 debug 构建的计时测试 `triangulate_large_jagged_polygon_is_fast` 在机器负载 12～17 时超时，
  earcut 代码没有改）、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt` 通过；`gpu_parity` 全部通过；
  `termframe` / `gpu_perf_gates` 关卡通过；`termchart` / `eguichart` 的 `perf_gates` 在其他 agent 并行编译（负载 7～17）时有 1～3 个
  p99 超标（termchart 代码没有改也同样超），负载降到 3～4 后单独跑超标的用例（悬停、10 万点面积）通过，旧的 master 测试二进制同样表现；
  `tests/e2e/third_party/tui_live_panel.sh` 通过（负载 15 时一次超时，之后连续两次通过）。
- 应用截图（浅色 / 深色，GPU 路径；`style__graphic__*`、`style__pattern__*` 等 17 个 G2 示例放进一篇 Markdown、远程图片换成本地副本；
  chart-authoring 仪表盘；big.md 的 30 万柱；Live Panel showcase）逐张看过。

### 2.15 P5 实施记录（2026-11-23）：密度、heatmap、超大数据

**像素场（`crates/eguichart/src/field.rs`、`gpu/field.rs`、`gpu/field.wgsl`、`gpu/density_bin.wgsl`）。** 新图元 `Prim::Field`
（`Sink::field`）：先在物理像素上累积，再逐像素着色。两种：

- **密度**（过绘严重的散点）。列式点 mark（`paint_columns`）在以下条件下整体换成一个密度场，不再逐点画：
  - 自动：≥ 10 万点（`field::AUTO_MIN_POINTS`），且点的总面积 `n · π (r̄ + 0.5)²`（逻辑像素）≥ 绘图区面积的 4 倍
    （`AUTO_OVERDRAW`；与 ppp 无关）；
  - 显式：`style.density: true` 总用、`false` 不用；`style.densityScale: "linear"` 换线性传递函数（缺省 log）。
    G2 没有这个概念，写在 style 里（G2 忽略未知样式键，终端也忽略）；schema 的 style 说明与 `docs/chart-authoring.md` 已写上。
  - 有交互状态（选中 / 高亮 / 图例悬停）、阴影 / 透明组、或某个视觉类画不成单个标记时不走密度。

  数据：点按视觉类计数排序，位置存成绘图区内的 unorm16（4 B / 点；1000 万点 40 MB，逐点实例要 280 MB，超过默认
  `max_buffer_size` 256 MB）。累积：GPU 上是计算着色器 `cs_bin`（`density_bin.wgsl`），每个点一个调用 `atomicAdd` 进图表大小的
  u32 计数 buffer（多类别时 r / g / b 类别颜色定点和 + 计数）。先试过设计里的 `PointList` + 加法混合进 R32F / R16F：Iris Plus 上
  1000 万点约 45 ms（R16F 同样慢，瓶颈在点图元本身），计算着色器约 12 ms，而且计数精确（R16F 到 2048 就不再增长）。
  着色：`fs_resolve` 在层缓存的 pass 里对半径 `round(r · ppp)`（最多 4 个物理像素）+ 0.5 的圆盘求和（孤立的点是圆点），
  `t = ln(1 + c) / ln(1 + max)`（或 `c / max`），不透明度 `0.25 + 0.75 t`，颜色是单类别的颜色或按计数加权的类别颜色平均。
  圆盘的每一行用行前缀和两次读取：`cs_prefix`（一个工作组一行，组内扫描）写前缀和，`cs_max`（`density_max.wgsl`，前缀和只读绑定）
  求每个像素的圆盘和的最大值作归一化分母，后台不用在 CPU 上分箱。
- **G2 heatmap mark**（以前 eguichart 把它当多边形画，画廊里 heatmap 示例是空的或一团乱）：G2 `HeatmapRenderer` 的移植。每个点一个
  径向模板（内半径 `r × (1 − blur)` 处 1，到 `r` 线性降到 0）乘强度，`a + b (1 − a)` 叠加（GPU：实例化四边形 + 混合进 R16F），
  再按 256 色色带着色；不透明度取 `opacity`（默认 0.6），为 0 时取强度并夹在 `minOpacity..maxOpacity`，`useGradientOpacity`
  取色带 alpha。`termchart::mark::heatmap_gradient` / `heatmap_gradient_at` 公开给 eguichart 用（终端输出不变）。

场所在的层总是走层缓存：缓存失效时在 `prepare` 里累积（临时的计数 buffer / 纹理，提交后释放）+ 着色进缓存纹理，静止帧只贴图、
滚动不重画。场的层按构建尺寸缓存，resize 拉伸期间贴图按 `scale` 拉伸（`blit.wgsl` 现在乘 `view.scale`，其他层缓存同样受益）。
悬停 / tooltip 照旧走列式空间索引（每个点都能命中）。

**CPU 路径。** `TessSink::field` 用 `field::rasterize` 在后台线程把同样的公式算成 `ColorImage`，经新的 `Fonts::texture`
（egui `load_texture`）贴成一个网格；纹理句柄随 `ChartScene::textures` / `Chart` 的绘制缓存释放。`field::rasterize` 也是
`gpu_parity` 里密度 / heatmap 的 CPU 参照。

**CPU 路径的超大图（`raster.rs`）。** 以前网格超过 64 MB 时只写一行"needs the GPU renderer"。现在 `TessSink::enable_raster`
（`build::render` 与 IR 重放都开）：输出的网格超过 `CPU_MESH_BUDGET_BYTES` 后，已有的与之后的无纹理网格都按 8 MB 一批画进一张
图表大小的物理像素图（与离屏 PNG 同一个软件光栅 `raster_triangle`，从 `offscreen.rs` 挪过来），文字、图片仍是矢量形状；
没有纹理系统时退回原来的说明。代码只有一个开关和一个缓冲，没有第二套绘制。

**资源与可见性（§5.2、§6.4）。** `Chart::gpu_bytes` / `Chart::release_gpu`：释放 GPU 场景（实例、网格、场、效果图集、层缓存槽），
保留布局；再构建时 `scene_job` 复用布局，只重做记录、编译、上传。gsdv Markdown 预览：
- 视口上下各一屏以内的图在后台预建场景（`prefetch_chart`），滚到视口时已经就绪，不闪；
- 一篇文档的图表 GPU buffer 超过 `PREVIEW_GPU_BUDGET`（128 MB）时，按最近在视口附近的 pass 从旧到新释放不在附近的图
  （`MarkdownChartCommand::ReleaseGpu`，经 AppEvent）；层缓存纹理仍是 eguichart 全局 64 MB 的 LRU。
- 重建期间旧图像保留：resize / 数据变化时旧场景一直画到新场景到达（P1 起就是这样），被释放的图在进入附近带时就开始重建。

**渐进绘制。** `SceneJob::build_progressive`：数据 ≥ 200 万行、布局不能复用、且有逐项绘制的大 mark（point / interval / cell / rect）
时，先用等距抽样的约 50 万行建一个粗略场景（`ChartScene::coarse`，同一代数）交出去，再建完整场景。`Chart::accept_scene` 只在完整
场景还在构建时接受粗略场景、不清构建状态、不学耗时、不触发动画。gsdv 的场景构建任务把粗略场景作为一个额外的 `ChartSceneReady`
投递。折线 / 面积不走渐进（按像素列 M4，完整构建本来就快）。

**10M 关卡（`gpu_perf_gates::gpu_ten_million_points_density_and_line`，release，960×540，ppp 2，Intel Iris Plus / Metal）。**

| 1000 万点 | 散点（密度） | 折线 | 面积 |
|---|---:|---:|---:|
| prepare（termchart，关卡外） | 189 ms | 122 ms | 161 ms |
| 后台构建合计（关卡 ≤ 1.5 s） | 0.97 s | 0.20 s | 0.27 s |
| 其中 layout / 记录 / 编译 / 上传 | 625 / 117 / 0.1 / 51 ms | 187 / 0.3 / 0.4 / 0.8 ms | 255 / 0.2 / 3.4 / 1.5 ms |
| 渐进绘制：粗略场景（抽样 50 万点） | 0.17 s | —（M4） | —（M4） |
| GPU buffer | 40 MB | 0.2 MB | 0.7 MB |
| 静止帧 UI 线程 p50 / p99（关卡 p99 ≤ 80 µs） | 2.0 / 2.7 µs | 2.5 / 3.7 µs | 1.6 / 1.8 µs |
| 场景到达后第一帧（`accept_scene` + `show_scene`） | 24 µs | 24 µs | 20 µs |
| GPU 密度 pass（缓存失效那一帧，10 次的最小值；目标 25 ms，关卡 35 ms） | 22.0 ms（各次运行 19.6～30 ms），p50 25～34 ms | — | — |
| GPU 静止帧（层缓存贴图） | 0.65 ms | 0.87 ms | 0.70 ms |

GPU 时间是"缓存失效那一帧"：作废层缓存后按 `prepare` 的路径重画（含临时 buffer 分配、计数清零、`cs_bin` / `cs_prefix` /
`cs_max`、着色、提交到完成的墙钟；这块 Iris Plus 没有 `TIMESTAMP_QUERY`）。GPU 与显示合成器、其他进程共用，同一台机器上连续几次
的 p50 在 20～34 ms 之间跳，所以关卡取 10 次里的最小值。**目标 ≤ 25 ms 没有稳定达到**：同一份代码在不同时刻的最小值是 19.6～30 ms（机器空闲时也有 30 ms 的一次，
应是 GPU 频率 / 温度：同一次运行里静止帧贴图也从 0.65 ms 变成 1.1～1.4 ms），所以关卡按回归防线设为 35 ms，并打印是否达到 25 ms。
下一步的做法（没有做）：后台按（类别，像素块）计数排序，每个工作组只处理一个块的点，在共享内存里做块内直方图，再把非零格
`atomicAdd` 到全局计数——全局原子操作从 1000 万次降到块数 × 非零格数。（在 GPU 上按行排序点、不用共享内存的试验没有效果。）分项（关掉某一步的差）：`cs_bin` 约 12 ms，
着色约 6 ms，其余（前缀和、最大值、分配、提交）约 3～5 ms。后台构建的大头是 termchart 的列式布局（1000 万行约 0.65～0.75 s），其次是记录 IR 时的计数排序（约 0.12 s）。

**验收。**

- `gpu_parity`（全部 14 个用例通过）新增：`gpu_density_and_heatmap_match_cpu_raster`（12 万点自动密度、3 万点 4 类 `density: true`、
  12 万点线性传递函数、两种 heatmap，ppp 2 / 1；GPU 对 `field::rasterize` 的 CPU 参照，严格分 ≤ 0.015、容差分 ≤ 0.001；
  `density: false` 时没有场）、`cpu_raster_of_huge_chart_matches_gpu`（15 万点逐点画：CPU 路径光栅化 vs GPU 逐点，0.016 / 0.0007）、
  `released_chart_rebuilds_from_kept_layout`（释放后重建：布局复用、图像逐像素相同）。`tests/field.rs`：heatmap 记录成场、
  自动阈值的两侧与开关、CPU 路径的密度是一张纹理、超大网格光栅化、渐进构建先交抽样场景；`columns.rs` 的超大 CPU 网格用例改成
  "光栅成一张图片、文字仍是矢量"；gsdv：`gpu_budget_releases_least_recently_seen_far_charts_first`。
- termchart v4 画廊 100×30（`TERMCHART_IMAGE_CACHE=/tmp/g2-images`）与 P3 基线逐字节相同（858 个文件，除 `report.md`）。
- CPU 画廊 PNG（429）与 P4 结果比：5 张不同——两个 heatmap 示例（以前没画出来）、`style__graphic__gauge`（P4 最后一个提交改的，
  基线早于它）、两个面积示例（几千个像素差 1 级：软件光栅 `raster_triangle` 挪到 `raster.rs` 后浮点运算顺序不同，只影响离屏 PNG）。
  GPU 画廊 429 个全部渲染（424 成功、5 空图，0 错误 0 崩溃）。
- G2 快照对照不变：CPU 0.072 / 0.035 / 0.201 / 严格 0.337，GPU 0.071 / 0.033 / 0.199 / 严格 0.336。
- `cargo test --workspace`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt` 通过；`tests/e2e/third_party/tui_live_panel.sh`
  通过；release 关卡（termframe / termchart / eguichart `perf_gates`、`gpu_perf_gates`、`gpu_parity`）都通过。其他 agent 并行编译
  （负载 5～11）时 eguichart / termchart 的几个 CPU 计时用例（10 万点面积、100 万点折线、Top 20、悬停）p99 超标、1000 万点的后台构建到
  1.58 s，负载降到 3～4 后单独重跑通过（termchart 代码只改了两个函数的可见性）；debug 计时测试
  `triangulate_large_jagged_polygon_is_fast` 同 P4，负载高时超时。100 万点散点（以前的关卡场景）现在走密度：后台 0.12 s、GPU buffer
  4.1 MB（P3：0.20 s、28 MB）；它的缓存失效帧现在是累积 + 着色（1000 万点约 22 ms，100 万点远低于它），不再是约 90 ms 的逐点重画
  （`gpu_perf_gates` 里旧用例的"full redraw"直接画各层、不含只经层缓存画的场，数字不再代表这一帧）。
- 应用截图（release，隔离 HOME / store，浅色 / 深色）在 `/tmp/gpu-p5/shots/`，逐张看过：1000 万点散点（密度）、100 万 / 1000 万点
  折线与面积、heatmap mark + 30 万点 5 类密度、`GSDV_CHART_GPU=0` 下 30 万点逐点画（CPU 光栅）与 300 万点密度、6 张 40 万点图的
  长文档滚到底再滚回顶（图立即在位）。

**和设计的出入 / 留给后面的事：**

- 累积用计算着色器，不是设计里的"计数纹理 + 加法混合"（实测慢 4～7 倍）；heatmap 仍用光栅（点少、面积大）。
- 多类别密度只在计数 buffer 不超过单个存储绑定上限（默认 128 MB，约 4K 分辨率）时用颜色平均，超过时只计数、用第一类颜色。
- "密集矩形当纹理上传"（大网格的 cell）没有做：30 万格的 cell 仍是圆角矩形 SDF 实例 + 层缓存，静止帧只贴图，够快。
- 效果图集没有单独计入 `CacheBudget`（P4 的建议）；它的字节数计入 `Chart::gpu_bytes`，由 gsdv 的文档预算一起释放。
- 列式点的渐变 / 图案仍画代表色（P4 的建议，留给 P6/P7）。
- 渐进绘制的粗略场景按抽样数据布局：比例尺沿用完整数据，tooltip 只命中抽样到的点（约 0.2 s 后换成完整场景）。
- 1000 万行 Markdown 文档的"打开到看见"仍以 JSON 解析为主（约 200 MB 文本解析 3～4 s），不在图表。

### 2.16 P6 实施记录（2026-11-24）：动画上 GPU

**做法：动画编译成"起点 / 终点"图元对（`crates/eguichart/src/animate.rs`），两条路径都只插值。**

- **动画标签**：`Sink::set_tag`（`SceneSink::with_tags`，`SceneIr::tags` 与图元一一对应）。`paint_plan` 给每个图元、它的标签、
  每个列式项（`tag::column(ci) | 项号`）、每个**离散**坐标轴组件（`tag::axis(vi, ci)`；连续轴不打标签，与 termchart
  `interpolate_axes` 一致）打标签；连续的点标记只在同一标签内合批。开了动画的图，静止场景的 IR 留作 `AnimSource`
  （`ChartScene::anim_src`：IR、每个图元记录时的裁剪 / 不透明度、按标签排序的下标），下一段动画的起点从这里取。
- **`AnimIr::build`（后台）**：按 key（`Element::key`；列式项是（视图，mark，数据行）；离散轴是组件）配对上一张场景与新场景，
  每个图元得到一个槽（延迟、时长、缓动、透明度起止、裁剪效果与进度起止）和逐图元的起点：
  - enter：按 G2 默认（柱 scaleInY / 转置 scaleInX、饼 waveIn、线 / 面积 pathIn、其余 fadeIn）或 `animate.enter.type` /
    `enterType` 通道。几何类效果是屏幕空间的仿射压缩（scaleIn* 的柱从基线、其余以左边 / 底边为轴；zoomIn 绕中心，标记半径
    一起缩）或扇形参数（waveIn 扫角度、极坐标柱长半径、zoomIn 在归一化空间缩到中心）——起点 = 变换后的终点图元，同类同点数；
    growInX / growInY 是裁剪线（露出），pathIn 是路径长度（线段按实例累计、面积按上边线的 x → 长度表），fadeIn 是透明度。
  - update（默认 morphing）：起点是画面上此刻的样子——没有动画在放时是上一张静止场景同 key 的图元，**打断时是被打断的动画在冻结时刻
    插值后的图元**（含此刻的透明度、裁剪进度，接着走）。同类同点数直接插值；系列点数变化（流式追加）按 termchart `frame` 的
    规则（重叠部分插值、新增点直接出现）；**形状不同**（柱 ↔ 扇形、点数不同的多边形、点 ↔ 柱）两边轮廓按周长重采样成同样点数
    （≥ 48）、对齐朝向与起点后作为多边形插值（动画期间画多边形，结束后的静止场景画原图元）；还对不上的旧图元淡出、新图元淡入。
    key 没对上时按 key / groupKey（termchart `keyframe::idents`，现在公开）找旧图元：一对多（split）时每个新图元都从同一个
    旧图元的样子出发，多对一（merge）时新图元从第一个匹配的旧图元出发，其余旧图元按 exit 退场。
  - exit：上一张有、新布局没有的 key，默认 G2 fadeOut；`animate.exit.type`（scaleOutX / scaleOutY / zoomOut / 任何 enter
    类型）倒放。exit 插在所属视图第一个新图元之前（termchart：先画退场的）。
  - 时间参数用 termchart `timing`（图元通道 > `animate.<阶段>` > `animate`；exit 默认跟 update 一样长；默认缓动 `cubicInOut`），
    没写时长的用 300 ms（G2 主题）。离散轴刻度标签按文字配对、从旧位置移到新位置（缓动取视图第一个 mark 的 update easing）。
  - 动画中的图元不画阴影 / 透明组（动画结束后的静止场景里画）。
- **缓动 LUT**：每条缓动 256 项（`animate::lut`），GPU 与 CPU 都查同一张表（线性插值），两边进度逐位相同。
- **CPU 路径**（后备 / 对照）：`AnimIr::frame(ms)` 逐图元插值（扇形按插值后的参数重新生成多边形）、套上透明度 / 裁剪 / 路径截断，
  得到一份 IR 重放到细分器——不重新布局、不克隆图元列表（`Anim::frame` 与它的逐帧克隆删掉了）。只在估计每帧细分在同步预算内的小图上播放
  （和以前一样）。同步接口（`paint` / `show`）同样走 `AnimIr`。
- **GPU 路径**（`gpu/anim.rs`、`anim_mix.wgsl`、`anim.wgsl`）：后台把 `AnimIr` 编译成一份普通 GPU 场景（终点实例）+ 每种实例
  一份起点实例（同一个编译器逐图元编译起点，逐种实例数必须相同；动画编译不跳过退化 / 透明的图元、折线不去重不断尖角、细矩形也走 SDF，
  保证一一对应；对不上时这个图元退回静止终点并计数 `fallbacks`）+ 每实例 48 B 记录（延迟、时长、缓动行、效果、透明度与裁剪进度起止、
  范围、本实例的路径起止长度），连同 LUT 上传。形状不同的 morph 两边用同一套三角形（按中间形状 earcut）+ 1 px 羽化环，逐顶点插值。
  UI 线程每帧只构造 paint 回调（带毫秒数）；回调的 `prepare` 在 egui 的帧 encoder 里派发计算着色器 `cs_mix`：按字类型（取终点 /
  f32 插值 / 预乘颜色插值并乘透明度）把起点 / 终点混合进绘制用的实例 buffer，并写出逐实例的片元效果（露出的裁剪线、pathIn 的目标长度）。
  网格、点、线段、矩形、扇形、trail 六条 pipeline 都有动画变体（`vs_anim`：多一个 16 B 的效果 buffer；片元按它丢弃——静止 pipeline
  的效果恒为 0，`anim_keep` 直接通过）。同一帧多层只派发一次。动画场景不走层缓存（每帧在变；像素场的层照旧）。
  动画中的文字（离散轴标签移动、跟着图元淡入淡出）在 UI 线程按槽的进度移动 / 改 `opacity_factor`，O(动画中的文字数)。
- **打断**：宿主要换数据时（`scene_job` 发现数据变了，或 Live Panel 追加用的 `scene_params_update`）旧动画在此刻冻结，后台从冻结时刻的
  样子构建新动画，换入后从 0 开始播——画面不跳（冻结的那几帧停住，超过 1 s 没等到新动画就解冻）。
- 调试：`EGUICHART_ANIM_SLOW=<倍数>` 放慢动画（截图看中间帧），`Chart::pin_animation` 钉住时钟（测试）。

**验收：**

- **t = 0.5 中间帧 GPU 对 CPU 路径**（`tests/animate.rs::mid_frame_gpu_matches_cpu_for_every_animation_type`，480×300，ppp 2，
  默认 300 ms cubicInOut 的 150 ms；fadeIn 用例 delay 50 + 200 ms linear）。阈值：不超过同一张图静止画面的 CPU / GPU 差异
  （文字、虚线在两种光栅下的差别）+ 严格分 0.1 / 容差分 0.006，且 GPU 起点逐实例对上（fallbacks = 0）、中间帧确实与终点不同。

  | 用例 | 严格分 | 容差分 | 静止画面的 CPU / GPU 差异（严格 / 容差） |
  |---|---:|---:|---:|
  | bars_scaleInY | 0.0120 | 0.0015 | 0.006/0.0009 |
  | bars_scaleInX_transposed | 0.0120 | 0.0014 | 0.006/0.0010 |
  | bars_growInX | 0.0120 | 0.0015 | 0.006/0.0009 |
  | bars_growInY | 0.0120 | 0.0015 | 0.006/0.0009 |
  | bars_zoomIn | 0.0310 | 0.0026 | 0.006/0.0009 |
  | bars_fadeIn_delay_linear | 0.0248 | 0.0080 | 0.006/0.0009 |
  | bars_morph_update | 0.0064 | 0.0009 | 0.006/0.0009 |
  | bars_exit_fadeOut | 0.0080 | 0.0021 | 0.004/0.0006 |
  | bars_exit_scaleOutY | 0.0052 | 0.0007 | 0.004/0.0006 |
  | bars_exit_zoomOut | 0.0060 | 0.0008 | 0.004/0.0006 |
  | bars_exit_scaleOutX | 0.0052 | 0.0007 | 0.004/0.0006 |
  | pie_waveIn | 0.0017 | 0.0007 | 0.000/0.0001 |
  | pie_morph_update | 0.0011 | 0.0001 | 0.000/0.0001 |
  | bar_to_pie_resample | 0.0098 | 0.0010 | 0.000/0.0001 |
  | line_pathIn | 0.2391 | 0.0159 | 0.166/0.0111 |
  | area_pathIn | 0.0186 | 0.0039 | 0.004/0.0005 |
  | line_morph_update | 0.1907 | 0.0127 | 0.163/0.0109 |
  | area_morph_update | 0.0072 | 0.0008 | 0.005/0.0005 |
  | line_stream_append | 0.2178 | 0.0140 | 0.156/0.0100 |
  | points_fadeIn | 0.2766 | 0.0163 | 0.219/0.0113 |
  | points_zoomIn | 0.3182 | 0.0151 | 0.219/0.0113 |
  | points_scaleInY | 0.3182 | 0.0151 | 0.219/0.0113 |
  | points_morph | 0.2171 | 0.0109 | 0.217/0.0109 |
  | sorted_bars_axis_labels_move | 0.0123 | 0.0011 | 0.006/0.0009 |

  全部 24 个用例 GPU 起点逐实例对上（fallbacks 0）。折线 / 点的严格分高是静止画面本来就有的文字、虚线、空心小圆抗锯齿差异（静止时已经 0.16～0.22）；柱、扇形、面积、形状重采样 morph 的中间帧与 CPU 的差别和静止画面同一量级。另有 split 测试（groupKey 一对多：三根新柱的起点都是旧的那一根柱）。

- **打断**（`interrupted_animation_continues_from_the_current_visual_state`、GPU 版）：A→B 播到 120 ms 时换成 C，新动画第 0 ms 与被打断
  时的画面相比：CPU 容差分 0.0046（严格 0.011），GPU（折线）0.0060（严格 0.10，文字）（< 0.01；只差连续轴的刻度，它们是新数据的，按 termchart 语义直接跳）；之后停在
  C 上（与不开动画、同样数据序列的画面相同）。
- **UI 线程关卡**（`tests/anim_perf_gates.rs`，release，960×540，ppp 2，Iris Plus）：

  | 场景 | 动画帧 UI 线程 p50 / p99（关卡 ≤ 80 µs） | 后台：配对 / 编译 + 上传 | GPU 一帧（插值 + 绘制，提交→完成） | 动画 buffer |
  |---|---:|---:|---:|---:|
  | 12 万点散点（逐点画），数据更新 → 每点按行号 morph | 5.4 / 7.4 µs | 183 / 256 ms | 11.0 ms | 17.9 MB |
  | 10 万根柱（列式，亚像素柱合成 872 列），enter scaleInY | 2.5 / 2.6 µs | 0.8 / 2.6 ms | 0.93 ms | 0.3 MB |

  之前（P5）：动画只在"逐帧插值细分在同步预算内"的小图上播放，300 柱 scaleInY 每帧 UI 线程 0.64 ms、1 万点折线 pathIn
  0.69 ms（§1.2），大图根本不播。

- termchart 终端输出：v4 画廊 100×30（`TERMCHART_IMAGE_CACHE=/tmp/g2-images`）与 master 逐字节相同（0 / 858，除 `report.md`）；termchart 只把 `keyframe::idents` 改成公开。
- CPU 画廊 PNG：429 张与 master 逐字节相同（0 / 429；静止路径不受影响）。GPU 画廊 429 个：成功 424、空图 5、错误 0、崩溃 0。
- G2 快照对照：与 master 相同——CPU 容差分 0.065 / 中位数 0.029 / p90 0.182 / 严格 0.321，GPU 0.064 / 0.028 / 0.181 / 0.319。
- 应用截图（浅色 / 深色，`EGUICHART_ANIM_SLOW` 放慢后连拍）在 `/tmp/gpu-p6/shots/`，逐张看过：Live Panel showcase（`showcase-{light,dark}-*`，放慢 4 倍：排名柱换位、标签跟着移动，环图、流式折线在 0.5 s 一次的更新里不断被打断，画面连续）、柱 scaleInY / 环 waveIn / 折线 pathIn（`anim-{light,dark}-*`，放慢 10 倍、`GSDV_CHART_ENTER=1`）、12 万点散点 zoomIn（`big-{light,dark}-*`）。Live Panel 的图表行数上限是 5000，10 万点以上的应用内截图用 Markdown 预览 + `GSDV_CHART_ENTER=1`（调试开关：预览图表第一次显示也播放 enter，默认关）。`cargo test --workspace`、`clippy --workspace --all-targets -D warnings`、`cargo fmt --check`、全部 release 关卡（termframe / termchart / eguichart `perf_gates`、`gpu_perf_gates`、`anim_perf_gates`、`gpu_parity` + `animate`）、`tests/e2e/third_party/tui_live_panel.sh` 都通过。

**和设计的出入 / 留给后面的事：**

- 设计写的是"vertex shader 里 mix(from, to)"；实际用一个计算 pass 把插值写回绘制用的实例 buffer，六条图元 pipeline 只多一个效果
  buffer 和片元里的一次比较——静止路径不受影响，插值规则（哪些字插值、颜色怎么混）只写一处。
- 列式点（≥ 1 万行）现在也动画（按数据行配对）；像素场（密度、heatmap）的层没有交叉淡化（换数据时直接换成新的场）。（§2.19 已做交叉淡化）
- 渐变 / 图案填充的图元动画时颜色不插值（颜料表按终点）；动画中的图元不画阴影 / 透明组。（§2.19 已做：颜料混合、效果组跟着动画）
- 12 万点的配对在后台约 0.2 s（逐图元的分配为主），动画开始比数据到达晚这么多；GPU 一帧（插值 + 逐点重画）约 10 ms。
- 形状不同的 morph 在 GPU 上用中间形状的三角化，起点 / 终点与中间差别很大的凹多边形在过渡中可能有重叠或缝（CPU 路径每帧重新三角化，精确）。
- 数值标签的过渡文字（termchart `tween_text`）没有做：标签跟着图元移动 / 淡入，文字直接是新值（逐帧排版新文字在 UI 线程上太贵，
  后台预排若干步留给 P7）。（§2.19 已做：后台预排每个可显示值的 galley）

### 2.17 P7 实施记录（2026-11-24）：交互状态、框选、缩放、拾取上 GPU

**做法：GPU 场景按"普通"状态编译一次，交互状态是 GPU 上的一组小 buffer，shader 在顶点阶段解析（`crates/eguichart/src/gpu/state.rs`、`state.wgsl`）。**

- **图元号**：GPU 状态模式下场景按普通状态记录（`build::strip_style`：去掉高亮、选中、图例高亮、区域高亮），`SceneSink::with_ids`
  给每个图元记标签（点标记照样跨图元合批，每个标记的标签记在 `SceneIr::marker_tags`）；编译时每个实例（网格逐顶点）记下所属
  图元的稠密号（`compile_with`；`plan.elements` 在前，列式项按 mark 接着排），亚像素柱合成一列时记下合成区间（`SceneIr::aliases`，
  状态取区间内的并）。动画场景（P6）按 `AnimItem::tag` 同样记，与静止场景**共用**状态 buffer。
- **buffer**（group 2，六条图元 pipeline 的静止与动画变体都绑）：每种实例一个图元号 buffer（`inst`，bit 24 = 状态描边，bit 25 = 细矩形）、
  每个图元 12 B 静态记录（外框中心、mark 槽、颜色类）、动态 `dyn`（每个图元一个状态字节：bit0 高亮集合、bit1 选中；每个颜色类一个字：
  视图有图例高亮 / 是高亮的值 / 被图例过滤）、每个 mark 槽 176 B（四种状态样式 + 缩放仿射）、32 B 全局（有选中 / 有高亮 / 区域高亮与矩形）。
  解析顺序与 CPU `paint::elem_state` 相同：选中 > 图例高亮 > 高亮（集合或区域）。没有状态的场景绑一个全 0 的共享 bind group。
- **状态样式**（`state::state_style`，与 `paint::apply_state` 一一对应）：填充 / 描边透明度倍数、填充 / 描边覆盖色、线宽覆盖、G2 默认的
  active / selected 1 px 黑色描边。点、矩形、扇形在 SDF 里直接改描边（矩形按 Middle 描边外扩；细到描边盖住填充时画成描边色，与 egui
  相同）；线段改颜色与线宽；网格改填充；只有填充的图元（面积、多边形）在记录时多画一遍 active / selected 样式、只留折线
  （`SceneIr::ghosts`，CPU 重放与动画都不画），编译成平时透明、状态加描边时才显示的线段；CPU 细分的细矩形状态加描边时整块画成描边色。
- **同步**（`GpuState::sync`，UI 线程每帧）：比较交互状态与上次写进 GPU 的副本，只写变化的字（高亮 / 选中按 key 找稠密号：图元 key 查表，
  列式 key 按行号二分；连续的字一次 `write_buffer`）；颜色类、全局、槽只在变了时写。写了就加状态版本，层缓存按版本失效重画。
  `SceneKey::style` 在 GPU 状态模式下只含 elementHoverScale（改几何），**高亮、选中、图例高亮、框选不再重建场景**。
- **框选**：brushHighlight / brushXHighlight / brushYHighlight 改成区域高亮（`ChartState::active_region`、`Action::SetActiveRegion`），
  两条路径都在绘制时按外框中心判断（GPU 在 shader 里，UI 线程 O(1)；以前每帧把框里的 key 放进集合）；列式 mark 因此不再因为框选退回
  逐行 `Element`。区域查询 `interact::brushed` / `SpatialIndex::query_rect` 只看矩形覆盖的格，与逐个扫描结果相同（测试）。
  brushFilter 仍是视口（后台重新布局）。
- **图例过滤**：颜色类的隐藏位立即生效（旧场景里该类的实例全透明），宿主照旧在后台重新布局（比例尺、图例跟着变）。
- **缩放 / 平移 / slider / scrollbar**：每个槽一个定义域窗口仿射（`state::window_affine`：构建时窗口 → 当前窗口，直角非转置坐标系的
  x / y），视口一变 UI 线程只写 176 B，旧场景马上跟手；后台重新布局（新刻度、新的 M4 降采样）到达后换入。与 CPU 按新窗口重新布局的
  画面相同（测试里容差分 0.0000）。
- **拾取**：粗线按画出来的宽度命中（max(4, 线宽 / 2 + 1)，索引与线性扫描同步改）；按 key 高亮只取命中项的 key（不把列式项实例化成
  完整图元）；同一帧交互与 tooltip 的两次拾取共用一次结果。面积、多边形、扇形（极坐标外轮廓）、点、矩形照旧（多边形内 / 距离），
  tooltip、十字线、元素选择两条路径共用同一份布局与拾取，结果相同。
- **退回烘焙**：像素场（密度、heatmap）、效果组（阴影、透明组）、渐变的状态覆盖色，GPU 状态表达不了：这张图记住
  （`Chart::state_baked`），之后按旧规则把状态烘焙进场景、状态变化时重建（后台）。
- 调试：gsdv 的截图请求文件支持 `pointer:x,y` / `click:x,y` / `drag:x0,y0,x1,y1` / `zoom:x,y,f`（`GSDV_SCREENSHOT_REQUEST_POLL`，
  经 `raw_input_hook` 注入真实的 egui 输入）。

**验收：**

- **状态样式 CPU / GPU 对照**（`tests/interact.rs`，480×300，ppp 2；GPU 路径断言没有重建场景）：

  | 用例 | 严格分 | 容差分 | 说明 |
  |---|---:|---:|---|
  | bars_hover_highlight | 0.049 | 0.0104 | 悬停（默认黑色描边）+ inactive 0.3；半透明描边矩形的边缘叠加差异（静止画面同样存在），阈值 0.015 |
  | scatter_highlight_by_color | 0.072 | 0.0023 | 按颜色高亮，active 描边覆盖 + inactive 透明度 |
  | lines_select | 0.104 | 0.0072 | 选中折线（默认描边 → 黑线）+ unselected |
  | area_select_outline | 0.015 | 0.0020 | 面积选中：状态描边 |
  | pie_legend_highlight | 0.017 | 0.0029 | 图例高亮（颜色类） |
  | pie_hover | 0.012 | 0.0014 | 扇形 SDF 加描边 |
  | columnar_scatter_hover | 0.027 | 0.0009 | 2 万点列式散点悬停 |
  | bars_brush_highlight | 0.027 | 0.0044 | 框选高亮（区域） |
  | columnar_bars_brush | 0.092 | 0.0233 | 2 万根亚像素柱框选：GPU 按普通状态合成像素列、CPU 按状态分开合成，阈值 0.03 |
  | scatter_legend_filtered | 0.024 | 0.0000 | 图例过滤：GPU 旧场景 + 隐藏位 vs CPU 重新布局 |
  | scatter_zoom_uniform | 0.025 | 0.0000 | 缩放：GPU 旧场景 + 窗口仿射 vs CPU 按新窗口重新布局 |

  另有：两条路径同样输入给出同样动作、状态清掉后画面逐像素回到原样（`interaction_round_trip_on_both_paths`）；动画中改状态
  （`state_change_during_animation_applies_to_interpolated_instances`：动画场景共用状态 buffer、插值后的柱子带上高亮，不重建，fallbacks 0，
  播完与 CPU 静止画面容差分 0.013）。
- **UI 线程关卡**（`tests/interact_perf_gates.rs`，release，960×540，Iris Plus；每帧 = 输入 → 动作 → 应用 → `show_scene`，GPU 路径）：

  | 图 | 悬停（tooltip + 高亮）p50 / p99 | 框选高亮 p50 / p99 | 滚轮缩放 p50 / p99 |
  |---|---:|---:|---:|
  | 100 万点散点（逐点、列式，后台构建 0.40 s） | 82～86 / 200～260 µs | 21 / 56～105 µs | 21 / 50～63 µs |
  | 10 万根柱 | 48～52 / 160～230 µs | 24～27 / 64～73 µs | 24～26 / 53～63 µs |

  关卡：框选、缩放 p50 ≤ 80 µs；悬停 p50 ≤ 100 µs（其中约 40 µs 是 tooltip 的文字排版与行 tooltip 求值，关掉 tooltip 时悬停 p50 约 40 µs）；
  p99 < 300 µs。之前（P6）这些交互每次都要重建场景：高亮 / 选中 / 框选在 100 万点上是一次 0.4 s 的后台构建（画面晚 0.4 s），
  框选高亮每帧在 UI 线程上把框里的 key 放进集合（10 万项几毫秒），缩放要等重新布局。
- G2 快照对照与 P6 相同：CPU 容差分 0.065 / 中位数 0.029 / p90 0.182 / 严格 0.321，GPU 0.064 / 0.028 / 0.181 / 0.319；P6 的动画中间帧对照
  逐项不变。`cargo test --workspace`、`clippy --workspace --all-targets -D warnings`（另加 eguichart `--features gpu,offscreen`）、
  `cargo fmt --check`、全部 release 关卡（termframe / termchart / eguichart `perf_gates`、`gpu_perf_gates`、`anim_perf_gates`、
  `interact_perf_gates`、`gpu_parity` + `animate` + `interact`）、`tests/e2e/third_party/tui_live_panel.sh` 都通过。
- 应用截图（浅色 / 深色，`/tmp/gpu-p7/shots/`，用截图请求注入真实指针输入）：柱图悬停 tooltip + 高亮（`hover-*`）、散点图例过滤
  （`legend-*`）、10 万根柱框选高亮（`brush-*`）、20 万点 slider 窗口缩放（`zoom-*`）、隔离运行没有 "Remote server failed" 提示
  （`isolated-run-*`）。隔离运行的 store 只写工作区、不写字体设置时预览图表停在 "preparing…"（master 同样，与本阶段无关），截图用完整的 store。
- termchart 终端输出：v4 画廊 100×30 与 master 逐字节相同（0 / 859 个文件差异）；termchart 只加了 `ChartState::active_region` 与
  `Action::SetActiveRegion`（终端后端不用）。

**和设计的出入 / 留给后面的事：**

- （§2.18 已做：热集合 + 层缓存底图 + 覆盖层）§3.8 设计的"悬停元素在覆盖层重画、其余元素按 uniform 整层调制"没有做：状态写进 buffer 后，走层缓存的层（≥ 2 万实例）每次状态变化
  整层重画一次（100 万点约 90 ms GPU），悬停在大图上移动时 GPU 时间偏高（UI 线程不受影响）。
- 渐变 / 图案填充的透明度状态样式不作用在颜料上（覆盖色可以；§2.19 已做）；网格的半透明填充用覆盖色时按顶点 alpha 近似。
- CPU 同步接口（`paint` / `show`）的动画帧按普通状态画，状态在动画结束后生效（GPU 路径的动画帧带状态）。
- 缩放仿射只用于直角、非转置坐标系；转置、极坐标的视口变化等后台重新布局。band 比例尺的窗口按类别取整，仿射是近似（重新布局后精确）。
- 悬停 1 万行以上的按颜色 / x 分组高亮（ByColor / ByX）仍走逐行 `Element`（分组要遍历全部 key）。

### 2.18 P0～P7 之后的修复轮（2026-11-24）：真实 bug、slider 文字、深色高亮、悬停与动画、密度

**1. "store 没有字体设置时预览图表一直 preparing…"（P7 记录）：不是图表管线的 bug，是截图调试的时序。**
全新 store 第一次启动时 `save_font_settings` 把字体默认值写回 store，写回的 `StoredWorkspace` 不序列化只读的旧键
`center_mode` / `selected_file`（`skip_serializing`），于是手写 store 里的 `center_mode: "preview"` 丢了，应用从 Agent 视图开始；
截图命令 `preview` 切到预览并**在同一帧截图**，这一帧图表块第一次出现、刚派发准备，所以截到 "preparing…"。真实使用时
（用户停在预览）图表正常出现（同样的空 store 第二次截图就有图）。修复：`preview` / `preview-scroll:` 截图等预览里的图表
都安定后再截（`MarkdownCharts::settled`：没有等待后台准备的块、没有进行中的场景构建、没有待换入的新结果；最多等 8 s）。
测试 `preview_debug_capture_waits_until_markdown_charts_settle`。截图（空 store、只写工作区）：
`/tmp/fix-r1/shots/item1-fresh-store-{light,dark}-a.png`。

**2. slider 手柄文字的浮点长尾。** G2 的手柄文字是 `labelFormatter ?? scale.getFormatter?.() ?? String`，线性比例尺没有
formatter，于是网页版同样显示 `48539.82176108565`。现在两条路径（终端 `termchart::layout`、egui `eguichart::layout`）的数值
（连续、非时间）按刻度间隔取精度：d3 `precisionFixed(step / 10)`（比刻度多一位），去掉末尾的 0（`Scale::format_slider`、
`format::fixed_for_step`）；`labelFormatter` 照旧优先（egui 以前忽略它，现在与终端一致）；时间仍是 `YYYY/M/D`。scrollbar
在两条路径上都没有文字。测试 `slider_labels_round_to_tick_precision`（termchart）、`slider_handle_labels_use_tick_precision_and_label_formatter`
（eguichart）。截图 `/tmp/fix-r1/shots/item2-slider-{light,dark}-a.png`（`48104` / `91320`）。

**3. 深色主题里的默认高亮描边。** G2 的 elementHighlight / elementSelect 写死 `{lineWidth: 1, stroke: '#000'}`。视图主题树加
`stateStroke`：浅色 `#000000`（与 G2 相同），深色 / 深色宿主 `#ffffff`（G2 dark 的 `colorBlack`）。CPU `paint::apply_state`
与 GPU 状态样式（`state_style` 把颜色写进槽，`state.wgsl` 读它，不再是常量黑）共用。终端后端不画状态描边。测试：
`interact` 新用例 `bars_hover_highlight_dark`（严格 0.0046 / 容差 0.0000）、`default_state_stroke_follows_theme`。
截图 `/tmp/fix-r1/shots/item3-hover-{light,dark}-a.png`。

**4. 悬停。** 剖析（`sample`，100 万点散点悬停循环）：UI 线程约 44% 在 `GpuState::sync` 的 `write_buffer`——wgpu 的每次
`write_buffer` 都新建一个暂存 buffer，Metal 上是一次 `IOAccelResourceCreate` 内核调用（约 15 µs，有抖动），悬停移动一次
要 2～3 次（旧元素、新元素的状态字节、全局）；约 28% 是 tooltip 文字排版（测量与绘制颜色不同，egui 排版缓存命中不了，
每段新文字排两次）。改动：

- **热集合**：不超过 8 个图元（含合成区间画出来的那个）的高亮集合放在全局统一变量里（`StGlobal::hot`，64 B），不写状态
  字节；悬停移动只写一次全局。大集合（按颜色 / x 分组）照旧写状态字节。
- **覆盖层**（§3.8 设计、P7 没做）：视图统一变量的 `_pad` 作绘制模式——0 普通（热集合算高亮）、1 层缓存的底图（热集合
  不算高亮）、2 覆盖层（只画热集合，其余实例在顶点阶段移出裁剪体）。层缓存按 `GpuState::version` 失效，热集合变化只加
  `hot_version`，所以悬停移动不再重画整层；`paint` 贴完缓存后，有热集合时用覆盖层的 bind group 再画这一层。图例过滤
  隐藏的实例也改成顶点剔除（以前画透明片元）。叠放顺序：悬停的图元画在最上面（底图里它按 inactive 画，被覆盖层盖住）。
- **文字**：排版一律用占位色、颜色走 `TextShape` 的 fallback 色（结果逐像素相同），测量与绘制、不同颜色共用一次排版。

| 960×540，Iris Plus，GPU 路径 | 之前（P7） | 之后 |
|---|---:|---:|
| 100 万点散点 悬停 UI 线程 p50 / p99 | 82～92 / 200～370 µs | 54～62 / 110～330 µs |
| 10 万根柱 悬停 UI 线程 p50 / p99 | 48～52 / 160～230 µs | 29～33 / 105～185 µs |
| 100 万点 悬停移动后一帧 GPU（`time_state_frames`） | 116 ms（整层重画） | 14～17 ms（贴图 + 覆盖层） |
| 框选 / 缩放 p50 | 21～27 µs | 14～38 µs（不变，噪声） |

关卡（`interact_perf_gates`）：悬停、框选、缩放 p50 ≤ 80 µs（悬停原来 100）；p99 框选 / 缩放 < 300 µs，悬停 ≤ 400 µs；
100 万点悬停移动后一帧 GPU ≤ 40 ms 且小于整层重画的 1/3。测试 `hover_on_cached_layer_uses_overlay_without_layer_redraw`
（3 万点走层缓存：悬停两个位置，状态版本不变、与 CPU 容差分 0.0006）。剩下的：悬停 p99 的尖峰主要是那一次
`write_buffer` 的内核调用——把状态写入挪到 `prepare` 用 `StagingBelt`（复用映射好的暂存块 + `copy_buffer_to_buffer`）能去掉；
覆盖层仍对全部 100 万个实例跑顶点着色（约 14 ms），记下每个图元的实例区间后只画那几个实例能到 1 ms 以下。

**5. 动画 GPU 帧。** 安静的机器上（负载 1.8）重测 12 万点散点变形：p50 14.6～21.8 ms（各次运行）；把 P7 的状态查找从
`st_of` 里去掉做对照仍是 14.1～14.7 ms——不是 P7 造成的，P6 的 11 ms 与 P7 回归时的 20.7 ms 是共用集显的频率 / 温度差异。
`anim_perf_gates` 加 GPU 帧回归防线 p50 ≤ 35 ms。

**6. 1000 万点密度 pass（没有合入）。** 基线：最小值 18.6～19.6 ms、p50 26～28 ms（同一份代码，§2.15 记 19.6～30）。试了两种预聚合：

- 按归一化坐标 64 × 64 块排序（后台），每个工作组一个块、共享内存直方图（4000 格）后把非零格加到全局：**更慢**，
  最小值 32～39 ms、p50 40～49 ms（Gen11 的共享内存原子操作在聚集的数据上冲突严重，16 KB 共享内存也压低了占用率）。
- 按 4096 × 4096 细网格行优先基数排序（后台约 +60 ms），每个调用处理连续 16 个点、像素不变时在寄存器里累加：图像与
  逐点原子操作逐像素相同，但交替 A/B 三轮的最小值 24.7 / 23.2 / 17.9 ms 对 26.8 / 22.3 / 19.3 ms，在噪声之内。
- 去掉累积本身做对照：最小值 19.6 → 14.4 ms——累积现在只占约 5 ms，其余约 14 ms 是行前缀和、`cs_max`、着色、临时
  buffer 分配与提交。所以预聚合没有合入；关卡保持 35 ms（25 ms 的目标最小值偶尔达到，不稳定）。下一步应针对着色
  （圆盘核每个像素读 2 × 直径次前缀和）与 `cs_max`，以及按尺寸复用计数 / 前缀和 buffer。

**回归**（`/tmp/fix-r1/regress`）：`cargo test --workspace`、`cargo clippy --workspace --all-targets -D warnings`（另加 eguichart
`--features gpu,offscreen`）、`cargo fmt --check`、全部 release 关卡（termframe / termchart / eguichart `perf_gates`、`gpu_perf_gates`、
`anim_perf_gates`、`interact_perf_gates`、`gpu_parity` + `animate` + `interact`）、`tests/e2e/third_party/tui_live_panel.sh` 都通过。
termchart v4 画廊 100×30（`TERMCHART_IMAGE_CACHE=/tmp/g2-images`）与 master 逐字节相同（0 / 859 个文件差异；画廊里没有落在刻度之间的
数值 slider 手柄，终端的 slider 文字改动没有在画廊里出现）。G2 快照对照：CPU 0.065 / 0.029 / 0.182 / 严格 0.321、GPU 0.064 / 0.028 /
0.181 / 0.319，与 P7 相同。应用截图（release，隔离 HOME / store，浅色 / 深色）在 `/tmp/fix-r1/shots/`，逐张看过：空 store 的预览图表
（`item1-*`）、slider 手柄文字（`item2-*`）、柱图悬停的主题描边（`item3-*`）、6 万点散点悬停（层缓存 + 覆盖层，两个位置，`item4-*`）。

### 2.19 效果补全轮（2026-11-24）：过渡文字、动画 / 状态下的颜料与效果、像素场交叉淡化、点的颜料、图集预算、深色 tooltip

用户要求：egui 画出 G2 的全部效果，GPU 优先，重活在后台。这一轮补 §2.12～§2.18 记下的效果缺口。

**1. 数值标签的过渡文字（P6 遗留）。** termchart `tween_text` 的语义（前后缀相同、只差一个数字时按进度插值数字，
小数位取两者较多的）。后台构建 `AnimIr` 时（`AnimIr::build` 现在带排版接口）对每个起点 / 终点都是文字、只差一个数字的
图元预排 `animate::Tween`：数值跨度在 256 个可显示值以内时**每个可显示的值**各排一个 galley（按数值取，与 termchart
逐帧算出的文字完全相同）；跨度更大时按进度排 64 步。一段动画最多预排 5 万个 galley（上万个标签的大图超出部分直接显示新值）。
UI 线程每帧只按进度取 `Arc<Galley>` 换进 `TextShape`，再按记录时的水平锚点（`SceneIr::text_anchors`）修正宽度变化——
居中的标签保持居中。CPU 路径（`AnimIr::frame`）与 GPU 路径（`TextAnim::tween`）共用同一份 `Tween`；打断时起点是此刻的
过渡文字。termchart 只把 `animate::split_number` 改成公开。测试：`animate::number_labels_tween_during_update_animation`
（150 ms 时 33 → 71、85 → 21 的标签是 52 / 53，90 ms 时在 33～52 之间，结束是 71 / 21；GPU 场景每个标签都有过渡文字），
`mid_frame_gpu_matches_cpu_for_every_animation_type` 加 `bars_label_text_tween`（严格 0.0081 / 容差 0.0010，静止画面 0.008 / 0.0011）。

**2. 动画与交互状态下的渐变 / 图案。**

- **颜料乘实例的不透明度。** 着色实例的颜色本来就是白色 × 整体不透明度（矩形、扇形、线段经 `self.a`），以前 `paint_fill`
  不看它、记录里另带一份不透明度。现在记录只带颜料自己的不透明度，`paint_fill` 乘 `base.a`（覆盖率网格的顶点色也改成
  白色 × 不透明度 × 覆盖率）。于是交互状态的透明度（`st_fill` 乘的系数）、动画的淡入淡出（`cs_mix` 乘的透明度）都作用在
  渐变 / 图案上。状态覆盖色照旧把颜料号清零画实色。
- **着色图元跟着动画。** `Prim::Painted` 有了插值 / 仿射：每块几何（多边形、多环、圆角矩形、扇形、描边）按对应的图元
  规则插值，参照包围盒一起插值 / 变换，CPU 图元能对上就插值（`FillGradient` 也有了插值）。GPU 编译起点时，颜料相同就用
  终点的颜料号（不混合，渐变按终点包围盒）；颜料不同时起点的颜料记进同一张颜料表，`anim_mix.wgsl` 的颜料字（新类型 3：
  u32，4：网格 uv.x 的 f32）两边不同时在效果里记下起点颜料号与进度（`fx.x` 第 4 位、`fx.z`、`fx.w`），片元
  `paint_fill_anim` 按进度混合两种颜料在这个像素的颜色。pathIn 的 `z / w` 另有用途，不混合。
- **顺带修掉的真 bug：** `SceneSink::painted` 录内层 CPU 图元时把它们的标签也推进了外层的标签表，之后每个图元的标签
  错位一格——渐变 / 图案柱的 GPU 状态认错图元（悬停的那根也按 inactive 画）、动画配对认错 key。现在内层标签截掉。
- **阴影 / 透明组动画期间照常画。** `AnimIr` 只在效果组的组员不是同一个槽、有文字、是 pathIn、或中间插了退场图元时才
  丢掉效果；其余的组（一个图元的全部绘制，绝大多数情况）留下。GPU 动画编译把整组按起点、终点各编译一遍（阴影一律走离屏，
  离屏块取两边范围的并；逐种实例数对上才用），记录统一用组员的槽。`ScenePaint::prepare` 在派发插值之后、同一个 encoder
  里重画效果图集（内容 → 模糊），阴影与透明组跟着插值后的实例走（静止场景仍是只画一次）。

测试（`tests/paint_effects.rs`，480×300，ppp 2）：

| 用例 | 结果 |
|---|---|
| inactive 0.3 下的实色 / 线性渐变 / 径向渐变 / lines 图案柱：非悬停柱的"墨量"比值 | 0.30 / 0.30 / 0.30 / 0.30（以前颜料柱是 1.0），悬停的柱不变 |
| 渐变柱 fadeIn（200 ms linear）100 ms 时 / 结束时的墨量 | 0.50 |
| 红 → 蓝两种渐变之间 update，t = 0.5 的像素 | (134, 13, 134)，两端平均 (134, 13, 134)（以前是交叉淡化的 (134, 70, 191)） |
| 带阴影的柱 scaleInY，t = 0.5：柱右侧 6 px 处下半段 / 上半段墨量 | 213 / 0（阴影跟着长出来的柱），6 个效果组，图集每帧重画（1 → 2 次） |
| 环（opacity 0.6 + 6 px 白描边）waveIn | 3 个离屏透明组动画中保留，fallbacks 0 |

**3. 密度 / heatmap 换数据时交叉淡化（P5/P6 遗留）。** 动画场景里每个像素场单独成一层（`Compiler::layer_break`），
层缓存贴图时乘这个场所在槽的透明度（`AnimBuffers::layer_alpha`；`blit.wgsl` 的不透明度经实例号传入，平常是实例 0 →
1）；旧场作为淡出的退场图元、新场淡入。列式 mark 的密度场有了动画 key（每个 mark 一个，`AnimKey::Row(视图, mark, MAX)`），
新旧两张场能配上对。测试 `density_and_heatmap_fields_crossfade_on_data_update`：heatmap 旧团 / 新团的墨量 359 → 180、
180 → 359；密度（2 万点，`density: true`）145 → 72、66 → 132（以前直接换成新场）。

**4. 点标记的渐变 / 图案（P4/P5 遗留）。** 填充是渐变或只有 GPU 能画的颜料的点交给 `Sink::painted`：标记轮廓（圆按 48 边、
其余与点 SDF 相同的顶点）的覆盖率网格逐像素着色 + 实色描边；CPU 路径的闭包照旧画代表色的标记（CPU 输出不变）。列式点
的类模板探测遇到着色图元时退回逐项画（≤ 5 万行；更多时取代表色模板，保持列式快路径）。测试
`gradient_fills_on_points_and_columnar_points`（3 个点与 1.2 万行列式点：`l(0)` 红 → 蓝的点左侧 (204, 0, 51)、右侧 (51, 0, 204)）。
trail 与文字的渐变 / 图案没有做（见末尾）。

**5. 效果图集计入全局纹理预算（P4/P5 遗留）。** `CacheBudget` 也登记效果图集（弱引用），总量 = 层缓存 + 图集，超出时
按最近使用回收层缓存；图集随场景释放、不单独回收（画阴影的那一帧必须有它）。`ChartGpu::layer_cache_bytes` 含图集，
新增 `fx_atlas_bytes`。测试 `effects_atlas_counts_in_the_texture_cache_budget`（环的透明组图集 5.3 MB 计入，图表释放后为 0）。

**6. 深色主题的 tooltip。** G2 的 tooltip 是 HTML，`dark.ts` 给它 `background #1f1f1f`、`opacity 0.95`、标题 / 名字 / 值
`#A6A6A6`、十字线 `#fff` × 0.25。视图主题树的 `tooltip` 加上这些键（浅色：白底、原来的深灰文字），`tooltip::tip_style` 读它，
两条路径共用。测试 `tooltip_follows_the_dark_theme`（深色 tooltip 底在两条路径上都是 (33, 35, 40)——0.95 透出深色视图底；
浅色 255）。

**7. 性能跟进（悬停 `write_buffer` 尖峰、覆盖层只画热实例、密度 buffer 复用）没有做**（时间留给效果项）。

**gsdv：Live Panel 的 `set`（换数据 / spec）现在在原图表上换入**（`termchart::Chart::adopt_prepared`，O(1)），播放 update
动画；以前是新建 `eguichart::Chart`，直接跳到新画面，所以面板里看不到过渡文字、颜料混合、交叉淡化。窗口变了时照旧新建。
测试 `set_chart_data_morphs_the_existing_chart_instead_of_jumping`。

**应用截图**（release，隔离 HOME / store，`/tmp/fix-r2/shots/`，逐张看过）：

- `enter-{light,dark}-{a,b,c,d}`：Markdown 预览，`GSDV_CHART_ENTER=1`、`EGUICHART_ANIM_SLOW=20`——渐变 + 阴影柱 scaleInY
  （阴影跟着柱长）、透明组环（深色下白描边压在填充上、不透底）、径向渐变的点淡入；d 是结束画面。
- `panel-{light,dark}-{1..8}` 与拼图 `panel-{light,dark}-grid`：Live Panel 每 6 s 换一次数据（`EGUICHART_ANIM_SLOW=10`）——
  柱顶标签 77 → 76 → 73 → 68 → 61 → 53 逐帧过渡、渐变柱带阴影 morph、heatmap 旧团淡出新团淡入。
- `tip-{light,dark}-a`：悬停柱的 tooltip，深色是 #1f1f1f 底 + #A6A6A6 文字。

**回归**（`/tmp/fix-r2/regress`）：`cargo test --workspace`（1228 个通过）、`cargo clippy --workspace --all-targets -D warnings`（另加 eguichart `--features gpu,offscreen`）、`cargo fmt --check`、release 关卡（termframe / termchart `perf_gates`、eguichart `gpu_perf_gates`、`anim_perf_gates`、`interact_perf_gates`、`gpu_parity` + `animate` + `interact` + `paint_effects`）、`tests/e2e/third_party/tui_live_panel.sh` 都通过。eguichart CPU `perf_gates` 在这台机器负载约 3.3 时偶尔有一项擦边（10 万点面积 15.3 ms / 15 ms、bars_300 首帧 p99 228 µs / 200 µs），重跑通过；同样条件下 master（d51a70f）串行跑三次三次都超（面积、悬停 p99），是环境噪声。GPU 数字：12 万点 morph 动画帧 UI p50 5.3 µs、GPU 一帧 20.9 ms；100 万点悬停 UI p50 / p99 65 / 168 µs、悬停后 GPU 14.4 ms；1000 万点密度 pass 最小 19.9 ms。termchart v4 画廊 100×30（`TERMCHART_IMAGE_CACHE=/tmp/g2-images`）与 master 逐字节相同（0 / 859）。G2 快照对照与之前相同：CPU 0.065 / 0.029 / 0.182 / 严格 0.321，GPU 0.064 / 0.028 / 0.181 / 0.319。

**留给后面的事：**

- trail、文字的渐变 / 图案仍画代表色（trail 的梯形 + 圆没有简单轮廓；文字是 egui 形状，要自己的文字 pipeline 才能逐像素着色）。
- 着色图元 morph 时颜料相同就按终点包围盒着色（柱长高时渐变不随柱缩放；G 每帧按当前包围盒算）；颜料不同按各自包围盒混合。
- 动画中保留的效果组有限制：组员不同槽（交叉淡化的拆分）、含文字（文字阴影）、pathIn 的线 / 面积，仍在动画期间不画效果。
- 列式点超过 5 万行时渐变 / 图案画代表色；每个着色点一块覆盖率网格 + 一条颜料记录（记录按包围盒各一条）。
- 效果图集只计入预算、不被回收；单张图的图集很大时只挤掉层缓存。
- 第 7 项性能跟进全部留着：悬停 p99 的 `write_buffer` 尖峰（`StagingBelt`）、覆盖层只画热集合的实例区间、密度 pass 复用计数 / 前缀和 buffer。

### 2.20 整体复审的修复轮（2026-11-24）：空绘制、构建失败、能力检查、上限与预算、device 丢失、UI 线程的重活

对 eguichart（GPU 与 CPU 路径）做了一次整体复审，下面每一条都先写了能复现的测试（除注明的以外，改之前都失败），
回归测试在 `tests/gpu_robust.rs`、`tests/build_failures.rs`、`tests/cpu_scroll.rs`。

**真实 bug：**

1. **空像素场 → 没绑 buffer 的网格绘制。** 全部点落在显式定义域外、或 y 全是 NaN 的密度图（≥ 10 万行自动开），像素场为空，
   上传时被换成 `Draw::Mesh(0..0)`；场景没有别的网格时 mesh buffer 是 `None`，`draw_indexed` 触发 wgpu 校验错误（渲染线程
   panic）。现在 `Draw::is_empty()` 的绘制直接跳过，只剩空绘制的层换成空的形状层（不再发 paint 回调）。
   测试 `empty_density_field_renders_without_validation_error`。
2. **崩溃的后台构建无限循环。** gsdv 里 `spawn_blocking(..).await.ok()` 把 panic 变成 `None` → `abandon_build` → 下一帧又给出同一个任务。
   现在 `SceneJob::try_build` / `try_build_progressive` 用 `catch_unwind` 捕获 panic 并记下原因（`Chart::abandon_build` 取回），
   `Chart::fail_build` 按场景摘要计数：第一次立即重试（多半是任务被取消），之后 100 ms 起翻倍退避（最多 5 s，`next_frame`
   给出重试时间）；失败 3 次后 GPU 后端的图退回 CPU 路径（`Chart::gpu_fallback()`，重新计数），CPU 路径的图不再重试、画
   "图表构建失败 …"（换 spec / 数据后重试）。UI 线程同步构建也经 `try_build`。摘要里的 prepare 结果按地址比较，失败记录
   留住那个 `Arc`，地址不会被新的 prepare 结果复用。gsdv 只把 `build_progressive` 换成 `try_build_progressive`。
   测试 `panicking_build_backs_off_and_stops_after_repeated_failures`、`repeated_gpu_build_failures_fall_back_to_cpu`。
3. **没有 adapter 能力检查。** GL 后端上 egui-wgpu 按 `downlevel_webgl2` 请求 device（没有顶点 storage buffer、没有计算着色器），
   图表 GPU 后端照样启用，第一次画就校验失败；而选卡时独显 GL 排在集显 Metal / Vulkan 前面。现在：
   - `ChartGpu::check_capabilities(adapter, device)` 查 `VERTEX_STORAGE | COMPUTE_SHADERS`、每阶段 ≥ 6 个 storage buffer、
     storage 绑定 ≥ 1 MiB、计算工作组 ≥ 64；gsdv 在 `start_chart_gpu` 里先查，不满足时打印原因、图表走 CPU 路径。
   - `eguichart::gpu::adapter_rank` 是 headless 与 gsdv 选卡共用的排序键（原来两份 `device_rank` / `backend_rank`）：
     硬件原生后端（按独显 → 集显 → 虚拟 / 其他）→ 硬件 GL → 软件 adapter。gsdv 测试
     `integrated_native_backend_wins_over_discrete_gl`、`hardware_gl_still_wins_over_software_adapter`。
   - `ChartGpu::from_render_state` 的采样数取 egui 渲染器的（当时由 vendor 加 `Renderer::msaa_samples()`；现在由宿主传入 samples），不再写死 1。
4. **GPU buffer 没有大小上限。** 600 万格的 heatmap 要 288 MB 的矩形 buffer（> 256 MiB 的 `max_buffer_size`），280 万实例以上的
   动画超过 128 MiB 的 storage 绑定。现在编译完先 `GpuSceneData::check_limits(device.limits())`：静止场景超限时这张图退回
   CPU 路径（超大网格在那里光栅化，§2.15），`ChartScene::gpu_fallback` 记下原因，图表记住、之后不再试 GPU（换数据 / 后端时
   清掉）；动画超过 storage 绑定上限或整段动画估计超过 `anim::ANIM_BYTE_BUDGET`（256 MiB）时不播 GPU 动画（直接换成终点）。
   测试 `oversized_instance_buffers_fall_back_instead_of_failing_validation`（device 上限压到 1 MiB / 64 KiB 复现）。
5. **层缓存超预算时互相回收。** 可见的图的层缓存合计超过 64 MB 时，每帧 A 重新分配挤掉 B、B 再挤掉 A，整层每帧重画。
   现在预算按帧序号（回调的 egui pass 号变化时加一）保护这一帧、上一帧画过的缓存，不回收它们；放不下时不分配，这一层直接画
   （像素场的层例外，只能经缓存画）。上传时（后台）同样先 `reserve`。测试 `visible_layer_caches_over_budget_do_not_thrash`
   （8 × 9 MB 同屏：之前每帧 +8 次分配，现在 0）。
6. **效果图集无上限。** 图集按需长到 8192²，两张约 512 MB，且随场景常驻。现在每张图的图集（A、B、文字遮罩合计）封顶
   `effects::FX_ATLAS_BYTES_MAX`（96 MiB），装箱时超出面积的块放不下：透明组直接画（逐颜料 opacity，与图集不可用时相同），
   阴影不画。测试 `shelf_pack_keeps_the_atlas_under_the_area_cap`。（相同尺寸与 σ 的区域共用一块没有做：区域内容按图元
   各不相同，要比较内容才能共用。）
7. **离屏的图留着动画 buffer。** `release_gpu` 只释放静止场景；正在播放的动画（起点、终点、记录 buffer）留着。现在一起释放
   （后台），`gpu_bytes` 也计入动画。测试 `release_gpu_also_releases_the_playing_animation`。
8. **device 丢失。** `ChartGpu::on_device_lost(f)` 注册 wgpu 的回调：置位 `is_lost()`，持有这个后端的图表随即不再用它
   （`uses_gpu()` 为假、旧 GPU 场景不再画、状态不再写），按 CPU 路径重建；`f` 投递消息。gsdv：回调投递
   `AppEvent::ChartGpuLost`，处理函数丢掉 `chart_gpu`，渲染路径随后对每张图 `set_gpu(None)`（换后端时释放旧场景）。
   测试 `device_loss_switches_charts_to_the_cpu_path`（`device.destroy()` 触发）。
9. **跳过的帧之后动画不再派发。** 插值在 `prepare` 里录进 egui 的 encoder，按毫秒数记"已派发"；eframe 在 surface
   Timeout / Outdated 时丢弃 encoder，钉住 / 暂停的动画之后同一毫秒数永远不再派发。现在 `prepare` 只记"这一帧（帧号）已录制"，
   `paint` 确认后才算完成。`GpuOffscreen` 的跳帧模拟改成完整的一帧（自己的 egui pass）。测试
   `skipped_frame_redispatches_animation_at_the_same_ms`。
10. **同一场景一帧画两处共用一个视图统一变量。** 后写的位置覆盖先写的，两处都画在第二个位置。现在场景有视图槽（最多 8 个），
    回调在 `prepare` 里按帧号认领：同一帧里视图相同的共用一个，不同的各用一个；`paint` 用认领到的槽（`ScenePaint::new`，
    带 `frame`）。测试 `same_scene_painted_twice_in_one_frame_draws_at_both_places`（`GpuOffscreen::render_ui`）。

**UI 线程的重活：**

11. **失败的 prepare 每帧重跑。** termchart 不缓存 prepare 的错误；eguichart 按关键帧缓存失败（termchart 在输入变化时清掉错误），
    1000 帧坏 spec 约 30 µs。测试 `failed_prepare_is_not_rerun_every_frame`。关键帧切换时的 prepare 也不在 UI 线程了
    （之后的修复轮）：termchart `Chart::keyframe_job` 给出 `Send` 的任务（按播放顺序 prepare 还没有结果的关键帧，
    带稳定颜色的记忆与终端背景，每帧一个 `KeyframeDone`），`adopt_keyframe` 换回（输入变了的代数作废）；
    `set_keyframe_prefetch(true)` 在当前帧好了之后起一个后台线程跑它，到了换帧时间目标帧还没好时停在当前帧
    （`next_frame` 每 16 ms 再看），好了再换、过渡从那时开始。每个关键帧的 prepare 错误也缓存。eguichart 的
    `Chart` 与 gsdv TUI 的图表默认打开。测试 `keyframe_switch_does_not_prepare_on_the_ui_thread`（第 1 帧 15 万点：
    prepare 约 36 ms，换帧期间最慢一次 `scene_job` 约 75 µs）与 termchart `keyframe_prefetch_*`。
12. **CPU 路径滚动复制整份网格。** 原点变了时 `translate` 克隆并改写整份网格（最多 64 MB）。现在按构建时的原点画、
    `transform_after_rounding_range` 在细分之后整体平移（平移量取到物理像素整数倍，像素对齐不变），形状只克隆 `Arc`。
    测试 `scrolled_cpu_scene_is_translated_after_tessellation_without_copying_meshes`。
13. **像素场每次重画都分配累积 buffer。** `GpuField` 现在留着计数 / 前缀和 buffer、统一变量与 bind group（≤ 32 MiB；更大的
    仍临时分配），尺寸不变时只 `clear_buffer`。
14. **选中集合每帧比较。** 没改：`ChartState` 的集合没有版本号（termchart 的类型），比较只在集合非空时 O(|集合|)，克隆只在变化时。
15. **图片解码一图一线程、缓存无界、以整段 data URL 为键。** 现在 2 个常驻解码线程、按内容摘要为键、最多 256 张（LRU，解码中的
    不回收）；场景记下构建时的解码完成次数，有图片在解码的场景只在它变了之后才重建（之前解码期间每帧重建）。
    测试 `decoded_images_are_kept_in_a_bounded_lru`。

**文档与质量：** §5.2 改成实际情况（层缓存在回调里的重新分配、像素场累积资源、视图槽）；`scene_job` 的"一帧多次调用安全"
现在属实：`play_enter` 的请求在宿主接下任务（`begin_build`）或换入场景时才清（测试
`discarded_scene_job_keeps_the_enter_replay_request`）；后台释放队列有界（64 项，满了就地释放；
`flush_background_drops`，测试 `background_drop_queue_is_bounded_and_flushable`）；vendor egui-wgpu 在没有 backdrop 回调的
帧 `destroy` 离屏纹理并移除 `BackdropTexture`（透镜关掉后不再常驻一张整屏纹理）。

**perf_gates 用 `--test-threads=1` 失败（20，master 上也一样）。** 单独跑（`--exact`）每个关卡都稳定通过（安静时 10 万点面积
p50 约 6 ms、悬停 p50 / p99 约 80 / 170 µs）。逐对排查：只有排在 `background_scene_…`（以及 `hybrid_relayout_…`）之后的关卡变慢
（面积 p50 6 → 13～16 ms、悬停 p99 0.2 → 2～8 ms，约一半的轮次）；把 `drop_in_background` 临时改成就地释放后这种变慢消失（3 / 3）。
等后台释放队列清空（`flush_background_drops`）、`malloc_zone_pressure_relief`、再等 300 ms 都没有用：是这两个关卡经
`accept_scene` 交给后台线程的几十 MB 旧场景在别的线程上释放之后，同一进程里之后的大分配变慢（macOS 分配器的跨线程释放），
不是关卡本身。修法：
- 这两个关卡移到 `tests/scene_perf_gates.rs`（自己的进程）；
- 计时关卡互斥（`perf::exclusive`：并行跑时关卡之间不再互相抢 4 核机器），每个关卡开始前 `perf::settle`（等后台释放线程清空、
  跑两帧空的 egui pass）；
- 帧经 `ctx.run_ui`（帧末的 galley 缓存整理会跑，之前直接调 `frame_shapes`）；测量前预热 3 次；
- 上限按实测写实（`tests/perf_gates.rs` 开头列出每项的实测与余量；之前写的"约 3 倍"并不属实，面积只有 2 倍、并行时更少）：
  10 万点面积 15 → 20 ms（并行时偶尔整轮 15～17 ms），其余不变。

之后 `perf_gates` + `scene_perf_gates` 在 `--test-threads=1` 与默认并行下各连跑三次都通过（负载 < 2：面积 p99 5.9～7.0 ms，
悬停 p99 152～197 µs）。

**回归**（合并 master 57bbafc 之后，`/tmp/fix-eg/regress`）：`cargo fmt --check`、`cargo clippy --workspace --all-targets -D warnings`
（另加 eguichart `--features gpu,offscreen` 与不带 feature）、`cargo test --workspace`（1309 个通过）、eguichart
`--features gpu,offscreen` 全部测试（含 `gpu_parity`、`animate`、`interact`、`paint_effects`、新的 `gpu_robust`）、release 关卡
（eguichart `perf_gates`、`scene_perf_gates`、`gpu_perf_gates`、`anim_perf_gates`、`interact_perf_gates`；`perf_gates` +
`scene_perf_gates` 另跑 `--test-threads=1`；termchart / termframe `perf_gates`）都通过。CPU 画廊（官网示例 429 个，
`/tmp/g2-resolved-v4`）与 master 57bbafc 的 eguichart 逐字节相同（0 / 429）；termchart 没有改动。G2 快照对照：
CPU 0.064 / 0.029 / 0.182 / 严格 0.319，GPU 0.063 / 0.028 / 0.181 / 0.318（比 §2.19 略好，来自 termchart 的 d3 分箱）。

### 2.21 遗留 A 轮（2026-11-24）：悬停的状态写入与覆盖层、效果图集按内容共用

§2.18 / §2.19 记下的性能遗留（悬停 p99 的 `write_buffer` 尖峰、覆盖层对全部实例剔除）与 §2.20 的图集共用。

**1. 状态写入挪到 `prepare`，经复用的暂存带（`gpu/state.rs`）。** `GpuState::sync`（UI 线程）不再调 `queue.write_buffer`
（wgpu 每次都新建一个暂存 buffer，Metal 上是一次 `IOAccelResourceCreate` 内核调用），只在副本里改字、记下待写的区间
（`dyn` 的字区间、全局、槽；一直不画时最多 64 个区间、多了合成一个）。paint 回调的 `prepare` 调 `GpuState::flush`：从
`ChartGpu` 共用的 `wgpu::util::StagingBelt`（64 KiB 一块，`finish_and_recall_on_submit`，提交完成后自动重新映射、循环复用）
取空间，`copy_buffer_to_buffer` 录进 egui 的 encoder；超过一块的单次写入（大集合的状态字节）照旧 `write_buffer`。
跳帧安全：录进 egui encoder 的改动等 `paint` 里 `confirm(帧号)` 才清掉（eframe 跳过的帧丢弃 encoder，下一帧按新帧号重录；
同一帧这张图的其他层不重录）；层缓存重画用自己的 encoder 并立即提交，先把待写的改动录进那个 encoder（排在 egui 的
encoder 之前）。离屏计时（`time_state_frames` / `time_gpu`）同样先录。测试 `state_change_in_a_skipped_frame_is_rerecorded_next_frame`
（`gpu_robust`：改状态的那一帧被跳过，下一帧悬停高亮照样出现；把"录了就算写完"放回去时失败，32910 字节不同）。

| 960×540，Iris Plus，GPU 路径 | 之前（负载约 4） | 之后（负载约 4） | 之后（负载 2.7～3.5） |
|---|---:|---:|---:|
| 100 万点散点 悬停 UI p50 / p99 | 56～65 / 190～330 µs | 47～50 / 160～260 µs | 47～48 / 156～174 µs |
| 10 万根柱 悬停 UI p50 / p99 | 25～34 / 140～265 µs | 14～20 / 97～146 µs | 14～15 / 101～114 µs |
| 框选 / 缩放 UI p99 | 60～80 µs | 5～25 µs |
| `prepare` 里录状态 p50 / p99（暂存带预热后） | — | 1.1～1.6 / 2.4～2.8 µs |

悬停 p99 剩下的尖峰不是状态写入：分段计时与 `sample` 剖析都指向 tooltip——egui 0.37 给每段新文字排版（harfrust 每次
现编 shape plan，约占排版的 1/3），这个进程里一次新数字排版 10～240 µs（同一进程单独测是 p50 7 µs / p99 80 µs），
另有 tooltip 阴影的 6 个圆角矩形 CPU 细分（约为排版的一半）。关掉 tooltip 时 100 万点悬停 p50 / p99 是 10～11 / 48～80 µs。
所以 100 万点散点的 p99 ≤ 150 µs 目标没有稳定达到（较安静时 156～174 µs），10 万根柱达到了；要继续压得改 egui 的排版
（缓存 shape plan）或者 tooltip 的阴影（按尺寸缓存细分结果）。关卡（`interact_perf_gates`）：p50 ≤ 80 µs 不变；p99 框选 / 缩放
300 → 100 µs，悬停 400 → 300 µs；新增 `prepare` 录状态 p50 ≤ 10 µs、p99 ≤ 100 µs（关卡里每帧提交后等完成，与应用里
垂直同步的帧间隔相同；不等时紧循环里暂存块来不及回收、偶尔新分配一块）。暂存带每个 `ChartGpu` 第一次用时分配几块
（关卡丢掉前 8 次）。

**2. 覆盖层只画热集合的实例区间（`gpu/scene.rs` `InstRuns` / `HotRanges`）。** 上传时（后台）对每种实例（点、线段、矩形、
扇形、trail）的图元号字建连续段（段起点 + 图元号；图元号不是非降时另存按图元号排序的段号），`hot_ranges()` 按热集合
（≤ 8 个图元）二分出实例区间，覆盖层的 `draw_with(.., Some(&hot))` 对每个绘制只发与这些区间的交（`pass.draw(0..6, 子区间)`），
没有交的绘制不设 pipeline；阴影、合成、像素场没有交互状态，覆盖层不画；网格（逐顶点）照旧整块画、顶点阶段剔除。
叠放顺序与之前相同（绘制顺序、绘制内按实例号）。100 万点散点 CPU 侧多 8 B / 实例（段起点 + 图元号）。

| 100 万点散点，悬停移动后一帧（`time_state_frames`，墙钟，含贴 1920×1080 的层缓存与提交） | |
|---|---:|
| 之前（覆盖层对 100 万个实例跑顶点着色再剔除） | 13.7～16.7 ms |
| 之后 | 0.86～1.3 ms |
| 对照：没有悬停（只贴层缓存） | 0.49～1.05 ms |

关卡改成"悬停后一帧 ≤ 没有悬停的一帧 + 1 ms"（之前是 ≤ 40 ms），且仍小于整层重画的 1/3。

实施中的一个 bug（合并前已修，应用截图发现）：`inst` 字与热集合的图元号都是"稠密号 + 1"（0 = 不属于图元），第一版
`hot_ids` 减了 1，覆盖层画的是相邻的那个（在顶点阶段又被剔除）图元，悬停的点在走层缓存的层上不见了。整图的容差分
（0.0006）看不出一个点的差异，所以 `hover_on_cached_layer_uses_overlay_without_layer_redraw` 现在另外数指针附近的深色
（描边）像素：CPU 67 / GPU 75，错一位时 GPU 是 0（测试失败）。这个测试也断言覆盖层只画 1～4 个实例（3 万点）；
单元测试 `instance_runs_find_every_range_of_an_element`、`hot_ranges_clip_to_the_drawn_instance_range`。

**3. 效果图集按内容共用离屏阴影块（`gpu/effects.rs`）。** 离屏阴影（不能用解析式的：渐变 / 图案填充、描边参与的阴影、
非矩形内容）的块在编译时算一个平移不变的内容键：每个绘制的种类、实例数据（位置减块原点、按 1/256 逻辑像素取整，其余
按位）、裁剪落在块内的部分（相对）、块的像素尺寸、下采样、σ；颜料号换成颜料记录在包围盒平移到块原点之后重新算出的内容
（`PaintTable::relative_key`，浮点去掉末 8 位尾数，接近 0 的取 0；颜料表为此记下每条记录的来源）。键相同就用已有的块
（这次捕获的内容丢掉），合成实例照旧按自己的范围放（阴影只取块的 alpha，颜色在合成实例里，所以不同颜色的阴影也共用）。
含文字的阴影（CPU 光栅的文字遮罩）、透明组（不在图集时要直接画自己的内容）、动画中的效果组（图集每帧按插值重画）不共用。
测试 `identical_shadowed_bars_share_one_atlas_region`（`paint_effects`）：12 根一样高的渐变柱带阴影 12 块 / 图集 1.19 MB →
2 块 / 158 KB（最右一根的阴影被绘图区裁掉一截，内容不同），与关掉共用（`gpu::scene::set_fx_region_sharing(false)`，只作用于
当前线程）逐像素相同；高度不同的 12 根仍是 12 块；每根柱的阴影都在自己右边。

**4. trail、文字、5 万行以上列式点的渐变 / 图案：没有做。** 三者都要改 shader 与实例布局（trail 实例加颜料号、
`anim_mix` 的字类型表跟着改；文字要自己的文字 pipeline 才能逐像素着色；列式点要"相对点中心"的颜料记录，否则每个点一条
记录会撑满颜料表），各自还要 CPU / GPU 对照用例，这一轮的时间不够，留到下一轮。

**回归**（合并 master 825e73d 之后，`/tmp/left-a/regress`）：`cargo fmt --check`、`cargo clippy --workspace --all-targets -D warnings`
（另加 eguichart `--features gpu,offscreen`）、`cargo test --workspace`（1317 个通过）、eguichart `--features gpu,offscreen` 全部测试
（release，含 `gpu_parity`、`animate`、`interact`、`paint_effects`、`gpu_robust`）、release 关卡（termframe / termchart `perf_gates`，
eguichart `perf_gates`、`scene_perf_gates`、`gpu_perf_gates`、`anim_perf_gates`、`interact_perf_gates`）默认并行与
`--test-threads=1` 各一轮都通过（负载 2.7～3.6；负载 10 时 `gpu_ten_million_points_density_and_line` 的后台构建 2.0 s 超过 1.5 s，
与本轮无关）。CPU 画廊（官网示例 429 个，`/tmp/g2-resolved-v4`）与 master 825e73d 的 eguichart 逐字节相同（0 / 429）；termchart
没有改动。G2 快照对照（`/tmp/left-b/g2-tests2/resolved`）：CPU 0.059 / 0.028 / 0.173 / 严格 0.311，GPU 0.058 / 0.028 / 0.172 / 0.310，
与 master 第 8 轮相同。应用截图（release，隔离 HOME / store，`/tmp/left-a/shots/`，看过）：100 万点散点悬停（tooltip、悬停点的黑色
描边画在覆盖层，`hover-1m-*`），12 根带阴影的渐变柱（共用图集块，每根的阴影在自己右下，`shadow-shared-bars-light`）。

### 2.22 第 10 轮（2026-12-01）：morph 中的颜料跟当前形状、效果图集回收、tooltip 文字不排版、密度 pass

用户要求同前：GPU 优先，重活不在 UI 线程，性能好过网页版，egui 画出 G2 的全部效果。探针与截图在
`~/.cache/gsdv-work/eg-r10/`（`probes/r10_*.rs`，不入库）。

**1. 渐变 / 图案在 morph 中跟着当前形状（§2.19 遗留）。** G 每帧按当前包围盒算渐变；以前 GPU 上颜料相同就用终点
包围盒的记录（柱子长高时渐变不跟着缩放），颜料不同按各自的包围盒。现在动画编译时给每个 morph 的着色图元的颜料记录
（终点的；颜料不同时也给起点的）建一条 `PaintEntry`（延迟、时长、缓动行、起点 / 终点参照包围盒、按种类的参数，
`paint::anim_params`），`prepare` 里与 `cs_mix` 同一个计算 pass 派发 `anim_paint.wgsl` 的 `cs_paint`：按缓动进度插值包围盒，
照 `PaintTable::record` 的几何部分重算记录的第 1 个 texel（G2 / CSS 线性、G 线性、两种径向、conic、图案单元原点），
`textureStore` 进颜料表（这种场景的颜料表多一个 `STORAGE_BINDING`）。颜料不同的一对仍按进度混合颜色，只是两种颜料
都按当前包围盒算。CPU 路径（插值参照包围盒）是对照：

| 中途帧 GPU 对 CPU（严格分，480×300，ppp 2） | 之前 | 之后 |
|---|---:|---:|
| 线性渐变柱 update，90 / 150 ms | 0.067 / 0.047 | 0.0014 / 0.0016 |
| 径向渐变柱 update | 0.338 / 0.231 | 0.0041 / 0.0046 |
| 线性渐变柱 scaleInY enter | 0.097 / 0.057 | 0.0034 / 0.0020 |
| 线性 → 径向（颜料不同） | 0.512 / 0.361 | 0.503 / 0.350（CPU 不混合颜料、直接换终点；GPU 按进度混合，语义本就不同） |

截图 `shots/item2-*`（径向渐变的圆心以前停在终点柱的中心，现在在这一帧柱子的中心）。

**2. 效果图集按预算回收（§2.19 遗留）。** 图集的 A、B 纹理挪进 `Mutex<Option<AtlasTex>>`；`CacheBudget::evict` 在层缓存与
图集里挑最久没用的回收（这一帧、上一帧用过的都不动；文字遮罩 C 留着，重画要从它复制）。`ensure_fx` / 动画的
`encode` 先记下"这一帧用过"再拿 `busy` 锁，回收也持 `busy` 再看是否最近用过，所以要画的图集不会在 `prepare` 与 `paint`
之间被回收；回收过的在下次 `prepare` 里按同样尺寸重新分配、重画。合成取样经 `FxAtlas::atlas_bind()`。
探针 `r10_atlas_evict`：36 张各 2.7 MB 图集的图（1400×900，ppp 2）依次画，总量停在 64～67 MB（预算 64 MiB = 67.1 MB；
以前会涨到约 98 MB）；第 0 张被回收后再画，与第一次逐字节相同（`shots/item4-chart0-{first,again}.png`）。

**3. 悬停：tooltip 的数字不交给 egui 排版（`tip_text.rs`），阴影网格缓存。** §2.21 量到悬停 p99 剩下的是 egui 0.37 给每段新文字
排版（harfrust 现编 shape plan）与 tooltip 阴影 6 个圆角矩形的 CPU 细分。按 (文字, 字体) 的 LRU 对每帧都是新数字的悬停没用，
所以换了做法：

- 只由 `0-9 . , - + % e 空格` 组成的文字按字符拼：每个字符在 egui 的 4 个亚像素档各排一次（`Fonts::galley_lead`，前导空白
  定档）并缓存；拼的时候照 egui 的光标累加（物理像素）与 `SubpixelBin` 分档算出每个字形的整数位置与档，取那一档的字符行
  放进同一个 `Galley`。字体对这些字符没有字距调整 / 连字时与整段排版逐顶点相同——每种字号第一次用时排一段 2 阶
  de Bruijn 序列（每个有序字符对都相邻出现一次，切成 20 段）核对每个字形的前进宽度与行高，有调整就这一字号退回整段排版。
  探针 `r10_tip_text`：ppp 1 / 1.25 / 1.5 / 2 下 12000 段数字，拼出的与 egui 排版的顶点（位置差 < 1e-3 px、uv、颜色）全部相同。
- 拼出的与整段排版的 galley 都进有界 LRU（256 段，键是哈希，命中再比文字，满了丢较旧的一半）：同一帧先量宽再画只拼一次。
- egui 清字体图集（满了、换字体、换 ppp）时它的 galley 缓存整个清掉；`TipFonts::new` 每帧排一段空串探针，`Arc` 变了就全部丢掉。
  探针用空串：不往字体图集里放字形（图集排布变了 CPU 光栅的采样会变，没有 tooltip 的画面必须与以前逐字节相同）。
- 预热：`show` / `show_scene` 在静止、指针不在图上的帧里每帧最多排 1 个单字符或 1 段字距核对（各约 7～10 µs，约 90 帧做完；静止帧 / 动画帧的 UI 关卡 p99 ≤ 80 µs），第一次悬停不再
  现排约 0.3～1 ms；离屏 CPU 路径不预热。缓存按线程，`tip_text::set_enabled(false)` 关掉（探针 A/B）。
- 阴影：egui 细分矩形前先取整到物理像素，所以按取整后框的像素尺寸缓存在原点细分好的网格（LRU 64），之后平移整数个物理像素
  （外扩量与下移乘 ppp 是整数时逐顶点相同）。`Sink::pixels_per_point` 告诉 tooltip 这是立即细分的 sink。

| 新数字串一段 | egui 排版 | 拼字 |
|---|---:|---:|
| p50 / p99 / max | 6.9 / 14.4 / 49 µs | 1.1 / 3.1 / 15 µs |

| 100 万点散点悬停 UI 线程（`r10_hover`，同一进程交替 A/B） | 缓存关 | 缓存开 | 没有 tooltip |
|---|---:|---:|---:|
| 负载 5～11：p50 / p99 | 36～57 / 89～152 µs | 19～32 / 82～107 µs | 5～9 / 27～54 µs |
| 负载 30：p50 / p99 | 98 / 893 µs | 52 / 333 µs | 15 / 105 µs |

关卡（`interact_perf_gates`）先显示 100 帧再悬停（预热，量的是稳定悬停），悬停 p99 300 → 200 µs（负载约 5 时 113～166 µs）。
负载 20 以上（这一轮大部分时间有别的代理在编译）master 与本轮都过不了 p50 80 µs，交替对照见上表。tooltip 的 PNG A/B：
GPU 逐字节相同，CPU 6～9 个像素差 ≤ 3/255（阴影网格平移的浮点末位），文字相同（`shots/crop5-*`）。

**4. 1000 万点密度 pass。** 临时开关逐段去掉做对照（负载 18）：累积 8.5、行前缀和 3.5、`cs_max` 6.5、着色 2、其余（清 buffer、
贴图、提交）4.5 ms。`cs_max` 以前每个非空像素对同一个地址做一次 `atomicMax`（约 200 万次串行原子操作），且按行 256 个一组。
现在一个工作组是 16 × 16 的像素块，组内共享内存树形归约，每块一次 `atomicMax`；`sums` 每格都被 `cs_prefix` 重写，不再先清。
最小值 22.1～22.3 ms（负载 5）→ 16.7～18.8 ms（负载 25），p50 23～24 → 17.5～21.3 ms；目标 25 ms 稳定达到，关卡 35 → 30 ms。
100 万点单类 / 多类密度图与 master 的 shader 逐字节相同（`r10_density`）。

**没有做（留给下一轮）：**

- trail、文字、5 万行以上列式点的渐变 / 图案（第 1 项）：trail 实例要加颜料号并改 `anim_mix` 的字类型表；文字要自己的文字
  pipeline；列式点要"相对点中心"的颜料记录。这一轮时间给了 morph 颜料与性能项。
- 动画中的效果组（第 3 项）：含文字的组（文字阴影的遮罩是上传时 CPU 光栅的，文字在动画里换 galley / 平移）、pathIn 的线 /
  面积、组员不同槽的组，动画期间仍不画效果。
- 颜料不同的一对 morph：GPU 按进度混合两种颜料，CPU / G 直接换成终点颜料。

**回归**（`~/.cache/gsdv-work/eg-r10/`）：eguichart `cargo clippy --all-targets -D warnings`（默认与 `--features gpu,offscreen`）、
`cargo fmt --check`、`--features gpu,offscreen` 的 lib 与全部非关卡测试（`gpu_parity`、`animate`、`interact`、`paint_effects`、
`gpu_robust`、`field` 等 14 个）都通过。CPU 画廊（官网示例 429 个）与 master 08afe51 的 eguichart 逐字节相同（0 / 429）；termchart
没有改动。G2 快照对照：CPU 0.059 / 0.028 / 0.173 / 严格 0.311，GPU 0.058 / 0.028 / 0.172 / 0.310，与 §2.21 相同。release 关卡逐个
单线程跑，与 master 的二进制在同一负载下交替（负载 6～8，这一轮别的代理一直在编译）：`perf_gates`、`scene_perf_gates`、
`anim_perf_gates` 两边都通过（master 的 `scene_perf_gates` 有一次擦边失败）；`gpu_perf_gates` 第一次 1M 静止帧 p99 擦边、重跑两次
49～53 µs 通过；`interact_perf_gates` 悬停 p50 / p99 本轮 64～124 / 151～619 µs，master 181～201 / 632～3193 µs（负载 8 时两边的
p50 都过不了 80 µs）。第一版预热每帧排 2 个单字符、动画帧也做，`anim_perf_gates` 的 p99 到 93 µs——改成每帧 1 步、动画中不做之后通过。

### 2.23 第 11 轮（2026-12-01）：trail 与大列式点的颜料、透明色标发灰、关卡收紧

探针与截图在 `~/.cache/gsdv-work/eg-r11/`（`probes/r11_*.rs`，不入库；`shots/`）。

**1. trail 的渐变 / 图案（§2.12 / §2.19 遗留）。** trail 的颜色取填充（G2 trail 的颜色属性是 fill），填充是渐变或只有 GPU
能画的颜料时交给 `Sink::painted`：新的 `PaintGeom::Trail`（顶点、半宽、代表色），参照包围盒是整条 trail 的外轮廓（各点按
半宽外扩）。GPU 编译成原来的 trail 实例（每段梯形 + 圆头），实例多一个颜料号（32 → 36 B；`anim_mix` 的字类型表加一个
颜料字，morph 中颜料不同时照旧按进度混合），`trails.wgsl` 片元先查颜料、再按这个像素的 alpha 算重叠处的叠加次数；交互
状态覆盖颜色时画实色。CPU 路径照旧画代表色（梯形 + 圆分块填充没有简单的渐变网格），输出逐字节不变。动画插值走
`Prim::Trail` 的规则（`geom_prim` / `prim_geom` 加了这一种）。

**2. 5 万行以上列式点的渐变 / 图案（§2.19 遗留）——做了又撤回（commit 28a6105，撤回 34e3aa6）。** 做法：列式模板带上
填充的颜料，`Sink::marker_paint` 登记一次（`SceneIr::marker_paints`），模板标记带编号 `Marker::paint`；GPU 每种颜料只建一条按
单位框 [-1, 1]² 的记录，点实例（28 → 32 B）带这个号，片元 `paint_fill_rel`：渐变按"到圆心的偏移 / 半径"取（按包围盒归一化的
渐变对 `center ± r` 与单位框给出同一个 t），图案按"偏移 + r − 1"取。图像是对的（下表），但颜料求值内联进 `points.wgsl` 后，
即使分支不走，每个点片元都变慢（Iris Plus 上寄存器压力）：`anim_perf_gates` 12 万点 morph 的 GPU 帧 p50 master 17.8 ms →
31.8 ms（同负载交替 3 次），把调用换成桩之后 19～24 ms。所以要给着色点单独的 pipeline / 片元入口（新的 `Draw` 种类，层缓存、
覆盖层、状态、动画都按种类分），留到下一轮；现在仍画代表色。

| 探针 `r11_paint`（480×300，ppp 2；参照 = CPU 画黑 / 白两遍得到覆盖率，再按 `Gradient::color` / `Texture::sample` 逐像素合成，4 × 4 子样本） | GPU 对参照 严格 / 容差 | CPU（代表色）对参照 |
|---|---:|---:|
| trail `l(0)` 红 → 蓝 | 0.0005 / 0.0000 | 0.057 / 0.027 |
| trail `r(0.5,0.5,0.7)` | 0.0020 / 0.0000 | 0.157 / 0.074 |
| trail lines 图案（旋转 45°） | 0.0087 / 0.0000 | CPU 的代表色是图案的白线色，画出来看不见 |
| 6 万行列式点 `l(0)`（6 个可见，参照用同样 6 个点的逐点着色；撤回的实现） | 0.0020 / 0.0000 | 0.048 / 0.023 |
| 6 万行列式点 `r(0.5,0.5,0.6)`（撤回的实现） | 0.0034 / 0.0000 | 0.163 / 0.075 |

顺带看到（没有改）：逐图元路径的点不认 `encode.shape` 的常量（画成圆），列式模板认（菱形）；同一份数据 6 行与 6 万行画出的
形状不同，与颜料无关（实色时 CPU / GPU 一致，都是圆）。

**3. "面积渐变发灰"。** `stocksAreaGradient` / `general__area__area-gradient` 本身不灰（白 → darkgreen，两个色标都不透明；
`r11_area_grad`：静止、悬停、enter 中途、GPU 对 CPU 严格 0.013～0.026，面积中段平均色两边相同）——对照图第三栏的灰是差异叠图。
真正发灰的是 README 记下的 `labelExceedAdjustBoundsMain`：`linear-gradient(-90deg, rgba(255,255,255,0) 0%, … 50%,
rgba(105,168,255,0.61) 100%)`。原因：色标存成预乘的 `Color32`，`rgba(255,255,255,0)` 只剩 (0,0,0,0)，`lerp_color` 在未预乘分量上
插值时把它当成透明的**黑**，中间是半透明的暗蓝。canvas（以及 SVG）规范是在未预乘分量上插值、保留透明色标的 RGB。
修法：`canvas::unmultiplied_stops` 从解析出的未预乘色标生成 `Gradient` 的色标，两端 alpha 不同的一段按精确公式补 15 个中间
色标（之间预乘线性插值，误差 < 0.2 / 255）；`Gradient::at` 在 alpha 不同的两个色标之间改成预乘插值（细分点之间最准，透明色标
的 RGB 不参与）。alpha 相同的段不细分、仍走 `lerp_color`，以前的渐变逐字节不变。CSS `linear-gradient`、G2 `l(…)` / `r(…)` 与
termchart 纹理的色标（`tc_stops`）都走它；GPU LUT 由 `Gradient::at` 取样，跟着变。

| `labelExceedAdjustBoundsMain` 对 G2 快照（严格 / 容差） | CPU | GPU |
|---|---:|---:|
| 之前 | 0.661 / 0.272 | 0.660 / 0.273 |
| 只改成预乘插值（中间试过） | 0.534 / 0.190 | 0.537 / 0.190 |
| 未预乘 + 细分（提交的） | 0.411 / 0.109 | 0.403 / 0.106 |

剩下的差异是面积伸到绘图区下面（y 定义域 [600, 900]，面积的基线在 0）——那是布局 / 比例尺（G2 保真轮）的事。
截图 `shots/item3-labelExceed-{gpu-before,gpu-after,cpu-after}.png`。

**4. 关卡（只改测试文件）。** 数字来自 `~/.cache/gsdv-work/perf-audit/`（master 在安静机器上的 13 次运行）。

| 关卡 | 实测 | 以前 | 现在 |
|---|---|---:|---:|
| 1000 万点换入 + 第一帧（`gpu_perf_gates`） | 点 25～65、折线 100～155（一次 405）、面积 55～135 µs | 单样本 < 400 µs | 点 3 张、折线 / 面积各 5 张新图的中位数 < 400 µs |
| 1000 万点密度 pass（10 次最小值） | 17.2～20.5 ms | 30 ms | 25 ms（= 设计目标） |
| 悬停帧 p99（`perf_gates`） | 115～122 µs，一次 428 µs | 5 ms | 1.5 ms |
| 20 万点拾取 p99 | 6.6～7.3 µs（p50 1.9） | 200 µs | 25 µs（关卡改名 `…_stays_under_25us`） |

每个关卡的注释里写了实测值与余量的理由（悬停关卡改名 `hover_frame_stays_under_1500us`）。本轮最后一次逐个单线程跑（负载 6～7）：
五组关卡全部通过；悬停 p99 120 µs、拾取 p99 6.9 µs、密度 pass 15.5 ms；1000 万点折线的换入 + 第一帧 5 个样本是
[947, 36, 68, 81, 84] µs——第一张图的冷启动尖峰又出现了一次（以前的单样本关卡会失败），中位数 81 µs。

**回归**（`~/.cache/gsdv-work/eg-r11/`）：CPU 画廊（官网示例 429 个）与 master 691880e 逐字节相同（0 / 429），GPU 画廊也是
0 / 429（没有示例用到 alpha 不同的渐变色标或 trail 颜料）；G2 快照对照 CPU 容差均值 0.047 / 中位数 0.025 / p90 0.121 → 0.120、
严格 0.291 → 0.290，GPU 0.046 / 0.024 / 0.120 → 0.045 / 0.024 / 0.119、严格 0.289 → 0.288（只有 `labelExceedAdjustBoundsMain` 变了）。
eguichart `--features gpu,offscreen` 的 lib 与全部非关卡测试（`gpu_parity`、`animate`、`interact`、`paint_effects` 等 14 个）、
clippy `-D warnings`（默认与 `gpu,offscreen`）、`cargo fmt --check` 都通过。

**没有做（留给下一轮）：**

- 文字的渐变 / 图案：文字是 egui 形状，要自己的文字 pipeline（字形网格 + 颜料号）。5 万行以上列式点的颜料：见第 2 项。
- 动画中的效果组（含文字的组、pathIn 的线 / 面积、组员不同槽的组）：GPU 动画把整组按起点 / 终点各编译一遍、记录用一个槽；
  组员不同槽时要按组员把实例（遮罩内容与正式内容两份）对回各自的槽，pathIn 的 `fx.z / w` 与颜料混合共用，文字阴影的遮罩是上传时
  CPU 光栅的。这一轮时间给了颜料与"发灰"。

### 2.24 第 12 轮（2026-12-01）：着色点单独的 pipeline、文字的颜料、动画中的效果组

探针、截图与数字在 `~/.cache/gsdv-work/eg-r12/`（`probes/r12_*.rs`，不入库；`shots/`、`notes.md`）。

**0. diagram 关卡复查。** 安静机器（1 分钟负载 3.2～3.4）上 master dcf96d3 的 `compound_flowchart_200` 单独跑 5 次：
layout cells 34.3～36.1 ms、pixels 33.2～33.9 ms（关卡 50 ms），全部通过；之前 57～80 ms 是负载造成的，不用二分。

**1. 5 万行以上列式点的渐变（§2.23 第 2 项重做）。** IR 一侧沿用撤回的 28a6105（`Marker::paint`、`SceneIr::marker_paints`、
`Sink::marker_paint`、按单位框建的相对颜料记录、`paint_fill_rel`）。GPU 一侧不再改点的 pipeline：

- 点实例保持 28 B：相对颜料的记录号 + 1 放在 `shape` 字的 8～15 位（低 8 位是形状、高 16 位是透明组的 opacity，
  中间本来空着）。为了让记录号放得进 8 位，`Compiler::set_marker_paints` 在编译任何图元之前先给前 255 种标记颜料建记录
  （1..=255 号）；更多的、或建不成的画代表色。
- 着色的点是新的绘制种类 `Draw::PaintedPoints`（与 `Points` 共用实例 buffer、交互状态的 bind group、覆盖层的热实例区间——
  `Draw::buf()`；pipeline 下标另算——`Draw::kind()`），用新的 `PipelineKind::PaintedPoints`（静止与动画两个变体）。
  它的着色器是 `points.wgsl` 的变体：源文里以 `// @painted: ` 开头的行在这个 pipeline 里去掉前缀、以 `// @unpainted`
  结尾的行删掉（`gpu/mod.rs` `painted_variant`）。于是没有颜料的点的着色器源文与以前只差注释，片元代价不变；场景里没有
  着色点时不取这个 pipeline。动画里形状字按 `LAYOUT` 取终点的（颜料号取终点的、不混合）；交互状态覆盖颜色时清掉颜料号。

| 探针 `r12_paint`（480×300，ppp 2；参照同 §2.23） | GPU 对参照 严格 / 容差 | CPU（代表色）对参照 |
|---|---:|---:|
| 6 万行列式点 `l(0)` | 0.0020 / 0.0000 | 0.048 / 0.023 |
| 6 万行列式点 `r(0.5,0.5,0.6)` | 0.0034 / 0.0000 | 0.163 / 0.075 |

| 12 万点 morph 的 GPU 帧 p50（`anim_perf_gates`，同负载 4.7～4.9 交替 3 次） | master | 本轮 |
|---|---:|---:|
| ms | 19.5 / 18.3 / 17.7 | 18.4 / 18.6 / 17.7 |

上一轮内联进 `points.wgsl` 的做法是 17.8 → 31.8 ms。`gpu_perf_gates` 两边都通过（本轮有一次 100 万点"换入 + 第一帧"冷启动
尖峰 450 µs，之后交替 6 次 45～64 µs，master 48～72 µs；这张图没有着色点，与本项无关）。点的图案填充：termchart 不给
point mark 解析纹理（5 万行以内也是代表色），不在本项。

**2. 文字的渐变 / conic 填充。** text mark 的填充是渐变（G2 `l(…)` / `r(…)`、CSS `linear-gradient`）或只有 GPU 能画的颜料
（conic 等，`fill_gpu`）时，`shape::paint_text` 把 `canvas.text` 交给 `Sink::painted`：新的 `PaintGeom::Text { color }`
（几何就是同一个 `Prim::Painted` 的 CPU 图元里的文字形状），参照包围盒是量出的文字框（按锚点放好，旋转时取外接矩形）。
CPU 路径照旧画代表色的文字（输出逐字节不变）。GPU 编译（`Compiler::painted_text`）：

- 按 egui 的规则细分 galley（`Tessellator::tessellate_text`，字形位置按物理像素取整），每个字形四边形对应字体图集里的一块；
  这块（外扩 1 像素）从 egui 字体图集复制进颜料表的图片图集（`PaintTable::glyph`，相同的块共用；字体图集每次编译取一次副本）。
- 字形顶点（24 B：位置、图片图集里的像素坐标、白色 × 整体不透明度、颜料号）是三角形列表，新的 `Draw::Glyphs` 与
  `PipelineKind::Glyphs`（`glyphs.wgsl`）：覆盖率按图片图集的 alpha 双线性取样（与 egui 按线性过滤取字体图集相同），
  颜色是这个像素的颜料色 × 覆盖率。不用新的 bind group：图片图集本来就在颜料表的 group 1 里。
- 不着色、照旧画 egui 文字（代表色）的情况：动画编译（文字在动画里由 UI 线程换 galley / 平移，字形顶点没有动画数据）、
  效果图集的内容、没有字体图集、图集满。有着色文字的场景"烘焙状态"（`bakes_state`：交互状态变化时重建场景，
  字形顶点没有状态 buffer）。

| 探针 `r12_paint` 文字（44 px 粗体三段，含 CJK 方框） | GPU 对 CPU 覆盖率的参照 | 同样的文字实色：egui GPU 对 CPU | GPU 对 GPU 覆盖率的参照 |
|---|---:|---:|---:|
| `l(0)` 红 → 蓝 | 0.172 / 0.0009 | 0.172 / 0.0008 | 0.0002 / 0.0000 |
| `r(0.5,0.5,0.7)` | 0.172 / 0.0010 | 0.172 / 0.0008 | 0.0017 / 0.0000 |
| CSS `linear-gradient(90deg, …)`，旋转 −20° | 0.132 / 0.0002 | 0.131 / 0.0001 | 0.0035 / 0.0000 |

（严格 / 容差。）对 CPU 覆盖率参照的严格分与"实色文字 egui GPU 对 CPU"相同——那是文字光栅本身的差异；用 egui GPU 文字画黑 / 白
两遍得到覆盖率的参照，着色文字只差千分之几，说明覆盖率与 egui 自己画的文字相同、颜料逐像素正确。截图 `shots/item1-text-*`、
`shots/item2-text-*-gpu-oracle.png`。

**3. 动画中的效果组。** §2.19 起 `AnimIr` 只留下"组员同一个槽、没有文字、不是 pathIn、中间没插退场图元"的效果组，GPU 动画把
整组按起点 / 终点各编译一遍、所有实例用一个槽的记录。现在：

- 编译动画中的一组时记组员表（`Compiler::member_marks`）：每个组员图元编译之前先排空细分缓冲，记下（组员下标, 每种实例数）；
  遮罩内容（`fill_part` 过滤后保留组员下标）、离屏透明组的内容与正式内容都经 `member_prim` 记。之后
  `member_owners` 把每种实例的区间分给各自的组员，`member_recs` 按组员的槽写记录，pathIn 的组员按自己那段实例算路径长度
  （`path_s`，起点 `s0`；遮罩与正式内容各算一份，同样的几何得到同样的长度）。静止编译不记表，行为与以前相同。
- `AnimIr` 的保留条件改成：有动画中的组员、没有文字 / 形状组员、组内没有插入退场图元。组员不同槽（例如一个面积换数据时
  多出一段：第一段按轮廓 morph、新的一段淡入）、pathIn 的线 / 面积，效果都跟着动画。

| 探针 `r12_anim`（480×300，ppp 2；"阴影墨量" = 灰色像素的暗度，按图宽三等分） | master dcf96d3 | 本轮 | 静止画面 |
|---|---|---|---|
| 折线 pathIn 1000 ms，500 ms 时 | 效果组 0，[0 0 0] | 效果组 1，[860 422 0] | [781 824 746] |
| 面积 pathIn，500 ms 时 | 效果组 0，[0 0 0] | 效果组 1，[1402 840 0] | [1608 1655 1565] |
| 面积换数据后多一段（两个槽），500 / 1000 ms 时 | 效果组 0，0 | 效果组 1，3501 | 4552 |

退回（fallbacks）都是 0；动画结束的画面与静止画面严格分 0（换数据那一例两边都是 0.017：静止 spec 里多一条黑色轮廓，
动画结束时没有——master 一样，与本项无关，留着）。截图 `shots/item3-*`。

**没有做：** 含文字的效果组（文字阴影：liquid / gauge 文字、标签阴影）动画期间仍不画效果。文字的遮罩是上传时按字体图集在
CPU 上光栅的，动画里文字由 UI 线程按进度换 galley、平移；要跟上就得每帧在 UI 线程重光栅（重活），或者让文字遮罩走 GPU
（本轮的字形 pipeline 能画进图集，但字形顶点没有动画数据，要把文字的平移 / 换 galley 也放进 `anim_mix`）。只是淡入、
位置与文字都不变的文字组可以把合成实例单独成层、按槽的透明度贴（像素场的做法），留到下一轮。

**回归**（`~/.cache/gsdv-work/eg-r12/`）：CPU 画廊（官网示例 429 个）与 master dcf96d3 逐字节相同（0 / 429），GPU 画廊也是
0 / 429（没有示例用到文字颜料、5 万行以上的着色点）；G2 快照对照与 master 相同：CPU 容差均值 0.043 / 中位数 0.025 / p90 0.111、
严格 0.281，GPU 0.042 / 0.024 / 0.106、严格 0.279。eguichart `--features gpu,offscreen` 的 lib 与全部非关卡测试（`gpu_parity`、
`animate`、`interact`、`paint_effects` 等 14 个）、clippy `-D warnings`（默认与 `gpu,offscreen`）、`cargo fmt --check` 都通过。
release 关卡逐个单线程跑（负载 2.6～3）：五组全部通过；悬停 p99 109 µs、拾取 p99 7.9 µs、10 万点面积 p50 6.8 ms、密度 pass
21.5 ms、12 万点 morph UI p50 6.9 µs；之后与 master 的 `anim_perf_gates` 交替 3 次，12 万点 morph 的 GPU 帧 master
20.7 / 19.4 / 18.8 ms、本轮 19.7 / 19.6 / 20.6 ms。

### 2.25 第 13 轮（2026-12-01）：动画中的文字阴影、动画中的着色文字、字形的交互状态

探针、截图与数字在 `~/.cache/gsdv-work/eg-r13/`（`probes/r13_text.rs`、`probes/r13_state.rs`，不入库；`shots/`、`notes.md`）。

**做法：文字的运动放进 GPU 动画数据。** §2.24 末尾的两个方案里选了通用的一个（"只淡入的文字组单独成层"的便宜方案不再需要）：

- 字形顶点（§2.24 的 `GlyphVertex`，24 B）成为第 7 种实例（`scene::INST_KINDS`、`kind_counts`、`inst_of`）：动画字表
  `LAYOUT[6]` = 位置插值、uv 取终点（起点草稿的图片图集不同）、颜色插值 × 透明度、颜料号（不同时片元混合）；字形 buffer 在
  动画场景里也是计算着色器的输出；状态的图元号、状态 bind group 也按它分。`glyphs.wgsl` 有了 `vs_anim` 与状态，颜料号 0 是
  实色（顶点色 = egui 细分出的文字颜色 × 整体不透明度）。
- 字形段 `TextRun`（终点的文字形状、到起点的平移、可见的缓动进度窗口）：没有过渡文字时一段；数值标签的过渡文字
  （`Tween`）每个预排的 galley 一段，窗口是 `Tween::apply` 选中它的进度区间（`Tween::window`：按数值取时边界在数值 × scale
  跨过 `lo + k − 0.5` 处，按进度取时在 `k / n` 处），再加终点文字一段（[1, ∞)）。CPU 的位置是
  `lerp(f, t, p) − a·(w_i − lerp(w0, w1, p))·方向`，对进度 p 仍是线性的，每段的起点 / 终点各自按锚点修正后 GPU 线性插值就是
  同一个位置——UI 线程不再换 galley。
- 记录的效果字 + 16 表示带窗口（`rec[10..12]` = [lo, hi)，与 pathIn 的长度共用，文字没有 pathIn）：`anim_mix.wgsl` 在窗口外
  把透明度置 0、效果写 −1，字形的 `vs_anim` 把顶点移出裁剪体。
- 编译：动画中的效果组（`AnimIr` 现在保留有文字组员的组，只排除图片等别的 egui 形状）给每个文字组员建字形段
  （`Compiler::text_runs`，按组员下标；起点草稿 `text_from`），遮罩内容与正式内容都画成字形，`offscreen_shadow` 对这些组员
  不再做 CPU 光栅遮罩——遮罩随插值后的字形每帧重画。动画中的着色文字（组外）同样建一段画成字形（第 2 项）。实色文字不在
  效果组里时仍是 egui 形状、UI 线程移动（便宜，且与 egui 自己的文字逐像素相同）。
- 顺带修的：`PaintTable::is_empty` 只看记录，只有实色字形（只有图集里的覆盖率块、没有记录）的场景不上传颜料表，字形全透明；
  现在图集非空也上传。静止的阴影组里的着色文字以前没有进遮罩（静止的渐变文字没有阴影），现在按它的文字形状光栅。
  效果组里颜料相同的组员，起点草稿的颜料号换成终点的（之前起点用的是草稿自己颜料表的号，没被观察到出错，但不对）。

| 探针 `r13_text`（480×300，ppp 2；阴影墨量 = 灰色像素的暗度；文字差异 = 与 CPU 同一时刻的画面相比，彩色像素里某通道差 > 40 的个数，静止帧给出光栅差异的底） | master 4fcad4e | 本轮 | 静止画面 |
|---|---|---|---|
| 文字 fadeIn 1000 ms + 阴影，250 / 500 / 750 ms 的墨量 | 0 / 0 / 0（效果组 0） | 151 / 278 / 381（效果组 1） | 456 |
| 文字 y 20 → 80、数值 10 → 90（过渡文字）+ 阴影：墨量 | 0 | 297～370 | 409 |
| 同上，500 ms 帧对"中间状态"（y 50、"50"）的静止图 严格 / 容差 | 0.483 / 0.209 | 0.058 / 0.0001 | — |
| 渐变文字 y 20 → 80 + 阴影：500 ms 帧对中间状态的静止图 | 1.000 / 0.500（代表色、没有阴影） | 0.070 / 0.0001 | — |
| 6 根柱的标签阴影，换数据（标签移动 + 数值过渡）：效果组 | 0 | 6，中间帧的数字与位置同 CPU（29…64） | — |
| 渐变文字 fadeIn（无阴影）：左 / 右半边彩色像素的平均 R − B，500 ms | 0 / 0（代表色） | 61 / −63（终点 117 / −125） | — |

fallbacks 都是 0。截图 `shots/<case>-<ms>-{new,master}.png`（`text-fade`、`solid-move-tween`、`grad-move`、`labels-update`、
`painted-*` 的帧序列）。

**UI 线程与 GPU 的代价**（`r13_text ui`：200 根柱、每个标签带阴影，换数据动画，同负载交替 3 次；负载 15～16）：

| | master | 本轮 |
|---|---:|---:|
| 动画帧 UI 线程 p50（µs） | 169 / 169 / 169（负载 6 时 86～88） | 5.2 / 4.9 / 5.0（负载 6 时 2.0～2.7） |
| GPU 帧 p50（插值 + 画，ppp 2；ms） | 2.25 / 2.18 / 2.16（不画阴影） | 4.70 / 4.56 / 4.82（每帧重画 200 块阴影：内容 + 两遍模糊） |

master 的 UI 线程每帧移动、换 200 个 egui 文字形状；本轮这些文字是字形，UI 线程只发 paint 回调。

**第 3 项：字形的交互状态。** 字形顶点逐个带图元号（`IdTrack` 第 7 种），`glyphs.wgsl` 按状态：填充覆盖色替换颜料与顶点色
（保留整体不透明度）、透明度乘上去、隐藏的移出裁剪体；悬停覆盖层像网格一样整段画（不在热集合的顶点被状态剔除）。
`bakes_state` 不再因为字形烘焙。探针 `r13_state`（3 段渐变文字，elementHighlight、inactive opacity 0.3、active fill
#00aa00）：之前每次状态变化重建（generation 1 → 2 → 3），现在不重建（1 → 1 → 1），与烘焙的画面比严格 0.0075 / 0.0059、
容差 0.0014 / 0.0011（active 的绿色文字以前是 egui 文字，现在是字形）。

**没有做 / 剩下的：**

- 着色文字的数值过渡：`Tween` 只给实色文字对建（CPU 帧也只对它们换 galley），着色的数值标签动画中显示终点数字。
- 标签（`labels`）的渐变填充：标签照旧画代表色（静止也是），与本轮无关。
- 组里的文字画字形失败（没有字体图集、图片图集满）时退回 egui 文字：这时它不跟着动、遮罩里没有它（极少见）。
- 每个过渡文字的 galley 都是一段字形：上万个带阴影 / 着色的数值标签、按数值预排 256 步时顶点数可观（受
  `ANIM_BYTE_BUDGET` 约束，超出不播 GPU 动画）。
- 阴影组每帧重画图集：GPU 帧随组数增加（上表 200 组 +2.5 ms）；CPU 路径照旧不画效果。

**回归**（`~/.cache/gsdv-work/eg-r13/`）：CPU / GPU 画廊（官网示例 429 个）与 master 4fcad4e 逐字节相同（0 / 429、0 / 429：
没有示例在动画里有文字阴影，静止的着色文字阴影也没有示例用到）；G2 快照对照不变（CPU 容差 0.043 / 0.025 / 0.111、严格 0.281，
GPU 0.042 / 0.024 / 0.106、严格 0.279）。clippy `-D warnings`（默认与 `gpu,offscreen`）、`cargo fmt --check` 通过。
`anim_perf_gates` 与 master 交替 3 次（负载 14～15）：12 万点 morph GPU 帧 master 20.0 / 18.9 / 20.6 ms、本轮
18.9 / 20.1 / 21.6 ms；10 万柱 enter 1.72 / 1.82 / 2.09 ms 对 1.81 / 2.18 / 1.96 ms。
eguichart `--features gpu,offscreen` 的 lib 与全部非关卡测试（`gpu_parity`、`animate`、`interact`、`paint_effects` 等 14 个）
通过（lib 里 debug 计时的 `triangulate_large_jagged_polygon_is_fast` 在负载 10+ 时超时一次，单独跑 0.8 s 通过，canvas 未改）。
release 关卡逐个单线程跑：负载 10～12 时 perf / scene / gpu 关卡有计时失败，同负载下 master 也失败（gpu 关卡冷启动尖峰、
`bars_300` 第一帧 p99 248 µs）；负载 4～5 时本轮五组都通过（gpu 关卡密度 pass 11.5～14.9 ms，master 12.2 ms），
`scene_perf_gates` 本轮 2 / 2 次通过、master 同时段 0 / 2。

## 3. 渲染架构

### 3.1 总体

```text
             后台（background_runtime + spawn_blocking，可并行）                                  UI 线程
┌──────────────────────────────────────────────────────────────────────────────┐
│ termchart prepare（不变）                                                    │
│   → eguichart layout（G2 computeLayout、刻度、标签、图例；用 egui::Context    │
│     作为 Fonts 测量文字；Context 是 Send + Sync）                            │
│   → SceneBuilder：把 Plan 编译成场景 IR                                       │
│       · 静态组件：网格线、轴线、刻度 → 线实例                                 │
│       · 图元：按 mark 族分组的实例数组（SoA，比例尺输入空间，见 3.3）         │
│       · 多边形：earcut / 面积带状三角化（一次）                               │
│       · 渐变表、图案参数、动画 from/to 配对                                    │
│       · 文字：(锚点, 字号, 颜色, 文本, 旋转) 列表（galley 在 UI 线程从缓存取）│
│       · 拾取用的空间索引                                                       │
│   → 有 GPU：device.create_buffer + queue.write_buffer（后台）                  │
└──────────────────── AppEvent::ChartSceneReady { id, generation, Arc<ChartScene> } ┘
                                                                                      │
UI 线程 handle_app_event：替换 Arc（O(1)），旧场景随 Arc 释放（wgpu 延迟销毁）          ▼
UI 线程 ui pass：Chart::show_scene(ui, &scene, &state)
   ├ 输入 → 空间索引查询 → actions（经 AppEvent 应用）
   ├ painter.add(egui_wgpu::Callback::new_paint_callback(rect, ChartPaint { scene: Arc, uniforms }))
   ├ 文字、tooltip：egui Shape::Text / 少量 Shape（有界）
   └ next_frame：动画中 → 按 uiloop max_frame_rate 唤醒
GPU（egui-wgpu 渲染阶段，仍在 UI 线程，但只录制命令）：
   prepare：写 uniform（≤ 1 KB）；需要时在 egui encoder 上做离屏 pass（层缓存、密度、模糊）
   paint：set_pipeline / set_bind_group / draw(0..6, 0..instances) × 每个 mark 族
```

### 3.2 场景 IR（两条路径共用）

`Canvas` 现在暴露的那组方法（`fill`、`fill_rings`、`fill_gradient`、`stroke`、`line`、`circle`、`rect`、`text`、`image`）
本身就是一套图元词汇。改动方式：

- 新增 `crates/eguichart/src/scene.rs`，定义 `trait Sink`（方法签名与 `Canvas` 现有方法一致），实现有两个：
  - `TessSink`：现在的 `Canvas`，改个名字，行为不变。它是 CPU 路径，也是离屏 PNG 的参照。
  - `SceneSink`：把图元记录成 `ChartScene`（按族分组的实例数组 + 多边形网格 + 文字列表）。
- `shape.rs`、`paint.rs`、`axis.rs`、`legend.rs`、`label.rs`、`gtree.rs`、`liquid.rs` 改成面向 `&mut dyn Sink` 编程。
  每种 mark × shape 的画法只写一份，GPU 和 CPU 两条路径的语义天然一致。
- 大数据 mark（point / line / area / interval / cell，并且只用连续或分类比例尺、没有逐元素自定义 shape）走**列式快路径**：
  不经过 `Element`，直接从 termchart 的列和比例尺参数生成实例（§3.10）。`Element` 每个 datum 都要分配 `Vec` 和 `Arc<str>`，
  这正是 100 万散点 layout 要 4 s 的原因。

### 3.3 坐标与比例尺放进 shader

实例里存的是**比例尺输入**（数据值），不是像素：

- 连续值存 f32，并先减去一个 f64 基准（时间戳在后台减去 `x0`，避免 f32 精度损失）；
- 分类值存序号。

vertex shader 里按 uniform 做映射：

```text
uniform ScaleX/ScaleY { kind: linear|log|pow|sqrt|time|band|point, domain[2], range[2], base/exponent, band{step,bandwidth,offset} }
uniform Coord        { kind: cartesian|transpose|polar|theta|radial, plot_rect, inner/outer radius, start/end angle }
vertex:  data → scale(normalized 0..1) → coord(px) → clip
```

- **缩放、平移、slider 窗口、流式窗口滑动、resize 拉伸，都只改 uniform**，不重新上传。G2 的 nice 刻度会变，
  这时轴和网格要重新布局：这部分在 CPU 上、量小。
- 极坐标：直边在极坐标下会变成弧，所以柱子、扇形用专门的 sector SDF（§3.4），线条在后台按角度细分后再交给 shader 映射。
- 比例尺参数由 termchart 共享核心导出（`ScaleDesc` → `ShaderScale`，§7.2）。shader 映射和 termchart 的 `Scale::map`
  按同一份测试向量对拍。

### 3.4 mark 族 → GPU 技术

| mark / 图元 | 技术 | 每实例数据 | 说明 |
|---|---|---|---|
| point（circle、square、diamond、triangle、hexagon、cross、plus、hyphen、tick、bowtie 及各自的 hollow 版） | 实例化四边形 + 片元 SDF，抗锯齿 `clamp(0.5 - d·ppp, 0, 1)` | x, y（f32×2）、size（f16）、fill / stroke（u32×2，sRGB 预乘前）、shape + 状态位（u16） | 一次 draw 画一个 mark 的全部点 |
| interval、rect、cell（直角） | 实例化圆角矩形 SDF，四角半径各自独立 | x0, x1, y0, y1、radius[4]（f16×4）、颜色 | `radius` 对应 G2 的 `radiusTopLeft` 等 |
| interval（极坐标：饼、环、玫瑰、径向柱） | 实例化扇形 SDF（内外半径、起止角、圆角） | r0, r1, a0, a1、圆角、颜色 | 覆盖范围是包住扇形的四边形；圆角扇形按 G2 的 `radius` 语义 |
| line、trail、link、vector、connector、lineX / lineY | 实例化线段：每个实例是 p[i]→p[i+1]，从 storage buffer 读 p[i-1]、p[i+2] 来做 miter / round / bevel 连接；端头 butt / round / square；虚线用后台算好的累计长度做 `fract(s / period)`；trail 的变宽在相邻点之间插值（实际做法见 §2.10：单独的 trail pipeline，每段梯形 + 圆头） | 点数组（storage）、每系列 uniform | `miterlimit` 的语义与 `canvas.rs` 现在一致（转角 > ~150° 时断开）；平滑曲线（`path.rs` 的 monotone / catmull / step）在后台展开成折线 |
| area、density 轮廓、polygon、geo choropleth、funnel、自定义 path | 后台三角化一次，缓存到 GPU；边缘抗锯齿用 1 px feather 环（同 epaint） | 顶点 + 索引 | **面积用带状三角化**（上下沿配对成四边形，O(n)），不走 earcut。这会修掉 §1.2 里的 O(n²) |
| box、boxplot、gauge、liquid、sankey 节点 / 边、chord | 拆成上面几种图元 | — | liquid 的波浪裁剪（Greiner–Hormann）继续在后台 CPU 上做 |
| 文字（刻度、标签、标题、图例、tooltip） | **继续用 egui galley**（`Shape::Text`，egui 字体纹理） | — | 数量有界：label transform 会隐藏重叠，屏幕上最多几百个。只有当 text mark 达到 10 万级时，才在 P5 之后考虑 SDF 字形图集 |
| 图片（image mark、图形树 image、图例图片） | egui 纹理（现在的 `image.rs`）；image mark 多时打成图集，实例化带纹理四边形 | uv、rect | 解码仍在后台 |
| 渐变（G2 `l(…)` / `r(…)`，以及 conic） | 片元着色：每实例带一个渐变 id，指向一张 256×N 的 RGBA8 LUT 纹理（每行一个渐变）；线性渐变 t = dot(p - p0, dir)，径向 t = 距离，conic t = atan2 | 渐变 id（u16） | 逐像素精确，不用再像 `paint.rs` 那样按色标把多边形切成条带 |
| 图案（dot、line、square） | 片元程序化：按间距、尺寸、角度算 SDF | 图案 id → uniform 数组 | 不再在 CPU 上把图案裁剪成几何 |
| 阴影（`shadowBlur`、`shadowColor`、`shadowOffsetX/Y`） | 矩形 / 圆 / 圆角矩形：解析式模糊阴影（erf 近似，单 pass）；任意形状：在 `prepare` 里把遮罩画进离屏纹理 → 两遍可分离高斯模糊 → 在 `paint` 里合成 | — | 多 pass 只出现在有阴影的 mark 上 |
| heatmap mark（G2 的点 → 模糊 → 色带） | `prepare` 里把高斯核以加法混合 splat 进 R16F 纹理，`paint` 里用色带 LUT 着色 | — | 与 G2 heatmap 的 `gradient`、`maxOpacity`、`blur` 参数对应 |
| 过绘严重的点（§3.10） | 计数纹理（R32F / R16F 加法混合）→ 色带 / alpha 映射；有颜色通道时，每个类别一个通道（RGBA16F ×2，≤ 8 类） | — | 每个点都参与，不降采样 |

所有 pipeline 的输出遵守 egui-wgpu 的颜色约定。目标格式是非 sRGB 时，egui-wgpu 用 `fs_main_gamma_framebuffer`，在 gamma 空间
做预乘混合，我们的 shader 也必须在 gamma 空间输出预乘色，和 egui 的 Mesh（也就是 CPU 路径）保持一致的观感。
pipeline 的 `multisample.count` 必须等于 eframe 的 `multisampling`（gsdv 没设置，等于 1）；`format` 取
`RenderState::target_format`。

### 3.5 动画放到 GPU 上

```text
后台（数据变化时）：from = 旧场景的实例，to = 新场景的实例；按 Element.key / 列式 key 配对：
  同 key → update（morph）；只在新场景 → enter；只在旧场景 → exit（保留到动画结束）
  形状不同的 morph（rect → path 等）：两边都重采样到同样的 N 个顶点（后台）
GPU：两个实例 buffer 同时绑定（from / to），uniform：t_global、每 mark 的 duration / delay / easing id
  vertex：t = ease(clamp((t_global - delay_i) / dur, 0, 1))；attr = mix(from, to, t)
  scaleInX/Y、growInX/Y：缩放原点 / 裁剪窗口在归一化空间里随 t 变化
  zoomIn：绕中心缩放；fadeIn / fadeOut：乘 alpha
  pathIn：片元按累计长度 s 丢弃 s > t·total（精确，与 G2 按路径长度一致）
  waveIn：极坐标片元按角度丢弃 a > a0 + t·sweep
UI 线程每帧：写 t_global（16 B）+ 录制同样的 draw → O(1)，与数据量无关
```

`ease` 的曲线（CSS `cubic-bezier`、d3 的各种缓动）先在 CPU 上采样成 256 项 LUT，作为 1D 纹理；shader 里查表。
曲线的定义仍然只在 `animate.rs` 一处。动画期间的唤醒交给 uiloop 的 `max_frame_rate`，不再固定 8 ms。

### 3.6 静态层缓存

```text
图层：背景 + 网格 + 轴线 ─┐
      图元（重）         ─┼─ 层缓存纹理（物理像素，RGBA8，每张图一张）
      数据标签、轴文字   ─┘   （文字仍是 egui Shape，画在缓存之上）
      交互覆盖：高亮图元的重画、十字线、框选、tooltip ← 每帧画，量小
```

- 不是所有图都缓存。按估计的 GPU 成本决定：实例数 × 平均覆盖像素 > 阈值（例如 > 5 万实例，或上一次测到的 GPU 时间 > 2 ms），
  或者开了阴影 / 模糊，才渲染进缓存纹理，之后每帧只是一次贴图（< 0.1 ms GPU）。
- 缓存失效条件：场景代数、尺寸、ppp、样式状态（高亮 / 选中 / 图例过滤）。
  只有悬停变化时不失效：悬停元素在覆盖层里单独重画，其余元素的 inactive 状态通过 uniform 的不透明度做全层调制。
  G2 的 inactive 状态样式通常是 mark 级的统一不透明度，所以可以这样做；如果 inactive 样式改的是颜色或描边，
  就让缓存失效后重画（这种情况少见）。
- 缓存的渲染在 `CallbackTrait::prepare` 里，用 egui 提供的 encoder 做离屏 pass。
  缓存纹理属于这张图的 `ChartGpu` 资源，资源在场景到达时由后台创建，不在回调里分配（§5.2）。

### 3.7 悬停与拾取：选 CPU 空间索引

| | GPU ID buffer（离屏画元素 id → 异步回读） | CPU 空间索引（后台建好） |
|---|---|---|
| 延迟 | `map_async` + poll：1～3 帧之后才知道悬停的是谁，tooltip 跟不上指针 | 同一帧，µs 级 |
| G2 语义 | 只能给出"像素下面是谁"。G2 折线的 tooltip 是按 x 找最近（`series` 模式），框选是区域查询，都不是像素拾取 | 能直接表达：按 x 二分、最近邻、矩形查询、逐元素精确测试 |
| 回退路径 / 终端 | 只有 GPU 路径有 | CPU 路径共用；终端 hit test 也可以复用 |
| 测试 | 依赖 GPU | 确定性的单元测试 |
| 成本 | 每次交互一次离屏 pass + 回读 | 后台建索引（100 万点估计 10～20 ms），查询 < 10 µs |

**结论：用 CPU 空间索引。** 具体做法：

- 点和矩形：均匀网格，或者 x 已排序时用 x 分桶；
- 折线：每个系列按 x 有序，二分查找；
- 多边形：先用 bbox 筛出候选，再做精确的点在多边形内测试。

索引建在后台，随 `ChartScene` 一起到达。坐标用归一化空间，所以缩放和平移之后也不用重建。

### 3.8 交互状态

高亮、选中、图例过滤在 GPU 上是一个每实例的状态字节数组（`u8` storage buffer）加 mark 级的状态样式 uniform：

- 悬停一个元素：在覆盖层重画它，加上 `has_active` uniform，不写 buffer；
- 选中 / 图例过滤变化：只写变化的那些字节（`queue.write_buffer` 局部更新），或者对整类别用 uniform 掩码。

### 3.9 流式追加

```text
后台：push_rows → prepare（窗口有界）→ 新行转成实例 → 环形 buffer 的尾部 write_buffer（只上传新行）
      x 窗口滑动 → 只改 ScaleX uniform 的 domain（老数据不动）
      窗口外的行：环形 buffer 的头指针前移（draw 的实例范围分两段）
      y 定义域变化（nice 刻度）→ 只改 uniform + 轴重新布局
UI 线程：收到 AppEvent → 换 Arc / 更新实例范围 → 画（O(1)）
```

`crates/gsdv-gui/src/workspace/live_panel.rs` 现在 `push_rows + prepare` 发生在 UI 线程上，P1 起改成派发到后台，结果用 AppEvent 送回。
iperf 一类的每次追加只上传 5 行 × 16 B。M4 管理的折线系列例外：新数据只影响尾部若干像素列，所以只重算并上传最后几个桶。

### 3.10 超大数据（1000 万点）

| 情形 | 做法 | 是否丢信息 |
|---|---|---|
| 折线，点数远大于像素列数 | 在**物理像素列**上做 M4（首、末、最小、最大）。Jugel 等人（VLDB 2014，*M4: A Visualization-Oriented Time Series Data Aggregation*）证明，在 1 px 宽的桶上 M4 对折线光栅化没有误差。后台建一个 min/max 多级金字塔（类似线段树，O(n) 建，O(W log n) 查），缩放和平移时直接查金字塔，不重新扫描 | 光栅化结果无损 |
| 散点，过绘轻 | 实例化 SDF。实测：100 万点约 16 ms GPU（Iris Plus，1920×1080）。超过阈值时只渲染一次进层缓存，悬停帧就是贴图 | 无 |
| 散点，过绘重（N × 点面积 > k × 绘图区面积，k 约 4） | 自动切到密度渲染：每个点向计数纹理加 1 → 用色带 / alpha 映射。实测 1000 万点约 20 ms，100 万点约 3 ms。悬停时仍可以查空间索引，给出点或局部计数 | 无：每个点都计入；只是视觉编码从"每点一个圆"变成"计数 → 颜色" |
| 1000 万点首次绘制 | 渐进绘制：每帧画 100 万实例进层缓存（约 16 ms GPU / 帧），10 帧画完，期间显示已经画完的部分；或者直接用密度模式 | 无 |
| 内存 | 每个点在 GPU 上约 10～12 B（x、y 用 f32，颜色序号 u16），1000 万点约 120 MB；探针测得 adapter 的 `max_buffer_size` 是 2048 MB，单个 buffer 装得下。CPU 侧大 mark 不建 `Element`，只保留 termchart 的列 | — |

渲染模式是"自动 / 逐点 / 密度"。是否作为 eguichart 的扩展键暴露在 spec 里（G2 没有这个概念），需要用户决定（Q5）。

### 3.11 继续留在 CPU 的部分及原因

以下这些都留在 CPU（后台线程）：

- spec 解析、数据变换、mark 变换、比例尺推断；
- d3 风格的 ticks / nice；
- G2 布局（`computeLayout`、`placeComponents`）、文字测量；
- 数据标签的位置与标签变换（重叠避让）；
- 图例、tooltip 的内容；
- 曲线插值、三角化、M4 金字塔、动画 key 配对、空间索引。

原因：

1. 这些步骤分支多、数据量和元素数无关或很小，放到 GPU 上没有收益。
2. 需要字体度量。
3. 必须与终端后端和 CPU 回退路径**逐字节一致**，G2 语义只能有一份实现（termchart + eguichart 的布局）。
4. 它们只在数据或尺寸变化时运行，从来不在每帧里运行。

## 4. 回退与正确性

### 4.1 CPU 路径

以下情况走 CPU 路径：

- `RenderState` 不存在（glow 渲染器）；
- adapter 是 `DeviceType::Cpu`；
- eguichart 编译时没开 feature `gpu`；
- 离屏、测试、画廊。

CPU 路径就是现在的 `TessSink`（今天的 `Canvas`）。CPU 路径也要从这次改造里受益：

- 布局和细分移到后台：`Output` 在后台生成，随 `ChartSceneReady` 送达，UI 线程只做 `painter.add`；
- 面积带状三角化；
- 动画按 `max_frame_rate` 唤醒；
- 软件 adapter 上，大数据一律按密度 / M4 降级，并且限制实例数（例如 > 20 万点就用 CPU 分箱后的密度图，画成一张 egui 纹理）。

### 4.2 GPU 与 CPU 的图像对照测试

```text
crates/eguichart/tests/gpu_parity.rs   （feature "gpu"；没有 adapter 时打印原因后跳过，不算失败）
  for spec in 固定集合（每个 mark 族 × 直角 / 极坐标 × 渐变 / 图案 / 虚线 / 圆角 / 动画中间帧 t=0.5）:
    cpu = offscreen::render（现在的软件光栅，TessSink）
    gpu = wgpu headless：Instance → request_adapter(HighPerformance) → 离屏 Rgba8Unorm 纹理
          → 同一 egui 帧：egui 的 Mesh 用 egui_wgpu::Renderer 画，图表用我们的 pipeline 画
          → copy_texture_to_buffer → map_async → RGBA
    比较：复用 compare.rs 的两种分数（严格分 / 2 px 邻域容差分）
    断言：容差分 < 0.01，严格分 < 0.08（SDF 抗锯齿和 feather 抗锯齿边缘不同；阈值在 P0 用实测值定）
```

能不能在测试 / CI 里跑：

- **这台机器能跑**：探针已经证明 wgpu 在 macOS 上不用窗口就能拿到 Metal adapter 并完成离屏渲染。
- 仓库现在的 CI（`.github/workflows/nightly-release.yml`、`windows-artifact.yml`）只做 `make build` 和发布，不跑测试。
  以后加测试 CI 时：
  - macOS runner 有 Metal（虚拟化 GPU），可以跑；
  - Linux runner 没有 GPU，可以装 mesa 的 lavapipe（Vulkan 软件实现，wgpu 自己的 CI 就是这么做的），
    也可以跳过，只跑 CPU 测试。
- 跳过时测试打印 `no wgpu adapter: …`，不会默默变绿。

### 4.3 G2 快照对照

`examples/compare.rs` 和 `examples/gallery.rs` 新增 `--backend cpu|gpu`（gpu 需要 feature `gpu` 和 adapter），两条路径都出报告。
README 里"容差分均值 0.072"这类数字按后端分两行。验收要求：

- **GPU 路径的分数不差于 CPU 路径**；
- P1 的 IR 重构前后，CPU 路径的 PNG **逐字节相同**。

## 5. 线程与事件

### 5.1 准备在哪里跑

| 工作 | 位置 | 结果 |
|---|---|---|
| spec 解析、prepare | 现有 `spawn_markdown_chart_build`：`background_runtime.spawn` + `tokio::task::spawn_blocking` | `AppEvent::MarkdownChartPrepared`（不变） |
| 布局 + 场景构建 + GPU 上传 | 新的 `spawn_chart_scene_build`，同样跑在 `spawn_blocking` 里。输入：`Arc<Prepared>`、尺寸、ppp、影响布局的状态、主题、`Option<ChartGpu>`（device / queue 的克隆和 pipeline 句柄） | `AppEvent::ChartSceneReady { owner, id, generation, scene: Arc<ChartScene> }` |
| Live Panel 追加 | push → prepare 已经在后台（e2b37f5，`Chart::fork` / `adopt_prepared`）；P1 在同一个后台任务里接着做增量场景（环形 buffer 尾部写入） | 现有的 `AppEvent::LivePanelView` |
| pipeline 编译 | 第一次需要图表时在后台编译（这台机器每条约 45 ms），完成后发 `AppEvent::ChartGpuReady`，事件处理把句柄放进 `Renderer::callback_resources` | 编译完成之前，图表走 CPU 路径 |

这些都遵守 `docs/gui-event-architecture.md`：

- 后台不修改 UI 状态，结果作为 AppEvent 回来；
- 事件处理只替换 Arc；
- 结果事件本身就是重绘请求，不再另外请求重绘。

**防抖与代数**：同一张图正在构建时，新的尺寸或数据只记下"最新请求"，当前构建完成后再派发一次；结果按 `generation` 丢弃过期的。

**resize 期间**：旧场景按 uniform 把图元拉伸到新尺寸，绘制区的 uniform 立即生效；轴和文字沿用旧布局，直到新场景到达（1～2 帧）。
是否接受这个短暂不一致，见 Q6。

### 5.2 GPU 资源的创建与销毁

- **创建**：buffer、纹理（层缓存、密度纹理）、bind group 都在后台构建时创建，随 `ChartScene` 交给 UI 线程。
  回调（`prepare` / `paint`）平常**只写 uniform**（`queue.write_buffer`，≤ 1 KB）。会在回调里分配的例外（§2.20）：
  - 层缓存纹理被预算回收（或上传时预算不够没分配）后这张图又被画、预算放得下时，在 `prepare` 里重新分配；
    ppp / 尺寸变了时不分配，直接画这一层、等后台的新场景；
  - 像素场第一次重画层缓存时分配累积 buffer / bind group，之后留在 `GpuField` 里复用（> 32 MiB 的每次临时分配）；
  - 同一场景一帧画在第二个位置时分配一个视图槽（最多 8 个，之后复用）；
  - 动画中的效果组、层缓存的重画各用自己的 encoder 并立即提交。
- **销毁**：`ChartScene` 由 `Arc` 持有，可能被以下几方共同持有：
  - 被替换前的状态；
  - 已经提交给 egui、还没执行的 `PaintCallback`；
  - 动画的 from 场景。

  最后一个引用释放时，wgpu 资源的 `Drop` 只是登记销毁，真正的释放由 wgpu 在 GPU 用完之后进行。这种 drop 在任何线程都安全，
  在事件处理里也足够便宜。
- 场景对象被移出可见区后（预览滚走、Markdown 文档关闭），按 LRU 释放 GPU 侧（§6.4 的预算），保留 CPU 侧的 Plan，滚回来时重新上传。

### 5.3 egui 一帧多次 `ui`（multipass）

- `show_scene` 每个 pass 只做三件事：Arc 克隆、算 uniform、`painter.add(Callback)`，都是 O(1)。
  egui 丢弃的 pass 的形状（包括 callback）不会执行，所以多次调用安全。
- 只有确定不会被丢弃时（`ctx.will_discard()` 为假）才收集"需要构建场景"的命令。沿用 `markdown_chart.rs` 现在的做法。
- 文字 galley 走 egui 的 galley 缓存，多次 pass 不重复排版。

## 6. 性能目标与关卡

### 6.1 UI 线程每帧（960×540 pt，ppp 2；GPU 路径）

| 场景 | 现在（实测 p50 / p99） | 目标 p50 / p99 | 关卡（约 2.5 倍余量） |
|---|---:|---:|---:|
| 静止图（任意数据量，场景已到达） | 37 µs～218 µs（小图）；10 万散点 113 ms；100 万散点 1.65 s | ≤ 30 / 80 µs | p99 < 200 µs |
| 悬停（命中 + tooltip + 录制） | 68 / 194 µs（5×60 折线）；100 万散点无法交互 | ≤ 60 / 150 µs，与数据量无关 | p99 < 400 µs（100 万点散点） |
| 流式 60 fps（iperf 每帧追加） | 1.00 / 1.35 ms（全在 UI 线程） | UI 线程 ≤ 50 / 120 µs；后台每次 ≤ 1 ms | UI p99 < 300 µs |
| 动画帧 | 0.64～0.69 ms（300 柱 / 1 万点），随 N 增长 | ≤ 30 / 80 µs，与 N 无关 | p99 < 200 µs |
| 首帧 / 重新布局（UI 线程部分） | 25 ms（300 柱）、117 ms（1 万面积）、22 ms（100 万折线）、7.9 s（100 万散点） | UI 线程 ≤ 50 µs（全在后台） | p99 < 200 µs |
| 后台：100 万点 layout + 场景 + 上传 | — | ≤ 150 ms | < 400 ms |
| 后台：1000 万点 | — | ≤ 1.5 s（含 M4 金字塔 / 密度），期间有进度 | < 4 s |

### 6.2 GPU 时间预算（目标机器：Iris Plus 这类集显；有独显时按 1/3～1/5 估）

| 场景 | 预算 | 依据 |
|---|---:|---|
| 静止 / 悬停帧（有层缓存） | ≤ 0.3 ms / 图 | 一次贴图 + 覆盖层 |
| ≤ 1 万实例的图，全量重画 | ≤ 1 ms | 10 万 SDF 圆实测 2.9 ms |
| 10 万实例全量重画（缓存失效那一帧） | ≤ 4 ms | 实测 2.9 ms |
| 100 万点重画 | ≤ 16 ms，只在失效时做一次；超过时分帧渐进 | 实测 16.1 ms |
| 1000 万点密度 | ≤ 25 ms，只在失效时做一次 | 实测 19.9 ms |

GPU 关卡（`tests/gpu_perf_gates.rs`，没有 adapter 时跳过）：

- 有 `Features::TIMESTAMP_QUERY` 时测 GPU 时间，否则测 submit + wait 的墙钟时间；
- 上限是本机实测的 2.5 倍；
- 同时断言 UI 线程的录制成本 < 200 µs（与 N 无关）。

### 6.3 现有关卡

`crates/eguichart/tests/perf_gates.rs`（CPU 路径：100 万点 < 75 ms、Top 20 < 12 ms、流式 < 12 ms、悬停 p99 < 5 ms）继续保留，
也继续通过。新增两项：

- `examples/bench.rs` 按 prep / layout / paint / tess / 上传字节数分列输出（把探针并进来）；
- CPU 路径的面积图 3 万点 < 20 ms 关卡（防 O(n²) 回归）。

### 6.4 内存

| 项 | 预算 |
|---|---|
| 实例数据 | 每个 mark 实例 12～24 B；动画期间 from / to 两份 |
| 层缓存 | 物理像素 × 4 B（960×540 @2x ≈ 8.3 MB / 图）；可见图才保留 |
| 密度纹理 | 物理像素 × 4 B（R32F），只有密度模式有 |
| 每个 Markdown 文档 | GPU ≤ 64 MB（超出按 LRU 释放不可见图的 GPU 侧） |
| CPU 侧 | 大 mark 不建 `Element`；每点 ≤ 24 B（termchart 列 f64 ×2 + 颜色序号） |

### 6.5 与网页版 G2 的比较（估计，未实测）

G2 v5 默认通过 `@antv/g` 的 canvas 渲染器画图：每个元素一个 `DisplayObject` 的保留式场景图，动画也是逐元素驱动的。
浏览器的 canvas 2D 本身由 GPU 加速，但瓶颈在 JS 侧逐元素的场景图和样式计算。按这个结构估计：

- 1 万个元素时，首次渲染在百毫秒量级；
- 10 万个元素时在秒量级；
- 100 万点不在 G2 的设计范围内（网页上的百万点通常交给 deck.gl / regl 这类 WebGL 库）。

**这些是估计，没有在这台机器上测过。** 如果要硬数字，可以用 puppeteer + Chrome 加载 G2，`performance.now()` 计时
`chart.render()`，按同样的 4 个场景测（Q9）。目标：

- 中小图交互不输网页版（悬停、动画帧 ≤ 0.1 ms 的 UI 线程成本，网页版做不到）；
- 10 万～1000 万点达到 WebGL 库的量级，比 G2 快 1～3 个数量级。

## 7. 迁移计划

每个阶段都要保持全绿：`cargo test`、`cargo clippy`、`crates/termframe` / `termchart` / `eguichart` 的 perf_gates。
另外，termchart 画廊在 `/tmp/g2-harness/resolved` 上 100×30 的输出要**逐字节不变**。

### 7.1 阶段

| 阶段 | 内容 | 能单独发布的理由 | 验收 |
|---|---|---|---|
| **P0 基础设施** | **已完成**（§2.6：渲染器切到 wgpu、删除 glow、选卡、关于页、透镜；§2.7：eguichart 的 `gpu` feature / `ChartGpu` / headless 骨架 / bench 分列 / 动画唤醒；面积带状三角化更早已完成）。原计划：eframe 加 `wgpu` feature，保留 `glow`；`crates/gsdv-gui/src/workspace/app.rs` 在 `run_native` 前探测 adapter、选渲染器（设置项 + `GSDV_GPU` 环境变量）；日志和关于页显示 adapter；黑洞透镜按 Q2 的结论迁移；eguichart 新 feature `gpu`（依赖 `egui-wgpu = "0.37"`、`wgpu = "30"`、`bytemuck`）、`ChartGpu`（device / queue / pipeline 缓存）、headless 测试骨架、bench 分列。顺带修两个 CPU 路径问题：面积带状三角化、动画唤醒改用 `max_frame_rate` | 图表仍走 CPU 路径，只是跑在 egui-wgpu 上 | 应用在 wgpu 上功能等价；终端、编辑器、预览的帧时间对比 glow 不劣化（P0 报告里列出数字）；透镜按决定实现；全部测试通过 |
| **P1 场景 IR + 后台布局** | **已完成**（§2.7；出入见 §2.7 末）。`scene.rs`（`Sink`、`TessSink`、`SceneSink`）；`shape.rs` 等改成面向 `Sink`；`Chart::build_scene`（后台）/ `Chart::show_scene`（UI）；gsdv 的 `ChartSceneReady` 事件；Live Panel 追加的场景构建也放进已有的后台 prepare 任务（push + prepare 已在后台，e2b37f5） | 只有 CPU 后端，但 UI 线程上不再有 layout 和细分 | CPU 路径 PNG 逐字节不变；UI 线程关卡：首帧 / 重新布局 ≤ 200 µs |
| **P2 点、线** | **已完成**（§2.8；列式快路径在 P3 开头补上，§2.11；金字塔接入留给 P7，出入见 §2.8 末）。点 SDF pipeline（全部 point shape）、线段 pipeline（连接、端头、虚线、trail）、轴 / 网格线；`ShaderScale` / `ShaderCoord`（直角坐标）；termchart 列式快路径（point / line）；M4 改到物理像素列 + 金字塔；CPU 空间索引（让悬停能用） | 点、线类图走 GPU，其余 mark 仍走 CPU（同一张图里混合：`Sink` 按图元能力分流） | gpu_parity（点、线）；100 万点散点静止帧 UI ≤ 80 µs；画廊两个后端分数 |
| **P3 矩形、面积、多边形** | **已完成**（§2.9～§2.11：SDF 与 parity 见 §2.9，trail / 合并层见 §2.10，列式快路径与打开大文档见 §2.11；出入见各节）。圆角矩形 / 扇形 SDF；极坐标 uniform；面积带状 + 多边形 earcut（后台）；box、funnel、link、vector、sankey、chord、geo | 覆盖 G2 画廊的绝大多数 mark | gpu_parity 扩到全部 mark 族；画廊 GPU 容差分 ≤ CPU |
| **P4 渐变、效果** | **已完成**（§2.12 渐变 / 图案，§2.13 阴影 / 透明组，§2.14 CPU `fill_polygon` 法线与截图里的小问题；出入见各节）。渐变 LUT（线性 / 径向 / conic）、图案、解析阴影、离屏模糊、透明组 | — | 渐变 / 图案 / 阴影专项对照 |
| **P5 密度、超大数据** | **已完成**（§2.15；出入见该节末）。层缓存纹理、渐进绘制、密度模式（自动阈值）、heatmap mark；1000 万点关卡 | — | 1000 万点：UI ≤ 80 µs / 帧，后台 ≤ 1.5 s，GPU 密度 ≤ 25 ms |
| **P6 动画** | **已完成**（§2.16；出入见该节末）。from / to 实例 buffer、缓动 LUT、enter / update / exit 全部类型、形状重采样 morph；删除 `Anim::frame` 的逐帧克隆（CPU 路径也改成每帧只插值、不重新布局） | — | 动画帧 UI ≤ 80 µs；t=0.5 中间帧和 CPU 路径对照 |
| **P7 拾取、交互** | **已完成**（§2.17；出入见该节末）。GPU 状态字节 buffer（选中、图例过滤局部写入）、框选的区域查询、slider / 缩放走 uniform、精确形状测试 | — | 交互回归测试（现有 `interact.rs` 测试两条路径都跑） |

顺序和题目要求一致：基础设施 → 点 / 线 → 矩形 / 面积 → 渐变 / 效果 → 密度 → 动画 → 拾取。只有一处调整：拾取的最小部分
（空间索引）要在 P2 随点、线一起提前上线，否则 GPU 化的图没法悬停；P7 做的是其余交互。

### 7.2 termchart 共享核心与 eguichart 的分工

| 进入 termchart 共享核心（与后端无关；终端输出不变） | 留在 eguichart |
|---|---|
| `ShaderScale` 导出：`ScaleDesc` / `Scale` → (kind, domain, range, base / exponent, band 参数, f64 基准) + 对拍测试向量 | 全部 wgpu 代码（pipeline、WGSL、`ChartGpu`、层缓存、密度） |
| 列式 mark 几何 `MarkColumns`（point / line / area / interval / cell 的 SoA 输出：比例尺输入值、颜色序号、尺寸、key 序号），终端可以选用、不强制 | `Sink`、`TessSink`、`SceneSink`、场景 IR |
| M4 金字塔（`stat.rs` 的 `m4` 扩展：多级 min / max，O(W log n) 查询），终端的 M4 也可以用 | SDF、渐变 LUT、动画 shader |
| 空间索引（归一化空间：网格 / x 二分），终端的命中测试可以复用 | 像素布局（G2 computeLayout 移植，现状不变） |
| 动画配对（按 key 匹配 enter / update / exit、形状重采样） | 拾取后的像素级精确测试 |

每一处 termchart 改动都要满足：`cargo test -p termchart`、`perf_gates` 通过，画廊 100×30 逐字节不变。新代码只是增加 API，
终端现有调用路径不切换。

### 7.3 风险

| 风险 | 影响 | 缓解 |
|---|---|---|
| 黑洞透镜在 wgpu 下无法同帧读 framebuffer | 视觉效果改变 | Q2；方案 1 有界可做 |
| wgpu 的启动成本（device 286 ms、pipeline 每条约 45 ms） | 冷启动变慢 | device 创建和字体扫描并行；图表 pipeline 在第一次需要时在后台编译，期间走 CPU 路径 |
| 不同 GPU 的抗锯齿 / 浮点差异 | 测试不稳定 | 用容差分数比较；阈值按实测确定；CPU 路径仍是快照参照 |
| egui-wgpu 的颜色空间（gamma 混合）、MSAA 必须一致 | 图表和 UI 颜色、边缘不一致 | 统一 shader 输出约定（§3.4 末）；P0 用纯色、半透明叠加的测试图校验 |
| f32 精度（时间戳、大坐标） | 抖动、错位 | 后台减 f64 基准；缩放到极深时重新设基准 |
| Linux 驱动差异（Wayland / X11 + Vulkan、Optimus） | 选卡错误或崩溃 | 允许 `GSDV_GPU=glow` / `WGPU_BACKEND` 覆盖；adapter 信息写日志 |
| 独显耗电 | 笔记本续航 | Q3：默认按用户要求选高性能，提供"省电"选项 |
| `Sink` 重构牵涉面大（shape / axis / legend / label / gtree / liquid） | P1 工作量 | 用 CPU 路径 PNG 逐字节不变作为硬关卡，分模块迁移 |
| 后台布局用 `egui::Context` 测字体，会和 UI 线程争锁 | 偶发卡顿 | galley 走缓存；P1 实测锁等待时间，必要时给后台一份字体快照 |
| 同一张图里 GPU / CPU 混合（P2～P3 过渡期） | z 序错误 | `Sink` 按图元顺序切批，GPU 段和 egui Shape 段交替提交（egui 的 callback 和 Shape 按添加顺序绘制） |

## 8. 新增和修改的主要类型（草案）

```text
crates/eguichart/src/
  scene.rs     trait Sink；TessSink（原 Canvas）；SceneSink；ChartScene { generation, plan: Arc<Plan>, layers, text, index, gpu: Option<SceneGpu> }
  build.rs     Chart::build_scene(&self, size, ppp, state, fonts, gpu: Option<&ChartGpu>) -> Arc<ChartScene>（后台）
  index.rs     SpatialIndex（网格 / x 二分），query_point / query_rect
  gpu/mod.rs   ChartGpu { device, queue, pipelines: Arc<Pipelines>, target_format, sample_count, info: AdapterInfo }
  gpu/points.rs  gpu/segments.rs  gpu/fills.rs（矩形、扇形、网格）  gpu/gradient.rs  gpu/effects.rs（阴影、模糊）
  gpu/density.rs  gpu/cache.rs（层缓存）  gpu/anim.rs  gpu/shaders/*.wgsl
  chart.rs     Chart::show_scene(ui, &Arc<ChartScene>, &ChartState) -> ChartResponse；
               ChartPaint: egui_wgpu::CallbackTrait（prepare：写 uniform / 离屏 pass；paint：draw）
crates/termchart/src/
  scale.rs     ShaderScale；stat.rs  M4Pyramid；columns.rs  MarkColumns；index.rs（可选共享）
gsdv：
  crates/gsdv-gui/src/workspace/app.rs  渲染器探测与选择（run_native 之前）
  crates/gsdv-gui/src/workspace/app_markdown_chart.rs  spawn_chart_scene_build；AppEvent::ChartSceneReady / ChartGpuReady
  crates/gsdv-gui/src/workspace/live_panel.rs  追加搬到后台
  glow_gravity_lens.rs（已删除）→ crates/gsdv-gui/src/workspace/gravity_lens.rs（wgpu）
```

## 9. 用户已做的决定（2026-11-23）

1. **整个应用改用 wgpu**（用户原本就想要），glow 删除。
2. **黑洞透镜**：保留现有效果。实现方式：整帧（准确说是透镜之前的全部 UI）画到离屏纹理后做后处理（§2.4 的方案 1
   "只扭曲浮层自己的内容"作废）。P0 评估后没有自己接管 winit 循环，而是给 egui-wgpu 打补丁，理由见 §2.6。
3. **不考虑电池**：一律优先独显。
4. **连集显都没有的机器**：以代码复杂度最低为准 —— 只用 wgpu（系统软件 adapter 自动兜底），不保留 glow；
   连软件 adapter 都没有时明确报错。
5. **resize 时文字晚 1～2 帧**：按耗时选择 —— 小图在 UI 线程同帧重新布局（< 1 ms，无延迟），只有大数据图表才放到
   后台、接受 1～2 帧延迟。
6. 其余问题（密度模式开关、测试 CI、显存预算等）按本文推荐默认值执行。

以下是原来列出的问题，保留作记录。

## 9. 需要用户决定的问题

1. **Q1 整体换 wgpu**：同意把 `eframe::Renderer::Glow` 换成 `Renderer::Wgpu`（glow 只作为没有硬件 GPU 时的后备）吗？
   这是本设计的前提。如果坚持 glow，GPU 化仍然可以做（实例化 / FBO / 浮点纹理都有），但上传必须在 UI 线程分帧，
   没有 compute，也不能显式选卡和报告。
2. **Q2 黑洞透镜**：wgpu 下同一帧读不到已经画好的 UI。选哪一种：
   - (a) 只扭曲浮层自己的内容（推荐）；
   - (b) 用截图回读、延迟一帧（贵）；
   - (c) 去掉透镜？
3. **Q3 选卡策略**：用电池时也坚持用独显吗？建议设置项"GPU：高性能（默认）/ 省电 / 跟随电源"，再加环境变量覆盖。
4. **Q4 无硬件 GPU 时**：渲染器用 glow + 软件 GL，还是 wgpu 的软件 adapter（lavapipe / WARP）？两种情况下图表都走 CPU 路径。
5. **Q5 密度模式的 spec 表达**：要不要加一个 eguichart 扩展键（例如 `style.renderMode: "auto" | "marks" | "density"`，
   终端忽略）？默认 `auto`（过绘超过阈值时自动切换）可以接受吗？
6. **Q6 resize 时的短暂不一致**：图元立即按 uniform 拉伸，轴和文字 1～2 帧后才更新到新布局。可以接受吗？
   不接受的话，小图仍然在 UI 线程同步布局（有界），只有大图走后台。
7. **Q7 像素一致性的标准**：GPU 的 SDF 抗锯齿和 CPU 的 feather 边缘不会逐像素相同。快照参照继续用 CPU 路径，GPU 只要求容差分。
   可以吗？
8. **Q8 测试 CI**：现在没有跑测试的 CI。是否新增 macOS runner（可以跑 GPU 对照），并在 Linux 上用 lavapipe 跑？
9. **Q9 网页版基准**：是否值得用 puppeteer + G2 实测网页版的 4 个场景，把 §6.5 的估计换成数字？
10. **Q10 每个文档的 GPU 内存预算**：64 MB 合适吗？

## 附录 A：探针

都在 `/tmp/gpu-design/`，一次性使用，不进仓库：

- `probe-cpu`：依赖本 worktree 的 eguichart / termchart。按场景拆分 prep / layout / paint / tess 的耗时，统计顶点数和每帧字节数。
  运行：`CARGO_TARGET_DIR=/tmp/gpu-design/target cargo run --release -- 2 [static|hover|stream|anim|big|areaN]`。
- `probe-gpu`：wgpu 30 headless。枚举 adapter，测量上传、实例化 SDF 圆、SDF 线段、R16F 加法密度在 10 万 / 100 万 / 1000 万点下的耗时。
- 测量环境：MacBook（i7-1068NG7，Intel Iris Plus，32 GB），macOS 15（Darwin 24.6），机器 load 2～4。数字只代表这台机器，
  用作"之前"和"可行性"的量级参考。
